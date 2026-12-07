
use model::{DiscordDevice, OwnDevice};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    pub input_id: Option<String>,
    pub output_id: Option<String>,
    pub input_devices: Vec<DiscordDevice>,
    pub output_devices: Vec<DiscordDevice>,
    pub mute: bool,
    pub deaf: bool,
}

impl Voice {
    /// Reads the settings object of `GET_VOICE_SETTINGS`, `SET_VOICE_SETTINGS` and
    /// `VOICE_SETTINGS_UPDATE`. A field the object lacks keeps its value from `self`.
    pub fn updated(&self, data: &Value) -> Voice {
        let side = |key: &str, id: &Option<String>, devices: &Vec<DiscordDevice>| {
            let side = data.get(key);
            let id = match side.and_then(|s| s.get("device_id")) {
                Some(Value::String(id)) => Some(id.clone()),
                Some(_) => None,
                None => id.clone(),
            };
            let list = side.and_then(|s| s.get("available_devices")).and_then(Value::as_array).map(|list| {
                list.iter()
                    .filter_map(|d| Some(DiscordDevice { id: d.get("id")?.as_str()?.to_string(), name: d.get("name")?.as_str()?.to_string() }))
                    .collect()
            });
            (id, list.unwrap_or_else(|| devices.clone()))
        };
        let (input_id, input_devices) = side("input", &self.input_id, &self.input_devices);
        let (output_id, output_devices) = side("output", &self.output_id, &self.output_devices);
        Voice {
            input_id,
            output_id,
            input_devices,
            output_devices,
            mute: data.get("mute").and_then(Value::as_bool).unwrap_or(self.mute),
            deaf: data.get("deaf").and_then(Value::as_bool).unwrap_or(self.deaf),
        }
    }
}

/// The Discord device a user's value names: an id Discord lists, or a name. A value may also be
/// the uid of one of the app's own devices, which Discord lists by name only.
pub fn resolve_device(value: &str, available: &[DiscordDevice], own: &[OwnDevice]) -> Option<String> {
    let value = value.trim();
    if let Some(device) = available.iter().find(|d| d.id == value) {
        return Some(device.id.clone());
    }
    let name = own.iter().find(|d| d.uid == value).map_or(value, |d| d.name.as_str());
    let found = available.iter().find(|d| d.name == name).or_else(|| available.iter().find(|d| d.name.to_lowercase() == name.to_lowercase()));
    found.map(|d| d.id.clone())
}
