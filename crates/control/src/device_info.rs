//! What the system knows about each device, merged from Core Audio and the Bluetooth report into
//! the state's `devices.info`. Everything here runs on the device worker (ADR-0014).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use model::{BluetoothInfo, Device, DeviceCreator, DeviceInfo, DeviceSide, MAX_REMEMBERED};
use platform::{AudioDevices, Bluetooth, BluetoothDevice, DeviceDetails, DeviceInfo as Listed, Direction, SideDetails};

/// Core Audio facts are read again this often, for rates and data sources that change.
const REREAD_AFTER: Duration = Duration::from_secs(30);
/// The Bluetooth report is read again this often, and when a Bluetooth device comes or goes.
const BLUETOOTH_EVERY: Duration = Duration::from_secs(60);

const APPLE_VENDOR: &str = "0x004C";

/// Marketing names of Apple's audio products by Bluetooth product ID. Unknown IDs stay unnamed.
const APPLE_PRODUCTS: [(&str, &str); 10] = [
    ("0x2002", "AirPods (1st generation)"),
    ("0x200F", "AirPods (2nd generation)"),
    ("0x2013", "AirPods (3rd generation)"),
    ("0x2019", "AirPods 4"),
    ("0x201B", "AirPods 4 (ANC)"),
    ("0x200E", "AirPods Pro"),
    ("0x2014", "AirPods Pro (2nd generation)"),
    ("0x2024", "AirPods Pro (2nd generation, USB-C)"),
    ("0x200A", "AirPods Max"),
    ("0x201F", "AirPods Max (USB-C)"),
];

fn apple_model(vendor_id: Option<&str>, product_id: Option<&str>) -> Option<&'static str> {
    if vendor_id != Some(APPLE_VENDOR) {
        return None;
    }
    let product_id = product_id?;
    APPLE_PRODUCTS.iter().find(|(id, _)| *id == product_id).map(|(_, name)| *name)
}

/// The address in a Bluetooth device's UID ("0A-1B-2C-3D-4E-51:input"), colon separated.
fn address_of_uid(uid: &str) -> Option<String> {
    let head = uid.split(':').next()?;
    let parts: Vec<&str> = head.split('-').collect();
    let valid = parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
    valid.then(|| parts.join(":").to_ascii_uppercase())
}

/// What a paired device can do as audio, from the minor type the system reports: `Some(true)` when
/// it also has a microphone. Mice, phones and computers are not audio devices.
fn audio_capability(minor_type: Option<&str>) -> Option<bool> {
    let kind = minor_type?.to_ascii_lowercase().replace(['-', ' '], "");
    match kind.as_str() {
        "headphones" | "headset" | "handsfree" | "caraudio" => Some(true),
        "speaker" | "loudspeaker" | "portableaudio" | "hifiaudio" => Some(false),
        _ => None,
    }
}

/// The uid Core Audio gives a Bluetooth device's side once connected ("0A-1B-2C-3D-4E-51:output").
fn predicted_uid(address: &str, direction: Direction) -> String {
    let side = match direction {
        Direction::Input => "input",
        Direction::Output => "output",
    };
    format!("{}:{side}", address.replace(':', "-"))
}

/// Paired audio devices for one direction, not present yet: every audio device has an output, and
/// the ones with a microphone an input. They are what `State::seed_devices` lists (ADR-0021).
pub(crate) fn paired_seeds(paired: &[BluetoothDevice], direction: Direction) -> Vec<Device> {
    paired
        .iter()
        .filter(|d| match (audio_capability(d.minor_type.as_deref()), direction) {
            (Some(_), Direction::Output) => true,
            (Some(has_mic), Direction::Input) => has_mic,
            (None, _) => false,
        })
        .map(|d| Device {
            uid: predicted_uid(&d.address, direction),
            name: d.name.clone(),
            transport: "bluetooth".to_string(),
            is_virtual: false,
            present: false,
        })
        .collect()
}

fn hex_id(digits: &str) -> Option<String> {
    Some(format!("0x{:04X}", u32::from_str_radix(digits, 16).ok()?))
}

