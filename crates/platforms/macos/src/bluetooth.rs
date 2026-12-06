//! Paired Bluetooth devices from `system_profiler`, which knows what Core Audio does not: the
//! product ID, the firmware and the battery levels.

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

use platform::sync::lock;
use platform::{Bluetooth, BluetoothBattery, BluetoothDevice, PlatformError, Result};
use objc2_foundation::NSString;
use objc2_io_bluetooth::IOBluetoothDevice;
use serde_json::Value;

#[derive(Clone, Default)]
pub struct BluetoothReport(Arc<Mutex<Cache>>);

#[derive(Default)]
struct Cache {
    devices: Vec<BluetoothDevice>,
    running: bool,
}

impl BluetoothReport {
    pub fn devices(&self) -> Vec<BluetoothDevice> {
        lock(&self.0).devices.clone()
    }

    /// Runs `system_profiler` on its own thread unless a read is already running. A failed read
    /// keeps the last good one.
    pub fn refresh(&self) {
        {
            let mut cache = lock(&self.0);
            if cache.running {
                return;
            }
            cache.running = true;
        }
        let cache = Arc::clone(&self.0);
        let spawned = thread::Builder::new().name("bluetooth-report".to_string()).spawn({
            let cache = Arc::clone(&cache);
            move || {
                let devices = read();
                let mut cache = lock(&cache);
                match devices {
                    Some(devices) => cache.devices = devices,
                    None => tracing::warn!("cannot read the Bluetooth report"),
                }
                cache.running = false;
            }
        });
        if spawned.is_err() {
            lock(&cache).running = false;
        }
    }
}

#[derive(Default)]
pub struct MacBluetooth {
    report: BluetoothReport,
}

impl Bluetooth for MacBluetooth {
    fn paired(&self) -> Vec<BluetoothDevice> {
        self.report.devices()
    }

    fn refresh(&self) {
        self.report.refresh();
    }

    fn connect(&self, address: &str) -> Result<()> {
        connect(address)
    }
}

/// Opens the baseband connection to a paired device, which the system then routes audio to. Blocks
/// until it is up or the page timeout passes.
pub fn connect(address: &str) -> Result<()> {
    let dashed = address.replace(':', "-");
    // SAFETY: plain Objective-C calls on an object this function owns.
    let status = unsafe {
        let device = IOBluetoothDevice::deviceWithAddressString(Some(&NSString::from_str(&dashed)))
            .ok_or_else(|| PlatformError::NotFound(address.to_string()))?;
        if !device.isPaired() {
            return Err(PlatformError::Failed(format!("{address} is not paired")));
        }
        if device.isConnected() {
            return Ok(());
        }
        device.openConnection()
    };
    if status == 0 { Ok(()) } else { Err(PlatformError::Failed(format!("cannot connect to {address} (error {status:#x})"))) }
}

fn read() -> Option<Vec<BluetoothDevice>> {
    let output = Command::new("/usr/sbin/system_profiler").args(["-json", "SPBluetoothDataType"]).output().ok()?;
    output.status.success().then(|| parse(&output.stdout)).flatten()
}

/// `None` when the text is not the expected JSON at all; devices that lack fields still parse.
pub fn parse(json: &[u8]) -> Option<Vec<BluetoothDevice>> {
    let root: Value = serde_json::from_slice(json).ok()?;
    let controller = root.get("SPBluetoothDataType")?.as_array()?.first()?;
    let mut devices = Vec::new();
    for (key, connected) in [("device_connected", true), ("device_not_connected", false)] {
        let Some(entries) = controller.get(key).and_then(Value::as_array) else { continue };
        for entry in entries {
            let Some(fields) = entry.as_object() else { continue };
            for (name, device) in fields {
                if let Some(device) = device_of(name, device, connected) {
                    devices.push(device);
                }
            }
        }
    }
    Some(devices)
}

fn device_of(name: &str, fields: &Value, connected: bool) -> Option<BluetoothDevice> {
    let text = |key: &str| fields.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let percent = |key: &str| {
        let value = text(key)?.trim_end_matches('%').trim().parse::<u8>().ok()?;
        (value <= 100).then_some(value)
    };
    let address = normalize_address(text("device_address")?)?;
    Some(BluetoothDevice {
        address,
        name: name.to_string(),
        connected,
        product_id: text("device_productID").and_then(normalize_hex),
        vendor_id: text("device_vendorID").and_then(normalize_hex),
        firmware: text("device_firmwareVersion").map(str::to_string),
        minor_type: text("device_minorType").map(str::to_string),
        battery: BluetoothBattery {
            left: percent("device_batteryLevelLeft"),
            right: percent("device_batteryLevelRight"),
            case: percent("device_batteryLevelCase"),
            single: percent("device_batteryLevelMain").or_else(|| percent("device_batteryLevel")),
        },
    })
}

