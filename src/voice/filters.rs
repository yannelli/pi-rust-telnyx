//! Narrowing the voice list by what Telnyx says about each voice.

use std::collections::HashMap;

use super::names::voice_model;
use crate::telnyx::Voice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facet {
    Language,
    Gender,
    Age,
    Provider,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetChoice {
    pub value: String,
    pub count: usize,
}

/// The value each facet must have. `None` takes any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceFilter([Option<String>; 4]);

const UNKNOWN: &str = "not stated";

impl Facet {
    pub const ALL: [Self; 4] = [Self::Language, Self::Gender, Self::Age, Self::Provider];

    pub fn label(self) -> &'static str {
        match self {
            Self::Language => "Language",
            Self::Gender => "Gender",
            Self::Age => "Age",
            Self::Provider => "Provider",
        }
    }

    /// What a voice counts as under this facet.
    pub fn of(self, voice: &Voice) -> String {
        match self {
            Self::Language => language_name(voice.language.as_deref()),
            Self::Gender => voice
                .gender
                .as_ref()
                .map_or(UNKNOWN.into(), |gender| gender.to_lowercase()),
            Self::Age => age_of(voice),
            Self::Provider => provider_name(voice),
        }
    }
}

impl VoiceFilter {
    pub fn get(&self, facet: Facet) -> Option<&str> {
        self.0[facet as usize].as_deref()
    }

