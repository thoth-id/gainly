use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;

use std::sync::Arc;

use api::{ArtworkHooks, CoreHandle, IconHooks, SoundHooks, VideoHooks, load_or_create_token, serve};
use branding::{API_PORT, ENV_API_PORT, PRODUCT_NAME};
use control::driver::DriverProfile;
use control::platform::Platform;
use control::{AudioRuntime, Control, Mailbox, Message, connection_closed, submitter, subscribe};
use feature_discord::DiscordRuntime;
use feature_media::MediaRuntime;
use feature_noise_suppression::NoiseSuppression;
use feature_now_playing::NowPlayingRuntime;
use feature_soundboard::Soundboard;
use feature_talk::Talk;
use feature_video::{VideoParts, output_window_closed};
use model::{LoadSource, StateStore};
use tokio::net::TcpListener;

mod logging;
mod native;

/// EX_SOFTWARE: launchd starts the app again because `KeepAlive` is on.
const HANG_EXIT_CODE: i32 = 70;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() -> ExitCode {
    let platform = native::platform();
    if let Err(error) = logging::init(&platform.directories.logs()) {
        eprintln!("file logging disabled: {error}");
    }
    // The main thread serves the run loop that keeps NSWorkspace's app list current; the core runs beside it.
    let main_loop = Arc::clone(&platform.main_loop);
    let stop_loop = Arc::clone(&main_loop);
    let core = match thread::Builder::new().name("core".to_string()).spawn(move || {
        let result = run(platform);
        stop_loop.request_stop();
        result
    }) {
        Ok(core) => core,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: cannot start the core thread: {error}");
            return ExitCode::FAILURE;
        }
    };
    main_loop.run();
    let outcome = core.join().unwrap_or_else(|_| Err("the core thread panicked".to_string()));
    let code = match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            eprintln!("{PRODUCT_NAME}: {error}");
            ExitCode::FAILURE
        }
    };
    logging::flush();
    code
}

/// Leaves at once, without closing devices or removing listeners: those are Core Audio calls,
/// and the one that hung may be the reason they would hang too.
fn exit_for_restart() -> ! {
    logging::flush();
    std::process::exit(HANG_EXIT_CODE)
}

fn run(platform: Platform) -> Result<(), String> {
    let support = platform.directories.support();
    let cache = platform.directories.cache();
    let token = load_or_create_token(&support).map_err(|e| format!("cannot prepare the token file: {e}"))?;

    let store = StateStore::new(&support);
    let loaded = store.load();
    for warning in &loaded.warnings {
        tracing::warn!("{warning}");
    }
    if loaded.source == LoadSource::Defaults {
        tracing::info!("starting with default settings");
    }

    let images_dir = support.join("images");
    let removed = feature_video::images::remove_unreferenced(&images_dir, &loaded.state);
    if removed > 0 {
        tracing::info!(removed, "removed image files the state no longer lists");
    }

    let sounds_dir = support.join("sounds");
    let removed = feature_soundboard::remove_unreferenced(&sounds_dir, &loaded.state);
    if removed > 0 {
        tracing::info!(removed, "removed sound files the state no longer lists");
    }

    let icons = Arc::clone(&platform.icons);
    let decode = feature_soundboard::decoder(platform.decoder.clone());
    let profile = DriverProfile::production();
    let (messages_tx, messages_rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(loaded.state.clone(), submitter(messages_tx.clone()));
    core.set_connection_closed(connection_closed(messages_tx.clone()));
    let subscriptions = subscribe(&platform, &messages_tx);
    let mailbox = |id| Mailbox::new(messages_tx.clone(), id);
    let media = MediaRuntime::spawn(Arc::clone(&platform.pause_media), Arc::clone(&platform.apps), mailbox(feature_media::ID))
        .map_err(|e| format!("cannot start the media worker: {e}"))?;
    let artwork_dir = cache.join("artwork");
    let now_playing = NowPlayingRuntime::spawn(Arc::clone(&platform.now_playing), Arc::clone(&platform.apps), artwork_dir.clone(), mailbox(feature_now_playing::ID))
        .map_err(|e| format!("cannot start the now playing worker: {e}"))?;
    let discord = DiscordRuntime::spawn(&support, mailbox(feature_discord::ID)).map_err(|e| format!("cannot start the discord worker: {e}"))?;
    let runtime = AudioRuntime::new(platform, profile).map_err(|e| format!("cannot start the device worker: {e}"))?;
    let canvas = loaded.state.video.canvas;
    let stored_sounds = loaded.state.sounds.clone();
    let control = Control::new(loaded.state, runtime, store, core.clone(), subscriptions);
    let video_platform =
        native::video_platform(canvas.fps, (canvas.width, canvas.height), output_window_closed(messages_tx.clone()));
    let preview_core = core.clone();
    let VideoParts { runtime: video_runtime, preview } = feature_video::launch(
        video_platform,
        canvas,
        images_dir.clone(),
        Arc::new(move || preview_core.preview_wanted()),
    )
    .map_err(|e| format!("cannot start the video worker: {e}"))?;
    core.set_video(VideoHooks { preview: preview.provider(), images_dir, submit_image: mailbox(feature_video::ID).callback(|upload| upload) });
    core.set_sounds(SoundHooks {
        sounds_dir: sounds_dir.clone(),
        decode: decode.clone(),
        submit_sound: mailbox(feature_soundboard::ID).callback(|upload| upload),
    });
    core.set_icons(IconHooks { icons, cache_dir: cache.join("icons") });
    core.set_artwork(ArtworkHooks { dir: artwork_dir });
    feature_soundboard::spawn_loader(sounds_dir.clone(), decode, stored_sounds, mailbox(feature_soundboard::ID));
    let control = control
        .register(video_runtime)
        .register(Talk::default())
        .register(NoiseSuppression::default())
        .register(Soundboard::new(sounds_dir))
        .register(media)
        .register(now_playing)
        .register(discord)
        .with_hang_handler(|_| exit_for_restart());
    let control_thread = control.spawn(messages_rx).map_err(|e| format!("cannot start the control thread: {e}"))?;

    let server = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start the async runtime: {e}"))?;
    let port = api_port();
    let outcome = server.block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("cannot listen on 127.0.0.1:{port}: {e}"))?;
        tracing::info!(port, "api listening");
        tokio::select! {
            result = serve(listener, core, token) => result.map_err(|e| format!("api stopped: {e}")),
            _ = shutdown_signal() => {
                tracing::info!("shutting down");
                Ok(())
            }
        }
    });

    let _ = messages_tx.send(Message::Shutdown);
    let _ = control_thread.join();
    drop(preview);
    outcome
}

/// The port from `branding.toml`, or the one in `ENV_API_PORT` for trial runs next to a running core.
fn api_port() -> u16 {
    std::env::var(ENV_API_PORT).ok().and_then(|p| p.parse().ok()).unwrap_or(API_PORT)
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
        std::future::pending::<()>().await;
        return;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
}
