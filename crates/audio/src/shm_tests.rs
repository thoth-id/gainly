//! The shared memory reader against objects built in memory. `TestWriter` follows the driver's
//! `RingView::write`, and the golden file is built by the driver's own tests, so a drift in the
//! layout on either side fails here or there.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering, fence};
use std::thread;

use assert_no_alloc::assert_no_alloc;
use platform::SharedRegion;

use crate::engine::{Command, engine};
use crate::frames::CHANNELS;
use crate::params::Mix;
use crate::shm::{CONTROL_BYTES, HEADER_BYTES, RING_ALERTS, RING_SYSTEM, ShmError, ShmReader, SharedInput};

const GOLDEN: &[u8] = include_bytes!("../../../platforms/shared/shm_golden.bin");
const GOLDEN_CAPACITY: u32 = 64;

#[derive(Clone)]
struct Memory {
    words: Arc<Vec<AtomicU64>>,
    skip: usize,
    len: usize,
}

impl Memory {
    fn zeroed(len: usize) -> Memory {
        Memory { words: Arc::new((0..len.div_ceil(8) + 1).map(|_| AtomicU64::new(0)).collect()), skip: 0, len }
    }

    fn from_bytes(bytes: &[u8]) -> Memory {
        let memory = Memory::zeroed(bytes.len());
        for (i, byte) in bytes.iter().enumerate() {
            memory.u8_at(i).store(*byte, Ordering::Relaxed);
        }
        memory
    }

    fn base(&self) -> *const u8 {
        // SAFETY: `skip` stays inside the allocation.
        unsafe { self.words.as_ptr().cast::<u8>().add(self.skip) }
    }

    fn u8_at(&self, offset: usize) -> &std::sync::atomic::AtomicU8 {
        // SAFETY: tests stay inside `len`.
        unsafe { &*self.base().add(offset).cast::<std::sync::atomic::AtomicU8>() }
    }

    fn u32_at(&self, offset: usize) -> &AtomicU32 {
        // SAFETY: tests stay inside `len` and use aligned offsets.
        unsafe { &*self.base().add(offset).cast::<AtomicU32>() }
    }

    fn i64_at(&self, offset: usize) -> &AtomicI64 {
        // SAFETY: as above.
        unsafe { &*self.base().add(offset).cast::<AtomicI64>() }
    }

    fn region(&self) -> Box<dyn SharedRegion> {
        Box::new(self.clone())
    }
}

impl SharedRegion for Memory {
    fn as_ptr(&self) -> *const u8 {
        self.base()
    }

    fn len(&self) -> usize {
        self.len
    }
}

struct TestWriter {
    memory: Memory,
    capacity: u32,
}

impl TestWriter {
    fn new(capacity: u32) -> TestWriter {
        let total = HEADER_BYTES + 2 * CONTROL_BYTES + 2 * capacity as usize * CHANNELS * 4;
        let memory = Memory::zeroed(total);
        let header = [0x4853_584d, 1, 2, 2, capacity, 48_000];
        for (i, word) in header.into_iter().enumerate() {
            memory.u32_at(i * 4).store(word, Ordering::Relaxed);
        }
        memory.u32_at(32).store(total as u32, Ordering::Relaxed);
        memory.u32_at(24).store(0xabcd_0001, Ordering::Release);
        TestWriter { memory, capacity }
    }

    fn control(&self, ring: usize, offset: usize) -> usize {
        HEADER_BYTES + ring * CONTROL_BYTES + offset
    }

    fn sample(&self, ring: usize, index: usize) -> &AtomicU32 {
        let ring_bytes = self.capacity as usize * CHANNELS * 4;
        self.memory.u32_at(HEADER_BYTES + 2 * CONTROL_BYTES + ring * ring_bytes + index * 4)
    }

