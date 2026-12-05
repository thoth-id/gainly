//! Device priority. Each role keeps an ordered list of every device ever seen, and the active
//! device is always the first one that is present (ADR-0017).

use crate::appearance::IconId;
use crate::command::{CommandError, DeviceRole};
use crate::state::{Device, Devices, State};

/// A present device is marked absent once this many reports in a row lack it. One short report
/// (wake from sleep, Core Audio listing late) must not drop the mic for a moment.
const MISSES_TO_ABSENT: u8 = 2;

/// Remembered devices per role. Absent devices past this are forgotten, last in the list first.
pub const MAX_REMEMBERED: usize = 64;

impl Devices {
    pub fn list(&self, role: DeviceRole) -> &[Device] {
        match role {
            DeviceRole::Mic => &self.inputs,
            DeviceRole::PersonalOutput => &self.outputs,
        }
    }

    pub fn is_own(&self, uid: &str) -> bool {
        self.own.iter().any(|d| d.uid == uid)
    }

    pub(crate) fn list_mut(&mut self, role: DeviceRole) -> &mut Vec<Device> {
        match role {
            DeviceRole::Mic => &mut self.inputs,
            DeviceRole::PersonalOutput => &mut self.outputs,
        }
    }
}

/// A device only known by its uid, from a state saved before the priority lists existed.
pub(crate) fn remembered_stub(uid: &str) -> Device {
    Device { uid: uid.to_string(), name: uid.to_string(), transport: "other".to_string(), is_virtual: false, present: false }
}

/// Bluetooth Classic and LE both report the transport "bluetooth".
fn is_bluetooth(device: &Device) -> bool {
    device.transport == "bluetooth"
}

impl State {
    /// Merges one report of the devices found into the priority lists and re-derives the selection.
    /// A known device keeps its place and takes the new name; an unknown one goes to the end. A
    /// present device missing from the report stays present until `MISSES_TO_ABSENT` reports in a
    /// row lack it, then it is marked absent but remembered. New and returning devices count at
    /// once. `found` holds the present devices only; call it once per report.
    pub fn sync_devices(&mut self, role: DeviceRole, found: Vec<Device>) {
        // The app's own devices never belong in the lists; an older install could have saved them.
        let own: Vec<String> = self.devices.own.iter().map(|d| d.uid.clone()).collect();
        let list = self.devices.list_mut(role);
        list.retain(|d| !own.contains(&d.uid));
        let missed = &mut self.missed[role as usize];
        for device in list.iter_mut().filter(|d| d.present) {
            if found.iter().any(|f| f.uid == device.uid) {
                continue;
            }
            let count = missed.entry(device.uid.clone()).or_insert(0);
            *count += 1;
            if *count >= MISSES_TO_ABSENT {
                device.present = false;
            }
        }
        for device in found {
            missed.remove(&device.uid);
            match list.iter_mut().find(|d| d.uid == device.uid) {
                Some(known) => *known = Device { present: true, ..device },
                None => list.push(Device { present: true, ..device }),
            }
        }
        missed.retain(|uid, _| list.iter().any(|d| d.present && &d.uid == uid));
        while list.len() > MAX_REMEMBERED {
            match list.iter().rposition(|d| !d.present) {
                Some(last) => {
                    list.remove(last);
                }
                None => break,
            }
        }
        self.derive_selection(role);
        self.prune_device_icons();
        self.refresh_destinations();
    }

    /// Lists paired Bluetooth devices that are not connected, so they can be ordered before they
    /// ever connect (ADR-0021). `seeds` are the paired audio devices of the role by their predicted
    /// uid. A uid already in the list is left alone; a new one goes to the end, absent. An entry that
    /// was only ever seeded is dropped when its device is no longer paired. An empty `seeds` means
    /// the paired list is unknown or empty, and changes nothing. Entries seeded in an earlier run
    /// are ordinary remembered devices, so only this run's can be dropped.
    pub fn seed_devices(&mut self, role: DeviceRole, seeds: Vec<Device>) {
        if seeds.is_empty() {
            return;
        }
        let list = self.devices.list_mut(role);
        let seeded = &mut self.seeded[role as usize];
        seeded.retain(|uid| list.iter().any(|d| !d.present && &d.uid == uid));
        let unpaired: Vec<String> = seeded.iter().filter(|uid| !seeds.iter().any(|s| &s.uid == *uid)).cloned().collect();
        list.retain(|d| !unpaired.contains(&d.uid));
        seeded.retain(|uid| !unpaired.contains(uid));
        for seed in seeds {
            if list.len() >= MAX_REMEMBERED {
                break;
            }
            if list.iter().any(|d| d.uid == seed.uid) {
                continue;
            }
            seeded.insert(seed.uid.clone());
            list.push(Device { present: false, ..seed });
        }
        self.derive_selection(role);
        self.prune_device_icons();
    }

