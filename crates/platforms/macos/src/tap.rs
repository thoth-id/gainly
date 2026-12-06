//! Per-app audio with Core Audio process taps (ADR-0005): a private tap of the app's processes,
//! muted at its normal output for as long as it exists, read through a private aggregate device
//! only while something needs the sound (ADR-0019).

use std::collections::HashMap;
use std::ffi::CStr;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use branding::PRODUCT_NAME;
use platform::sync::lock;
use platform::{
    AppAudioTap, AppTap, AudioApp, AudioStream, DeviceTiming, Notify, PlatformError, Result, Subscription,
    TapCallbackFactory, TapStream,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, msg_send};
use objc2_core_audio::{
    AudioHardwareCreateAggregateDevice, AudioHardwareCreateProcessTap, AudioHardwareDestroyAggregateDevice,
    AudioHardwareDestroyProcessTap, AudioObjectID, CATapDescription, CATapMuteBehavior,
    kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey, kAudioAggregateDeviceTapAutoStartKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioHardwarePropertyProcessObjectList,
    kAudioObjectPropertyScopeGlobal, kAudioProcessPropertyBundleID, kAudioProcessPropertyIsRunningOutput,
    kAudioProcessPropertyPID,
    kAudioSubTapDriftCompensationKey, kAudioSubTapUIDKey, kAudioTapPropertyFormat, kAudioTapPropertyUID,
};
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};

use crate::apps;
use crate::hal::{SYSTEM_OBJECT, buffer_frames, get_array, get_string, get_value, nominal_rate};
use crate::io::{self, DeviceIo};
use crate::listener::SystemPropertyListener;

const DEFAULT_BUFFER_FRAMES: u32 = 512;
const DEFAULT_SAMPLE_RATE: f64 = 48_000.0;

#[derive(Default)]
pub struct MacAppAudioTap {
    outputs: Arc<Mutex<OutputWatch>>,
    scan: Arc<Mutex<Option<Scan>>>,
}

/// How long a scan of the audio processes answers every question. A change of the process list
/// drops it at once; this only bounds the age when nothing is watching.
const SCAN_TTL: Duration = Duration::from_secs(1);

/// One pass over the audio processes (executable paths and bundle folders are slow to read),
/// and what it answered for each set of bundle IDs.
struct Scan {
    at: Instant,
    all: Vec<ProcessEntry>,
    matched: HashMap<Vec<String>, Vec<ProcessEntry>>,
}

#[derive(Default)]
struct OutputWatch {
    notify: Option<Notify>,
    objects: Vec<AudioObjectID>,
    listeners: HashMap<AudioObjectID, SystemPropertyListener>,
}

impl OutputWatch {
    fn follow(&mut self, objects: Vec<AudioObjectID>) {
        self.objects = objects;
        self.sync();
    }

    fn sync(&mut self) {
        let Some(notify) = self.notify.clone() else { return };
        let objects = std::mem::take(&mut self.objects);
        self.listeners.retain(|object, _| objects.contains(object));
        for object in &objects {
            if self.listeners.contains_key(object) {
                continue;
            }
            match SystemPropertyListener::on(*object, kAudioProcessPropertyIsRunningOutput, Arc::clone(&notify)) {
                Ok(listener) => {
                    self.listeners.insert(*object, listener);
                }
                Err(error) => tracing::debug!(object, %error, "cannot follow a process"),
            }
        }
        self.objects = objects;
    }
}

/// The process list listener plus the right to follow each process. Dropping it stops both.
struct ProcessWatch {
    _list: SystemPropertyListener,
    outputs: Arc<Mutex<OutputWatch>>,
}

impl Subscription for ProcessWatch {}

impl Drop for ProcessWatch {
    fn drop(&mut self) {
        let mut outputs = lock(&self.outputs);
        outputs.notify = None;
        outputs.objects.clear();
        outputs.listeners.clear();
    }
}

#[derive(Clone)]
struct ProcessEntry {
    object: AudioObjectID,
    pid: u32,
    bundle_id: String,
    /// Executable path of the process, when it can be read.
    path: Option<String>,
}

const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;

unsafe extern "C" {
    fn proc_pidpath(pid: i32, buffer: *mut u8, buffer_size: u32) -> i32;
}