    fn write(&self, ring: usize, start: i64, frames: &[f32]) {
        let count = (frames.len() / CHANNELS) as i64;
        let (restarts, valid_start, write_end, claim_end) = (
            self.memory.u32_at(self.control(ring, 0)),
            self.memory.i64_at(self.control(ring, 8)),
            self.memory.i64_at(self.control(ring, 16)),
            self.memory.i64_at(self.control(ring, 24)),
        );
        let contiguous = start == write_end.load(Ordering::Relaxed);
        if !contiguous {
            restarts.store(restarts.load(Ordering::Relaxed) + 1, Ordering::Release);
            fence(Ordering::SeqCst);
            valid_start.store(start, Ordering::Relaxed);
            write_end.store(start, Ordering::Relaxed);
        }
        claim_end.store(start + count, Ordering::Relaxed);
        fence(Ordering::SeqCst);
        let mask = self.capacity as usize - 1;
        for i in 0..count as usize {
            let slot = ((start as usize + i) & mask) * CHANNELS;
            for c in 0..CHANNELS {
                self.sample(ring, slot + c).store(frames[i * CHANNELS + c].to_bits(), Ordering::Relaxed);
            }
        }
        write_end.store(start + count, Ordering::Release);
        if !contiguous {
            restarts.store(restarts.load(Ordering::Relaxed) + 1, Ordering::Release);
        }
    }

    fn reader(&self) -> ShmReader {
        ShmReader::open(self.memory.region()).expect("a valid object")
    }
}

fn value(t: i64, c: usize) -> f32 {
    (t % 4096) as f32 + 0.5 * c as f32 + 1.0
}

fn block(start: i64, frames: usize) -> Vec<f32> {
    (0..frames).flat_map(|i| (0..CHANNELS).map(move |c| value(start + i as i64, c))).collect()
}

fn read(reader: &ShmReader, ring: usize, start: i64, frames: usize) -> Vec<f32> {
    let mut out = vec![-7.0_f32; frames * CHANNELS];
    assert_no_alloc(|| reader.read(ring, start, &mut out));
    out
}

fn silent(out: &[f32], from: usize, to: usize) -> bool {
    out[from * CHANNELS..to * CHANNELS].iter().all(|s| *s == 0.0)
}

fn matches(out: &[f32], start: i64, from: usize, to: usize) -> bool {
    (from..to).all(|i| (0..CHANNELS).all(|c| out[i * CHANNELS + c] == value(start + i as i64, c)))
}

#[test]
fn golden_object_from_the_driver_opens() {
    let reader = ShmReader::open(Memory::from_bytes(GOLDEN).region()).expect("the driver's object is valid");
    assert_eq!(reader.capacity_frames(), GOLDEN_CAPACITY);
    assert!(reader.is_current());
    assert_eq!(reader.written_until(RING_SYSTEM), 200);
    assert_eq!(reader.written_until(RING_ALERTS), 1020);
}

#[test]
fn golden_object_reads_what_the_driver_wrote() {
    let reader = ShmReader::open(Memory::from_bytes(GOLDEN).region()).unwrap();
    // 100 frames were written to the system ring in two blocks; only the last 64 are still there.
    let out = read(&reader, RING_SYSTEM, 130, 80);
    assert!(silent(&out, 0, 6), "older than the ring holds");
    assert!(matches(&out, 130, 6, 70), "the window that is left");
    assert!(silent(&out, 70, 80), "not written yet");
    let alerts = read(&reader, RING_ALERTS, 990, 40);
    assert!(silent(&alerts, 0, 10));
    assert!(matches(&alerts, 990, 10, 30));
    assert!(silent(&alerts, 30, 40));
    assert!(silent(&read(&reader, RING_ALERTS, 150, 40), 0, 40));
}

fn golden_with(change: impl FnOnce(&Memory)) -> Result<ShmReader, ShmError> {
    let memory = Memory::from_bytes(GOLDEN);
    change(&memory);
    ShmReader::open(memory.region())
}

