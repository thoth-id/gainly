use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use assert_no_alloc::assert_no_alloc;
use platform::{AudioStream, CHANNELS, ClockedOutputCallback, InputCallback, MAX_BLOCK_FRAMES, OutputCallback, PlatformError, Result};
use objc2_core_audio::{
    AudioDeviceCreateIOProcID, AudioDeviceDestroyIOProcID, AudioDeviceIOProc, AudioDeviceIOProcID, AudioDeviceStart,
    AudioDeviceStop, AudioObjectID,
};
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp, AudioTimeStampFlags};

use crate::hal::{DeviceId, io_workgroup};
use crate::stream;

pub struct DeviceIo {
    device: DeviceId,
    proc_id: AudioDeviceIOProcID,
    xruns: Arc<AtomicU64>,
    _context: Box<dyn Send>,
}

impl AudioStream for DeviceIo {
    fn xruns(&self) -> u64 {
        self.xruns.load(Ordering::Relaxed)
    }
}

impl DeviceIo {
    fn start<C: Send + 'static>(
        device: DeviceId,
        callback: AudioDeviceIOProc,
        mut context: Box<C>,
        xruns: Arc<AtomicU64>,
    ) -> Result<DeviceIo> {
        let context_ptr = (&mut *context as *mut C).cast::<c_void>();
        let mut proc_id: AudioDeviceIOProcID = None;
        // SAFETY: the context outlives the IOProc: `DeviceIo::drop` stops and destroys it first.
        let status = unsafe { AudioDeviceCreateIOProcID(device, callback, context_ptr, NonNull::from(&mut proc_id)) };
        if status != 0 {
            return Err(PlatformError::Failed(format!("AudioDeviceCreateIOProcID failed: {status}")));
        }
        // SAFETY: `proc_id` was just created for this device.
        let status = unsafe { AudioDeviceStart(device, proc_id) };
        if status != 0 {
            // SAFETY: as above.
            unsafe { AudioDeviceDestroyIOProcID(device, proc_id) };
            return Err(PlatformError::Failed(format!("AudioDeviceStart failed: {status}")));
        }
        Ok(DeviceIo { device, proc_id, xruns, _context: context })
    }
}

impl Drop for DeviceIo {
    fn drop(&mut self) {
        // SAFETY: stop waits for a running callback to return before the context is freed.
        unsafe {
            AudioDeviceStop(self.device, self.proc_id);
            AudioDeviceDestroyIOProcID(self.device, self.proc_id);
        }
    }
}

#[repr(C, align(8))]
struct JoinToken([u8; 64]);

unsafe extern "C" {
    fn os_workgroup_join(workgroup: *mut c_void, token: *mut JoinToken) -> i32;
}

/// Joins the device's IO workgroup from the IO thread, once. The join is a syscall, so it
/// happens on the first callback only.
struct WorkgroupJoin {
    workgroup: Option<*mut c_void>,
    token: JoinToken,
    attempted: bool,
}

// SAFETY: the workgroup pointer is only used by the IO thread that owns this value.
unsafe impl Send for WorkgroupJoin {}

impl WorkgroupJoin {
    fn new(device: DeviceId) -> WorkgroupJoin {
        WorkgroupJoin { workgroup: io_workgroup(device), token: JoinToken([0; 64]), attempted: false }
    }

    fn join_once(&mut self) {
        if self.attempted {
            return;
        }
        self.attempted = true;
        if let Some(workgroup) = self.workgroup {
            // SAFETY: `workgroup` came from the device and the token has the size libSystem expects.
            // EALREADY (Core Audio already placed the thread in the group) is fine.
            unsafe { os_workgroup_join(workgroup, &mut self.token) };
        }
    }
}

/// Counts jumps in the device's sample time: each one is a dropped or repeated block.
struct Continuity {
    expected: Option<f64>,
    xruns: Arc<AtomicU64>,
}

