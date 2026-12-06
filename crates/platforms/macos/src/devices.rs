use std::sync::{Arc, Mutex};

use platform::sync::lock;
use platform::{
    AudioDevices, AudioStream, ClockedOutputCallback, DeviceDetails, DeviceInfo, SideDetails, DeviceTiming, Direction, InputCallback, Notify, OutputCallback,
    OutputLevel, PlatformError, Result, SharedAudio, Subscription,
};
use objc2_core_audio::{
    kAudioDeviceTransportTypeAVB, kAudioDeviceTransportTypeAggregate, kAudioDeviceTransportTypeAirPlay,
    kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE, kAudioDeviceTransportTypeBuiltIn,
    kAudioDeviceTransportTypeContinuityCaptureWired, kAudioDeviceTransportTypeContinuityCaptureWireless,
    kAudioDeviceTransportTypeDisplayPort,
    kAudioDeviceTransportTypeFireWire, kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypePCI,
    kAudioDeviceTransportTypeThunderbolt, kAudioDeviceTransportTypeUSB, kAudioDeviceTransportTypeVirtual,
    kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioHardwarePropertyDefaultSystemOutputDevice, kAudioHardwarePropertyDevices,
};

use crate::drivers;
use crate::hal::{
    DeviceId, all_devices, available_rates, buffer_frames, channel_count, clock_domain, data_source_name, data_source_names, device_name,
    device_uid, has_control, is_hidden, is_running_somewhere, latency_frames, manufacturer, model_uid, nominal_rate,
    icon_path, output_level_addresses, output_mute, output_volume, set_output_mute, set_output_volume, set_system_sounds_device, system_sounds_device, transport_type, translate_uid,
};
use crate::io;
use crate::shared;
use crate::listener::SystemPropertyListener;

const DEFAULT_BUFFER_FRAMES: u32 = 512;
const DEFAULT_SAMPLE_RATE: f64 = 48_000.0;

#[derive(Default)]
pub struct MacAudioDevices {
    /// The AirPlay data source list in the last debug log line, so it is logged when it changes.
    airplay_logged: Mutex<Vec<String>>,
}

struct RunningListeners {
    _listeners: Vec<SystemPropertyListener>,
}

impl Subscription for RunningListeners {}

#[allow(non_upper_case_globals)]
fn transport_name(transport: u32) -> &'static str {
    match transport {
        kAudioDeviceTransportTypeBuiltIn => "builtin",
        kAudioDeviceTransportTypeUSB => "usb",
        kAudioDeviceTransportTypeBluetooth | kAudioDeviceTransportTypeBluetoothLE => "bluetooth",
        kAudioDeviceTransportTypeVirtual => "virtual",
        kAudioDeviceTransportTypeAggregate => "aggregate",
        kAudioDeviceTransportTypeHDMI => "hdmi",
        kAudioDeviceTransportTypeDisplayPort => "displayport",
        kAudioDeviceTransportTypeAirPlay => "airplay",
        kAudioDeviceTransportTypeContinuityCaptureWired | kAudioDeviceTransportTypeContinuityCaptureWireless => "continuity",
        kAudioDeviceTransportTypeThunderbolt => "thunderbolt",
        kAudioDeviceTransportTypePCI => "pci",
        kAudioDeviceTransportTypeFireWire => "firewire",
        kAudioDeviceTransportTypeAVB => "avb",
        _ => "other",
    }
}

fn describe(device: DeviceId) -> Option<DeviceInfo> {
    if is_hidden(device) {
        return None;
    }
    let (input_channels, output_channels) = (channel_count(device, Direction::Input), channel_count(device, Direction::Output));
    if input_channels == 0 && output_channels == 0 {
        return None;
    }
    let transport = transport_type(device);
    let mut name = device_name(device).unwrap_or_default();
    if transport == kAudioDeviceTransportTypeAirPlay {
        // Core Audio has one generic AirPlay device; the receiver chosen in the Sound menu is its data source.
        name = data_source_name(device, Direction::Output).unwrap_or(name);
    }
    Some(DeviceInfo {
        uid: device_uid(device)?,
        name,
        transport: transport_name(transport).to_string(),
        is_virtual: transport == kAudioDeviceTransportTypeVirtual || transport == kAudioDeviceTransportTypeAggregate,
        input_channels,
        output_channels,
    })
}