/// Bluetooth devices put "<product ID> <vendor ID>" in hex in their model UID ("2030 4c").
fn ids_of_model_uid(model_uid: &str) -> Option<(String, String)> {
    let mut parts = model_uid.split_whitespace();
    let (product, vendor) = (parts.next()?, parts.next()?);
    parts.next().is_none().then_some(())?;
    Some((hex_id(product)?, hex_id(vendor)?))
}

fn bluetooth_info(uid: &str, details: Option<&DeviceDetails>, paired: &[BluetoothDevice]) -> Option<BluetoothInfo> {
    let address = address_of_uid(uid)?;
    let found = paired.iter().find(|d| d.address == address);
    let from_model_uid = details.and_then(|d| d.model_uid.as_deref()).and_then(ids_of_model_uid);
    let product_id = found.and_then(|d| d.product_id.clone()).or_else(|| from_model_uid.as_ref().map(|(p, _)| p.clone()));
    let vendor_id = found.and_then(|d| d.vendor_id.clone()).or_else(|| from_model_uid.as_ref().map(|(_, v)| v.clone()));
    let connected = found.is_none_or(|d| d.connected);
    let battery = found.filter(|_| connected).map(|d| d.battery).unwrap_or_default();
    Some(BluetoothInfo {
        model: apple_model(vendor_id.as_deref(), product_id.as_deref()).map(str::to_string),
        address,
        product_id,
        vendor_id,
        firmware: found.and_then(|d| d.firmware.clone()),
        kind: found.and_then(|d| d.minor_type.clone()),
        connected,
        battery,
    })
}

/// Rounded to a tenth, so a rate change alone does not make the value flicker.
fn latency_ms(side: &SideDetails, buffer_frames: Option<u32>, rate: Option<f64>) -> f32 {
    let Some(rate) = rate.filter(|r| *r > 0.0) else { return 0.0 };
    let frames = f64::from(side.latency_frames) + f64::from(buffer_frames.unwrap_or(0));
    ((frames / rate * 10_000.0).round() / 10.0) as f32
}

fn side_of(side: &SideDetails, buffer_frames: Option<u32>, rate: Option<f64>) -> DeviceSide {
    DeviceSide {
        channels: side.channels,
        latency_ms: latency_ms(side, buffer_frames, rate),
        volume_control: side.volume_control,
        mute_control: side.mute_control,
        data_source: side.data_source.clone(),
    }
}

/// `None` when the system gave nothing about the device.
pub(crate) fn build(uid: &str, details: Option<DeviceDetails>, paired: &[BluetoothDevice]) -> Option<DeviceInfo> {
    let bluetooth = bluetooth_info(uid, details.as_ref(), paired);
    let Some(details) = details else {
        return bluetooth.map(|bluetooth| DeviceInfo { bluetooth: Some(bluetooth), ..DeviceInfo::default() });
    };
    let (rate, buffer) = (details.nominal_rate, details.buffer_frames);
    Some(DeviceInfo {
        manufacturer: details.manufacturer,
        model_uid: details.model_uid,
        sample_rate: rate.map(|r| r.round() as u32),
        sample_rates: details.rates,
        buffer_frames: buffer,
        clock_domain: details.clock_domain,
        input: details.input.as_ref().map(|s| side_of(s, buffer, rate)),
        output: details.output.as_ref().map(|s| side_of(s, buffer, rate)),
        creator: details.driver.map(|driver| DeviceCreator {
            driver_bundle_id: driver.bundle_id,
            driver_name: driver.name,
            app_bundle_id: driver.app.as_ref().map(|(id, _)| id.clone()),
            app_name: driver.app.map(|(_, name)| name),
        }),
        bluetooth,
    })
}

/// Keeps the device info the worker reports, and decides when to read it again: when a device
/// comes or goes, when the Bluetooth report changes, and every so often for the rest.
#[derive(Default)]
pub(crate) struct InfoCache {
    info: BTreeMap<String, DeviceInfo>,
    uids: Vec<String>,
    bluetooth_uids: Vec<String>,
    paired: Vec<BluetoothDevice>,
    read_at: Option<Instant>,
    bluetooth_asked_at: Option<Instant>,
}

impl InfoCache {
    pub fn info(&self) -> &BTreeMap<String, DeviceInfo> {
        &self.info
    }

    pub fn paired(&self) -> &[BluetoothDevice] {
        &self.paired
    }

