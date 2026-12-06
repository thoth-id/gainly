//! Sleep and wake notifications from IOKit power management.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use platform::{PlatformError, PowerEvent, Result, Subscription, SystemIntegration};
use objc2_core_foundation::{CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopDefaultMode};

type Port = u32;

const MESSAGE_CAN_SYSTEM_SLEEP: u32 = 0xE000_0270;
const MESSAGE_SYSTEM_WILL_SLEEP: u32 = 0xE000_0280;
const MESSAGE_SYSTEM_HAS_POWERED_ON: u32 = 0xE000_0300;

type PowerCallback = unsafe extern "C" fn(*mut c_void, Port, u32, *mut c_void);

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IORegisterForSystemPower(
        refcon: *mut c_void,
        port: *mut *mut c_void,
        callback: PowerCallback,
        notifier: *mut Port,
    ) -> Port;
    fn IODeregisterForSystemPower(notifier: *mut Port) -> i32;
    fn IOAllowPowerChange(kernel_port: Port, notification_id: isize) -> i32;
    fn IOServiceClose(connect: Port) -> i32;
    fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> *mut CFRunLoopSource;
    fn IONotificationPortDestroy(port: *mut c_void);
}

struct Context {
    notify: Arc<dyn Fn(PowerEvent) + Send + Sync>,
    root_port: AtomicU32,
}

unsafe extern "C" fn on_power(refcon: *mut c_void, _service: Port, message: u32, argument: *mut c_void) {
    // SAFETY: `refcon` is the `Context` kept alive by the watcher thread until it deregisters.
    let context = unsafe { &*refcon.cast::<Context>() };
    match message {
        MESSAGE_CAN_SYSTEM_SLEEP | MESSAGE_SYSTEM_WILL_SLEEP => {
            if message == MESSAGE_SYSTEM_WILL_SLEEP {
                (context.notify)(PowerEvent::WillSleep);
            }
            // Never hold the Mac awake: acknowledge at once.
            // SAFETY: the root port was set before notifications can arrive.
            unsafe { IOAllowPowerChange(context.root_port.load(Ordering::Relaxed), argument as isize) };
        }
        MESSAGE_SYSTEM_HAS_POWERED_ON => (context.notify)(PowerEvent::DidWake),
        _ => {}
    }
}

/// Runs a thread with a run loop that receives the power messages. Dropping it stops the loop.
struct PowerWatcher {
    run_loop: SendRunLoop,
    thread: Option<JoinHandle<()>>,
}

/// CFRunLoop is thread-safe for the one thing done with it off its thread: `stop`.
struct SendRunLoop(CFRetained<CFRunLoop>);

// SAFETY: see above.
unsafe impl Send for SendRunLoop {}

impl Subscription for PowerWatcher {}

impl Drop for PowerWatcher {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            // A stop sent before the loop started running is lost, so repeat until it exits.
            while !thread.is_finished() {
                self.run_loop.0.stop();
                thread::sleep(Duration::from_millis(5));
            }
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
pub struct MacSystemIntegration;

impl SystemIntegration for MacSystemIntegration {
    fn watch_power(&self, notify: Arc<dyn Fn(PowerEvent) + Send + Sync>) -> Result<Box<dyn Subscription>> {
        let (ready_tx, ready_rx) = mpsc::channel::<std::result::Result<SendRunLoop, String>>();
        let thread = thread::Builder::new()
            .name("power-events".to_string())
            .spawn(move || run_watcher(notify, ready_tx))
            .map_err(|e| PlatformError::Failed(e.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(run_loop)) => Ok(Box::new(PowerWatcher { run_loop, thread: Some(thread) })),
            Ok(Err(message)) => {
                let _ = thread.join();
                Err(PlatformError::Failed(message))
            }
            Err(_) => Err(PlatformError::Failed("power watcher thread exited".to_string())),
        }
    }
}

fn run_watcher(
    notify: Arc<dyn Fn(PowerEvent) + Send + Sync>,
    ready: mpsc::Sender<std::result::Result<SendRunLoop, String>>,
) {
    let context = Box::new(Context { notify, root_port: AtomicU32::new(0) });
    let mut port: *mut c_void = std::ptr::null_mut();
    let mut notifier: Port = 0;
    // SAFETY: `context` outlives the registration: it is dropped after deregistering below.
    let root = unsafe {
        IORegisterForSystemPower(std::ptr::from_ref::<Context>(&context).cast_mut().cast(), &mut port, on_power, &mut notifier)
    };
    if root == 0 {
        let _ = ready.send(Err("IORegisterForSystemPower failed".to_string()));
        return;
    }
    context.root_port.store(root, Ordering::Relaxed);
    // SAFETY: `port` was just returned by IORegisterForSystemPower.
    let source = unsafe { IONotificationPortGetRunLoopSource(port) };
    let Some(run_loop) = CFRunLoop::current() else {
        let _ = ready.send(Err("no run loop on the power thread".to_string()));
        return;
    };
    // SAFETY: the source is valid until the port is destroyed, after the loop ends.
    run_loop.add_source(unsafe { source.as_ref() }, unsafe { kCFRunLoopDefaultMode });
    let _ = ready.send(Ok(SendRunLoop(run_loop)));
    CFRunLoop::run();

    // SAFETY: tear down in the order IOKit documents.
    unsafe {
        IODeregisterForSystemPower(&mut notifier);
        IOServiceClose(root);
        IONotificationPortDestroy(port);
    }
}
