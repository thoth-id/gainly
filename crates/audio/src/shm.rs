//! Reader for the audio the driver publishes in shared memory (ADR-0029). The layout is defined
//! by `platforms/shared/shm_layout.h` and checked against its golden file in the tests.
//!
//! The memory is written by another process while it is read, so every access is an atomic load.
//! The ring algorithm is the driver's `RingView::read`: valid data is the window the writer says
//! it has written, clipped to the ring's capacity, and anything else reads as silence.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering, fence};

use platform::SharedRegion;

use crate::frames::CHANNELS;

pub const MAGIC: u32 = 0x4853_584d;
pub const VERSION: u32 = 1;
pub const SAMPLE_RATE: u32 = 48_000;
pub const HEADER_BYTES: usize = 64;
pub const CONTROL_BYTES: usize = 64;
pub const RING_SYSTEM: usize = 0;
pub const RING_ALERTS: usize = 1;

const RING_COUNT: usize = 2;
/// The driver's ring is 16384 frames; anything much bigger is not the object the core expects.
const MAX_CAPACITY_FRAMES: u32 = 1 << 20;

const GENERATION_OFFSET: usize = 24;
const GENERATION: usize = 0;
const VALID_START: usize = 8;
const WRITE_END: usize = 16;
const CLAIM_END: usize = 24;

#[derive(Debug, PartialEq, Eq)]
pub enum ShmError {
    TooSmall,
    Misaligned,
    BadMagic,
    BadVersion(u32),
    BadLayout(&'static str),
    NotReady,
}

impl fmt::Display for ShmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShmError::TooSmall => write!(f, "shared audio object is too small"),
            ShmError::Misaligned => write!(f, "shared audio object is misaligned"),
            ShmError::BadMagic => write!(f, "shared audio object has the wrong magic number"),
            ShmError::BadVersion(version) => write!(f, "shared audio layout version {version} is not supported"),
            ShmError::BadLayout(what) => write!(f, "shared audio object has a bad layout: {what}"),
            ShmError::NotReady => write!(f, "the driver has not finished the shared audio object"),
        }
    }
}

impl std::error::Error for ShmError {}

/// A validated view of the driver's object. Reading never allocates, locks or makes a system
/// call.
pub struct ShmReader {
    region: Box<dyn SharedRegion>,
    generation: u32,
    capacity: u32,
}

impl ShmReader {
    /// Checks the header and takes the view. Nothing in the object is trusted beyond what is
    /// checked here: every size is compared with the length of the region.
    pub fn open(region: Box<dyn SharedRegion>) -> Result<ShmReader, ShmError> {
        let len = region.len();
        if len < HEADER_BYTES {
            return Err(ShmError::TooSmall);
        }
        if (region.as_ptr() as usize) % 8 != 0 {
            return Err(ShmError::Misaligned);
        }
        let reader = ShmReader { region, generation: 0, capacity: 0 };
        let generation = reader.header_u32(GENERATION_OFFSET).load(Ordering::Acquire);
        if generation == 0 {
            return Err(ShmError::NotReady);
        }
        if reader.header_u32(0).load(Ordering::Relaxed) != MAGIC {
            return Err(ShmError::BadMagic);
        }
        let version = reader.header_u32(4).load(Ordering::Relaxed);
        if version != VERSION {
            return Err(ShmError::BadVersion(version));
        }
        if reader.header_u32(8).load(Ordering::Relaxed) as usize != CHANNELS {
            return Err(ShmError::BadLayout("channels"));
        }
        if reader.header_u32(12).load(Ordering::Relaxed) as usize != RING_COUNT {
            return Err(ShmError::BadLayout("ring count"));
        }
        let capacity = reader.header_u32(16).load(Ordering::Relaxed);
        if !capacity.is_power_of_two() || capacity > MAX_CAPACITY_FRAMES {
            return Err(ShmError::BadLayout("capacity"));
        }
        if reader.header_u32(20).load(Ordering::Relaxed) != SAMPLE_RATE {
            return Err(ShmError::BadLayout("sample rate"));
        }
        let samples_bytes = RING_COUNT * capacity as usize * CHANNELS * size_of::<f32>();
        let total = HEADER_BYTES + RING_COUNT * CONTROL_BYTES + samples_bytes;
        let declared = reader.header_u64(32);
        if declared != total as u64 || len < total {
            return Err(ShmError::BadLayout("size"));
        }
        Ok(ShmReader { generation, capacity, ..reader })
    }

    pub fn capacity_frames(&self) -> u32 {
        self.capacity
    }

    /// False once the driver replaced or reset the object. The reader then gives silence and
    /// the owner should map a new object.
    pub fn is_current(&self) -> bool {
        self.header_u32(GENERATION_OFFSET).load(Ordering::Acquire) == self.generation
    }

    /// Where the writer of a ring has written up to, as a sample time. Zero before the first
    /// write.
    pub fn written_until(&self, ring: usize) -> i64 {
        self.control_i64(ring, WRITE_END).load(Ordering::Acquire)
    }