fn executable_path(pid: u32) -> Option<String> {
    let pid = i32::try_from(pid).ok()?;
    let mut buffer = vec![0u8; PROC_PIDPATHINFO_MAXSIZE];
    // SAFETY: the buffer is valid for `buffer_size` bytes and `proc_pidpath` writes at most that many.
    let written = unsafe { proc_pidpath(pid, buffer.as_mut_ptr(), PROC_PIDPATHINFO_MAXSIZE as u32) };
    let written = usize::try_from(written).ok().filter(|n| *n > 0)?;
    String::from_utf8(buffer[..written].to_vec()).ok()
}

fn audio_processes() -> Vec<ProcessEntry> {
    let own_pid = std::process::id();
    get_array::<AudioObjectID>(SYSTEM_OBJECT, kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal)
        .into_iter()
        .filter_map(|object| {
            let pid = get_value::<i32>(object, kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal, None)?;
            let bundle_id =
                get_string(object, kAudioProcessPropertyBundleID, kAudioObjectPropertyScopeGlobal).unwrap_or_default();
            let pid = u32::try_from(pid).ok().filter(|pid| *pid != own_pid)?;
            Some(ProcessEntry { object, pid, bundle_id, path: executable_path(pid) })
        })
        .collect()
}

/// A bundle ID selects its own processes and helpers named under it (`com.x.App.helper`).
fn selected(bundle_ids: &[String], process_bundle: &str) -> bool {
    bundle_ids.iter().any(|id| {
        process_bundle == id || process_bundle.strip_prefix(id.as_str()).is_some_and(|rest| rest.starts_with('.'))
    })
}