#[test]
fn rejects_what_the_driver_would_not_write() {
    assert_eq!(golden_with(|_| {}).err(), None);
    assert_eq!(golden_with(|m| m.u32_at(0).store(1, Ordering::Relaxed)).err(), Some(ShmError::BadMagic));
    assert_eq!(golden_with(|m| m.u32_at(4).store(2, Ordering::Relaxed)).err(), Some(ShmError::BadVersion(2)));
    assert!(matches!(golden_with(|m| m.u32_at(8).store(6, Ordering::Relaxed)), Err(ShmError::BadLayout("channels"))));
    assert!(matches!(golden_with(|m| m.u32_at(12).store(3, Ordering::Relaxed)), Err(ShmError::BadLayout("ring count"))));
    assert!(matches!(golden_with(|m| m.u32_at(16).store(100, Ordering::Relaxed)), Err(ShmError::BadLayout("capacity"))));
    assert!(matches!(golden_with(|m| m.u32_at(16).store(1 << 30, Ordering::Relaxed)), Err(ShmError::BadLayout("capacity"))));
    assert!(matches!(golden_with(|m| m.u32_at(20).store(44_100, Ordering::Relaxed)), Err(ShmError::BadLayout("sample rate"))));
    assert!(matches!(golden_with(|m| m.u32_at(32).store(1_000_000, Ordering::Relaxed)), Err(ShmError::BadLayout("size"))));
    assert_eq!(golden_with(|m| m.u32_at(24).store(0, Ordering::Relaxed)).err(), Some(ShmError::NotReady));
}

#[test]
fn rejects_a_region_that_is_smaller_than_the_header_says() {
    let mut cut = Memory::from_bytes(GOLDEN);
    cut.len -= 4;
    assert!(matches!(ShmReader::open(cut.region()), Err(ShmError::BadLayout("size"))));
    let mut tiny = Memory::from_bytes(GOLDEN);
    tiny.len = 20;
    assert_eq!(ShmReader::open(tiny.region()).err(), Some(ShmError::TooSmall));
}

#[test]
fn rejects_a_misaligned_region() {
    let mut memory = Memory::from_bytes(GOLDEN);
    memory.skip = 4;
    memory.len -= 8;
    assert_eq!(ShmReader::open(memory.region()).err(), Some(ShmError::Misaligned));
}

#[test]
fn an_empty_object_reads_silence() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    assert!(silent(&read(&reader, RING_SYSTEM, 0, 256), 0, 256));
    assert!(silent(&read(&reader, RING_SYSTEM, 123_456, 256), 0, 256));
    assert!(silent(&read(&reader, 5, 0, 256), 0, 256), "a ring that does not exist");
}

#[test]
fn round_trip_and_partial_overlap() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    writer.write(RING_SYSTEM, 5000, &block(5000, 256));
    assert!(matches(&read(&reader, RING_SYSTEM, 5000, 256), 5000, 0, 256));
    let before = read(&reader, RING_SYSTEM, 4900, 200);
    assert!(silent(&before, 0, 100) && matches(&before, 4900, 100, 200));
    let after = read(&reader, RING_SYSTEM, 5100, 300);
    assert!(matches(&after, 5100, 0, 156) && silent(&after, 156, 300));
}

#[test]
fn wraps_around_the_ring() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    let mut t = 0_i64;
    for _ in 0..40 {
        writer.write(RING_ALERTS, t, &block(t, 300));
        assert!(matches(&read(&reader, RING_ALERTS, t, 300), t, 0, 300));
        t += 300;
    }
    let newest = read(&reader, RING_ALERTS, t - 1024, 1024);
    assert!(matches(&newest, t - 1024, 0, 1024));
    assert!(silent(&read(&reader, RING_ALERTS, t - 1024 - 200, 200), 0, 200), "older than the ring");
}

