//! The one place that names an operating system's platform crate.

use std::sync::Arc;

use control::platform::Platform;

use feature_video::VideoPlatform;

pub fn platform() -> Platform {
    use platform_macos::{MacAppAudioTap, MacAppIcons, MacAudioDecoder, MacAudioDevices, MacBluetooth, MacDirectories, MacMainLoop, MacMediaControl, MacSystemIntegration};
    let media = Arc::new(MacMediaControl);
    Platform {
        devices: Arc::new(MacAudioDevices::default()),
        bluetooth: Arc::new(MacBluetooth::default()),
        apps: Arc::new(MacAppAudioTap::default()),
        system: Arc::new(MacSystemIntegration),
        decoder: Arc::new(MacAudioDecoder),
        icons: Arc::new(MacAppIcons),
        pause_media: media.clone(),
        now_playing: media,
        directories: Arc::new(MacDirectories),
        main_loop: Arc::new(MacMainLoop),
    }
}

/// The operating system's video adapters. `window_closed` runs when the user closes the output
/// window with its button.
pub fn video_platform(fps: u32, aspect: (u32, u32), window_closed: Arc<dyn Fn() + Send + Sync>) -> VideoPlatform {
    use branding::PRODUCT_NAME;
    use platform_macos::video::{MacGpuInterop, MacImageCodec, MacOutputWindow, MacVideoCapture};
    let codec = Arc::new(MacImageCodec::new());
    let window = Arc::new(MacOutputWindow::new(&format!("{PRODUCT_NAME} Output"), aspect, window_closed));
    VideoPlatform {
        capture: Arc::new(MacVideoCapture::new(fps)),
        decoder: codec.clone(),
        interop: Arc::new(MacGpuInterop::new()),
        encoder: codec,
        sinks: vec![window.sink()],
        window,
    }
}
