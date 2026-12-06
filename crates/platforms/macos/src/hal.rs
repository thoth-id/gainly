
use std::ffi::c_void;
use std::mem::{MaybeUninit, size_of};
use std::ptr::{self, NonNull};

use platform::Direction;
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectHasProperty, AudioObjectSetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertyScope, AudioObjectPropertySelector, kAudioDevicePropertyBufferFrameSize,
    kAudioDevicePropertyClockDomain, kAudioDevicePropertyDeviceUID, kAudioDevicePropertyIOThreadOSWorkgroup,
    kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioDevicePropertyIsHidden, kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyStreamConfiguration,
    kAudioDevicePropertyTransportType, kAudioHardwarePropertyDefaultSystemOutputDevice, kAudioHardwarePropertyDevices, kAudioHardwarePropertyTranslateUIDToDevice,
    kAudioHardwarePropertyTranslateBundleIDToPlugIn,
    kAudioDevicePropertyAvailableNominalSampleRates, kAudioDevicePropertyDataSource,
    kAudioDevicePropertyDataSourceNameForIDCFString, kAudioDevicePropertyDataSources, kAudioDevicePropertyLatency, kAudioDevicePropertyModelUID,
    kAudioDevicePropertyMute, kAudioDevicePropertyIcon, kAudioDevicePropertySafetyOffset,
    kAudioDevicePropertyVolumeScalar, kAudioObjectPropertyManufacturer,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject, kAudioObjectUnknown,
};
use objc2_core_audio_types::{AudioBufferList, AudioValueTranslation};
use objc2_core_foundation::{CFRetained, CFString};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;

use crate::apps::string_of;
use crate::stream;

pub type DeviceId = AudioObjectID;

pub const SYSTEM_OBJECT: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;

pub fn scope_of(direction: Direction) -> AudioObjectPropertyScope {
    match direction {
        Direction::Input => kAudioObjectPropertyScopeInput,
        Direction::Output => kAudioObjectPropertyScopeOutput,
    }
}

pub fn address(selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain }
}

pub fn get_value<T: Copy>(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
    qualifier: Option<&[u8]>,
) -> Option<T> {
    get_value_at(object, address(selector, scope), qualifier)
}

fn get_value_at<T: Copy>(object: AudioObjectID, mut addr: AudioObjectPropertyAddress, qualifier: Option<&[u8]>) -> Option<T> {
    // Zeroed, because some plug-ins report success and leave the value untouched (a null pointer is then read as none).
    let mut value = MaybeUninit::<T>::zeroed();
    let mut size = size_of::<T>() as u32;
    let (qualifier_size, qualifier_ptr) = match qualifier {
        Some(bytes) => (bytes.len() as u32, bytes.as_ptr().cast::<c_void>()),
        None => (0, ptr::null()),
    };
    // SAFETY: `value` has room for `size` bytes and `addr`, `size` outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut addr),
            qualifier_size,
            qualifier_ptr,
            NonNull::from(&mut size),
            NonNull::new_unchecked(value.as_mut_ptr().cast::<c_void>()),
        )
    };
    // SAFETY: the values read here are plain numbers and pointers, for which all zeroes is valid.
    (status == 0 && size as usize == size_of::<T>()).then(|| unsafe { value.assume_init() })
}

