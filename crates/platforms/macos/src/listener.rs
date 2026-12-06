use std::ffi::c_void;
use std::ptr::NonNull;

use platform::{Notify, PlatformError, Result, Subscription};
use objc2_core_audio::{
    AudioObjectAddPropertyListener, AudioObjectID, AudioObjectPropertyAddress, AudioObjectRemovePropertyListener,
    AudioObjectPropertySelector, kAudioObjectPropertyScopeGlobal,
};

use crate::hal::{SYSTEM_OBJECT, address};

/// Calls `notify` on a Core Audio thread whenever a property of an audio object changes (the
/// system object's device and process lists, a device's running state). The callback must be quick.
pub struct SystemPropertyListener {
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    notify: *mut Notify,
}

// SAFETY: the pointer is only dereferenced by the listener callback and freed after it is removed.
unsafe impl Send for SystemPropertyListener {}

impl Subscription for SystemPropertyListener {}

unsafe extern "C-unwind" fn on_changed(
    _object: AudioObjectID,
    _count: u32,
    _addresses: NonNull<AudioObjectPropertyAddress>,
    client: *mut c_void,
) -> i32 {
    // SAFETY: `client` is the leaked `Notify` box, alive until the listener is removed.
    let notify = unsafe { &*client.cast::<Notify>() };
    notify();
    0
}

impl SystemPropertyListener {
    pub fn new(selector: AudioObjectPropertySelector, notify: Notify) -> Result<SystemPropertyListener> {
        SystemPropertyListener::on(SYSTEM_OBJECT, selector, notify)
    }

    pub fn on(object: AudioObjectID, selector: AudioObjectPropertySelector, notify: Notify) -> Result<SystemPropertyListener> {
        SystemPropertyListener::at(object, address(selector, kAudioObjectPropertyScopeGlobal), notify)
    }

    pub fn at(object: AudioObjectID, mut addr: AudioObjectPropertyAddress, notify: Notify) -> Result<SystemPropertyListener> {
        let notify: *mut Notify = Box::into_raw(Box::new(notify));
        // SAFETY: `addr` is copied by the call; `notify` stays valid until `drop`.
        let status = unsafe {
            AudioObjectAddPropertyListener(object, NonNull::from(&mut addr), Some(on_changed), notify.cast::<c_void>())
        };
        if status != 0 {
            // SAFETY: the listener was not registered, so nothing else holds the pointer.
            drop(unsafe { Box::from_raw(notify) });
            return Err(PlatformError::Failed(format!("AudioObjectAddPropertyListener failed: {status}")));
        }
        Ok(SystemPropertyListener { object, address: addr, notify })
    }
}

impl Drop for SystemPropertyListener {
    fn drop(&mut self) {
        let mut addr = self.address;
        // SAFETY: removal waits for in-flight callbacks, then the box can be freed.
        unsafe {
            AudioObjectRemovePropertyListener(self.object, NonNull::from(&mut addr), Some(on_changed), self.notify.cast::<c_void>());
            drop(Box::from_raw(self.notify));
        }
    }
}
