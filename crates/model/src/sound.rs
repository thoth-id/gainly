use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::{CommandError, checked_name};
use crate::state::State;

/// Sounds the model keeps. Matches the engine's sound slots (checked in the app).
pub const MAX_SOUNDS: usize = 64;
/// Longest decoded clip, in milliseconds.
pub const MAX_SOUND_MS: u32 = 60_000;
pub const MAX_CATEGORY_CHARS: usize = 32;
const MAX_EMOJI_CHARS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SoundMode {
    #[default]
    Play,
    Restart,
    Toggle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Sound {
    pub id: String,
    pub name: String,
    /// One emoji, or null.
    pub emoji: Option<String>,
    pub category: Option<String>,
    /// Linear gain of the clip, 0.0 to 1.0.
    pub volume: f32,
    pub mode: SoundMode,
    pub duration_ms: u32,
    pub file: String,
}

pub fn new_sound_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub const SOUND_EXTENSIONS: [&str; 6] = ["wav", "aiff", "mp3", "m4a", "aac", "caf"];

/// A file name this module's ids and extensions could have produced: no path parts.
pub fn sound_file_is_valid(file: &str) -> bool {
    file.split_once('.').is_some_and(|(id, extension)| {
        !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) && SOUND_EXTENSIONS.contains(&extension)
    })
}

/// True when `value` is one emoji: a single grapheme made of an emoji and its modifiers, a
/// joined sequence, a flag or a keycap. A heuristic that needs no Unicode tables.
pub fn is_single_emoji(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > MAX_EMOJI_CHARS {
        return false;
    }
    let (mut graphemes, mut after_joiner, mut open_flag) = (0, false, false);
    for (index, c) in value.chars().enumerate() {
        let code = u32::from(c);
        let extends = matches!(code, 0xFE0E | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F);
        let regional = (0x1F1E6..=0x1F1FF).contains(&code);
        let keycap_base = index == 0
            && (c.is_ascii_digit() || c == '#' || c == '*')
            && value.chars().nth(1).is_some_and(|next| matches!(u32::from(next), 0xFE0F | 0x20E3));
        if c.is_control() || c.is_whitespace() || (c.is_ascii() && !keycap_base) {
            return false;
        }
        if code == 0x200D {
            if index == 0 {
                return false;
            }
            after_joiner = true;
            continue;
        }
        if extends && index == 0 {
            return false;
        }
        if !extends && !after_joiner {
            if regional && open_flag {
                open_flag = false;
            } else {
                graphemes += 1;
                open_flag = regional;
            }
        }
        after_joiner = false;
    }
    graphemes == 1 && !after_joiner
}

pub(crate) fn checked_emoji(value: &str) -> Result<Option<String>, CommandError> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if is_single_emoji(value) { Ok(Some(value.to_string())) } else { Err(CommandError::InvalidEmoji) }
}

pub(crate) fn checked_category(value: &str) -> Result<Option<String>, CommandError> {
    let value = value.trim();
    if value.chars().count() > MAX_CATEGORY_CHARS || value.chars().any(char::is_control) {
        return Err(CommandError::InvalidName);
    }
    Ok((!value.is_empty()).then(|| value.to_string()))
}

impl State {
    pub fn sound(&self, id: &str) -> Option<&Sound> {
        self.sounds.iter().find(|s| s.id == id)
    }

    /// Registers a sound the API has stored and decoded. Not a client command: only the app calls it.
    pub fn add_sound(&mut self, sound: Sound) -> Result<Sound, CommandError> {
        if self.sounds.len() >= MAX_SOUNDS {
            return Err(CommandError::TooManySounds);
        }
        if self.sound(&sound.id).is_some()
            || !sound_file_is_valid(&sound.file)
            || sound.duration_ms == 0
            || sound.duration_ms > MAX_SOUND_MS
            || !sound.volume.is_finite()
            || !(0.0..=1.0).contains(&sound.volume)
        {
            return Err(CommandError::InvalidSound);
        }
        let stored = Sound {
            name: checked_name(&sound.name)?,
            emoji: sound.emoji.as_deref().map(checked_emoji).transpose()?.flatten(),
            category: sound.category.as_deref().map(checked_category).transpose()?.flatten(),
            ..sound
        };
        self.sounds.push(stored.clone());
        Ok(stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_emoji_forms_are_accepted() {
        for emoji in [
            "\u{1F600}",
            "\u{2764}\u{FE0F}",
            "\u{1F44D}\u{1F3FD}",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "\u{1F1E7}\u{1F1F7}",
            "1\u{FE0F}\u{20E3}",
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
        ] {
            assert!(is_single_emoji(emoji), "{emoji:?}");
        }
    }

    #[test]
    fn text_and_several_emojis_are_rejected() {
        for value in ["", "a", "ab", "1", "\u{1F600}\u{1F600}", "\u{1F600} ", "\u{1F1E7}\u{1F1F7}\u{1F1E7}", "\u{200D}", "\u{1F600}\u{200D}", "\u{FE0F}", "x\u{1F600}"] {
            assert!(!is_single_emoji(value), "{value:?}");
        }
    }

    #[test]
    fn file_names_cannot_leave_the_folder() {
        assert!(sound_file_is_valid("0123abcd.wav"));
        assert!(sound_file_is_valid("0123abcd.m4a"));
        for bad in ["", ".wav", "../a.wav", "a/b.wav", "a.exe", "zz.wav", "a.wav.mp3", "a"] {
            assert!(!sound_file_is_valid(bad), "{bad}");
        }
    }
}
