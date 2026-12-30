//! The values that the arrow keys step through.

use serde_json::{Value, json};

use super::VoiceSetting;
use crate::json::from_f64;

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub value: Value,
    pub label: String,
}

impl Choice {
    fn new(value: impl Into<Value>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

impl VoiceSetting {
    pub fn choices(self) -> Vec<Choice> {
        match self {
            Self::Voice | Self::ElevenKey | Self::Keyterms => Vec::new(),
            Self::Expressive
            | Self::SpeakerBoost
            | Self::Recording
            | Self::Interrupt
            | Self::Greeting => vec![Choice::new(true, "on"), Choice::new(false, "off")],
            Self::Speed => speeds(6..=15),
            Self::ElevenSpeed => speeds(7..=12),
            Self::Stability | Self::Style | Self::NoiseLevel => {
                percents((0..=10).map(|tenth| tenth * 10))
            }
            Self::Similarity => percents([0, 10, 20, 30, 40, 50, 60, 70, 75, 80, 90, 100]),
            Self::NoiseLimit => (0..=10)
                .map(|tenth| Choice::new(tenth * 10, format!("{}%", tenth * 10)))
                .collect(),
            Self::LanguageBoost => language_boosts(),
            Self::Noise => named(&[
                ("aicoustics", "ai-coustics"),
                ("krisp", "Krisp"),
                ("deepfilternet", "DeepFilterNet"),
                ("disabled", "off"),
            ]),
            Self::Background => backgrounds(),
            Self::Redaction => vec![
                Choice::new(json!([]), "nothing"),
                Choice::new(json!(["pci"]), "card numbers"),
                Choice::new(json!(["pci", "pii"]), "cards, names, and addresses"),
                Choice::new(
                    json!(["pci", "pii", "phi"]),
                    "cards, names, addresses, and health",
                ),
            ],
            Self::Channels => named(&[("dual", "separate"), ("single", "mixed")]),
            Self::Format => named(&[("mp3", "MP3"), ("wav", "WAV")]),
            Self::Patience => vec![
                Choice::new(0.6, "quick"),
                Choice::new(0.8, "balanced"),
                Choice::new(0.9, "patient"),
            ],
            Self::CheckIn => seconds(&[5, 10, 15, 20, 30]),
            Self::HangUp => seconds(&[20, 30, 40, 60, 90, 120]),
            Self::Transcriber => named(&[
                ("deepgram/flux", "Deepgram Flux"),
                ("deepgram/nova-3", "Deepgram Nova 3"),
                ("assemblyai/stt-3-7-realtime-agent", "AssemblyAI 3.7"),
                ("soniox/stt-rt-v6", "Soniox v6"),
                ("nvidia/parakeet-v3", "Parakeet v3"),
            ]),
            Self::Language => named(&[
                ("en", "English"),
                ("es", "Spanish"),
                ("fr", "French"),
                ("de", "German"),
                ("pt", "Portuguese"),
                ("it", "Italian"),
                ("nl", "Dutch"),
                ("hi", "Hindi"),
                ("ja", "Japanese"),
                ("ru", "Russian"),
                ("auto", "any language"),
            ]),
        }
    }
}

fn speeds(tenths: std::ops::RangeInclusive<u8>) -> Vec<Choice> {
    tenths
        .map(|tenth| {
            let speed = f64::from(tenth) / 10.0;
            let label = if tenth == 10 {
                "normal".to_owned()
            } else {
                format!("{speed}×")
            };
            Choice::new(from_f64(speed), label)
        })
        .collect()
}

fn percents(values: impl IntoIterator<Item = u8>) -> Vec<Choice> {
    values
        .into_iter()
        .map(|percent| {
            let share = f64::from(percent) / 100.0;
            Choice::new(from_f64(share), format!("{percent}%"))
        })
        .collect()
}

fn seconds(values: &[u32]) -> Vec<Choice> {
    values
        .iter()
        .map(|secs| Choice::new(*secs, format!("{secs} s")))
        .collect()
}

fn named(choices: &[(&str, &str)]) -> Vec<Choice> {
    choices
        .iter()
        .map(|(value, label)| Choice::new(*value, *label))
        .collect()
}

fn language_boosts() -> Vec<Choice> {
    let languages = [
        "English",
        "Spanish",
        "French",
        "German",
        "Portuguese",
        "Italian",
        "Dutch",
        "Hindi",
        "Japanese",
        "Chinese",
    ];
    let mut choices = vec![
        Choice::new(Value::Null, "off"),
        Choice::new("auto", "automatic"),
    ];
    choices.extend(languages.map(|language| Choice::new(language, language)));
    choices
}

fn backgrounds() -> Vec<Choice> {
    let office =
        |volume: f64| json!({ "type": "predefined_media", "value": "office", "volume": volume });
    vec![
        Choice::new(VoiceSetting::Background.fallback(), "none"),
        Choice::new(office(0.3), "quiet office"),
        Choice::new(office(0.7), "busy office"),
    ]
}
