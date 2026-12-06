//! The main thread's run loop.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use platform::MainLoop;
use objc2_core_foundation::{CFAbsoluteTimeGetCurrent, CFRunLoop, CFRunLoopTimer, kCFRunLoopDefaultMode};

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

/// How often the loop checks for a stop request, in case the request came before it started.
const POLL_SECONDS: f64 = 0.5;

unsafe extern "C-unwind" fn poll(_timer: *mut CFRunLoopTimer, _info: *mut c_void) {
    if STOP_REQUESTED.load(Ordering::Acquire) {
        if let Some(current) = CFRunLoop::current() {
            current.stop();
        }
    }
}

fn run() {
    // The timer also keeps the loop alive: a run loop without sources or timers returns at once.
    // SAFETY: `poll` ignores its arguments and the context is null.
    let timer = unsafe {
        CFRunLoopTimer::new(
            None,
            CFAbsoluteTimeGetCurrent() + POLL_SECONDS,
            POLL_SECONDS,
            0,
            0,
            Some(poll),
            std::ptr::null_mut(),
        )
    };
    let (Some(timer), Some(run_loop)) = (timer, CFRunLoop::current()) else {
        // No run loop to serve: wait for the stop request instead.
        while !STOP_REQUESTED.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        return;
    };
    // SAFETY: the default mode constant is always valid.
    run_loop.add_timer(Some(&timer), unsafe { kCFRunLoopDefaultMode });
    while !STOP_REQUESTED.load(Ordering::Acquire) {
        CFRunLoop::run();
    }
}

fn request_stop() {
    STOP_REQUESTED.store(true, Ordering::Release);
    if let Some(main) = CFRunLoop::main() {
        main.stop();
    }
}

/// `NSWorkspace.runningApplications` only updates while the main run loop runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct MacMainLoop;

impl MainLoop for MacMainLoop {
    fn run(&self) {
        run();
    }

    fn request_stop(&self) {
        request_stop();
    }
}
