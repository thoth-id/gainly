//! Effect chains on the channel slots (ADR-0042). The control side writes each slot's layout, a
//! list of stages, and the audio thread runs it right after the input is read. A layout change
//! fades the slot out, switches and fades it back in, so adding, removing or reordering effects
//! never clicks; enabling a noise suppression or changing a gain is smoothed by the effect itself.
//!
//! Layouts and gains are atomics: a layout is guarded by a per-slot version, so the audio thread
//! never sees half of a change, and nothing here locks or allocates on the audio side.

use std::array;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering, fence};

use rtrb::{Consumer, Producer};

use crate::dynamics::GainBlock;
use crate::engine::{Retired, Shared};
use crate::frames::{CHANNELS, peak};
use crate::noise::MicInsert;
use crate::params::{MAX_CHANNELS, MAX_EFFECTS};

/// Noise suppression inserts that exist: each runs its own worker thread.
pub const NOISE_POOL: usize = 3;
/// A layout change fades the slot out and in over this many frames each, 5 ms.
const FADE_FRAMES: usize = 240;

/// One effect of a chain as the engine runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Gain,
    /// The noise suppression insert of the pool with this index.
    Noise(usize),
}

const NONE: u8 = 0;
const GAIN: u8 = 1;
const NOISE: u8 = 2;

type Layout = [u8; MAX_EFFECTS];

fn code(stage: Stage) -> u8 {
    match stage {
        Stage::Gain => GAIN,
        Stage::Noise(index) => NOISE + index as u8,
    }
}

fn noise_index(code: u8) -> Option<usize> {
    code.checked_sub(NOISE).map(usize::from)
}

fn uses_noise(layout: &Layout, index: usize) -> bool {
    layout.iter().any(|code| noise_index(*code) == Some(index))
}

/// What the control side tells the audio thread about the chains.
pub struct ChainParams {
    /// Odd while a layout is being written.
    versions: [AtomicU32; MAX_CHANNELS],
    layouts: [[AtomicU32; MAX_EFFECTS]; MAX_CHANNELS],
    /// Linear gain target of each position. Changes are smoothed by the gain effect.
    gains: [[AtomicU32; MAX_EFFECTS]; MAX_CHANNELS],
    /// Whether the control side still has an effect on each noise suppression insert. An insert
    /// that is not used and is in no layout is retired.
    noise_used: [AtomicBool; NOISE_POOL],
    writer: Mutex<()>,
}

impl ChainParams {
    pub fn new() -> ChainParams {
        ChainParams {
            versions: array::from_fn(|_| AtomicU32::new(0)),
            layouts: array::from_fn(|_| array::from_fn(|_| AtomicU32::new(0))),
            gains: array::from_fn(|_| array::from_fn(|_| AtomicU32::new(1.0_f32.to_bits()))),
            noise_used: array::from_fn(|_| AtomicBool::new(false)),
            writer: Mutex::new(()),
        }
    }