    pub fn set(&mut self, facet: Facet, value: Option<String>) {
        self.0[facet as usize] = value;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn matches(&self, voice: &Voice) -> bool {
        Facet::ALL
            .into_iter()
            .all(|facet| self.get(facet).is_none_or(|value| facet.of(voice) == value))
    }

    /// The values a facet can take with the other filters on, most voices first and "not stated"
    /// last.
    pub fn choices(&self, voices: &[Voice], facet: Facet) -> Vec<FacetChoice> {
        let mut others = self.clone();
        others.set(facet, None);
        let mut counts: HashMap<String, usize> = HashMap::new();
        for voice in voices.iter().filter(|voice| others.matches(voice)) {
            *counts.entry(facet.of(voice)).or_default() += 1;
        }
        let mut choices: Vec<FacetChoice> = counts
            .into_iter()
            .map(|(value, count)| FacetChoice { value, count })
            .collect();
        choices.sort_by(|a, b| {
            let unknown = |choice: &FacetChoice| choice.value == UNKNOWN;
            (unknown(a), b.count, a.value.to_lowercase()).cmp(&(
                unknown(b),
                a.count,
                b.value.to_lowercase(),
            ))
        });
        choices
    }

    pub fn describe(&self) -> String {
        let parts: Vec<String> = Facet::ALL
            .into_iter()
            .filter_map(|facet| {
                let value = self.get(facet)?;
                Some(if value == UNKNOWN {
                    format!("{} {UNKNOWN}", facet.label().to_lowercase())
                } else {
                    value.to_owned()
                })
            })
            .collect();
        parts.join(" · ")
    }
}

const PROVIDERS: [(&str, &str); 10] = [
    ("aws", "AWS Polly"),
    ("azure", "Azure"),
    ("elevenlabs", "ElevenLabs"),
    ("humain", "Humain"),
    ("inworld", "Inworld"),
    ("minimax", "MiniMax"),
    ("resemble", "Resemble"),
    ("rime", "Rime"),
    ("soniox", "Soniox"),
    ("xai", "xAI"),
];

fn provider_name(voice: &Voice) -> String {
    // Telnyx's own models differ in speed and price, so each one is a choice of its own.
    if voice.provider.eq_ignore_ascii_case("telnyx") {
        let model = voice_model(&voice.id);
        return if model.is_empty() {
            "Telnyx".into()
        } else {
            model
        };
    }
    PROVIDERS
        .iter()
        .find(|(id, _)| voice.provider.eq_ignore_ascii_case(id))
        .map_or_else(|| voice.provider.clone(), |(_, name)| (*name).to_owned())
}

/// Words in a voice's name that say how old it sounds.
const AGES: [(&str, &[&str]); 4] = [
    (
        "child",
        &["child", "children", "kid", "kids", "baby", "toddler"],
    ),
    (
        "young",
        &[
            "young", "youth", "youthful", "teen", "teenage", "teenager", "boy", "girl",
        ],
    ),
    ("middle-aged", &["middle", "midlife"]),
    (
        "older",
        &[
            "old",
            "older",
            "elder",
            "elderly",
            "senior",
            "mature",
            "aged",
            "grandma",
            "grandpa",
            "grandmother",
            "grandfather",
        ],
    ),
];

/// Telnyx's list has no age, but some providers put it in the name, such as
/// `English_ReservedYoungMan`.
fn age_of(voice: &Voice) -> String {
    if let Some(age) = &voice.age {
        return age.to_lowercase();
    }
    let words = words(&format!("{} {}", voice.name, voice.id));
    AGES.iter()
        .find(|(_, names)| words.iter().any(|word| names.contains(&word.as_str())))
        .map_or(UNKNOWN, |(age, _)| age)
        .to_owned()
}

/// Lowercase words, also split where a capital letter starts one.
fn words(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut after_lowercase = false;
    for c in text.chars() {
        let starts_word = after_lowercase && c.is_ascii_uppercase();
        after_lowercase = c.is_ascii_lowercase();
        if starts_word || !c.is_ascii_alphabetic() {
            words.push(String::new());
        }
        if c.is_ascii_alphabetic()
            && let Some(word) = words.last_mut()
        {
            word.push(c.to_ascii_lowercase());
        }
    }
    words
}

const LANGUAGES: &str = "af Afrikaans|am Amharic|ar Arabic|az Azerbaijani|be Belarusian|bg Bulgarian|\
    bn Bengali|bs Bosnian|ca Catalan|cs Czech|cy Welsh|da Danish|de German|el Greek|en English|\
    es Spanish|et Estonian|eu Basque|fa Persian|fi Finnish|fil Filipino|fr French|ga Irish|\
    gl Galician|gu Gujarati|he Hebrew|hi Hindi|hr Croatian|hu Hungarian|hy Armenian|id Indonesian|\
    is Icelandic|it Italian|ja Japanese|jv Javanese|ka Georgian|kk Kazakh|km Khmer|kn Kannada|\
    ko Korean|lo Lao|lt Lithuanian|lv Latvian|mk Macedonian|ml Malayalam|mn Mongolian|mr Marathi|\
    ms Malay|mt Maltese|my Burmese|nb Norwegian|ne Nepali|nl Dutch|no Norwegian|or Odia|pa Punjabi|\
    pl Polish|ps Pashto|pt Portuguese|ro Romanian|ru Russian|si Sinhala|sk Slovak|sl Slovenian|\
    so Somali|sq Albanian|sr Serbian|su Sundanese|sv Swedish|sw Swahili|ta Tamil|te Telugu|th Thai|\
    tl Filipino|tr Turkish|uk Ukrainian|ur Urdu|uz Uzbek|vi Vietnamese|yue Cantonese|zh Chinese|\
    zu Zulu";

fn language_name(code: Option<&str>) -> String {
    let base = code
        .and_then(|code| code.split(['-', '_']).next())
        .unwrap_or_default()
        .to_lowercase();
    if base.is_empty() {
        return UNKNOWN.into();
    }
    let known = LANGUAGES
        .split('|')
        .filter_map(|entry| entry.split_once(' '))
        .find(|(id, _)| *id == base);
    if let Some((_, name)) = known {
        return name.to_owned();
    }
    if base.len() <= 3 {
        return base.to_uppercase();
    }
    let mut chars = base.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}", first.unwrap_or_default(), chars.as_str())
}

#[cfg(test)]
mod tests;