    /// Looks at the device list and the Bluetooth cache, and reads what is due. True when the
    /// info changed. Devices that left keep their last info.
    pub fn update(&mut self, devices: &dyn AudioDevices, bluetooth: &dyn Bluetooth, listed: &[Listed], now: Instant) -> bool {
        let mut uids: Vec<String> = listed.iter().map(|d| d.uid.clone()).collect();
        uids.sort();
        let mut bluetooth_uids: Vec<String> =
            listed.iter().filter(|d| d.transport == "bluetooth").map(|d| d.uid.clone()).collect();
        bluetooth_uids.sort();
        if bluetooth_uids != self.bluetooth_uids || self.bluetooth_asked_at.is_none_or(|at| now.duration_since(at) >= BLUETOOTH_EVERY) {
            bluetooth.refresh();
            self.bluetooth_asked_at = Some(now);
        }
        let paired = bluetooth.paired();
        let due = self.read_at.is_none_or(|at| now.duration_since(at) >= REREAD_AFTER);
        if !due && uids == self.uids && paired == self.paired {
            return false;
        }
        let mut next: BTreeMap<String, DeviceInfo> =
            self.info.iter().filter(|(uid, _)| !uids.contains(uid)).map(|(k, v)| (k.clone(), v.clone())).collect();
        while next.len() > MAX_REMEMBERED {
            next.pop_first();
        }
        for device in listed {
            if let Some(info) = build(&device.uid, devices.details(&device.uid), &paired) {
                next.insert(device.uid.clone(), info);
            }
        }
        for direction in [Direction::Input, Direction::Output] {
            for seed in paired_seeds(&paired, direction).into_iter().filter(|s| !uids.contains(&s.uid)) {
                if let Some(info) = build(&seed.uid, None, &paired) {
                    next.insert(seed.uid, info);
                }
            }
        }
        (self.uids, self.bluetooth_uids, self.paired, self.read_at) = (uids, bluetooth_uids, paired, Some(now));
        let changed = next != self.info;
        self.info = next;
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use platform::{
        AudioStream, BluetoothBattery as Battery, DriverDetails, DeviceTiming, Direction, InputCallback, Notify,
        OutputCallback, PlatformError, Result, Subscription,
    };

    use super::*;

    fn airpods() -> BluetoothDevice {
        BluetoothDevice {
            address: "0A:1B:2C:3D:4E:51".to_string(),
            name: "AirPods".to_string(),
            connected: true,
            product_id: Some("0x2014".to_string()),
            vendor_id: Some("0x004C".to_string()),
            firmware: Some("9B47".to_string()),
            minor_type: Some("Headphones".to_string()),
            battery: Battery { left: Some(77), right: Some(75), case: Some(100), single: None },
        }
    }

    fn side() -> SideDetails {
        SideDetails { channels: 2, latency_frames: 480, volume_control: true, mute_control: false, data_source: None }
    }

    #[test]
    fn finds_the_address_in_a_bluetooth_uid() {
        assert_eq!(address_of_uid("0A-1B-2C-3D-4E-51:output").as_deref(), Some("0A:1B:2C:3D:4E:51"));
        assert_eq!(address_of_uid("0a-1b-2c-3d-4e-51").as_deref(), Some("0A:1B:2C:3D:4E:51"));
        assert_eq!(address_of_uid("BuiltInSpeakerDevice"), None);
        assert_eq!(address_of_uid("0A1B2C3D-0000-0000-0000-000000000001"), None);
        assert_eq!(address_of_uid("0A-1B-2C-3D-4E:output"), None);
    }

    #[test]
    fn names_known_apple_products_only() {
        assert_eq!(apple_model(Some("0x004C"), Some("0x200F")), Some("AirPods (2nd generation)"));
        assert_eq!(apple_model(Some("0x004C"), Some("0x2014")), Some("AirPods Pro (2nd generation)"));
        assert_eq!(apple_model(Some("0x004C"), Some("0x2024")), Some("AirPods Pro (2nd generation, USB-C)"));
        assert_eq!(apple_model(Some("0x004C"), Some("0x201F")), Some("AirPods Max (USB-C)"));
        assert_eq!(apple_model(Some("0x004C"), Some("0x2030")), None);
        assert_eq!(apple_model(Some("0x046D"), Some("0x200F")), None);
        assert_eq!(apple_model(None, Some("0x200F")), None);
    }

    #[test]
    fn every_listed_product_is_unique() {
        let mut ids: Vec<&str> = APPLE_PRODUCTS.iter().map(|(id, _)| *id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), APPLE_PRODUCTS.len());
    }

