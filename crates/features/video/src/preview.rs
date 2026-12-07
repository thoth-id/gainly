//! JPEG previews of the output for `GET /api/v1/preview.jpg`. Encoding is CPU work, so it runs on
//! its own thread, at most 5 times per second and only while a client is polling.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use control::PreviewProvider;
use platform::sync::lock;
use platform::video::{JpegEncoder, NativeFrame};
use video::VideoEngine;

const EVERY: Duration = Duration::from_millis(200);
/// Width of the preview; narrower frames are not scaled up.
const WIDTH: u32 = 640;
const QUALITY: f32 = 0.7;
/// A preview older than this is not served: the client would see a frame from before it asked.
const STALE_AFTER: Duration = Duration::from_secs(1);

pub trait FrameSource: Send + Sync {
    fn latest(&self) -> Option<NativeFrame>;
}

impl FrameSource for VideoEngine {
    fn latest(&self) -> Option<NativeFrame> {
        self.latest_frame()
    }
}

struct Cache {
    latest: Mutex<Option<(Instant, Arc<Vec<u8>>)>>,
}

impl PreviewProvider for Cache {
    fn latest_jpeg(&self) -> Option<Vec<u8>> {
        let latest = lock(&self.latest);
        let (at, jpeg) = latest.as_ref()?;
        (at.elapsed() < STALE_AFTER).then(|| jpeg.as_ref().clone())
    }
}

pub struct Preview {
    cache: Arc<Cache>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Preview {
    /// `wanted` says whether a client asked for a preview recently. Without a `source` (no
    /// engine) the provider never has a frame.
    pub fn start(
        source: Option<Arc<dyn FrameSource>>,
        encoder: Arc<dyn JpegEncoder>,
        wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> std::io::Result<Preview> {
        let cache = Arc::new(Cache { latest: Mutex::new(None) });
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (cache, stop) = (cache.clone(), stop.clone());
            thread::Builder::new().name("preview".to_string()).spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    thread::sleep(EVERY);
                    if let Some(source) = &source {
                        step(&cache, source.as_ref(), encoder.as_ref(), wanted());
                    }
                }
            })?
        };
        Ok(Preview { cache, stop, thread: Some(thread) })
    }

    pub fn provider(&self) -> Arc<dyn PreviewProvider> {
        self.cache.clone()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn step(cache: &Cache, source: &dyn FrameSource, encoder: &dyn JpegEncoder, wanted: bool) {
    if !wanted {
        return;
    }
    let Some(frame) = source.latest() else { return };
    match encoder.encode_jpeg(&frame, WIDTH, QUALITY) {
        Ok(jpeg) => *lock(&cache.latest) = Some((Instant::now(), Arc::new(jpeg))),
        Err(error) => tracing::warn!(%error, "cannot encode the preview"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    struct Frames(Option<NativeFrame>);

    impl FrameSource for Frames {
        fn latest(&self) -> Option<NativeFrame> {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct Encoder {
        calls: AtomicUsize,
        widths: Mutex<Vec<u32>>,
    }

    impl JpegEncoder for Encoder {
        fn encode_jpeg(&self, _frame: &NativeFrame, max_width: u32, _quality: f32) -> platform::Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            lock(&self.widths).push(max_width);
            Ok(vec![0xFF, 0xD8, 0xFF])
        }
    }

    fn cache() -> Cache {
        Cache { latest: Mutex::new(None) }
    }

    #[test]
    fn nothing_is_encoded_while_nobody_watches() {
        let (cache, encoder) = (cache(), Encoder::default());
        let source = Frames(Some(NativeFrame::new((), 1920, 1080)));
        step(&cache, &source, &encoder, false);
        assert_eq!(encoder.calls.load(Ordering::Relaxed), 0);
        assert!(cache.latest_jpeg().is_none());
    }

    #[test]
    fn a_watched_frame_is_encoded_at_preview_width() {
        let (cache, encoder) = (cache(), Encoder::default());
        let source = Frames(Some(NativeFrame::new((), 1920, 1080)));
        step(&cache, &source, &encoder, true);
        assert_eq!(*lock(&encoder.widths), [640]);
        assert_eq!(cache.latest_jpeg().unwrap(), [0xFF, 0xD8, 0xFF]);
    }

    #[test]
    fn no_frame_means_no_preview() {
        let (cache, encoder) = (cache(), Encoder::default());
        step(&cache, &Frames(None), &encoder, true);
        assert_eq!(encoder.calls.load(Ordering::Relaxed), 0);
        assert!(cache.latest_jpeg().is_none());
    }

    #[test]
    fn an_old_preview_is_not_served() {
        let cache = cache();
        *lock(&cache.latest) = Some((Instant::now() - STALE_AFTER - Duration::from_millis(1), Arc::new(vec![1])));
        assert!(cache.latest_jpeg().is_none());
    }
}