#[test]
fn a_writer_that_stopped_gives_silence_not_old_audio() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    let mut t = 0_i64;
    for _ in 0..4 {
        writer.write(RING_SYSTEM, t, &block(t, 128));
        t += 128;
    }
    // The reader's clock keeps going, including over slots that still hold old audio.
    let mut at = t;
    while at < t + 5 * 1024 {
        assert!(silent(&read(&reader, RING_SYSTEM, at, 128), 0, 128), "at {at}");
        at += 128;
    }
    assert_eq!(reader.written_until(RING_SYSTEM), t);
    // It comes back much later: only the new range is valid.
    let resume = t + 3000;
    writer.write(RING_SYSTEM, resume, &block(resume, 128));
    assert!(matches(&read(&reader, RING_SYSTEM, resume, 128), resume, 0, 128));
    assert!(silent(&read(&reader, RING_SYSTEM, t, 128), 0, 128));
    assert!(silent(&read(&reader, RING_SYSTEM, 0, 128), 0, 128));
}

#[test]
fn a_writer_that_jumps_back_drops_the_old_range() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    writer.write(RING_SYSTEM, 5000, &block(5000, 256));
    writer.write(RING_SYSTEM, 100, &block(100, 256));
    assert!(matches(&read(&reader, RING_SYSTEM, 100, 256), 100, 0, 256));
    assert!(silent(&read(&reader, RING_SYSTEM, 5000, 256), 0, 256));
}

#[test]
fn a_new_generation_silences_the_reader() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    writer.write(RING_SYSTEM, 0, &block(0, 256));
    assert!(reader.is_current());
    assert!(matches(&read(&reader, RING_SYSTEM, 0, 256), 0, 0, 256));

    writer.memory.u32_at(24).store(0xabcd_0002, Ordering::Release);
    assert!(!reader.is_current());
    assert!(silent(&read(&reader, RING_SYSTEM, 0, 256), 0, 256));

    writer.memory.u32_at(24).store(0, Ordering::Release);
    assert!(!reader.is_current());
    assert!(silent(&read(&reader, RING_SYSTEM, 0, 256), 0, 256));

    // Going back to the old value is current again: the object was never replaced.
    writer.memory.u32_at(24).store(0xabcd_0001, Ordering::Release);
    assert!(matches(&read(&reader, RING_SYSTEM, 0, 256), 0, 0, 256));
}

#[test]
fn hostile_cursors_do_not_panic_or_read_out_of_bounds() {
    let writer = TestWriter::new(1024);
    let reader = writer.reader();
    for ring in [RING_SYSTEM, RING_ALERTS] {
        for (valid, end, claim) in [(i64::MIN, i64::MAX, i64::MAX), (i64::MAX, i64::MIN, i64::MIN), (-5, 1 << 62, -1 << 62), (0, 10, 1 << 40)] {
            writer.memory.i64_at(writer.control(ring, 8)).store(valid, Ordering::Relaxed);
            writer.memory.i64_at(writer.control(ring, 16)).store(end, Ordering::Relaxed);
            writer.memory.i64_at(writer.control(ring, 24)).store(claim, Ordering::Relaxed);
            for start in [0, -1000, 5000, i64::MAX - 100, i64::MIN + 100] {
                let out = read(&reader, ring, start, 64);
                assert_eq!(out.len(), 64 * CHANNELS);
            }
        }
    }
}

#[test]
fn the_input_reads_a_delay_behind_the_engine() {
    let writer = TestWriter::new(4096);
    let reader = Arc::new(writer.reader());
    writer.write(RING_SYSTEM, 10_000, &block(10_000, 512));
    let input = SharedInput::new(Arc::clone(&reader), RING_SYSTEM, 1024);
    let mut out = vec![0.0_f32; 256 * CHANNELS];
    // The engine at 11_024 asks for what was written at 10_000.
    assert_no_alloc(|| input.read(11_024, &mut out));
    assert!(matches(&out, 10_000, 0, 256));
    assert_no_alloc(|| input.read(11_024 + 512, &mut out));
    assert!(silent(&out, 0, 256), "past what was written");
}

