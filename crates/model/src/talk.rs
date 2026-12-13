use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::state::{MIC_CHANNEL_ID, MixId};

/// Which channels a talk acts on (ADR-0043).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TalkTarget {
    /// One channel, by id.
    Channel(String),
    /// The Mic plus every channel that has push-to-talk in at least one mix, read each time the
    /// gains are set, so a channel that gets push-to-talk during the talk joins it.
    AllPushToTalk,
}

impl TalkTarget {
    pub fn mic() -> TalkTarget {
        TalkTarget::Channel(MIC_CHANNEL_ID.to_string())
    }
}

/// The talk in progress (ADR-0030, ADR-0043): the target channels play in the `open` mixes even
/// when muted and are silent in the `close` mixes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ActiveTalk {
    pub open: Vec<MixId>,
    pub close: Vec<MixId>,
    /// The Mic when the command named none.
    pub target: TalkTarget,
    /// Set by the client when a short press latched the talk. For display only.
    pub latched: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Talk {
    /// Runtime only: never stored.
    #[serde(default)]
    pub active: Option<ActiveTalk>,
    /// The mic hears speech that nobody gets in Virtual Chat. Runtime only.
    #[serde(default)]
    pub muted_speech: bool,
    /// Mixes of a talk that ended and stay open for the release hold. Runtime only.
    #[serde(skip)]
    #[ts(skip)]
    pub held: Vec<MixId>,
    /// The target of the talk whose mixes are held. Runtime only.
    #[serde(skip)]
    #[ts(skip)]
    pub held_target: Option<TalkTarget>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Privacy {
    /// Runtime only: a restart starts with Privacy off.
    #[serde(default)]
    pub enabled: bool,
    /// The scene Privacy switches to. Stored.
    #[serde(default)]
    pub scene_id: Option<String>,
    /// The scene to go back to when Privacy ends. Runtime only.
    #[serde(skip)]
    #[ts(skip)]
    pub(crate) restore_scene: Option<String>,
}

impl Talk {
    pub fn starts(&mut self, open: Vec<MixId>, close: Vec<MixId>, latched: bool, target: TalkTarget) {
        self.clear_held();
        self.active = Some(ActiveTalk { open, close, target, latched });
    }

    pub fn stops(&mut self) {
        if let Some(talk) = self.active.take() {
            self.held = talk.open.into_iter().filter(|mix| !talk.close.contains(mix)).collect();
            self.held_target = (!self.held.is_empty()).then_some(talk.target);
        }
    }

    /// Ends the talk, and its release hold, when it targets exactly this channel.
    pub fn drops(&mut self, channel: &str) {
        if matches!(self.target(), Some(TalkTarget::Channel(id)) if id == channel) {
            self.active = None;
            self.clear_held();
        }
    }

    pub fn clear_held(&mut self) {
        self.held.clear();
        self.held_target = None;
    }

    /// The target of the talk in progress or, after it ended, of the one being held.
    pub fn target(&self) -> Option<&TalkTarget> {
        self.active.as_ref().map(|talk| &talk.target).or(self.held_target.as_ref())
    }

    pub fn opens(&self, mix: MixId) -> bool {
        match &self.active {
            Some(talk) => talk.open.contains(&mix) && !talk.close.contains(&mix),
            None => self.held.contains(&mix),
        }
    }

    pub fn closes(&self, mix: MixId) -> bool {
        self.active.as_ref().is_some_and(|talk| talk.close.contains(&mix))
    }
}