pub fn get_string(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Option<String> {
    let raw: *const CFString = get_value(object, selector, scope, None)?;
    // SAFETY: string properties are returned retained (+1), and the pointer is non-null on success.
    let string = unsafe { CFRetained::from_raw(NonNull::new(raw.cast_mut())?) };
    Some(string.to_string())
}

pub fn get_array<T: Copy + Default>(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Vec<T> {
    let mut addr = address(selector, scope);
    let mut size = 0_u32;
    // SAFETY: plain size query.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(object, NonNull::from(&mut addr), 0, ptr::null(), NonNull::from(&mut size))
    };
    if status != 0 {
        return Vec::new();
    }
    let mut values = vec![T::default(); size as usize / size_of::<T>()];
    // SAFETY: `values` holds `size` bytes.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut addr),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::new_unchecked(values.as_mut_ptr().cast::<c_void>()),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    values.truncate(size as usize / size_of::<T>());
    values
}

pub fn translate_uid(uid: &str) -> Option<DeviceId> {
    let cf_uid = CFString::from_str(uid);
    let cf_ptr: *const CFString = &*cf_uid;
    let qualifier = (cf_ptr as usize).to_ne_bytes();
    let device: AudioObjectID = get_value(
        SYSTEM_OBJECT,
        kAudioHardwarePropertyTranslateUIDToDevice,
        kAudioObjectPropertyScopeGlobal,
        Some(&qualifier),
    )?;
    (device != kAudioObjectUnknown).then_some(device)
}

pub fn system_sounds_device() -> Option<DeviceId> {
    let device: DeviceId =
        get_value(SYSTEM_OBJECT, kAudioHardwarePropertyDefaultSystemOutputDevice, kAudioObjectPropertyScopeGlobal, None)?;
    (device != kAudioObjectUnknown).then_some(device)
}

pub fn set_system_sounds_device(device: DeviceId) -> bool {
    let mut addr = address(kAudioHardwarePropertyDefaultSystemOutputDevice, kAudioObjectPropertyScopeGlobal);
    let mut device = device;
    // SAFETY: `addr` and `device` outlive the call and the size is that of `device`.
    let status = unsafe {
        AudioObjectSetPropertyData(
            SYSTEM_OBJECT,
            NonNull::from(&mut addr),
            0,
            ptr::null(),
            size_of::<DeviceId>() as u32,
            NonNull::from(&mut device).cast::<c_void>(),
        )
    };
    status == 0
}

pub fn device_uid(device: DeviceId) -> Option<String> {
    get_string(device, kAudioDevicePropertyDeviceUID, kAudioObjectPropertyScopeGlobal)
}

pub fn device_name(device: DeviceId) -> Option<String> {
    get_string(device, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal)
}

pub fn all_devices() -> Vec<DeviceId> {
    get_array(SYSTEM_OBJECT, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal)
}

pub fn is_running_somewhere(device: DeviceId) -> bool {
    get_value::<u32>(device, kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioObjectPropertyScopeGlobal, None).unwrap_or(0) != 0
}

pub fn is_hidden(device: DeviceId) -> bool {
    get_value::<u32>(device, kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal, None).unwrap_or(0) != 0
}

pub fn transport_type(device: DeviceId) -> u32 {
    get_value(device, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, None).unwrap_or(0)
}

pub fn clock_domain(device: DeviceId) -> u32 {
    get_value(device, kAudioDevicePropertyClockDomain, kAudioObjectPropertyScopeGlobal, None).unwrap_or(0)
}

pub fn channel_count(device: DeviceId, direction: Direction) -> u32 {
    let mut addr = address(kAudioDevicePropertyStreamConfiguration, scope_of(direction));
    let mut size = 0_u32;
    // SAFETY: size query, then a read into a buffer of that size (u64 words keep it aligned).
    unsafe {
        if AudioObjectGetPropertyDataSize(device, NonNull::from(&mut addr), 0, ptr::null(), NonNull::from(&mut size)) != 0
            || (size as usize) < size_of::<AudioBufferList>()
        {
            return 0;
        }
        let mut storage = vec![0_u64; (size as usize).div_ceil(8)];
        let list = storage.as_mut_ptr().cast::<AudioBufferList>();
        if AudioObjectGetPropertyData(
            device,
            NonNull::from(&mut addr),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::new_unchecked(list.cast::<c_void>()),
        ) != 0
        {
            return 0;
        }
        stream::buffers(list).iter().map(|b| b.mNumberChannels).sum()
    }
}

pub fn nominal_rate(device: DeviceId) -> Option<f64> {
    get_value(device, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, None)
}

pub fn buffer_frames(device: DeviceId) -> Option<u32> {
    get_value(device, kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeGlobal, None)
}

pub fn io_workgroup(device: DeviceId) -> Option<*mut c_void> {
    let workgroup: *mut c_void =
        get_value(device, kAudioDevicePropertyIOThreadOSWorkgroup, kAudioObjectPropertyScopeGlobal, None)?;
    (!workgroup.is_null()).then_some(workgroup)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RateRange {
    min: f64,
    max: f64,
}

/// Sample rates the device accepts, limited to the usual ones (a continuous range would
/// otherwise list thousands of values).
pub fn available_rates(device: DeviceId) -> Vec<u32> {
    const USUAL: [u32; 12] = [8_000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000];
    let ranges = get_array::<RateRange>(device, kAudioDevicePropertyAvailableNominalSampleRates, kAudioObjectPropertyScopeGlobal);
    USUAL
        .into_iter()
        .filter(|rate| ranges.iter().any(|r| r.min <= f64::from(*rate) && f64::from(*rate) <= r.max))
        .collect()
}

pub fn manufacturer(device: DeviceId) -> Option<String> {
    get_string(device, kAudioObjectPropertyManufacturer, kAudioObjectPropertyScopeGlobal).filter(|s| !s.is_empty())
}

pub fn model_uid(device: DeviceId) -> Option<String> {
    get_string(device, kAudioDevicePropertyModelUID, kAudioObjectPropertyScopeGlobal).filter(|s| !s.is_empty())
}

/// File path of the device's icon, which a plug-in keeps inside its own bundle. Not every device has one.
pub fn icon_path(device: DeviceId) -> Option<String> {
    let url: *const AnyObject = get_value(device, kAudioDevicePropertyIcon, kAudioObjectPropertyScopeGlobal, None)?;
    // SAFETY: the property returns a retained CFURL, which is toll-free bridged to NSURL; `path`
    // returns an NSString or nil.
    unsafe {
        let url: Retained<AnyObject> = Retained::from_raw(url.cast_mut())?;
        let path: Option<Retained<AnyObject>> = msg_send![&*url, path];
        string_of(&*path?)
    }
}

pub fn latency_frames(device: DeviceId, direction: Direction) -> u32 {
    let scope = scope_of(direction);
    let latency: u32 = get_value(device, kAudioDevicePropertyLatency, scope, None).unwrap_or(0);
    let safety: u32 = get_value(device, kAudioDevicePropertySafetyOffset, scope, None).unwrap_or(0);
    latency + safety
}

/// True when the object has a property on its global scope and main element, for custom
/// properties that only some versions of a driver have.
pub fn has_global_property(object: AudioObjectID, selector: AudioObjectPropertySelector) -> bool {
    has_property(object, selector, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain)
}

pub fn set_string(object: AudioObjectID, selector: AudioObjectPropertySelector, value: &str) -> i32 {
    let string = CFString::from_str(value);
    let pointer: *const CFString = &*string;
    let mut addr = address(selector, kAudioObjectPropertyScopeGlobal);
    // SAFETY: the property takes a CFStringRef, `pointer` outlives the call and `size` is its size.
    unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&mut addr),
            0,
            ptr::null(),
            size_of::<*const CFString>() as u32,
            NonNull::from(&pointer).cast::<c_void>(),
        )
    }
}

