//! Runs the real server on an ephemeral loopback port against a fake control thread.

mod client;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use api::{CoreHandle, DecodedSound, ImageUpload, PreviewProvider, Request, SoundHooks, SoundUpload, VideoHooks, serve};
use model::{Meters, MixMeters, State, apply};
use serde_json::Value;
use tokio::net::TcpListener;

const TOKEN: &str = "feedfacefeedfacefeedfacefeedfacefeedfacefeedfacefeedfacefeedface";

fn fake_core() -> CoreHandle {
    let slot: Arc<OnceLock<CoreHandle>> = Arc::new(OnceLock::new());
    let for_submit = Arc::clone(&slot);
    let core = CoreHandle::new(
        State::new(),
        Box::new(move |request: Request| {
            let Some(core) = for_submit.get() else { return };
            let mut state = (*core.state()).clone();
            let outcome = apply(&mut state, request.command).map_err(|e| e.to_string());
            if outcome.is_ok() {
                state.revision += 1;
                core.publish_state(state);
            }
            let _ = request.reply.send(outcome);
        }),
    );
    let _ = slot.set(core.clone());
    core
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn http_rules_and_websocket_flow() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let core = fake_core();
    tokio::spawn(serve(listener, core.clone(), TOKEN.to_string()));

    let meters_core = core.clone();
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");

        let page = client::http(port, "GET", "/", &[], "").unwrap();
        assert_eq!(page.status, 200);
        assert!(page.headers.contains(&format!("{}={TOKEN}; HttpOnly; SameSite=Strict; Path=/", branding::COOKIE_NAME)), "{}", page.headers);

        assert_eq!(client::http(port, "GET", "/api/v1/state", &[], "").unwrap().status, 401);
        assert_eq!(client::http(port, "GET", "/api/v1/state", &["Authorization: Bearer nope"], "").unwrap().status, 401);
        let state = client::http(port, "GET", "/api/v1/state", &[&bearer], "").unwrap();
        assert_eq!(state.status, 200);
        assert_eq!(json(&state.body)["revision"], 0);
        let cookie = format!("Cookie: {}={TOKEN}", branding::COOKIE_NAME);
        assert_eq!(client::http(port, "GET", "/api/v1/state", &[&cookie], "").unwrap().status, 200);

        let wrong_host = client::http(port, "GET", "/api/v1/state", &[&bearer, "Host: evil.example"], "").unwrap();
        assert_eq!(wrong_host.status, 403);
        let wrong_origin = client::http(port, "GET", "/api/v1/state", &[&bearer, "Origin: https://evil.example"], "").unwrap();
        assert_eq!(wrong_origin.status, 403);
        let own_origin = format!("Origin: http://127.0.0.1:{port}");
        assert_eq!(client::http(port, "GET", "/api/v1/state", &[&bearer, &own_origin], "").unwrap().status, 200);

        let body = r#"{"type":"setMixMute","mix":"chat","muted":true}"#;
        let ok = client::http(port, "POST", "/api/v1/command", &[&bearer], body).unwrap();
        assert_eq!((ok.status, json(&ok.body)), (200, serde_json::json!({"ok": true})));
        let bad = client::http(port, "POST", "/api/v1/command", &[&bearer], r#"{"type":"setVolume","channel":"nope","mix":"chat","volume":1}"#).unwrap();
        assert_eq!(bad.status, 400);
        assert_eq!(json(&bad.body)["ok"], false);
        let garbage = client::http(port, "POST", "/api/v1/command", &[&bearer], "{").unwrap();
        assert_eq!(json(&garbage.body)["ok"], false);
        assert_eq!(client::http(port, "POST", "/api/v1/command", &[], body).unwrap().status, 401);

        assert!(client::WebSocket::connect(port, "/api/v1/ws", &[]).is_err());
        let evil = client::WebSocket::connect(port, &format!("/api/v1/ws?token={TOKEN}"), &["Origin: https://evil.example"]);
        assert!(evil.is_err());

        let mut socket = client::WebSocket::connect(port, &format!("/api/v1/ws?token={TOKEN}"), &[]).unwrap();
        let hello = json(&socket.read_text().unwrap().unwrap());
        assert_eq!(hello["type"], "hello");
        assert_eq!(hello["protocol"], 1);
        let first = json(&socket.read_text().unwrap().unwrap());
        assert_eq!(first["type"], "state");
        assert_eq!(first["state"]["revision"], 1, "the earlier HTTP command already changed the state");

        socket.send_text(r#"{"type":"command","id":"a1","command":{"type":"setDialMix","mix":"stream"}}"#).unwrap();
        socket.send_text(r#"{"type":"command","id":"a2","command":{"type":"setMixVolume","mix":"chat","volume":3}}"#).unwrap();
        let mut seen_state = false;
        let mut results = Vec::new();
        while results.len() < 2 || !seen_state {
            let message = json(&socket.read_text().unwrap().unwrap());
            match message["type"].as_str().unwrap() {
                "state" => {
                    assert_eq!(message["state"]["revision"], 2);
                    assert_eq!(message["state"]["dialMix"], "stream");
                    seen_state = true;
                }
                "result" => results.push(message),
                other => panic!("unexpected {other}"),
            }
        }
        let a1 = results.iter().find(|r| r["id"] == "a1").unwrap();
        assert_eq!(a1["ok"], true);
        let a2 = results.iter().find(|r| r["id"] == "a2").unwrap();
        assert_eq!((a2["ok"].clone(), a2["error"].is_string()), (Value::Bool(false), true));

        meters_core.publish_meters(Meters {
            channels: [("mic".to_string(), [-6.0, -120.0])].into(),
            mixes: MixMeters { personal: [-120.0; 2], chat: [-120.0; 2], stream: [-120.0; 2] },
            sends: [("mic".to_string(), MixMeters { personal: [-20.0, -120.0], chat: [-120.0; 2], stream: [-120.0; 2] })].into(),
            sounds: Default::default(),
            mic_denoised: None,
            mic_processed: None,
            mic_limiter_reduction_db: None,
        });
        let meters = json(&socket.read_text().unwrap().unwrap());
        assert_eq!(meters["type"], "meters");
        assert_eq!(meters["meters"]["channels"]["mic"], serde_json::json!([-6.0, -120.0]));
    })
    .await
    .unwrap();
}

struct FakePreview(Mutex<Option<Vec<u8>>>);

impl PreviewProvider for FakePreview {
    fn latest_jpeg(&self) -> Option<Vec<u8>> {
        self.0.lock().unwrap().clone()
    }
}

fn video_core(images_dir: PathBuf, preview: Arc<FakePreview>) -> CoreHandle {
    let core = fake_core();
    let for_submit = core.clone();
    core.set_video(VideoHooks {
        preview,
        images_dir,
        submit_image: Box::new(move |upload: ImageUpload| {
            let mut state = (*for_submit.state()).clone();
            let outcome = state.add_image(upload.image).map_err(|e| e.to_string());
            if outcome.is_ok() {
                state.revision += 1;
                for_submit.publish_state(state);
            }
            let _ = upload.reply.send(outcome);
        }),
    });
    core
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes
}

fn jpeg_bytes(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xC0, 0x00, 0x0B, 8];
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&[1, 1, 0x11, 0]);
    bytes
}

