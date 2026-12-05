use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::state::MixId;

/// The talk in progress (ADR-0030): the mic send plays in the `open` mixes even when muted and is
/// silent in the `close` mixes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ActiveTalk {
    pub open: Vec<MixId>,
    pub close: Vec<MixId>,
    /// Set by the client when a short press latched the talk. For display only.
    pub latched: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Talk {
    /// Mixes where the mic is silent unless a talk opens it. Stored.
    #[serde(default)]
    pub push_to_talk: Vec<MixId>,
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
    pub fn starts(&mut self, open: Vec<MixId>, close: Vec<MixId>, latched: bool) {
        self.held.clear();
        self.active = Some(ActiveTalk { open, close, latched });
    }

    pub fn stops(&mut self) {
        if let Some(talk) = self.active.take() {
            self.held = talk.open.into_iter().filter(|mix| !talk.close.contains(mix)).collect();
        }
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