fn side(device: DeviceId, direction: Direction) -> Option<SideDetails> {
    let channels = channel_count(device, direction);
    (channels > 0).then(|| SideDetails {
        channels,
        latency_frames: latency_frames(device, direction),
        volume_control: has_control(device, direction, false),
        mute_control: has_control(device, direction, true),
        data_source: data_source_name(device, direction),
    })
}

impl MacAudioDevices {
    /// To find out whether the AirPlay device lists every receiver or only the selected one.
    fn log_airplay_sources(&self, device: DeviceId) {
        let sources = data_source_names(device, Direction::Output);
        let mut logged = lock(&self.airplay_logged);
        if *logged != sources {
            tracing::debug!(?sources, "AirPlay data sources");
            *logged = sources;
        }
    }
}

impl AudioDevices for MacAudioDevices {
    fn list(&self) -> Vec<DeviceInfo> {
        all_devices().into_iter().filter_map(describe).collect()
    }

    fn timing(&self, uid: &str, direction: Direction) -> Option<DeviceTiming> {
        let device = translate_uid(uid)?;
        Some(DeviceTiming {
            device_id: u64::from(device),
            sample_rate: nominal_rate(device).unwrap_or(DEFAULT_SAMPLE_RATE),
            buffer_frames: buffer_frames(device).unwrap_or(DEFAULT_BUFFER_FRAMES),
            clock_domain: clock_domain(device),
            channels: channel_count(device, direction),
        })
    }

    fn details(&self, uid: &str) -> Option<DeviceDetails> {
        let device = translate_uid(uid)?;
        if transport_type(device) == kAudioDeviceTransportTypeAirPlay {
            self.log_airplay_sources(device);
        }
        Some(DeviceDetails {
            manufacturer: manufacturer(device),
            model_uid: model_uid(device),
            nominal_rate: nominal_rate(device),
            rates: available_rates(device),
            buffer_frames: buffer_frames(device),
            clock_domain: clock_domain(device),
            driver: icon_path(device).and_then(|path| drivers::describe(&path)),
            input: side(device, Direction::Input),
            output: side(device, Direction::Output),
        })
    }