#[tokio::test(flavor = "multi_thread")]
async fn video_endpoints() {
    let dir = std::env::temp_dir().join(format!("app-api-test-images-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let preview = Arc::new(FakePreview(Mutex::new(None)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let core = video_core(dir.join("images"), Arc::clone(&preview));
    tokio::spawn(serve(listener, core.clone(), TOKEN.to_string()));

    let wanted = core.clone();
    let preview_frame = Arc::clone(&preview);
    let check_dir = dir.clone();
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");
        let png_type = "Content-Type: image/png";
        let upload = |extra: &[&str], path: &str, body: &[u8]| client::http_bytes(port, "POST", path, extra, body).unwrap();
        // A refusal sent before the body is read closes the socket with unread bytes,
        // so the client may see a reset instead of the status; both mean refused.
        let refused = |extra: &[&str], path: &str, body: &[u8], status: u16| match client::http_bytes(port, "POST", path, extra, body) {
            Ok(response) => assert_eq!(response.status, status),
            Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset),
        };

        let png = png_bytes(640, 360);
        refused(&[png_type], "/api/v1/images?name=Logo", &png, 401);
        assert_eq!(client::http(port, "GET", "/api/v1/images/builtin:brb", &[], "").unwrap().status, 401);
        assert_eq!(client::http(port, "GET", "/api/v1/preview.jpg", &[], "").unwrap().status, 401);
        refused(&[&bearer, png_type, "Host: evil.example"], "/api/v1/images?name=Logo", &png, 403);
        assert!(!wanted.preview_wanted(), "a rejected request must not count");

        let sent = upload(&[&bearer, png_type], "/api/v1/images?name=My%20logo", &png);
        assert_eq!(sent.status, 200, "{}", sent.body);
        let body = json(&sent.body);
        assert_eq!(body["ok"], true);
        assert_eq!((body["image"]["name"].clone(), body["image"]["width"].clone(), body["image"]["height"].clone()), ("My logo".into(), 640.into(), 360.into()));
        let id = body["image"]["id"].as_str().unwrap().to_string();
        assert!(check_dir.join("images").join(format!("{id}.png")).is_file());

        let jpeg = jpeg_bytes(800, 600);
        let sent = upload(&[&bearer, "Content-Type: image/jpeg"], "/api/v1/images?name=Photo", &jpeg);
        assert_eq!(sent.status, 200, "{}", sent.body);
        let jpeg_id = json(&sent.body)["image"]["id"].as_str().unwrap().to_string();
        assert!(check_dir.join("images").join(format!("{jpeg_id}.jpg")).is_file());

        let state = client::http(port, "GET", "/api/v1/state", &[&bearer], "").unwrap();
        let images = json(&state.body)["video"]["images"].clone();
        assert_eq!(images.as_array().unwrap().len(), 3, "built-in plus two uploads");

        let fetched = client::http(port, "GET", &format!("/api/v1/images/{id}"), &[&bearer], "").unwrap();
        assert_eq!(fetched.status, 200);
        assert!(fetched.headers.to_ascii_lowercase().contains("content-type: image/png"), "{}", fetched.headers);
        assert_eq!(fetched.body_bytes, png);
        let fetched = client::http(port, "GET", &format!("/api/v1/images/{jpeg_id}"), &[&bearer], "").unwrap();
        assert!(fetched.headers.to_ascii_lowercase().contains("content-type: image/jpeg"), "{}", fetched.headers);
        assert_eq!(fetched.body_bytes, jpeg);
        let cookie = format!("Cookie: {}={TOKEN}", branding::COOKIE_NAME);
        assert_eq!(client::http(port, "GET", &format!("/api/v1/images/{id}"), &[&cookie], "").unwrap().status, 200);

        let builtin = client::http(port, "GET", "/api/v1/images/builtin:brb", &[&bearer], "").unwrap();
        assert_eq!(builtin.status, 200);
        assert!(builtin.body_bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        assert_eq!(client::http(port, "GET", "/api/v1/images/builtin%3Abrb", &[&bearer], "").unwrap().status, 200);
        for missing in ["ffffffff", "..%2F..%2Ftoken", "nothex"] {
            let path = format!("/api/v1/images/{missing}");
            assert_eq!(client::http(port, "GET", &path, &[&bearer], "").unwrap().status, 404, "{missing}");
        }

        let gif = b"GIF89a\x01\x00\x01\x00";
        refused(&[&bearer, "Content-Type: image/gif"], "/api/v1/images?name=x", gif, 415);
        refused(&[&bearer], "/api/v1/images?name=x", &png, 415);
        refused(&[&bearer, png_type], "/api/v1/images?name=x", gif, 415);
        refused(&[&bearer, "Content-Type: image/jpeg"], "/api/v1/images?name=x", &png, 415);
        refused(&[&bearer, png_type], "/api/v1/images?name=x", &png[..14], 400);
        refused(&[&bearer, png_type], "/api/v1/images?name=x", &png_bytes(0, 5), 400);
        refused(&[&bearer, png_type], "/api/v1/images", &png, 400);
        let blank = upload(&[&bearer, png_type], "/api/v1/images?name=%20", &png);
        assert_eq!((blank.status, json(&blank.body)["ok"].clone()), (400, false.into()));
        refused(&[&bearer, png_type, "Content-Length: 20971521"], "/api/v1/images?name=x", &png, 413);
        let files = std::fs::read_dir(check_dir.join("images")).unwrap().count();
        assert_eq!(files, 2, "rejected uploads leave no file behind");

        // Preview: 204 until there is a frame, then the JPEG. Polling marks it wanted.
        let polled = client::http(port, "GET", "/api/v1/preview.jpg", &[&bearer], "").unwrap();
        assert_eq!(polled.status, 204);
        assert!(polled.body_bytes.is_empty());
        assert!(wanted.preview_wanted());
        *preview_frame.0.lock().unwrap() = Some(jpeg.clone());
        let frame = client::http(port, "GET", "/api/v1/preview.jpg", &[&bearer], "").unwrap();
        assert_eq!(frame.status, 200);
        assert!(frame.headers.to_ascii_lowercase().contains("content-type: image/jpeg"), "{}", frame.headers);
        assert_eq!(frame.body_bytes, jpeg);
    })
    .await
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_is_wanted_only_for_two_seconds() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let core = fake_core();
    tokio::spawn(serve(listener, core.clone(), TOKEN.to_string()));
    assert!(!core.preview_wanted());
    let polled = core.clone();
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");
        let response = client::http(port, "GET", "/api/v1/preview.jpg", &[&bearer], "").unwrap();
        assert_eq!(response.status, 204, "no video hooks: no frame");
        assert!(polled.preview_wanted());
        std::thread::sleep(std::time::Duration::from_millis(2100));
        assert!(!polled.preview_wanted());
        let upload = client::http_bytes(port, "POST", "/api/v1/images?name=x", &[&bearer, "Content-Type: image/png"], &[1]).unwrap();
        assert_eq!(upload.status, 503, "no video hooks: uploads are unavailable");
    })
    .await
    .unwrap();
}