/// The audio plug-in object loaded from the bundle with this ID. A device's owner cannot be
/// used for this: HAL reports the system object as the owner of plug-in devices to clients.
pub fn plugin_with_bundle_id(bundle_id: &str) -> Option<AudioObjectID> {
    let cf_id = CFString::from_str(bundle_id);
    let cf_ptr: *const CFString = &*cf_id;
    let qualifier = (cf_ptr as usize).to_ne_bytes();
    let plugin: AudioObjectID = get_value(
        SYSTEM_OBJECT,
        kAudioHardwarePropertyTranslateBundleIDToPlugIn,
        kAudioObjectPropertyScopeGlobal,
        Some(&qualifier),
    )?;
    (plugin != kAudioObjectUnknown).then_some(plugin)
}

fn has_property(device: DeviceId, selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope, element: u32) -> bool {
    let addr = AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: element };
    // SAFETY: `addr` outlives the call.
    unsafe { AudioObjectHasProperty(device, NonNull::from(&addr)) }
}

/// True when the device has the control on its main element or on one of its first channels.
pub fn has_control(device: DeviceId, direction: Direction, mute: bool) -> bool {
    let selector = if mute { kAudioDevicePropertyMute } else { kAudioDevicePropertyVolumeScalar };
    let scope = scope_of(direction);
    (0..=2).any(|element| has_property(device, selector, scope, element))
}

/// Elements that carry the output control: the main one, or the first two channels when the
/// device has no main element.
fn output_elements(device: DeviceId, selector: AudioObjectPropertySelector) -> Vec<u32> {
    let scope = kAudioObjectPropertyScopeOutput;
    if has_property(device, selector, scope, kAudioObjectPropertyElementMain) {
        return vec![kAudioObjectPropertyElementMain];
    }
    (1..=2).filter(|element| has_property(device, selector, scope, *element)).collect()
}