    #[test]
    fn reads_the_ids_in_a_model_uid() {
        assert_eq!(ids_of_model_uid("2030 4c"), Some(("0x2030".to_string(), "0x004C".to_string())));
        assert_eq!(ids_of_model_uid("200f 4C"), Some(("0x200F".to_string(), "0x004C".to_string())));
        assert_eq!(ids_of_model_uid("Digital Mic"), None);
        assert_eq!(ids_of_model_uid("Speaker"), None);
        assert_eq!(ids_of_model_uid("libaspl"), None);
    }

    #[test]
    fn merges_core_audio_and_the_bluetooth_report() {
        let details = DeviceDetails {
            manufacturer: Some("Apple Inc.".to_string()),
            model_uid: Some("2014 4c".to_string()),
            nominal_rate: Some(48_000.0),
            rates: vec![24_000, 48_000],
            buffer_frames: Some(480),
            output: Some(side()),
            ..DeviceDetails::default()
        };
        let info = build("0A-1B-2C-3D-4E-51:output", Some(details), &[airpods()]).unwrap();
        assert_eq!(info.sample_rate, Some(48_000));
        assert_eq!(info.output.as_ref().unwrap().latency_ms, 20.0);
        assert!(info.input.is_none());
        let bluetooth = info.bluetooth.unwrap();
        assert_eq!(bluetooth.model.as_deref(), Some("AirPods Pro (2nd generation)"));
        assert_eq!(bluetooth.firmware.as_deref(), Some("9B47"));
        assert_eq!(bluetooth.battery.left, Some(77));
        assert_eq!(bluetooth.battery.case, Some(100));
        assert!(bluetooth.connected);
    }

    #[test]
    fn falls_back_to_the_model_uid_without_a_report() {
        let details = DeviceDetails { model_uid: Some("200f 4c".to_string()), ..DeviceDetails::default() };
        let bluetooth = build("0A-1B-2C-3D-4E-52:input", Some(details), &[]).unwrap().bluetooth.unwrap();
        assert_eq!(bluetooth.product_id.as_deref(), Some("0x200F"));
        assert_eq!(bluetooth.model.as_deref(), Some("AirPods (2nd generation)"));
        assert_eq!(bluetooth.firmware, None);
        assert_eq!(bluetooth.battery, model::BluetoothBattery::default());
    }

    #[test]
    fn drops_the_battery_of_a_device_the_report_lists_as_not_connected() {
        let mut paired = airpods();
        paired.connected = false;
        let details = DeviceDetails::default();
        let bluetooth = build("0A-1B-2C-3D-4E-51:output", Some(details), &[paired]).unwrap().bluetooth.unwrap();
        assert!(!bluetooth.connected);
        assert_eq!(bluetooth.battery.left, None);
    }

    #[test]
    fn names_the_creator_of_a_virtual_device() {
        let details = DeviceDetails {
            driver: Some(DriverDetails {
                bundle_id: "com.elgato.WaveLink3VirtualAudio".to_string(),
                name: Some("WaveLink3VirtualAudio".to_string()),
                app: Some(("com.elgato.WaveLink3".to_string(), "Elgato Wave Link".to_string())),
            }),
            ..DeviceDetails::default()
        };
        let creator = build("3A4BCB54", Some(details), &[]).unwrap().creator.unwrap();
        assert_eq!(creator.app_name.as_deref(), Some("Elgato Wave Link"));
        assert_eq!(creator.app_bundle_id.as_deref(), Some("com.elgato.WaveLink3"));
    }

    #[test]
    fn says_nothing_when_the_system_says_nothing() {
        assert_eq!(build("BuiltInSpeakerDevice", None, &[airpods()]), None);
    }

    #[test]
    fn latency_adds_the_buffer_and_needs_a_rate() {
        let side = SideDetails { latency_frames: 7_680, ..side() };
        assert_eq!(latency_ms(&side, Some(512), Some(48_000.0)), 170.7);
        assert_eq!(latency_ms(&side, None, None), 0.0);
    }