    /// Sets the stages of a slot's chain, in order. Stages past `MAX_EFFECTS`, and noise
    /// suppression indexes outside the pool, are ignored. Writing the layout it already has
    /// changes nothing.
    pub fn set_layout(&self, slot: usize, stages: &[Stage]) {
        let (Some(versions), Some(cells)) = (self.versions.get(slot), self.layouts.get(slot)) else { return };
        let mut wanted = [NONE; MAX_EFFECTS];
        let valid = stages.iter().filter(|stage| !matches!(stage, Stage::Noise(index) if *index >= NOISE_POOL));
        for (cell, stage) in wanted.iter_mut().zip(valid) {
            *cell = code(*stage);
        }
        let _writer = self.writer.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let current: Layout = array::from_fn(|i| cells[i].load(Ordering::Relaxed) as u8);
        if current == wanted {
            return;
        }
        let version = versions.load(Ordering::Relaxed);
        versions.store(version.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (cell, value) in cells.iter().zip(wanted) {
            cell.store(u32::from(value), Ordering::Relaxed);
        }
        versions.store(version.wrapping_add(2), Ordering::Release);
    }

    /// The layout of a slot, or none while the control side is writing it.
    fn layout(&self, slot: usize) -> Option<Layout> {
        let (versions, cells) = (&self.versions[slot], &self.layouts[slot]);
        let before = versions.load(Ordering::Acquire);
        if before % 2 == 1 {
            return None;
        }
        let layout: Layout = array::from_fn(|i| cells[i].load(Ordering::Relaxed) as u8);
        fence(Ordering::Acquire);
        (versions.load(Ordering::Relaxed) == before).then_some(layout)
    }

    /// Linear gain of the gain effect at `position`.
    pub fn set_gain(&self, slot: usize, position: usize, gain: f32) {
        if let Some(cell) = self.gains.get(slot).and_then(|row| row.get(position)) {
            cell.store(if gain.is_finite() { gain.max(0.0) } else { 1.0 }.to_bits(), Ordering::Relaxed);
        }
    }

    fn gain(&self, slot: usize, position: usize) -> f32 {
        f32::from_bits(self.gains[slot][position].load(Ordering::Relaxed))
    }

    pub fn set_noise_used(&self, index: usize, used: bool) {
        if let Some(cell) = self.noise_used.get(index) {
            cell.store(used, Ordering::SeqCst);
        }
    }

    fn noise_used(&self, index: usize) -> bool {
        self.noise_used[index].load(Ordering::SeqCst)
    }
}

impl Default for ChainParams {
    fn default() -> ChainParams {
        ChainParams::new()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Steady,
    Out,
    In,
}

struct SlotChain {
    applied: Layout,
    /// The latest layout the control side wrote.
    wanted: Layout,
    was_open: bool,
    phase: Phase,
    fade: f32,
}

impl SlotChain {
    fn new() -> SlotChain {
        SlotChain { applied: [NONE; MAX_EFFECTS], wanted: [NONE; MAX_EFFECTS], was_open: false, phase: Phase::Steady, fade: 1.0 }
    }
}

/// The audio side: the gain effects of every slot and position, and the noise suppression pool.
pub struct Chains {
    slots: [SlotChain; MAX_CHANNELS],
    gains: Vec<GainBlock>,
    pool: [Option<Box<MicInsert>>; NOISE_POOL],
    /// The slot each insert last ran in.
    owners: [Option<usize>; NOISE_POOL],
    inserts: [Consumer<Box<MicInsert>>; NOISE_POOL],
}

pub(crate) fn retire(queue: &mut Producer<Retired>, retired: Retired) {
    // Dropping here would free memory on the IO thread; leaking is the lesser harm
    // and the queue is sized so this does not happen.
    if let Err(rtrb::PushError::Full(retired)) = queue.push(retired) {
        std::mem::forget(retired);
    }
}

impl Chains {
    pub(crate) fn new(inserts: [Consumer<Box<MicInsert>>; NOISE_POOL]) -> Chains {
        Chains {
            slots: array::from_fn(|_| SlotChain::new()),
            gains: (0..MAX_CHANNELS * MAX_EFFECTS).map(|_| GainBlock::new()).collect(),
            pool: array::from_fn(|_| None),
            owners: [None; NOISE_POOL],
            inserts,
        }
    }

    /// Takes in the inserts the control side attached. An insert it replaces is released.
    pub(crate) fn take_inserts(&mut self, retired: &mut Producer<Retired>) {
        for index in 0..NOISE_POOL {
            while let Ok(insert) = self.inserts[index].pop() {
                self.owners[index] = None;
                if let Some(old) = self.pool[index].replace(insert) {
                    old.release();
                    retire(retired, Retired::Insert(old));
                }
            }
        }
    }

    /// Retires the inserts the control side let go of once no slot runs them any more, which
    /// stops their workers.
    pub(crate) fn retire_unused(&mut self, shared: &Shared, retired: &mut Producer<Retired>) {
        for index in 0..NOISE_POOL {
            let running = self.owners[index].is_some_and(|slot| uses_noise(&self.slots[slot].applied, index));
            if running || shared.chains.noise_used(index) {
                continue;
            }
            let detached = self.pool[index].as_ref().is_some_and(|insert| insert.detach_unless(|| shared.chains.noise_used(index)));
            if detached {
                if let Some(insert) = self.pool[index].take() {
                    self.owners[index] = None;
                    retire(retired, Retired::Insert(insert));
                }
            }
        }
    }

