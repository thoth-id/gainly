//! The worker's side of the Virtual Output volume keys (ADR-0024): it follows the device's volume
//! and mute, writes the level the model wants, and tracks which apps play sound. The control
//! thread does the mapping to the model; HAL calls stay here (ADR-0014).

use std::collections::BTreeMap;

use platform::{AudioDevices, Direction, Notify, OutputLevel, Subscription};

/// The level the model wants on the device. `seen` is the last hardware change the control thread
/// has taken into the model; the worker writes only when it has not seen a newer one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LevelWish {
    pub level: OutputLevel,
    pub seen: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LevelReport {
    pub level: OutputLevel,
    pub seq: u64,
}

#[derive(Default)]
pub(crate) struct LevelSync {
    /// Only the volume is synced: the device's own mute is neither noticed nor written.
    volume_only: bool,
    known: Option<OutputLevel>,
    seq: u64,
    /// The wish last applied: a wish is written once, so a level the user dragged to is never
    /// overwritten by the same wish again.
    desired: Option<OutputLevel>,
    device_id: Option<u64>,
    subscription: Option<Box<dyn Subscription>>,
}

impl LevelSync {
    pub fn volume_only() -> LevelSync {
        LevelSync { volume_only: true, ..LevelSync::default() }
    }

    pub fn report(&self) -> Option<LevelReport> {
        self.known.map(|level| LevelReport { level, seq: self.seq })
    }

    /// Forgets the device. The change counter keeps counting, so a report of a later device never
    /// looks older than what the model has taken in.
    pub fn reset(&mut self) {
        *self = LevelSync { volume_only: self.volume_only, seq: self.seq, ..LevelSync::default() };
    }

    /// Reads the device, notes a change made by someone else, and writes the wish when the
    /// model has caught up with every such change. `wake` is called when the device's level
    /// changes, to get another look at it.
    pub fn sync(&mut self, devices: &dyn AudioDevices, uid: &str, wake: Option<&Notify>, wish: Option<LevelWish>) {
        let Some(timing) = devices.timing(uid, Direction::Output) else { return self.reset() };
        if self.device_id != Some(timing.device_id) {
            self.reset();
            self.device_id = Some(timing.device_id);
        }
        let Some(raw) = devices.output_level(uid) else { return self.reset() };
        let current = self.as_synced(raw);
        if self.subscription.is_none() {
            if let Some(wake) = wake {
                match devices.watch_output_level(uid, wake.clone()) {
                    Ok(subscription) => self.subscription = Some(subscription),
                    Err(error) => tracing::warn!(%error, "cannot watch the output volume"),
                }
            }
        }
        match self.known {
            None => self.known = Some(current),
            Some(known) if known != current => {
                self.seq += 1;
                self.known = Some(current);
            }
            Some(_) => {}
        }
        let Some(mut wish) = wish else { return };
        wish.level = self.as_synced(wish.level);
        if wish.seen != self.seq || self.desired == Some(wish.level) {
            return;
        }
        self.desired = Some(wish.level);
        if self.known == Some(wish.level) {
            return;
        }
        let level = if self.volume_only { OutputLevel { muted: raw.muted, ..wish.level } } else { wish.level };
        if let Err(error) = devices.set_output_level(uid, level) {
            tracing::warn!(%error, "cannot set the output volume");
        }
        // The device rounds the value; reading it back keeps our own write from looking like a change.
        self.known = devices.output_level(uid).map(|read| self.as_synced(read)).or(self.known);
    }

    fn as_synced(&self, level: OutputLevel) -> OutputLevel {
        if self.volume_only { OutputLevel { muted: false, ..level } } else { level }
    }
}

#[derive(Default)]
pub(crate) struct PlayingTracker {
    since: BTreeMap<usize, u64>,
    counter: u64,
}

impl PlayingTracker {
    pub fn update(&mut self, apps: &[(usize, &[String])], is_outputting: impl Fn(&[String]) -> bool) -> bool {
        let before: Vec<usize> = self.since.keys().copied().collect();
        self.since.retain(|slot, _| apps.iter().any(|(s, _)| s == slot));
        for (slot, bundle_ids) in apps {
            let playing = is_outputting(bundle_ids);
            match (playing, self.since.contains_key(slot)) {
                (true, false) => {
                    self.counter += 1;
                    self.since.insert(*slot, self.counter);
                }
                (false, true) => {
                    self.since.remove(slot);
                }
                _ => {}
            }
        }
        before != self.since.keys().copied().collect::<Vec<_>>()
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.since.is_empty();
        self.since.clear();
        changed
    }

    pub fn playing(&self) -> Vec<(usize, u64)> {
        self.since.iter().map(|(slot, since)| (*slot, *since)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn the_app_that_starts_later_gets_the_higher_number() {
        let (browser, music) = (ids(&["browser"]), ids(&["music"]));
        let apps = [(4, browser.as_slice()), (5, music.as_slice())];
        let mut tracker = PlayingTracker::default();
        assert!(!tracker.update(&apps, |_| false));
        assert!(tracker.update(&apps, |b| b == browser));
        assert!(tracker.update(&apps, |_| true));
        assert_eq!(tracker.playing(), [(4, 1), (5, 2)]);
        assert!(!tracker.update(&apps, |_| true), "nothing changed");
        assert!(tracker.update(&apps, |b| b == music));
        assert!(tracker.update(&apps, |_| true));
        assert_eq!(tracker.playing(), [(4, 3), (5, 2)], "a restart counts as a new start");
    }

    #[test]
    fn slots_that_left_the_topology_stop_counting() {
        let browser = ids(&["browser"]);
        let mut tracker = PlayingTracker::default();
        tracker.update(&[(4, browser.as_slice())], |_| true);
        assert!(tracker.update(&[], |_| true));
        assert!(tracker.playing().is_empty());
        assert!(!tracker.clear());
    }
}