    #[derive(Default)]
    struct World {
        details: Option<DeviceDetails>,
        paired: Vec<BluetoothDevice>,
        refreshes: u32,
    }

    struct Fake(Arc<Mutex<World>>);

    impl AudioDevices for Fake {
        fn list(&self) -> Vec<Listed> {
            Vec::new()
        }
        fn timing(&self, _uid: &str, _direction: Direction) -> Option<DeviceTiming> {
            None
        }
        fn watch(&self, _notify: Notify) -> Result<Box<dyn Subscription>> {
            Err(PlatformError::Failed("unused".to_string()))
        }
        fn is_running_somewhere(&self, _uid: &str) -> bool {
            false
        }
        fn watch_running(&self, _uids: &[String], _notify: Notify) -> Result<Box<dyn Subscription>> {
            Err(PlatformError::Failed("unused".to_string()))
        }
        fn open_input(&self, _uid: &str, _callback: InputCallback) -> Result<Box<dyn AudioStream>> {
            Err(PlatformError::Failed("unused".to_string()))
        }
        fn open_output(&self, _uid: &str, _callback: OutputCallback) -> Result<Box<dyn AudioStream>> {
            Err(PlatformError::Failed("unused".to_string()))
        }
        fn details(&self, _uid: &str) -> Option<DeviceDetails> {
            self.0.lock().unwrap().details.clone()
        }
    }

    impl Bluetooth for Fake {
        fn paired(&self) -> Vec<BluetoothDevice> {
            self.0.lock().unwrap().paired.clone()
        }
        fn refresh(&self) {
            self.0.lock().unwrap().refreshes += 1;
        }
        fn connect(&self, _address: &str) -> Result<()> {
            Err(PlatformError::Failed("unused".to_string()))
        }
    }

    fn listed(uid: &str, transport: &str) -> Listed {
        Listed {
            uid: uid.to_string(),
            name: uid.to_string(),
            transport: transport.to_string(),
            is_virtual: false,
            input_channels: 0,
            output_channels: 2,
        }
    }

    #[test]
    fn rereads_on_change_or_after_a_while_and_keeps_devices_that_left() {
        let world = Arc::new(Mutex::new(World {
            details: Some(DeviceDetails { manufacturer: Some("Apple Inc.".to_string()), ..DeviceDetails::default() }),
            ..World::default()
        }));
        let devices = Fake(Arc::clone(&world));
        let start = Instant::now();
        let mut cache = InfoCache::default();
        let both = [listed("a", "usb"), listed("b", "usb")];
        assert!(cache.update(&devices, &devices, &both, start));
        assert_eq!(cache.info().len(), 2);
        assert!(!cache.update(&devices, &devices, &both, start + Duration::from_secs(5)));

        world.lock().unwrap().details = Some(DeviceDetails { manufacturer: Some("Other".to_string()), ..DeviceDetails::default() });
        assert!(!cache.update(&devices, &devices, &both, start + Duration::from_secs(10)));
        assert!(cache.update(&devices, &devices, &both, start + Duration::from_secs(31)));
        assert_eq!(cache.info()["a"].manufacturer.as_deref(), Some("Other"));

        assert!(!cache.update(&devices, &devices, &[listed("a", "usb")], start + Duration::from_secs(32)));
        assert_eq!(cache.info().len(), 2);
    }

    #[test]
    fn asks_for_the_bluetooth_report_when_a_device_appears_and_every_minute() {
        let world = Arc::new(Mutex::new(World::default()));
        let devices = Fake(Arc::clone(&world));
        let start = Instant::now();
        let mut cache = InfoCache::default();
        let usb = [listed("a", "usb")];
        cache.update(&devices, &devices, &usb, start);
        assert_eq!(world.lock().unwrap().refreshes, 1);
        cache.update(&devices, &devices, &usb, start + Duration::from_secs(30));
        assert_eq!(world.lock().unwrap().refreshes, 1);

        let with_airpods = [listed("a", "usb"), listed("0A-1B-2C-3D-4E-51:output", "bluetooth")];
        cache.update(&devices, &devices, &with_airpods, start + Duration::from_secs(31));
        assert_eq!(world.lock().unwrap().refreshes, 2);
        cache.update(&devices, &devices, &with_airpods, start + Duration::from_secs(40));
        assert_eq!(world.lock().unwrap().refreshes, 2);
        cache.update(&devices, &devices, &with_airpods, start + Duration::from_secs(92));
        assert_eq!(world.lock().unwrap().refreshes, 3);
    }