    fn watch(&self, notify: Notify) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(SystemPropertyListener::new(kAudioHardwarePropertyDevices, notify)?))
    }

    fn device_id(&self, uid: &str) -> Option<u64> {
        translate_uid(uid).map(u64::from)
    }

    fn is_running_somewhere(&self, uid: &str) -> bool {
        translate_uid(uid).is_some_and(is_running_somewhere)
    }

    fn watch_running(&self, uids: &[String], notify: Notify) -> Result<Box<dyn Subscription>> {
        let listeners = uids
            .iter()
            .filter_map(|uid| translate_uid(uid))
            .map(|device| {
                SystemPropertyListener::on(device, kAudioDevicePropertyDeviceIsRunningSomewhere, Arc::clone(&notify))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Box::new(RunningListeners { _listeners: listeners }))
    }

    fn output_level(&self, uid: &str) -> Option<OutputLevel> {
        let device = translate_uid(uid)?;
        Some(OutputLevel { volume: output_volume(device)?, muted: output_mute(device).unwrap_or(false) })
    }

    fn set_output_level(&self, uid: &str, level: OutputLevel) -> Result<()> {
        let device = translate_uid(uid).ok_or_else(|| PlatformError::NotFound(uid.to_string()))?;
        if !set_output_volume(device, level.volume) {
            return Err(PlatformError::Failed(format!("cannot set the output volume of {uid}")));
        }
        if output_mute(device).is_some() && !set_output_mute(device, level.muted) {
            return Err(PlatformError::Failed(format!("cannot set the output mute of {uid}")));
        }
        Ok(())
    }

    fn watch_output_level(&self, uid: &str, notify: Notify) -> Result<Box<dyn Subscription>> {
        let device = translate_uid(uid).ok_or_else(|| PlatformError::NotFound(uid.to_string()))?;
        let addresses = output_level_addresses(device);
        if addresses.is_empty() {
            return Err(PlatformError::Failed(format!("{uid} has no output volume control")));
        }
        let listeners = addresses
            .into_iter()
            .map(|addr| SystemPropertyListener::at(device, addr, Arc::clone(&notify)))
            .collect::<Result<Vec<_>>>()?;
        Ok(Box::new(RunningListeners { _listeners: listeners }))
    }

    fn system_sounds_device(&self) -> Option<String> {
        device_uid(system_sounds_device()?)
    }

    fn set_system_sounds_device(&self, uid: &str) -> Result<()> {
        let device = translate_uid(uid).ok_or_else(|| PlatformError::NotFound(uid.to_string()))?;
        if !set_system_sounds_device(device) {
            return Err(PlatformError::Failed(format!("cannot make {uid} the system sounds device")));
        }
        Ok(())
    }

    fn watch_system_sounds_device(&self, notify: Notify) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(SystemPropertyListener::new(kAudioHardwarePropertyDefaultSystemOutputDevice, notify)?))
    }

    fn shared_audio_supported(&self, uid: &str) -> bool {
        shared::supported(uid)
    }

    fn shared_audio_nonce(&self, uid: &str) -> Option<String> {
        shared::nonce(uid)
    }

    fn open_shared_audio(&self, uid: &str, previous: Option<&str>) -> Result<SharedAudio> {
        shared::open(uid, previous)
    }

    fn open_input(&self, uid: &str, callback: InputCallback) -> Result<Box<dyn AudioStream>> {
        let device = translate_uid(uid).ok_or_else(|| PlatformError::NotFound(uid.to_string()))?;
        if channel_count(device, Direction::Input) == 0 {
            return Err(PlatformError::Failed(format!("{uid} has no input stream")));
        }
        Ok(Box::new(io::open_input(device, callback)?))
    }

    fn open_output(&self, uid: &str, callback: OutputCallback) -> Result<Box<dyn AudioStream>> {
        let device = translate_uid(uid).ok_or_else(|| PlatformError::NotFound(uid.to_string()))?;
        if channel_count(device, Direction::Output) == 0 {
            return Err(PlatformError::Failed(format!("{uid} has no output stream")));
        }
        Ok(Box::new(io::open_output(device, callback)?))
    }

    fn open_clocked_output(&self, uid: &str, callback: ClockedOutputCallback) -> Result<Box<dyn AudioStream>> {
        let device = translate_uid(uid).ok_or_else(|| PlatformError::NotFound(uid.to_string()))?;
        if channel_count(device, Direction::Output) == 0 {
            return Err(PlatformError::Failed(format!("{uid} has no output stream")));
        }
        Ok(Box::new(io::open_clocked_output(device, callback)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transport_type_has_its_own_name() {
        let named = [
            (kAudioDeviceTransportTypeBuiltIn, "builtin"),
            (kAudioDeviceTransportTypeUSB, "usb"),
            (kAudioDeviceTransportTypeBluetooth, "bluetooth"),
            (kAudioDeviceTransportTypeBluetoothLE, "bluetooth"),
            (kAudioDeviceTransportTypeHDMI, "hdmi"),
            (kAudioDeviceTransportTypeDisplayPort, "displayport"),
            (kAudioDeviceTransportTypeAirPlay, "airplay"),
            (kAudioDeviceTransportTypeVirtual, "virtual"),
            (kAudioDeviceTransportTypeAggregate, "aggregate"),
            (kAudioDeviceTransportTypeContinuityCaptureWired, "continuity"),
            (kAudioDeviceTransportTypeContinuityCaptureWireless, "continuity"),
            (kAudioDeviceTransportTypeThunderbolt, "thunderbolt"),
            (kAudioDeviceTransportTypePCI, "pci"),
            (kAudioDeviceTransportTypeFireWire, "firewire"),
            (kAudioDeviceTransportTypeAVB, "avb"),
            (0, "other"),
            (0x1234_5678, "other"),
        ];
        for (transport, name) in named {
            assert_eq!(transport_name(transport), name, "{transport:#x}");
        }
    }
}