fn output_address(selector: AudioObjectPropertySelector, element: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: kAudioObjectPropertyScopeOutput, mElement: element }
}

/// Addresses to watch for changes of the output volume and mute.
pub fn output_level_addresses(device: DeviceId) -> Vec<AudioObjectPropertyAddress> {
    [kAudioDevicePropertyVolumeScalar, kAudioDevicePropertyMute]
        .into_iter()
        .flat_map(|selector| output_elements(device, selector).into_iter().map(move |element| output_address(selector, element)))
        .collect()
}

/// Output volume as the mean of its elements, `None` when the device has no output volume control.
pub fn output_volume(device: DeviceId) -> Option<f32> {
    let values: Vec<f32> = output_elements(device, kAudioDevicePropertyVolumeScalar)
        .into_iter()
        .filter_map(|element| get_value_at(device, output_address(kAudioDevicePropertyVolumeScalar, element), None))
        .collect();
    (!values.is_empty()).then(|| values.iter().sum::<f32>() / values.len() as f32)
}

/// Output mute, which is on when any element is muted. `None` when the device has no output mute control.
pub fn output_mute(device: DeviceId) -> Option<bool> {
    let values: Vec<u32> = output_elements(device, kAudioDevicePropertyMute)
        .into_iter()
        .filter_map(|element| get_value_at(device, output_address(kAudioDevicePropertyMute, element), None))
        .collect();
    (!values.is_empty()).then(|| values.contains(&1))
}

/// Writes one value to every element that carries the control. Returns false when none does or a write fails.
fn set_output<T: Copy>(device: DeviceId, selector: AudioObjectPropertySelector, value: T) -> bool {
    let elements = output_elements(device, selector);
    !elements.is_empty()
        && elements.into_iter().all(|element| {
            let mut addr = output_address(selector, element);
            let mut value = value;
            // SAFETY: `addr` and `value` outlive the call and the size is that of `value`.
            let status = unsafe {
                AudioObjectSetPropertyData(
                    device,
                    NonNull::from(&mut addr),
                    0,
                    ptr::null(),
                    size_of::<T>() as u32,
                    NonNull::from(&mut value).cast::<c_void>(),
                )
            };
            status == 0
        })
}

pub fn set_output_volume(device: DeviceId, volume: f32) -> bool {
    set_output(device, kAudioDevicePropertyVolumeScalar, volume.clamp(0.0, 1.0))
}

pub fn set_output_mute(device: DeviceId, muted: bool) -> bool {
    set_output(device, kAudioDevicePropertyMute, u32::from(muted))
}

pub fn data_source_name(device: DeviceId, direction: Direction) -> Option<String> {
    let scope = scope_of(direction);
    let id: u32 = get_value(device, kAudioDevicePropertyDataSource, scope, None)?;
    source_name(device, scope, id)
}

pub fn data_source_names(device: DeviceId, direction: Direction) -> Vec<String> {
    let scope = scope_of(direction);
    get_array::<u32>(device, kAudioDevicePropertyDataSources, scope)
        .into_iter()
        .filter_map(|id| source_name(device, scope, id))
        .collect()
}

fn source_name(device: DeviceId, scope: AudioObjectPropertyScope, mut id: u32) -> Option<String> {
    let mut name: *const CFString = ptr::null();
    let mut translation = AudioValueTranslation {
        mInputData: NonNull::from(&mut id).cast::<c_void>(),
        mInputDataSize: size_of::<u32>() as u32,
        mOutputData: NonNull::from(&mut name).cast::<c_void>(),
        mOutputDataSize: size_of::<*const CFString>() as u32,
    };
    let mut addr = address(kAudioDevicePropertyDataSourceNameForIDCFString, scope);
    let mut size = size_of::<AudioValueTranslation>() as u32;
    // SAFETY: the translation points at `id` and `name`, which outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&mut addr),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut translation).cast::<c_void>(),
        )
    };
    // SAFETY: on success the name is returned retained (+1).
    let string = unsafe { CFRetained::from_raw(NonNull::new(name.cast_mut())?) };
    (status == 0).then(|| string.to_string()).filter(|s| !s.is_empty())
}
