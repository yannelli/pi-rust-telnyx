//! Which settings go together, and what else changes with one.

use serde_json::{Value, json};

use super::VoiceSetting;
use crate::assistant::DEFAULT_NOISE_LEVEL;
use crate::json::from_f64;
use crate::telnyx::AssistantSettings;

impl VoiceSetting {
    /// Whether the setting does anything with the rest of the draft.
    pub fn applies(self, draft: &AssistantSettings) -> bool {
        match self {
            Self::Speed | Self::Expressive => is_provider(draft, "telnyx.ultra."),
            Self::ElevenSpeed
            | Self::Stability
            | Self::Similarity
            | Self::Style
            | Self::SpeakerBoost
            | Self::ElevenKey => is_provider(draft, "elevenlabs."),
            Self::LanguageBoost => is_provider(draft, "minimax."),
            Self::NoiseLevel => noise_engine(draft) == Some("aicoustics"),
            Self::NoiseLimit => noise_engine(draft) == Some("deepfilternet"),
            Self::Redaction | Self::Channels | Self::Format => draft.records_calls(),
            Self::Greeting => Self::Interrupt.stored(draft) != Some(&json!(false)),
            Self::Patience => transcriber(draft) == "deepgram/flux",
            Self::Keyterms => {
                let model = transcriber(draft);
                model.starts_with("deepgram/") || model.starts_with("assemblyai/")
            }
            _ => true,
        }
    }

    /// Changes the fields that must follow this one.
    pub(super) fn settle(self, draft: &mut AssistantSettings) {
        match self {
            Self::Voice => drop_other_voice_fields(draft),
            Self::Noise => match_noise_config(draft),
            Self::Patience => {
                // Telnyx rejects an eager threshold above the main one, and its default is 0.8.
                let main = Self::Patience.value(draft).as_f64().unwrap_or(0.8);
                if let Some(Value::Object(settings)) = draft.transcription.get_mut("settings") {
                    let eager = settings
                        .get("eager_eot_threshold")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.8);
                    settings.insert("eager_eot_threshold".into(), from_f64(eager.min(main)));
                }
            }
            Self::Transcriber if transcriber(draft) != "deepgram/flux" => {
                if let Some(Value::Object(settings)) = draft.transcription.get_mut("settings") {
                    for key in ["eot_threshold", "eot_timeout_ms", "eager_eot_threshold"] {
                        settings.remove(key);
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn noise_engine(draft: &AssistantSettings) -> Option<&str> {
    draft.telephony.get("noise_suppression")?.as_str()
}

fn transcriber(draft: &AssistantSettings) -> &str {
    let model = draft.transcription.get("model");
    model.and_then(Value::as_str).unwrap_or_default()
}

fn is_provider(draft: &AssistantSettings, prefix: &str) -> bool {
    draft.voice_id().to_lowercase().starts_with(prefix)
}

fn drop_other_voice_fields(draft: &mut AssistantSettings) {
    let kept_by = [
        ("telnyx.ultra.", &["expressive_mode", "voice_speed"][..]),
        (
            "elevenlabs.",
            &[
                "api_key_ref",
                "speed",
                "temperature",
                "similarity_boost",
                "style",
                "use_speaker_boost",
            ],
        ),
        ("minimax.", &["language_boost"]),
    ];
    for (provider, fields) in kept_by {
        if !is_provider(draft, provider) {
            for field in fields {
                draft.voice.remove(*field);
            }
        }
    }
}

fn match_noise_config(draft: &mut AssistantSettings) {
    let config = match noise_engine(draft) {
        Some("aicoustics") => {
            json!({ "family": "quail", "size": "vf", "enhancement_level": DEFAULT_NOISE_LEVEL })
        }
        Some("deepfilternet") => json!({ "mode": "advanced", "attenuation_limit": 100 }),
        _ => {
            draft.telephony.remove("noise_suppression_config");
            return;
        }
    };
    draft
        .telephony
        .insert("noise_suppression_config".into(), config);
}