    #[test]
    fn shows_a_battery_change_when_the_report_changes() {
        let world = Arc::new(Mutex::new(World { paired: vec![airpods()], ..World::default() }));
        let devices = Fake(Arc::clone(&world));
        let start = Instant::now();
        let mut cache = InfoCache::default();
        let listed = [listed("0A-1B-2C-3D-4E-51:output", "bluetooth")];
        assert!(cache.update(&devices, &devices, &listed, start));
        let mut paired = airpods();
        paired.battery.left = Some(70);
        world.lock().unwrap().paired = vec![paired];
        assert!(cache.update(&devices, &devices, &listed, start + Duration::from_secs(2)));
        let bluetooth = cache.info()["0A-1B-2C-3D-4E-51:output"].bluetooth.as_ref().unwrap();
        assert_eq!(bluetooth.battery.left, Some(70));
    }

    fn paired(name: &str, address: &str, minor_type: Option<&str>) -> BluetoothDevice {
        BluetoothDevice {
            address: address.to_string(),
            name: name.to_string(),
            connected: false,
            minor_type: minor_type.map(str::to_string),
            ..BluetoothDevice::default()
        }
    }

    fn real_paired() -> Vec<BluetoothDevice> {
        vec![
            paired("Studio Headset", "0A:1B:2C:3D:4E:53", Some("Headphones")),
            paired("Party Speaker", "0A:1B:2C:3D:4E:58", Some("Speaker")),
            paired("Sport Earbuds", "0A:1B:2C:3D:4E:57", Some("Headset")),
            paired("Wireless Mouse", "0A:1B:2C:3D:4E:54", Some("Mouse")),
            paired("iPhone", "0A:1B:2C:3D:4E:55", None),
        ]
    }

    #[test]
    fn only_audio_devices_are_seeded_and_speakers_have_no_input() {
        let uids = |direction| -> Vec<String> { paired_seeds(&real_paired(), direction).into_iter().map(|d| d.uid).collect() };
        assert_eq!(
            uids(Direction::Output),
            ["0A-1B-2C-3D-4E-53:output", "0A-1B-2C-3D-4E-58:output", "0A-1B-2C-3D-4E-57:output"]
        );
        assert_eq!(uids(Direction::Input), ["0A-1B-2C-3D-4E-53:input", "0A-1B-2C-3D-4E-57:input"]);
    }

    #[test]
    fn a_seed_is_an_absent_bluetooth_device_with_the_paired_name() {
        let seeds = paired_seeds(&real_paired(), Direction::Output);
        assert_eq!(seeds[0].name, "Studio Headset");
        assert_eq!(seeds[0].transport, "bluetooth");
        assert!(!seeds[0].present && !seeds[0].is_virtual);
    }

    #[test]
    fn minor_types_are_matched_loosely() {
        assert_eq!(audio_capability(Some("Hands-free")), Some(true));
        assert_eq!(audio_capability(Some("Portable Audio")), Some(false));
        assert_eq!(audio_capability(Some("headphones")), Some(true));
        assert_eq!(audio_capability(Some("Keyboard")), None);
        assert_eq!(audio_capability(None), None);
    }

    #[test]
    fn publishes_info_for_paired_devices_that_are_not_listed() {
        let world = Arc::new(Mutex::new(World { paired: real_paired(), ..World::default() }));
        let devices = Fake(world);
        let mut cache = InfoCache::default();
        assert!(cache.update(&devices, &devices, &[], Instant::now()));
        let info = cache.info();
        let headset = info["0A-1B-2C-3D-4E-53:output"].bluetooth.as_ref().unwrap();
        assert_eq!(headset.address, "0A:1B:2C:3D:4E:53");
        assert!(!headset.connected);
        assert!(info.contains_key("0A-1B-2C-3D-4E-53:input"));
        assert!(!info.contains_key("0A-1B-2C-3D-4E-58:input"));
        assert!(!info.contains_key("0A-1B-2C-3D-4E-54:output"));
    }
}