    /// The active device of a role is the first present one in its list, or none. The mic skips
    /// Bluetooth devices unless the user picked that one by hand (ADR-0023).
    pub(crate) fn derive_selection(&mut self, role: DeviceRole) {
        if role == DeviceRole::Mic
            && let Some(uid) = &self.manual_bluetooth_mic
            && !self.devices.inputs.iter().any(|d| d.present && &d.uid == uid)
        {
            self.manual_bluetooth_mic = None;
        }
        let manual = &self.manual_bluetooth_mic;
        let allowed = |d: &Device| role != DeviceRole::Mic || !is_bluetooth(d) || manual.as_ref() == Some(&d.uid);
        let active = self.devices.list(role).iter().find(|d| d.present && allowed(d)).map(|d| d.uid.clone());
        match role {
            DeviceRole::Mic => self.selection.mic_uid = active,
            DeviceRole::PersonalOutput => self.selection.personal_output_uid = active,
        }
    }

    fn reject_own(&self, uid: &str) -> Result<(), CommandError> {
        if self.devices.is_own(uid) { Err(CommandError::OwnDevice(uid.to_string())) } else { Ok(()) }
    }

    pub(crate) fn use_device(&mut self, role: DeviceRole, uid: &str) -> Result<(), CommandError> {
        self.reject_own(uid)?;
        let list = self.devices.list_mut(role);
        let from = list
            .iter()
            .position(|d| d.present && d.uid == uid)
            .ok_or_else(|| CommandError::DeviceNotFound(uid.to_string()))?;
        let device = list.remove(from);
        if role == DeviceRole::Mic {
            self.manual_bluetooth_mic = is_bluetooth(&device).then(|| device.uid.clone());
        }
        list.insert(0, device);
        self.derive_selection(role);
        Ok(())
    }

    pub(crate) fn move_device(&mut self, role: DeviceRole, uid: &str, index: usize) -> Result<(), CommandError> {
        self.reject_own(uid)?;
        let list = self.devices.list_mut(role);
        let from = list.iter().position(|d| d.uid == uid).ok_or_else(|| CommandError::DeviceNotFound(uid.to_string()))?;
        if index >= list.len() {
            return Err(CommandError::OutOfRange("index"));
        }
        let device = list.remove(from);
        list.insert(index, device);
        self.derive_selection(role);
        Ok(())
    }

    /// A device that is listed, not connected and known to the system as paired over Bluetooth.
    pub(crate) fn check_connectable(&self, uid: &str) -> Result<(), CommandError> {
        self.reject_own(uid)?;
        let listed: Vec<&Device> = self.devices.inputs.iter().chain(&self.devices.outputs).filter(|d| d.uid == uid).collect();
        if listed.is_empty() {
            return Err(CommandError::DeviceNotFound(uid.to_string()));
        }
        if listed.iter().any(|d| d.present) {
            return Err(CommandError::DevicePresent(uid.to_string()));
        }
        match self.devices.info.get(uid).and_then(|i| i.bluetooth.as_ref()) {
            Some(_) => Ok(()),
            None => Err(CommandError::NotBluetooth(uid.to_string())),
        }
    }

    pub(crate) fn forget_device(&mut self, role: DeviceRole, uid: &str) -> Result<(), CommandError> {
        self.reject_own(uid)?;
        let list = self.devices.list_mut(role);
        let at = list.iter().position(|d| d.uid == uid).ok_or_else(|| CommandError::DeviceNotFound(uid.to_string()))?;
        if list[at].present {
            return Err(CommandError::DevicePresent(uid.to_string()));
        }
        list.remove(at);
        self.derive_selection(role);
        self.prune_device_icons();
        Ok(())
    }

    /// Sets or clears (`None`) the icon of a device that is in a priority list. The icon is by uid,
    /// so it applies to the input and output entry of a device alike.
    pub(crate) fn set_device_icon(&mut self, uid: &str, icon: Option<IconId>) -> Result<(), CommandError> {
        self.reject_own(uid)?;
        if !self.devices.inputs.iter().chain(&self.devices.outputs).any(|d| d.uid == uid) {
            return Err(CommandError::DeviceNotFound(uid.to_string()));
        }
        match icon {
            Some(icon) => self.devices.icons.insert(uid.to_string(), icon),
            None => self.devices.icons.remove(uid),
        };
        Ok(())
    }

    /// Drops icons of devices that left both lists, so the map stays within the remembered devices.
    pub(crate) fn prune_device_icons(&mut self) {
        let Devices { inputs, outputs, icons, .. } = &mut self.devices;
        icons.retain(|uid, _| inputs.iter().chain(outputs.iter()).any(|d| &d.uid == uid));
    }
}
