//! The control thread and the audio runtime against the fake platform.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use assert_no_alloc::assert_no_alloc;
use model::{CaptureReason, Command, Listen, MixId, State, apply};
use platform::{BluetoothDevice, Direction, PowerEvent};

use crate::demand::{CAPTURE_HOLD, Source, Wish};
use crate::driver::DriverProfile;
use crate::testing::*;
use crate::worker::{APPS_EVERY, Busy, GatePlan, InputPlan, Reconciler, Spec, Topology};

mod audio_routing;
mod control;
mod devices;
mod features;
mod noise;
mod shared_audio;
mod talk;
mod volume_keys;

fn reconciler(hold: Duration) -> (Reconciler, Shared, DriverProfile) {
    let world: Shared = Arc::default();
    let profile = DriverProfile::production();
    add_device(&world, &profile.mic_feed_uid, "feed", Direction::Output);
    add_device(&world, &profile.output_tap_uid, "tap", Direction::Input);
    add_device(&world, profile.stream_feed_uid.as_deref().unwrap(), "stream feed", Direction::Output);
    add_device(&world, "mic", "Mic Device", Direction::Input);
    let reconciler = Reconciler::new(bare_platform(&world), profile.clone(), Busy::default(), hold);
    (reconciler, world, profile)
}

fn mic_topology(wish: Option<Wish>) -> Topology {
    let spec = Spec::Device("mic".to_string());
    let gate = wish.map(|wish| GatePlan { wish, source: Source::Always });
    Topology { generation: 1, inputs: vec![InputPlan { slot: 0, label: "Mic".into(), spec, gate }], personal: Spec::Idle, stream: Spec::Idle, track_playing: false }
}

fn personal_only() -> Wish {
    Wish { enabled: true, chat: false, stream: false, personal: true }
}

fn gated(slot: usize, label: &str, spec: Spec, wish: Wish, source: Source) -> InputPlan {
    InputPlan { slot, label: label.into(), spec, gate: Some(GatePlan { wish, source }) }
}

fn topology_of(inputs: Vec<InputPlan>) -> Topology {
    Topology { generation: 1, inputs, personal: Spec::Idle, stream: Spec::Idle, track_playing: false }
}