/// Whether an executable path lies inside one of the bundle folders (each ending in `/`, so
/// `/Applications/A.app/` does not match `/Applications/A.app Beta/...`).
fn inside_bundle(path: &str, folders: &[String]) -> bool {
    folders.iter().any(|folder| {
        let folder = folder.trim_end_matches('/');
        !folder.is_empty() && path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Processes of these bundle IDs: matching bundle IDs, plus helpers that run from inside the
/// app's bundle folder (Electron, Chrome and WebKit helpers carry other bundle IDs).
fn matching_processes(bundle_ids: &[String], all: &[ProcessEntry]) -> Vec<ProcessEntry> {
    let folders = apps::bundle_folders(bundle_ids);
    let mut processes: Vec<ProcessEntry> = all
        .iter()
        .cloned()
        .filter(|p| {
            selected(bundle_ids, &p.bundle_id) || p.path.as_deref().is_some_and(|path| inside_bundle(path, &folders))
        })
        .collect();
    processes.sort_by_key(|p| p.pid);
    tracing::debug!(?bundle_ids, ?folders, covered = ?processes.iter().map(|p| (p.pid, p.path.as_deref())).collect::<Vec<_>>(), "tap processes");
    processes
}

impl MacAppAudioTap {
    fn processes_for(&self, bundle_ids: &[String]) -> Vec<ProcessEntry> {
        let mut guard = lock(&self.scan);
        if guard.as_ref().is_none_or(|scan| scan.at.elapsed() >= SCAN_TTL) {
            *guard = Some(Scan { at: Instant::now(), all: audio_processes(), matched: HashMap::new() });
        }
        let scan = guard.as_mut().expect("scan was just filled");
        let all = &scan.all;
        scan.matched.entry(bundle_ids.to_vec()).or_insert_with(|| matching_processes(bundle_ids, all)).clone()
    }
}

impl AppAudioTap for MacAppAudioTap {
    fn running_apps(&self) -> Vec<AudioApp> {
        apps::running_user_apps()
    }

    fn processes_of(&self, bundle_ids: &[String]) -> Vec<u32> {
        self.processes_for(bundle_ids).into_iter().map(|p| p.pid).collect()
    }

    fn is_outputting(&self, bundle_ids: &[String]) -> bool {
        self.processes_for(bundle_ids).iter().any(|p| {
            get_value::<u32>(p.object, kAudioProcessPropertyIsRunningOutput, kAudioObjectPropertyScopeGlobal, None)
                .unwrap_or(0)
                != 0
        })
    }

    fn follow_apps(&self, bundle_ids: &[String]) {
        let objects = self.processes_for(bundle_ids).iter().map(|p| p.object).collect();
        lock(&self.outputs).follow(objects);
    }

    fn watch(&self, notify: Notify) -> Result<Box<dyn Subscription>> {
        let scan = Arc::clone(&self.scan);
        let on_list: Notify = {
            let notify = Arc::clone(&notify);
            Arc::new(move || {
                *lock(&scan) = None;
                notify();
            })
        };
        let list = SystemPropertyListener::new(kAudioHardwarePropertyProcessObjectList, on_list)?;
        {
            let mut outputs = lock(&self.outputs);
            outputs.notify = Some(notify);
            outputs.sync();
        }
        Ok(Box::new(ProcessWatch { _list: list, outputs: Arc::clone(&self.outputs) }))
    }

    fn start_tap(&self, bundle_ids: &[String]) -> Result<Box<dyn AppTap>> {
        let processes = self.processes_for(bundle_ids);
        if processes.is_empty() {
            return Err(PlatformError::NotFound("no running process for the bundle IDs".to_string()));
        }
        let objects: Vec<CFRetained<CFNumber>> = processes
            .iter()
            .map(|p| CFNumber::new_i32(i32::try_from(p.object).unwrap_or(0)))
            .collect();
        let object_refs: Vec<&CFNumber> = objects.iter().map(|n| &**n).collect();
        let list = CFArray::<CFNumber>::from_objects(&object_refs);
        Ok(Box::new(MacTap {
            tap: Arc::new(ProcessTap::create(&list)?),
            processes: processes.iter().map(|p| p.pid).collect(),
        }))
    }
}

struct MacTap {
    tap: Arc<ProcessTap>,
    processes: Vec<u32>,
}

impl AppTap for MacTap {
    fn processes(&self) -> &[u32] {
        &self.processes
    }

    fn capture(&self, make_callback: TapCallbackFactory<'_>) -> Result<Box<dyn TapStream>> {
        let tap = &self.tap;
        let format = get_value::<AudioStreamBasicDescription>(
            tap.id,
            kAudioTapPropertyFormat,
            kAudioObjectPropertyScopeGlobal,
            None,
        );
        let tap_uid = get_string(tap.id, kAudioTapPropertyUID, kAudioObjectPropertyScopeGlobal)
            .ok_or_else(|| PlatformError::Failed("tap has no UID".to_string()))?;
        let aggregate = AggregateDevice::create(&tap_uid)?;

        let timing = DeviceTiming {
            device_id: u64::from(aggregate.id),
            sample_rate: format
                .map(|f| f.mSampleRate)
                .filter(|r| *r > 0.0)
                .or_else(|| nominal_rate(aggregate.id))
                .unwrap_or(DEFAULT_SAMPLE_RATE),
            buffer_frames: buffer_frames(aggregate.id).unwrap_or(DEFAULT_BUFFER_FRAMES),
            clock_domain: 0,
            channels: 2,
        };
        let io = io::open_input(aggregate.id, make_callback(timing)?)?;
        Ok(Box::new(TapIo { io, _aggregate: aggregate, _tap: Arc::clone(tap), timing }))
    }
}

/// Field order is drop order: stop the IO, then remove the aggregate, then let go of the tap.
struct TapIo {
    io: DeviceIo,
    _aggregate: AggregateDevice,
    _tap: Arc<ProcessTap>,
    timing: DeviceTiming,
}

impl AudioStream for TapIo {
    fn xruns(&self) -> u64 {
        self.io.xruns()
    }
}

impl TapStream for TapIo {
    fn timing(&self) -> DeviceTiming {
        self.timing
    }
}

struct ProcessTap {
    id: AudioObjectID,
}

impl ProcessTap {
    fn create(processes: &CFArray<CFNumber>) -> Result<ProcessTap> {
        // CFArray of CFNumber is toll-free bridged to the NSArray of NSNumber the API takes.
        let array: *const AnyObject = std::ptr::from_ref(processes).cast();
        // SAFETY: `array` is a valid NSArray<NSNumber> for the duration of the call.
        let description: Retained<CATapDescription> =
            unsafe { msg_send![CATapDescription::alloc(), initStereoMixdownOfProcesses: array] };
        // SAFETY: plain property setters on a description we own.
        unsafe {
            description.setPrivate(true);
            description.setMuteBehavior(CATapMuteBehavior::Muted);
        }
        let mut id: AudioObjectID = 0;
        // SAFETY: `id` is a valid out pointer.
        let status = unsafe { AudioHardwareCreateProcessTap(Some(&description), &mut id) };
        if status != 0 {
            return Err(PlatformError::Failed(format!("AudioHardwareCreateProcessTap failed: {status}")));
        }
        Ok(ProcessTap { id })
    }
}

impl Drop for ProcessTap {
    fn drop(&mut self) {
        // SAFETY: the tap was created by `create` and is destroyed once.
        unsafe { AudioHardwareDestroyProcessTap(self.id) };
    }
}

struct AggregateDevice {
    id: AudioObjectID,
}

fn key(name: &CStr) -> CFRetained<CFString> {
    CFString::from_str(&name.to_string_lossy())
}

impl AggregateDevice {
    /// A private aggregate device that holds only the tap, so no real device is opened for it.
    fn create(tap_uid: &str) -> Result<AggregateDevice> {
        // Under the app bundle ID so device lists skip it like the other devices the app owns.
        let aggregate_uid = format!("{}.tap.{tap_uid}", branding::APP_BUNDLE_ID);
        let sub_tap = CFDictionary::<CFString, CFType>::from_slices(
            &[&*key(kAudioSubTapUIDKey), &*key(kAudioSubTapDriftCompensationKey)],
            &[&**CFString::from_str(tap_uid), &**CFBoolean::new(true)],
        );
        let taps = CFArray::<CFDictionary<CFString, CFType>>::from_objects(&[&*sub_tap]);
        let keys = vec![
            key(kAudioAggregateDeviceUIDKey),
            key(kAudioAggregateDeviceNameKey),
            key(kAudioAggregateDeviceIsPrivateKey),
            key(kAudioAggregateDeviceTapAutoStartKey),
            key(kAudioAggregateDeviceTapListKey),
        ];
        let name = CFString::from_str(&format!("{PRODUCT_NAME} tap"));
        let uid = CFString::from_str(&aggregate_uid);
        let values: Vec<&CFType> = vec![&**uid, &**name, &**CFBoolean::new(true), &**CFBoolean::new(true), &**taps];
        let key_refs: Vec<&CFString> = keys.iter().map(|k| &**k).collect();
        let description = CFDictionary::<CFString, CFType>::from_slices(&key_refs, &values);
        let mut id: AudioObjectID = 0;
        // SAFETY: `description` is a valid dictionary and `id` a valid out pointer.
        let status = unsafe {
            AudioHardwareCreateAggregateDevice(description.as_opaque(), NonNull::from(&mut id))
        };
        if status != 0 {
            return Err(PlatformError::Failed(format!("AudioHardwareCreateAggregateDevice failed: {status}")));
        }
        Ok(AggregateDevice { id })
    }
}

impl Drop for AggregateDevice {
    fn drop(&mut self) {
        // SAFETY: the device was created by `create` and is destroyed once.
        unsafe { AudioHardwareDestroyAggregateDevice(self.id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn path_inside_bundle_matches() {
        let f = folders(&["/Applications/Orion.app/"]);
        assert!(inside_bundle("/Applications/Orion.app/Contents/MacOS/Orion", &f));
        assert!(inside_bundle(
            "/Applications/Orion.app/Contents/Frameworks/WebKit.framework/XPCServices/com.apple.WebKit.GPU.Orion.xpc/Contents/MacOS/com.apple.WebKit.GPU.Orion",
            &f
        ));
    }

    #[test]
    fn path_outside_bundle_does_not_match() {
        let f = folders(&["/Applications/Orion.app/"]);
        assert!(!inside_bundle("/Applications/Safari.app/Contents/MacOS/Safari", &f));
        assert!(!inside_bundle("/System/Library/Frameworks/WebKit.framework/XPCServices/com.apple.WebKit.GPU", &f));
        assert!(!inside_bundle("", &f));
    }

    #[test]
    fn prefix_collision_does_not_match() {
        let f = folders(&["/Applications/Orion.app/"]);
        assert!(!inside_bundle("/Applications/Orion.app Beta/Contents/MacOS/Orion", &f));
        assert!(!inside_bundle("/Applications/Orion.apple/Contents/MacOS/x", &f));
    }

    #[test]
    fn trailing_slashes_are_normalized() {
        let with = folders(&["/Applications/Orion.app/"]);
        let without = folders(&["/Applications/Orion.app"]);
        let path = "/Applications/Orion.app/Contents/MacOS/Orion";
        assert!(inside_bundle(path, &with));
        assert!(inside_bundle(path, &without));
        assert!(!inside_bundle("/Applications/Orion.app", &with));
    }

    #[test]
    fn no_folders_match_nothing() {
        assert!(!inside_bundle("/Applications/Orion.app/Contents/MacOS/Orion", &[]));
        assert!(!inside_bundle("/x", &folders(&["/"])));
    }
}