    /// Fills `out` (interleaved stereo) with the frames that start at sample time `start`.
    /// Frames the writer has not written, has overwritten or never wrote read as silence, and so
    /// does everything once the object is no longer current. Real-time safe.
    pub fn read(&self, ring: usize, start: i64, out: &mut [f32]) {
        if ring >= RING_COUNT || !self.is_current() {
            out.fill(0.0);
            return;
        }
        let capacity = i64::from(self.capacity);
        let frames = (out.len() / CHANNELS) as i64;
        let restarts = self.control_u32(ring, GENERATION);
        let g1 = restarts.load(Ordering::Acquire);
        if g1 & 1 != 0 {
            out.fill(0.0);
            return;
        }
        let end = self.control_i64(ring, WRITE_END).load(Ordering::Acquire);
        let valid_start = self.control_i64(ring, VALID_START).load(Ordering::Relaxed);
        let lo0 = valid_start.max(end.saturating_sub(capacity)).max(start);
        let hi = end.min(start.saturating_add(frames));
        if lo0 >= hi {
            out.fill(0.0);
            return;
        }

        let mask = (self.capacity - 1) as usize;
        let samples = self.samples(ring);
        for t in lo0..hi {
            let slot = (t as usize & mask) * CHANNELS;
            let dst = (t - start) as usize * CHANNELS;
            for c in 0..CHANNELS {
                out[dst + c] = f32::from_bits(samples_u32(samples, slot + c).load(Ordering::Relaxed));
            }
        }

        fence(Ordering::SeqCst);
        let claim = self.control_i64(ring, CLAIM_END).load(Ordering::Relaxed);
        let g2 = restarts.load(Ordering::Acquire);

        // Frames older than claim - capacity may have been overwritten while they were copied.
        // A change of the restart counter means the writer restarted under us: drop everything.
        let lo = if g1 == g2 { lo0.max(claim.saturating_sub(capacity)) } else { hi }.min(hi);

        let silence = |from: i64, to: i64, out: &mut [f32]| {
            out[(from - start) as usize * CHANNELS..(to - start) as usize * CHANNELS].fill(0.0);
        };
        silence(start, lo0, out);
        silence(lo0, lo, out);
        silence(hi, start + frames, out);
    }

    fn header_u32(&self, offset: usize) -> &AtomicU32 {
        // SAFETY: `open` checked that the header is inside the region, which is 8-byte aligned.
        unsafe { &*self.region.as_ptr().add(offset).cast::<AtomicU32>() }
    }

    fn header_u64(&self, offset: usize) -> u64 {
        let low = u64::from(self.header_u32(offset).load(Ordering::Relaxed));
        let high = u64::from(self.header_u32(offset + 4).load(Ordering::Relaxed));
        low | (high << 32)
    }

    fn control_u32(&self, ring: usize, offset: usize) -> &AtomicU32 {
        // SAFETY: `open` checked that every control block is inside the region.
        unsafe { &*self.region.as_ptr().add(HEADER_BYTES + ring * CONTROL_BYTES + offset).cast::<AtomicU32>() }
    }

    fn control_i64(&self, ring: usize, offset: usize) -> &AtomicI64 {
        // SAFETY: as above; the offsets are multiples of 8 inside a 64-byte aligned block.
        unsafe { &*self.region.as_ptr().add(HEADER_BYTES + ring * CONTROL_BYTES + offset).cast::<AtomicI64>() }
    }

    fn samples(&self, ring: usize) -> *const u8 {
        let ring_bytes = self.capacity as usize * CHANNELS * size_of::<f32>();
        // SAFETY: `open` checked that every ring's samples are inside the region.
        unsafe { self.region.as_ptr().add(HEADER_BYTES + RING_COUNT * CONTROL_BYTES + ring * ring_bytes) }
    }
}

fn samples_u32<'a>(samples: *const u8, index: usize) -> &'a AtomicU32 {
    // SAFETY: callers pass an index inside the ring, whose samples are 4-byte aligned.
    unsafe { &*samples.add(index * size_of::<f32>()).cast::<AtomicU32>() }
}

/// One ring as an engine input: reads the frames that were written `delay` frames before the
/// engine's own block. The delay is what gives the writer time to deliver a block before the
/// engine asks for it (both run ahead of the clock by about one buffer).
pub struct SharedInput {
    reader: Arc<ShmReader>,
    ring: usize,
    delay: i64,
}

impl SharedInput {
    pub fn new(reader: Arc<ShmReader>, ring: usize, delay_frames: u32) -> SharedInput {
        SharedInput { reader, ring, delay: i64::from(delay_frames) }
    }

    /// Real-time safe. `time` is the sample time of the first frame of `out`.
    pub fn read(&self, time: i64, out: &mut [f32]) {
        self.reader.read(self.ring, time - self.delay, out);
    }
}
