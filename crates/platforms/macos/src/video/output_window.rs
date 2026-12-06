//! The output window (ADR-0011 MVP path): an AppKit window whose layer shows the latest output
//! IOSurface, so other apps can share it as a screen. AppKit only runs on the main thread, so
//! every UI step is queued to the main run loop; the frame path only swaps a slot.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use platform::sync::lock;
use platform::video::{NativeFrame, OutputWindow};
use platform::gpu::FrameSink;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopTimer, CFType, kCFRunLoopCommonModes,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSNotification, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityResizeAspect};

use super::pixel_buffer::pixel_buffer;

const INITIAL_WIDTH: f64 = 960.0;
const MIN_WIDTH: f64 = 320.0;
/// How often the main thread drains AppKit's event queue while the window exists. The main
/// thread runs a plain Core Foundation run loop, which does not deliver window events itself.
const PUMP_SECONDS: f64 = 1.0 / 60.0;

struct Shared {
    title: String,
    aspect: (u32, u32),
    on_close: Arc<dyn Fn() + Send + Sync>,
    /// The window is on screen. Set on the main thread, read by the frame path.
    visible: AtomicBool,
    pending: Mutex<Option<NativeFrame>>,
    /// A `present` call is already queued.
    scheduled: AtomicBool,
}

/// Queues work on the main run loop. The block runs in any mode, including while a window is
/// being resized.
fn run_on_main(work: impl Fn() + 'static) {
    let Some(main) = CFRunLoop::main() else { return };
    // The main thread runs no autorelease pool of its own, so AppKit's temporaries would pile up.
    let block = RcBlock::new(move || autoreleasepool(|_| work()));
    // SAFETY: the mode is the immortal common-modes constant and the block is copied by Core
    // Foundation before this call returns.
    unsafe {
        let modes: Option<&CFType> = kCFRunLoopCommonModes.map(AsRef::as_ref);
        main.perform_block(modes, Some(&block));
    }
    main.wake_up();
}

struct Ui {
    window: Retained<NSWindow>,
    layer: Retained<CALayer>,
    pump: CFRetained<CFRunLoopTimer>,
    /// The two newest frames shown. The layer references only the IOSurface, so holding the
    /// pixel buffers keeps the output pool from recycling a surface that is still on screen.
    held: [Option<NativeFrame>; 2],
    _delegate: Retained<WindowDelegate>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

struct DelegateIvars {
    shared: Arc<Shared>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AppOutputWindowDelegate"]
    #[ivars = DelegateIvars]
    struct WindowDelegate;

    unsafe impl NSObjectProtocol for WindowDelegate {}

    unsafe impl NSWindowDelegate for WindowDelegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            let shared = self.ivars().shared.clone();
            shared.visible.store(false, Ordering::Release);
            (shared.on_close)();
            run_on_main(move || teardown());
        }
    }
);

impl WindowDelegate {
    fn new(mtm: MainThreadMarker, shared: Arc<Shared>) -> Retained<Self> {
        let this = mtm.alloc().set_ivars(DelegateIvars { shared });
        // SAFETY: NSObject's init has no preconditions.
        unsafe { msg_send![super(this), init] }
    }
}

unsafe extern "C-unwind" fn pump(_timer: *mut CFRunLoopTimer, _info: *mut c_void) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(mtm);
        let past = NSDate::distantPast();
        // SAFETY: the default run loop mode constant is always valid.
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(event) =
            app.nextEventMatchingMask_untilDate_inMode_dequeue(objc2_app_kit::NSEventMask::Any, Some(&past), mode, true)
        {
            app.sendEvent(&event);
        }
    });
}

fn start_pump() -> Option<CFRetained<CFRunLoopTimer>> {
    // SAFETY: `pump` ignores its arguments and the context is null.
    let timer = unsafe {
        CFRunLoopTimer::new(
            None,
            CFAbsoluteTimeGetCurrent() + PUMP_SECONDS,
            PUMP_SECONDS,
            0,
            0,
            Some(pump),
            std::ptr::null_mut(),
        )
    }?;
    // SAFETY: the common modes constant is always valid.
    CFRunLoop::main()?.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
    Some(timer)
}

