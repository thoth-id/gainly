use std::sync::Arc;

use platform::{AppAudioTap, AppIcons, AudioDecoder, AudioDevices, Bluetooth, Directories, MainLoop, NowPlaying, PauseMedia, SystemIntegration};

#[derive(Clone)]
pub struct Platform {
    pub devices: Arc<dyn AudioDevices>,
    pub bluetooth: Arc<dyn Bluetooth>,
    pub apps: Arc<dyn AppAudioTap>,
    pub system: Arc<dyn SystemIntegration>,
    pub decoder: Arc<dyn AudioDecoder>,
    pub icons: Arc<dyn AppIcons>,
    pub pause_media: Arc<dyn PauseMedia>,
    pub now_playing: Arc<dyn NowPlaying>,
    pub directories: Arc<dyn Directories>,
    pub main_loop: Arc<dyn MainLoop>,
}
