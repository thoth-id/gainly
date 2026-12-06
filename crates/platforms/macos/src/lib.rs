//! Core Audio implementation of the platform traits (ADR-0001, ADR-0005).

#![cfg(target_os = "macos")]

mod apps;
mod bluetooth;
mod decode;
mod devices;
mod directories;
mod drivers;
mod hal;
mod icons;
mod io;
mod listener;
mod media;
mod now_playing;
mod main_loop;
mod power;
mod shared;
mod stream;
mod tap;
pub mod video;

pub use bluetooth::MacBluetooth;
pub use decode::MacAudioDecoder;
pub use devices::MacAudioDevices;
pub use directories::MacDirectories;
pub use icons::MacAppIcons;
pub use main_loop::MacMainLoop;
pub use media::MacMediaControl;
pub use power::MacSystemIntegration;
pub use tap::MacAppAudioTap;