fn create(mtm: MainThreadMarker, shared: &Arc<Shared>) -> Option<Ui> {
    let app = NSApplication::sharedApplication(mtm);
    // The bundle is an agent app (LSUIElement); a bare binary needs the same policy to show a window.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();

    let (aw, ah) = (f64::from(shared.aspect.0.max(1)), f64::from(shared.aspect.1.max(1)));
    let size = NSSize::new(INITIAL_WIDTH, (INITIAL_WIDTH * ah / aw).round());
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    // SAFETY: valid arguments; the window is only used on the main thread.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the window is owned by `Ui`; AppKit must not release it on close as well.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(&shared.title));
    window.setContentAspectRatio(NSSize::new(aw, ah));
    window.setMinSize(NSSize::new(MIN_WIDTH, (MIN_WIDTH * ah / aw).round()));
    window.setBackgroundColor(Some(&NSColor::blackColor()));
    window.center();

    let view = window.contentView()?;
    view.setWantsLayer(true);
    let layer = view.layer()?;
    // SAFETY: the gravity constant is always valid.
    layer.setContentsGravity(unsafe { kCAGravityResizeAspect });

    let delegate = WindowDelegate::new(mtm, shared.clone());
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    window.makeKeyAndOrderFront(None);
    app.activate();

    let pump = start_pump()?;
    Some(Ui { window, layer, pump, held: [None, None], _delegate: delegate })
}

fn open(shared: &Arc<Shared>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        if ui.is_none() {
            *ui = create(mtm, shared);
            shared.visible.store(ui.is_some(), Ordering::Release);
        } else if let Some(ui) = ui.as_ref() {
            ui.window.makeKeyAndOrderFront(None);
            NSApplication::sharedApplication(mtm).activate();
        }
    });
}

fn close(shared: &Arc<Shared>) {
    shared.visible.store(false, Ordering::Release);
    let taken = UI.with(|ui| ui.borrow_mut().take());
    if let Some(ui) = taken {
        // No callback: the state change that asked for this is already made.
        ui.window.setDelegate(None);
        ui.window.close();
        ui.pump.invalidate();
    }
}

fn teardown() {
    let taken = UI.with(|ui| ui.borrow_mut().take());
    if let Some(ui) = taken {
        ui.pump.invalidate();
    }
}

fn present(shared: &Arc<Shared>) {
    shared.scheduled.store(false, Ordering::Release);
    let Some(frame) = lock(&shared.pending).take() else { return };
    let Ok(buffer) = pixel_buffer(&frame) else { return };
    let Some(surface) = buffer.io_surface() else { return };
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        let Some(ui) = ui.as_mut() else { return };
        // SAFETY: IOSurfaceRef is toll-free bridged to the Objective-C class IOSurface, which
        // CALayer accepts as contents.
        let contents: &AnyObject = unsafe { &*(&*surface as *const _ as *const AnyObject) };
        // Without this, CoreAnimation cross-fades every contents change.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        // SAFETY: the object is an IOSurface, the documented contents type for a layer.
        unsafe { ui.layer.setContents(Some(contents)) };
        CATransaction::commit();
        ui.held[1] = ui.held[0].replace(frame);
    });
}

pub struct MacOutputWindow {
    shared: Arc<Shared>,
}

impl MacOutputWindow {
    /// `on_close` runs when the user closes the window with its button.
    pub fn new(title: &str, aspect: (u32, u32), on_close: Arc<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new(Shared {
            title: title.to_string(),
            aspect,
            on_close,
            visible: AtomicBool::new(false),
            pending: Mutex::new(None),
            scheduled: AtomicBool::new(false),
        });
        Self { shared }
    }

    pub fn sink(&self) -> Arc<dyn FrameSink> {
        Arc::new(WindowSink { shared: self.shared.clone() })
    }
}

impl OutputWindow for MacOutputWindow {
    fn set_open(&self, open_window: bool) {
        let shared = self.shared.clone();
        run_on_main(move || if open_window { open(&shared) } else { close(&shared) });
    }
}

struct WindowSink {
    shared: Arc<Shared>,
}

impl FrameSink for WindowSink {
    fn offer(&self, frame: &NativeFrame) -> bool {
        if !self.shared.visible.load(Ordering::Acquire) {
            return true;
        }
        *lock(&self.shared.pending) = Some(frame.clone());
        if !self.shared.scheduled.swap(true, Ordering::AcqRel) {
            let shared = self.shared.clone();
            run_on_main(move || present(&shared));
        }
        true
    }
}
