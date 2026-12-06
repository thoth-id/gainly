use branding::{
    ALERTS_TAP_UID, ALERTS_UID, MIC_FEED_UID, MIC_NAME, MIC_UID, OUTPUT_NAME, OUTPUT_TAP_UID, OUTPUT_UID, STREAM_FEED_UID, STREAM_NAME, STREAM_UID,
};
use model::DeviceDirection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverProfile {
    /// Output side of the virtual mic: its IOProc is the engine's clock and carries the chat mix.
    pub mic_feed_uid: String,
    /// Input side of the virtual output: carries the system channel.
    pub output_tap_uid: String,
    /// Virtual Output, the device apps play to. The core never opens it.
    pub output_uid: String,
    pub stream_feed_uid: Option<String>,
    /// Input side of Virtual Alerts: carries the alerts channel.
    pub alerts_tap_uid: String,
    /// Virtual Alerts, where macOS plays alert sounds. The core never opens it.
    pub alerts_uid: String,
    /// Virtual Chat, the device apps record from. The core never opens it.
    pub mic_uid: String,
    /// Virtual Stream, the same for the stream mix.
    pub stream_uid: Option<String>,
}

impl DriverProfile {
    pub fn production() -> DriverProfile {
        DriverProfile {
            mic_feed_uid: MIC_FEED_UID.to_string(),
            output_tap_uid: OUTPUT_TAP_UID.to_string(),
            output_uid: OUTPUT_UID.to_string(),
            stream_feed_uid: Some(STREAM_FEED_UID.to_string()),
            alerts_tap_uid: ALERTS_TAP_UID.to_string(),
            alerts_uid: ALERTS_UID.to_string(),
            mic_uid: MIC_UID.to_string(),
            stream_uid: Some(STREAM_UID.to_string()),
        }
    }

    pub fn is_driver_uid(&self, uid: &str) -> bool {
        uid == self.mic_feed_uid
            || uid == self.output_tap_uid
            || uid == self.alerts_tap_uid
            || self.stream_feed_uid.as_deref() == Some(uid)
    }

    pub fn watched_devices(&self) -> Vec<String> {
        [Some(&self.mic_uid), Some(&self.output_uid), Some(&self.alerts_uid), self.stream_uid.as_ref()]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }

    /// The devices the user can pick in other apps, with the name to show while the driver is missing.
    /// The feeds and the taps are left out: nobody should pick them. So is Virtual Alerts, which
    /// only the system sounds use.
    pub fn user_devices(&self) -> Vec<(&str, &'static str, DeviceDirection)> {
        let mut devices = vec![(self.mic_uid.as_str(), MIC_NAME, DeviceDirection::Input)];
        if let Some(uid) = &self.stream_uid {
            devices.push((uid.as_str(), STREAM_NAME, DeviceDirection::Input));
        }
        devices.push((self.output_uid.as_str(), OUTPUT_NAME, DeviceDirection::Output));
        devices
    }
}
