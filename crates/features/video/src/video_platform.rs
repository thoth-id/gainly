use std::sync::Arc;

use platform::gpu::{FrameSink, GpuInterop};
use platform::video::{ImageDecoder, JpegEncoder, OutputWindow, VideoCapture};

#[derive(Clone)]
pub struct VideoPlatform {
    pub capture: Arc<dyn VideoCapture>,
    pub decoder: Arc<dyn ImageDecoder>,
    pub interop: Arc<dyn GpuInterop>,
    pub encoder: Arc<dyn JpegEncoder>,
    pub window: Arc<dyn OutputWindow>,
    /// Consumers of every output frame. The output window is one.
    pub sinks: Vec<Arc<dyn FrameSink>>,
}