/// "0a:1b:2c:3d:4e:51" or "0A-1B-2C-3D-4E-51" as "0A:1B:2C:3D:4E:51".
fn normalize_address(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split([':', '-']).collect();
    let valid = parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
    valid.then(|| parts.join(":").to_ascii_uppercase())
}

/// "0x004C (Apple)" as "0x004C"; "0x200f" as "0x200F".
fn normalize_hex(raw: &str) -> Option<String> {
    let token = raw.split_whitespace().next()?;
    let digits = token.strip_prefix("0x").or_else(|| token.strip_prefix("0X"))?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(format!("0x{value:04X}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("fixtures/sp_bluetooth.json");

    fn by_address<'a>(devices: &'a [BluetoothDevice], address: &str) -> &'a BluetoothDevice {
        devices.iter().find(|d| d.address == address).unwrap()
    }

    #[test]
    fn parses_the_connected_airpods() {
        let devices = parse(FIXTURE).unwrap();
        assert_eq!(devices.len(), 8);
        let airpods = by_address(&devices, "0A:1B:2C:3D:4E:51");
        assert!(airpods.connected);
        assert_eq!(airpods.name, "Sam\u{2019}s AirPods");
        assert_eq!(airpods.product_id.as_deref(), Some("0x2030"));
        assert_eq!(airpods.vendor_id.as_deref(), Some("0x004C"));
        assert_eq!(airpods.firmware.as_deref(), Some("9B47"));
        assert_eq!(airpods.minor_type.as_deref(), Some("Headphones"));
        assert_eq!(airpods.battery, BluetoothBattery { left: Some(77), right: Some(75), case: Some(100), single: None });
    }

    #[test]
    fn keeps_paired_devices_that_are_not_connected() {
        let devices = parse(FIXTURE).unwrap();
        let old = by_address(&devices, "0A:1B:2C:3D:4E:52");
        assert!(!old.connected);
        assert_eq!(old.product_id.as_deref(), Some("0x200F"));
        assert_eq!(old.firmware.as_deref(), Some("6F21"));
        assert_eq!(old.battery, BluetoothBattery::default());
    }

    #[test]
    fn tolerates_missing_fields() {
        let devices = parse(FIXTURE).unwrap();
        let iphone = by_address(&devices, "0A:1B:2C:3D:4E:55");
        assert_eq!(iphone.product_id, None);
        assert_eq!(iphone.firmware, None);
        assert_eq!(iphone.vendor_id, None);
        let mouse = by_address(&devices, "0A:1B:2C:3D:4E:54");
        assert_eq!(mouse.vendor_id.as_deref(), Some("0x046D"));
    }

    #[test]
    fn reads_single_battery_levels_and_odd_values() {
        let json = br#"{"SPBluetoothDataType":[{"device_connected":[
            {"Max":{"device_address":"aa-bb-cc-dd-ee-ff","device_batteryLevelMain":"61%","device_vendorID":"0x004C (Apple)","device_productID":"0x200a"}},
            {"Bad":{"device_address":"nope","device_batteryLevelMain":"61%"}},
            {"Odd":{"device_address":"11:22:33:44:55:66","device_batteryLevelMain":"abc%","device_batteryLevelLeft":"250%"}}
        ]}]}"#;
        let devices = parse(json).unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].address, "AA:BB:CC:DD:EE:FF");
        assert_eq!(devices[0].battery.single, Some(61));
        assert_eq!(devices[0].vendor_id.as_deref(), Some("0x004C"));
        assert_eq!(devices[0].product_id.as_deref(), Some("0x200A"));
        assert_eq!(devices[1].battery, BluetoothBattery::default());
    }

    #[test]
    fn rejects_text_that_is_not_the_report() {
        assert_eq!(parse(b"not json"), None);
        assert_eq!(parse(br#"{"other":[]}"#), None);
        assert_eq!(parse(br#"{"SPBluetoothDataType":[]}"#), None);
        assert_eq!(parse(br#"{"SPBluetoothDataType":[{}]}"#), Some(Vec::new()));
    }
}