fn wav_bytes(payload: usize) -> Vec<u8> {
    [b"RIFF".as_slice(), &[0; 4], b"WAVE", &vec![7; payload]].concat()
}

fn sound_core(sounds_dir: PathBuf) -> CoreHandle {
    let core = fake_core();
    let for_submit = core.clone();
    core.set_sounds(SoundHooks {
        sounds_dir,
        decode: Arc::new(|path: &std::path::Path| {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            if bytes.len() < 32 {
                return Err("the file is not a supported audio format".to_string());
            }
            Ok(DecodedSound { samples: vec![0.0_f32; 9600].into(), duration_ms: 100 })
        }),
        submit_sound: Box::new(move |upload: SoundUpload| {
            let mut state = (*for_submit.state()).clone();
            let outcome = state.add_sound(upload.sound).map_err(|e| e.to_string());
            if outcome.is_ok() {
                state.revision += 1;
                for_submit.publish_state(state);
            }
            let _ = upload.reply.send(outcome);
        }),
    });
    core
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_upload_rules() {
    let dir = std::env::temp_dir().join(format!("app-api-test-sounds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener, sound_core(dir.join("sounds")), TOKEN.to_string()));

    let check_dir = dir.clone();
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");
        let wav_type = "Content-Type: audio/wav";
        let upload = |extra: &[&str], path: &str, body: &[u8]| client::http_bytes(port, "POST", path, extra, body).unwrap();
        let refused = |extra: &[&str], path: &str, body: &[u8], status: u16| match client::http_bytes(port, "POST", path, extra, body) {
            Ok(response) => assert_eq!(response.status, status),
            Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset),
        };

        let wav = wav_bytes(64);
        refused(&[wav_type], "/api/v1/sounds?name=Horn", &wav, 401);
        refused(&[&bearer, wav_type, "Host: evil.example"], "/api/v1/sounds?name=Horn", &wav, 403);
        refused(&[&bearer, wav_type, "Origin: http://evil.example"], "/api/v1/sounds?name=Horn", &wav, 403);

        refused(&[&bearer], "/api/v1/sounds?name=x", &wav, 415);
        refused(&[&bearer, "Content-Type: audio/ogg"], "/api/v1/sounds?name=x", &wav, 415);
        refused(&[&bearer, "Content-Type: image/png"], "/api/v1/sounds?name=x", &wav, 415);
        refused(&[&bearer, "Content-Type: audio/mpeg"], "/api/v1/sounds?name=x", &wav, 415);
        refused(&[&bearer, wav_type], "/api/v1/sounds?name=x", b"GIF89a not audio at all, not even close", 415);
        refused(&[&bearer, wav_type], "/api/v1/sounds", &wav, 400);
        refused(&[&bearer, wav_type, "Content-Length: 20971521"], "/api/v1/sounds?name=x", &wav, 413);
        let blank = upload(&[&bearer, wav_type], "/api/v1/sounds?name=%20", &wav);
        assert_eq!((blank.status, json(&blank.body)["ok"].clone()), (400, false.into()));
        let undecodable = upload(&[&bearer, wav_type], "/api/v1/sounds?name=x", &wav_bytes(4));
        assert_eq!(undecodable.status, 400);
        assert_eq!(json(&undecodable.body)["error"], "the file is not a supported audio format");
        let files = std::fs::read_dir(check_dir.join("sounds")).map_or(0, Iterator::count);
        assert_eq!(files, 0, "rejected uploads leave no file behind");

        let sent = upload(&[&bearer, wav_type], "/api/v1/sounds?name=Air%20horn", &wav);
        assert_eq!(sent.status, 200, "{}", sent.body);
        let body = json(&sent.body);
        let sound = &body["sound"];
        assert_eq!((sound["name"].clone(), sound["durationMs"].clone(), sound["mode"].clone()), ("Air horn".into(), 100.into(), "play".into()));
        let file = sound["file"].as_str().unwrap();
        assert!(file.ends_with(".wav") && check_dir.join("sounds").join(file).is_file());
        let state = client::http(port, "GET", "/api/v1/state", &[&bearer], "").unwrap();
        assert_eq!(json(&state.body)["sounds"].as_array().unwrap().len(), 1);
    })
    .await
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_upload_without_hooks_is_unavailable() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener, fake_core(), TOKEN.to_string()));
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");
        let response = client::http_bytes(port, "POST", "/api/v1/sounds?name=x", &[&bearer, "Content-Type: audio/wav"], &wav_bytes(64)).unwrap();
        assert_eq!(response.status, 503);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn websocket_commands_have_an_owner_and_the_end_of_the_connection_is_reported() {
    let owners: Arc<Mutex<Vec<Option<u64>>>> = Arc::default();
    let closed: Arc<Mutex<Vec<u64>>> = Arc::default();
    let seen = Arc::clone(&owners);
    let core = CoreHandle::new(
        State::new(),
        Box::new(move |request: Request| {
            seen.lock().unwrap().push(request.owner);
            let _ = request.reply.send(Ok(()));
        }),
    );
    let ended = Arc::clone(&closed);
    core.set_connection_closed(Box::new(move |id| ended.lock().unwrap().push(id)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener, core, TOKEN.to_string()));

    let (owners_seen, closed_seen) = (Arc::clone(&owners), Arc::clone(&closed));
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");
        let command = r#"{"type":"stopTalk"}"#;
        client::http(port, "POST", "/api/v1/command", &[&bearer], command).unwrap();

        let path = format!("/api/v1/ws?token={TOKEN}");
        let mut first = client::WebSocket::connect(port, &path, &[]).unwrap();
        let mut second = client::WebSocket::connect(port, &path, &[]).unwrap();
        for socket in [&mut first, &mut second] {
            socket.send_text(r#"{"type":"command","id":"a","command":{"type":"stopTalk"}}"#).unwrap();
            loop {
                let message = json(&socket.read_text().unwrap().unwrap());
                if message["type"] == "result" {
                    break;
                }
            }
        }
        let owners = owners_seen.lock().unwrap().clone();
        assert_eq!(owners[0], None, "an HTTP command has no owner");
        let (a, b) = (owners[1].unwrap(), owners[2].unwrap());
        assert_ne!(a, b);

        assert!(closed_seen.lock().unwrap().is_empty());
        drop(first);
        let started = std::time::Instant::now();
        while closed_seen.lock().unwrap().is_empty() {
            assert!(started.elapsed() < std::time::Duration::from_secs(5), "the end of the connection was not reported");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(*closed_seen.lock().unwrap(), [a]);
        drop(second);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn artwork_is_served_with_the_token_and_only_for_valid_ids() {
    let dir = std::env::temp_dir().join(format!("app-api-artwork-route-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ab01.jpg"), b"jpeg-bytes").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let core = fake_core();
    core.set_artwork(api::ArtworkHooks { dir: dir.clone() });
    tokio::spawn(serve(listener, core, TOKEN.to_string()));

    let check = dir.clone();
    tokio::task::spawn_blocking(move || {
        let bearer = format!("Authorization: Bearer {TOKEN}");
        assert_eq!(client::http(port, "GET", "/artwork/ab01", &[], "").unwrap().status, 401);
        let found = client::http(port, "GET", "/artwork/ab01", &[&bearer], "").unwrap();
        assert_eq!((found.status, found.body.as_str()), (200, "jpeg-bytes"));
        assert!(found.headers.to_lowercase().contains("content-type: image/jpeg"), "{}", found.headers);
        assert!(found.headers.to_lowercase().contains("cache-control: private, max-age=3600"), "{}", found.headers);
        assert_eq!(client::http(port, "GET", "/artwork/ab01.jpg", &[&bearer], "").unwrap().status, 200);
        for path in ["/artwork/ffff", "/artwork/..", "/artwork/AB01", "/artwork/a%2fb"] {
            assert_eq!(client::http(port, "GET", path, &[&bearer], "").unwrap().status, 404, "{path}");
        }
        let _ = std::fs::remove_dir_all(check);
    })
    .await
    .unwrap();
}
