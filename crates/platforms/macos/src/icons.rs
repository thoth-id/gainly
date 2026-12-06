//! App icons from AppKit: the running app's own icon, or the icon of the installed bundle, drawn
//! into a bitmap of the wanted size and encoded as PNG by AppKit.

use std::ffi::c_void;
use std::ptr;

use platform::AppIcons;
use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::apps::string_of;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

const BITMAP_FILE_TYPE_PNG: usize = 4;
const COMPOSITE_SOURCE_OVER: usize = 2;

pub struct MacAppIcons;

struct FoundApp {
    url: Retained<AnyObject>,
    running: Option<Retained<AnyObject>>,
}

fn class(name: &'static std::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn find(bundle_id: &str) -> Option<FoundApp> {
    let bundle_id = NSString::from_str(bundle_id);
    let running_class = class(c"NSRunningApplication")?;
    // SAFETY: the selector takes an NSString and returns an NSArray of NSRunningApplication.
    let running: Option<Retained<AnyObject>> = unsafe {
        let apps: Option<Retained<AnyObject>> =
            msg_send![running_class, runningApplicationsWithBundleIdentifier: &*bundle_id];
        apps.and_then(|apps| msg_send![&*apps, firstObject])
    };
    if let Some(app) = running {
        // SAFETY: `bundleURL` returns an NSURL or nil.
        let url: Option<Retained<AnyObject>> = unsafe { msg_send![&*app, bundleURL] };
        if let Some(url) = url {
            return Some(FoundApp { url, running: Some(app) });
        }
    }
    let workspace_class = class(c"NSWorkspace")?;
    // SAFETY: `sharedWorkspace` returns the workspace, and the selector takes an NSString and
    // returns an NSURL or nil.
    let url: Option<Retained<AnyObject>> = unsafe {
        let workspace: Option<Retained<AnyObject>> = msg_send![workspace_class, sharedWorkspace];
        workspace.and_then(|w| msg_send![&*w, URLForApplicationWithBundleIdentifier: &*bundle_id])
    };
    url.map(|url| FoundApp { url, running: None })
}

fn info_string(info: &AnyObject, key: &str) -> Option<String> {
    let key = NSString::from_str(key);
    // SAFETY: `info` is an NSDictionary; `objectForKey:` returns an object or nil, and Info.plist
    // version values are strings.
    let value: Option<Retained<AnyObject>> = unsafe { msg_send![info, objectForKey: &*key] };
    value.as_deref().and_then(string_of)
}

fn bundle_version(url: &AnyObject) -> Option<String> {
    let bundle_class = class(c"NSBundle")?;
    // SAFETY: `bundleWithURL:` takes an NSURL and returns an NSBundle or nil; `infoDictionary`
    // returns an NSDictionary or nil.
    let info: Retained<AnyObject> = unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send![bundle_class, bundleWithURL: url];
        msg_send![&*bundle?, infoDictionary]
    };
    let build = info_string(&info, "CFBundleVersion").unwrap_or_default();
    let short = info_string(&info, "CFBundleShortVersionString").unwrap_or_default();
    Some(format!("{build}-{short}"))
}

fn workspace_icon(url: &AnyObject) -> Option<Retained<AnyObject>> {
    let workspace_class = class(c"NSWorkspace")?;
    // SAFETY: `iconForFile:` takes an NSString path and returns an NSImage; `path` returns an NSString.
    unsafe {
        let workspace: Retained<AnyObject> = msg_send![workspace_class, sharedWorkspace];
        let path: Retained<AnyObject> = msg_send![url, path];
        msg_send![&*workspace, iconForFile: &*path]
    }
}

fn encode_png(image: &AnyObject, size: u32) -> Option<Vec<u8>> {
    let rep_class = class(c"NSBitmapImageRep")?;
    let context_class = class(c"NSGraphicsContext")?;
    let side = isize::try_from(size).ok()?;
    let color_space = NSString::from_str("NSDeviceRGBColorSpace");
    let target = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::from(size), f64::from(size)));
    // SAFETY: plain AppKit calls with the argument types the selectors declare. The bitmap owns
    // its pixels (null planes), and the graphics state is restored before the bitmap is encoded.
    let data: Option<Retained<AnyObject>> = unsafe {
        let blank: Allocated<AnyObject> = msg_send![rep_class, alloc];
        let rep: Retained<AnyObject> = msg_send![
            blank,
            initWithBitmapDataPlanes: ptr::null_mut::<*mut u8>(),
            pixelsWide: side,
            pixelsHigh: side,
            bitsPerSample: 8_isize,
            samplesPerPixel: 4_isize,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: &*color_space,
            bytesPerRow: 0_isize,
            bitsPerPixel: 0_isize,
        ];
        let context: Option<Retained<AnyObject>> = msg_send![context_class, graphicsContextWithBitmapImageRep: &*rep];
        let context = context?;
        let _: () = msg_send![context_class, saveGraphicsState];
        let _: () = msg_send![context_class, setCurrentContext: &*context];
        let _: () = msg_send![
            image,
            drawInRect: target,
            fromRect: NSRect::ZERO,
            operation: COMPOSITE_SOURCE_OVER,
            fraction: 1.0_f64,
        ];
        let _: () = msg_send![context_class, restoreGraphicsState];
        let properties: Retained<AnyObject> = msg_send![class(c"NSDictionary")?, dictionary];
        msg_send![&*rep, representationUsingType: BITMAP_FILE_TYPE_PNG, properties: &*properties]
    };
    let data = data?;
    // SAFETY: `bytes` points at `length` bytes that live as long as the NSData.
    let bytes = unsafe {
        let length: usize = msg_send![&*data, length];
        let bytes: *const c_void = msg_send![&*data, bytes];
        if bytes.is_null() { return None }
        std::slice::from_raw_parts(bytes.cast::<u8>(), length).to_vec()
    };
    Some(bytes)
}

impl AppIcons for MacAppIcons {
    fn version(&self, bundle_id: &str) -> Option<String> {
        bundle_version(&find(bundle_id)?.url)
    }

    fn png(&self, bundle_id: &str, size: u32) -> Option<Vec<u8>> {
        let app = find(bundle_id)?;
        let image = match &app.running {
            // SAFETY: `icon` returns an NSImage or nil.
            Some(running) => unsafe { msg_send![&**running, icon] },
            None => None,
        };
        let image: Retained<AnyObject> = image.or_else(|| workspace_icon(&app.url))?;
        encode_png(&image, size)
    }
}