    /// Runs the chain of `slot` over `buffer` in place and returns the peak of the result, or
    /// `level` (the peak of the input) when nothing ran. `open` is false while the input is
    /// closed: the noise suppression inserts then flush and wait for the signal to come back.
    pub(crate) fn process(
        &mut self,
        slot: usize,
        buffer: &mut [f32],
        open: bool,
        level: [f32; CHANNELS],
        shared: &Shared,
        retired: &mut Producer<Retired>,
    ) -> [f32; CHANNELS] {
        if let Some(layout) = shared.chains.layout(slot) {
            self.slots[slot].wanted = layout;
        }
        let differs = self.slots[slot].applied != self.slots[slot].wanted;
        if !open || !self.slots[slot].was_open {
            // Nothing is playing through the chain, so there is nothing to fade.
            self.slots[slot].phase = Phase::Steady;
            self.slots[slot].fade = 1.0;
            if differs && !self.switch(slot, shared) && open {
                // Reopened while another slot still runs an insert it needs: stay silent until then.
                self.slots[slot].phase = Phase::Out;
                self.slots[slot].fade = 0.0;
            }
        } else if differs && !self.blocked(slot) && self.only_adds_bypassed(slot) {
            self.adopt(slot, shared);
        } else if differs && self.slots[slot].phase != Phase::Out {
            self.slots[slot].phase = Phase::Out;
        }
        let chain = &mut self.slots[slot];
        chain.was_open = open;
        let applied = chain.applied;
        if applied == [NONE; MAX_EFFECTS] && chain.phase == Phase::Steady {
            return level;
        }

        for (position, code) in applied.into_iter().enumerate() {
            match code {
                NONE => break,
                GAIN => {
                    if open {
                        let block = &mut self.gains[slot * MAX_EFFECTS + position];
                        let reduction = block.process(buffer, shared.chains.gain(slot, position));
                        shared.meters.record_limiter(slot, position, reduction);
                    }
                }
                code => {
                    let index = noise_index(code).unwrap_or(0);
                    if let Some(insert) = self.pool[index].as_mut() {
                        if self.owners[index] != Some(slot) {
                            if self.owners[index].is_some() {
                                insert.restart();
                            }
                            shared.noise[index].reset_misses();
                            self.owners[index] = Some(slot);
                        }
                        if insert.process(buffer, open) {
                            if let Some(done) = self.pool[index].take() {
                                self.owners[index] = None;
                                retire(retired, Retired::Insert(done));
                            }
                        }
                    }
                }
            }
            shared.meters.record_effect(slot, position, peak(buffer));
        }
        self.fade(slot, buffer, shared);
        peak(buffer)
    }

    /// Fades the slot out while a layout change waits, and back in once it is applied.
    fn fade(&mut self, slot: usize, buffer: &mut [f32], shared: &Shared) {
        let chain = &mut self.slots[slot];
        let step = match chain.phase {
            Phase::Steady => return,
            Phase::Out => -1.0 / FADE_FRAMES as f32,
            Phase::In => 1.0 / FADE_FRAMES as f32,
        };
        for frame in buffer.chunks_exact_mut(CHANNELS) {
            chain.fade = (chain.fade + step).clamp(0.0, 1.0);
            frame[0] *= chain.fade;
            frame[1] *= chain.fade;
        }
        match chain.phase {
            Phase::Out if chain.fade == 0.0 => {
                if self.switch(slot, shared) {
                    self.slots[slot].phase = Phase::In;
                }
            }
            Phase::In if chain.fade == 1.0 => chain.phase = Phase::Steady,
            _ => {}
        }
    }

    /// Whether another slot still runs a noise suppression insert the wanted layout of `slot`
    /// uses: an insert never runs in two slots at once.
    fn blocked(&self, slot: usize) -> bool {
        let wanted = self.slots[slot].wanted;
        (0..NOISE_POOL).any(|index| {
            uses_noise(&wanted, index) && self.slots.iter().enumerate().any(|(other, chain)| other != slot && uses_noise(&chain.applied, index))
        })
    }

    /// Applies the wanted layout when no other slot holds what it needs. Otherwise the slot, which
    /// is silent now, lets go of its own layout so two slots waiting for each other cannot stall.
    /// Returns whether the wanted layout is applied.
    fn switch(&mut self, slot: usize, shared: &Shared) -> bool {
        if self.blocked(slot) {
            self.slots[slot].applied = [NONE; MAX_EFFECTS];
            return false;
        }
        self.adopt(slot, shared);
        true
    }

    /// True when the wanted layout is the applied one plus noise suppression stages at the end
    /// that start bypassed, so nothing audible changes and the slot need not fade.
    fn only_adds_bypassed(&self, slot: usize) -> bool {
        let chain = &self.slots[slot];
        let kept = chain.applied.iter().take_while(|code| **code != NONE).count();
        let added = &chain.wanted[kept..];
        chain.phase == Phase::Steady
            && chain.wanted[..kept] == chain.applied[..kept]
            && added.iter().any(|code| *code != NONE)
            && added.iter().all(|code| noise_index(*code).is_some_and(|index| self.owners[index] != Some(slot)) || *code == NONE)
    }

    /// Makes the wanted layout the applied one. A gain block that stays at its position keeps its
    /// state; one that is new starts at the gain it is set to, so it does not swell.
    fn adopt(&mut self, slot: usize, shared: &Shared) {
        let chain = &mut self.slots[slot];
        for (position, (old, new)) in chain.applied.into_iter().zip(chain.wanted).enumerate() {
            if new == GAIN && old != GAIN {
                self.gains[slot * MAX_EFFECTS + position] = GainBlock::starting_at(shared.chains.gain(slot, position));
            }
        }
        chain.applied = chain.wanted;
    }
}
