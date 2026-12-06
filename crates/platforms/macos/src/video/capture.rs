//! `VideoCapture` for macOS: cameras through AVFoundation, displays and windows through ScreenCaptureKit.

use platform::Result;
use platform::video::{
    DisplayInfo, FrameCallback, Permission, VideoCapture, VideoDevice, VideoSourceHandle, WindowInfo, WindowTarget,
};

use super::{camera, display, window};

pub struct MacVideoCapture {
    fps: u32,
}

impl MacVideoCapture {
    pub fn new(fps: u32) -> Self {
        Self { fps }
    }
}

impl VideoCapture for MacVideoCapture {
    fn cameras(&self) -> Vec<VideoDevice> {
        camera::list()
    }

    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        display::list()
    }

    fn windows(&self) -> Result<Vec<WindowInfo>> {
        window::list()
    }

    fn camera_permission(&self) -> Permission {
        camera::permission()
    }

    fn screen_permission(&self) -> Permission {
        display::permission()
    }

    fn request_camera_permission(&self) -> Permission {
        camera::request_permission()
    }

    fn request_screen_permission(&self) -> bool {
        display::request_permission()
    }

    fn open_camera(&self, uid: Option<&str>, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>> {
        camera::open(uid, callback)
    }

    fn open_display(&self, id: Option<u32>, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>> {
        display::open(id, self.fps, callback)
    }

    fn open_window(&self, target: &WindowTarget, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>> {
        window::open(target, self.fps, callback)
    }
}
