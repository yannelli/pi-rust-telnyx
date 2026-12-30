//! The rows of `/telnyx voice`. Each one is bound to a field of the assistant on Telnyx.

mod choices;
mod rules;
mod words;

use serde_json::{Value, json};

pub(super) use rules::noise_engine;

use super::names::voice_name;
use crate::json::same;
use crate::telnyx::{AssistantSettings, Section};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceSetting {
    Voice,
    Speed,
    Expressive,
    ElevenSpeed,
    Stability,
    Similarity,
    Style,
    SpeakerBoost,
    ElevenKey,
    LanguageBoost,
    Noise,
    NoiseLevel,
    NoiseLimit,
    Background,
    Recording,
    Redaction,
    Channels,
    Format,
    Interrupt,
    Greeting,
    Patience,
    CheckIn,
    HangUp,
    Transcriber,
    Language,
    Keyterms,
}

use Section::{Interruption, Telephony, Transcription, Voice};

impl VoiceSetting {
    pub const ALL: [Self; 26] = [
        Self::Voice,
        Self::Speed,
        Self::Expressive,
        Self::ElevenSpeed,
        Self::Stability,
        Self::Similarity,
        Self::Style,
        Self::SpeakerBoost,
        Self::ElevenKey,
        Self::LanguageBoost,
        Self::Noise,
        Self::NoiseLevel,
        Self::NoiseLimit,
        Self::Background,
        Self::Recording,
        Self::Redaction,
        Self::Channels,
        Self::Format,
        Self::Interrupt,
        Self::Greeting,
        Self::Patience,
        Self::CheckIn,
        Self::HangUp,
        Self::Transcriber,
        Self::Language,
        Self::Keyterms,
    ];

    /// The section and the keys to the field.
    fn path(self) -> (Section, &'static [&'static str]) {
        match self {
            Self::Voice => (Voice, &["voice"]),
            Self::Speed => (Voice, &["voice_speed"]),
            Self::Expressive => (Voice, &["expressive_mode"]),
            Self::ElevenSpeed => (Voice, &["speed"]),
            Self::Stability => (Voice, &["temperature"]),
            Self::Similarity => (Voice, &["similarity_boost"]),
            Self::Style => (Voice, &["style"]),
            Self::SpeakerBoost => (Voice, &["use_speaker_boost"]),
            Self::ElevenKey => (Voice, &["api_key_ref"]),
            Self::LanguageBoost => (Voice, &["language_boost"]),
            Self::Noise => (Telephony, &["noise_suppression"]),
            Self::NoiseLevel => (
                Telephony,
                &["noise_suppression_config", "enhancement_level"],
            ),
            Self::NoiseLimit => (
                Telephony,
                &["noise_suppression_config", "attenuation_limit"],
            ),
            Self::Background => (Voice, &["background_audio"]),
            Self::Recording => (Telephony, &["recording_settings", "enabled"]),
            Self::Redaction => (Telephony, &["recording_settings", "redaction"]),
            Self::Channels => (Telephony, &["recording_settings", "channels"]),
            Self::Format => (Telephony, &["recording_settings", "format"]),
            Self::Interrupt => (Interruption, &["enable"]),
            Self::Greeting => (Interruption, &["disable_greeting_interruption"]),
            Self::Patience => (Transcription, &["settings", "eot_threshold"]),
            Self::CheckIn => (Telephony, &["user_idle_reply_secs"]),
            Self::HangUp => (Telephony, &["user_idle_timeout_secs"]),
            Self::Transcriber => (Transcription, &["model"]),
            Self::Language => (Transcription, &["language"]),
            Self::Keyterms => (Transcription, &["settings", "keyterm"]),
        }
    }

    /// What Telnyx uses when the field is not set.
    pub fn fallback(self) -> Value {
        match self {
            Self::Voice | Self::ElevenKey | Self::Keyterms => json!(""),
            Self::Speed | Self::ElevenSpeed => json!(1),
            Self::Expressive | Self::Greeting => json!(false),
            Self::Stability => json!(0.5),
            Self::Similarity => json!(0.75),
            Self::Style => json!(0),
            Self::SpeakerBoost | Self::Recording | Self::Interrupt => json!(true),
            Self::LanguageBoost => Value::Null,
            Self::Noise => json!("disabled"),
            Self::NoiseLevel | Self::Patience => json!(0.8),
            Self::NoiseLimit => json!(100),
            Self::Background => json!({ "type": "predefined_media", "value": "silence" }),
            Self::Redaction => json!([]),
            Self::Channels => json!("dual"),
            Self::Format => json!("mp3"),
            Self::CheckIn => json!(10),
            Self::HangUp => json!(40),
            Self::Transcriber => json!("deepgram/flux"),
            Self::Language => json!("auto"),
        }
    }

    /// Whether the setting is a form of its own instead of a row of choices.
    pub fn is_text(self) -> bool {
        matches!(self, Self::Voice | Self::ElevenKey | Self::Keyterms)
    }

    fn stored(self, draft: &AssistantSettings) -> Option<&Value> {
        let (section, path) = self.path();
        let (first, rest) = path.split_first()?;
        let mut value = draft.section(section).get(*first)?;
        for key in rest {
            value = value.get(key)?;
        }
        (!value.is_null()).then_some(value)
    }

    /// The field in the draft, or what Telnyx uses without it.
    pub fn value(self, draft: &AssistantSettings) -> Value {
        self.stored(draft)
            .cloned()
            .unwrap_or_else(|| self.fallback())
    }

    /// Changes the field and those that must follow it. An empty text or null removes it.
    pub fn write(self, draft: &mut AssistantSettings, value: Value) {
        let (section, path) = self.path();
        let Some((last, parents)) = path.split_last() else {
            return;
        };
        let mut target = draft.section_mut(section);
        for key in parents {
            let next = target.entry(*key).or_insert_with(|| json!({}));
            if !next.is_object() {
                *next = json!({});
            }
            let Value::Object(object) = next else { return };
            target = object;
        }
        if value.is_null() || value == "" {
            target.remove(*last);
        } else {
            target.insert((*last).to_owned(), value);
        }
        self.settle(draft);
    }

    pub fn describe(self, draft: &AssistantSettings) -> String {
        let value = self.value(draft);
        if self == Self::Voice {
            return match value.as_str() {
                Some(voice) if !voice.is_empty() => voice_name(voice),
                _ => "Telnyx default".into(),
            };
        }
        let known = self
            .choices()
            .into_iter()
            .find(|choice| same(&choice.value, &value));
        if let Some(choice) = known {
            return choice.label;
        }
        match value {
            Value::Null => "none".into(),
            Value::String(text) if text.is_empty() => "none".into(),
            Value::String(text) => text,
            Value::Object(_) | Value::Array(_) => "custom".into(),
            other => other.to_string(),
        }
    }
}

/// The settings that differ, among those that apply to the draft.
pub fn changed_settings(
    before: &AssistantSettings,
    draft: &AssistantSettings,
) -> Vec<VoiceSetting> {
    VoiceSetting::ALL
        .into_iter()
        .filter(|setting| setting.applies(draft))
        .filter(|setting| !same(&setting.value(before), &setting.value(draft)))
        .collect()
}

#[cfg(test)]
mod tests;