/// A writer thread and a reader chasing it: every frame is silence or exactly the frame of its
/// own sample time, never a torn or stale one.
#[test]
fn concurrent_reader_never_sees_torn_frames() {
    const BLOCK: usize = 64;
    const TOTAL: i64 = 2_000_000;
    let writer = Arc::new(TestWriter::new(1024));
    let reader = writer.reader();
    let written = Arc::new(AtomicI64::new(0));
    let done = Arc::new(AtomicBool::new(false));

    let thread = {
        let (writer, written, done) = (Arc::clone(&writer), Arc::clone(&written), Arc::clone(&done));
        thread::spawn(move || {
            let mut t = 0;
            while t < TOTAL {
                writer.write(RING_SYSTEM, t, &block(t, BLOCK));
                t += BLOCK as i64;
                written.store(t, Ordering::Release);
            }
            done.store(true, Ordering::Release);
        })
    };

    let (mut bad, mut checked) = (0_u64, 0_u64);
    let mut out = vec![0.0_f32; BLOCK * CHANNELS];
    while !done.load(Ordering::Acquire) {
        let w = written.load(Ordering::Acquire);
        let start = if w > 1024 { w - 1024 + 8 } else { 0 };
        reader.read(RING_SYSTEM, start, &mut out);
        for i in 0..BLOCK {
            let (l, r) = (out[i * CHANNELS], out[i * CHANNELS + 1]);
            if l == 0.0 && r == 0.0 {
                continue;
            }
            checked += 1;
            if l != value(start + i as i64, 0) || r != value(start + i as i64, 1) {
                bad += 1;
            }
        }
    }
    thread.join().unwrap();
    assert_eq!(bad, 0);
    assert!(checked > 0);
}

#[test]
fn the_engine_plays_a_shared_channel_by_its_own_clock() {
    let (mut engine, mut handle) = engine();
    let writer = TestWriter::new(4096);
    let reader = Arc::new(writer.reader());
    let slot = 3;
    let delay = 512;
    for mix in Mix::ALL {
        handle.shared().params.set_target(slot, mix, 1.0);
    }
    handle.shared().params.set_send_gain(slot, Mix::Chat, 1.0);
    assert!(handle.send(Command::SetShared(slot, Some(Box::new(SharedInput::new(Arc::clone(&reader), RING_SYSTEM, delay))))).is_ok());

    let tone = |t: i64| ((t % 100) as f32 / 100.0) * 0.5;
    let frames = 256;
    let audio: Vec<f32> = (0..2000).flat_map(|t| [tone(t), tone(t)]).collect();
    writer.write(RING_SYSTEM, 20_000, &audio);

    let mut out = vec![0.0_f32; frames * CHANNELS];
    // Before the audio, and after it, the channel is silent.
    assert_no_alloc(|| engine.process_at(0, &mut out));
    assert!(out.iter().all(|s| *s == 0.0));
    assert_eq!(handle.shared().meters.take_channel(slot), [0.0, 0.0]);

    // The engine at time T plays what was written at T - delay.
    assert_no_alloc(|| engine.process_at(20_000 + i64::from(delay) + 10, &mut out));
    assert!(handle.shared().meters.take_channel(slot).iter().any(|peak| *peak > 0.0));
    for i in 0..frames {
        let t = 20_000 + 10 + i as i64;
        let expected = tone(t - 20_000);
        assert!((out[i * CHANNELS] - expected).abs() < 1e-5, "frame {i}");
    }

    assert_no_alloc(|| engine.process_at(50_000, &mut out));
    assert!(out.iter().all(|s| *s == 0.0));

    // Taking the input away hands the channel back to its bridge (none here: silence), and the
    // input comes back on the retired queue to be freed off the audio thread.
    assert!(handle.send(Command::SetShared(slot, None)).is_ok());
    assert_no_alloc(|| engine.process_at(20_000 + i64::from(delay), &mut out));
    assert!(out.iter().all(|s| *s == 0.0));
    handle.collect_retired();
}