impl Continuity {
    fn observe(&mut self, time: &AudioTimeStamp, frames: usize) {
        if !time.mFlags.contains(AudioTimeStampFlags::SampleTimeValid) {
            return;
        }
        if let Some(expected) = self.expected {
            if (time.mSampleTime - expected).abs() > 0.5 {
                self.xruns.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.expected = Some(time.mSampleTime + frames as f64);
    }
}

struct Context<C> {
    callback: C,
    scratch: Vec<f32>,
    workgroup: WorkgroupJoin,
    continuity: Continuity,
}

fn context<C>(device: DeviceId, callback: C, xruns: &Arc<AtomicU64>) -> Box<Context<C>> {
    Box::new(Context {
        callback,
        scratch: vec![0.0; MAX_BLOCK_FRAMES * CHANNELS],
        workgroup: WorkgroupJoin::new(device),
        continuity: Continuity { expected: None, xruns: Arc::clone(xruns) },
    })
}

unsafe extern "C-unwind" fn input_callback(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    input_time: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    // SAFETY: `client` is the boxed context owned by the DeviceIo; only this thread touches it.
    let context = unsafe { &mut *client.cast::<Context<InputCallback>>() };
    context.workgroup.join_once();
    // SAFETY: Core Audio passes valid pointers for the duration of the callback. A duplex
    // device also asks for output; give it silence.
    let frames = unsafe {
        stream::silence(output.as_ptr());
        stream::frames_in(input.as_ptr()).min(MAX_BLOCK_FRAMES)
    };
    // SAFETY: as above.
    context.continuity.observe(unsafe { input_time.as_ref() }, frames);
    let samples = &mut context.scratch[..frames * CHANNELS];
    let callback = &mut context.callback;
    assert_no_alloc(|| {
        // SAFETY: `input` is valid for this callback.
        unsafe { stream::read_stereo(input.as_ptr(), samples) };
        callback(samples);
    });
    0
}

unsafe extern "C-unwind" fn output_callback(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    _input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>,
    output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    // SAFETY: see `input_callback`.
    let context = unsafe { &mut *client.cast::<Context<OutputCallback>>() };
    context.workgroup.join_once();
    // SAFETY: see `input_callback`.
    let frames = unsafe { stream::frames_in(output.as_ptr()) }.min(MAX_BLOCK_FRAMES);
    context.continuity.observe(unsafe { output_time.as_ref() }, frames);
    let samples = &mut context.scratch[..frames * CHANNELS];
    let callback = &mut context.callback;
    assert_no_alloc(|| callback(samples));
    // SAFETY: `output` is writable for this callback.
    unsafe { stream::write_stereo(output.as_ptr(), samples) };
    0
}

unsafe extern "C-unwind" fn clocked_output_callback(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    _input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>,
    output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    // SAFETY: see `input_callback`.
    let context = unsafe { &mut *client.cast::<Context<ClockedOutputCallback>>() };
    context.workgroup.join_once();
    // SAFETY: see `input_callback`.
    let frames = unsafe { stream::frames_in(output.as_ptr()) }.min(MAX_BLOCK_FRAMES);
    // SAFETY: as above.
    let time = unsafe { output_time.as_ref() };
    // The same rounding the driver applies to the sample time of what it is handed.
    let start = if time.mFlags.contains(AudioTimeStampFlags::SampleTimeValid) {
        time.mSampleTime.round() as i64
    } else {
        context.continuity.expected.map_or(0, |expected| expected.round() as i64)
    };
    context.continuity.observe(time, frames);
    let samples = &mut context.scratch[..frames * CHANNELS];
    let callback = &mut context.callback;
    assert_no_alloc(|| callback(start, samples));
    // SAFETY: `output` is writable for this callback.
    unsafe { stream::write_stereo(output.as_ptr(), samples) };
    0
}

pub fn open_input(device: DeviceId, callback: InputCallback) -> Result<DeviceIo> {
    let xruns = Arc::new(AtomicU64::new(0));
    DeviceIo::start(device, Some(input_callback), context(device, callback, &xruns), xruns)
}

pub fn open_output(device: DeviceId, callback: OutputCallback) -> Result<DeviceIo> {
    let xruns = Arc::new(AtomicU64::new(0));
    DeviceIo::start(device, Some(output_callback), context(device, callback, &xruns), xruns)
}

pub fn open_clocked_output(device: DeviceId, callback: ClockedOutputCallback) -> Result<DeviceIo> {
    let xruns = Arc::new(AtomicU64::new(0));
    DeviceIo::start(device, Some(clocked_output_callback), context(device, callback, &xruns), xruns)
}
