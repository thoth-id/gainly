use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Curated icons for channels, mixes and devices. The artwork lives in the clients (`scripts/icons.mjs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum IconId {
    Mic,
    Headphones,
    Speaker,
    Music,
    Globe,
    Monitor,
    Gamepad,
    Message,
    Phone,
    Users,
    Video,
    Radio,
    Waveform,
    Bell,
    Code,
    Film,
    Podcast,
    Guitar,
    Keyboard,
    Tv,
    Camera,
    Book,
    Star,
    Heart,
    Headset,
    Laptop,
    Smartphone,
    Car,
    Boombox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ColorId {
    Gray,
    Red,
    Orange,
    Amber,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
}

/// A null icon or color means the client's default for the kind of channel or mix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Appearance {
    pub icon: Option<IconId>,
    pub color: Option<ColorId>,
}
