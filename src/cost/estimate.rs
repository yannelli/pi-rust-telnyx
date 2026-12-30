use serde_json::Value;

use super::PriceList;
use crate::models::{ModelChoice, TokenPrices, provider_name};
use crate::phone::is_us48;
use crate::telnyx::AssistantSettings;

/// What Telnyx assumes for a voice agent on its pricing page: 6,000 prompt tokens a minute, 60%
/// cached, and 500 tokens out.
const PROMPT_TOKENS: f64 = 6_000.0;
const CACHED_SHARE: f64 = 0.6;
const COMPLETION_TOKENS: f64 = 500.0;
/// About half of a minute of speech.
const SPOKEN_CHARACTERS: f64 = 500.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Per {
    Minute,
    Call,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CostLine {
    pub label: &'static str,
    /// US dollars. `None` when somebody else bills it or the price is unknown.
    pub amount: Option<f64>,
    pub per: Per,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CostEstimate {
    pub per_minute: f64,
    pub per_call: f64,
    pub lines: Vec<CostLine>,
}

pub struct CostInput<'a> {
    pub settings: &'a AssistantSettings,
    pub model: Option<&'a ModelChoice>,
    pub token_prices: Option<TokenPrices>,
    pub prices: &'a PriceList,
    pub detects_voicemail: bool,
    /// The number to call, for the price of the phone network.
    pub to: Option<&'a str>,
}

impl CostEstimate {
    pub fn new(input: &CostInput) -> Self {
        let CostInput {
            settings, prices, ..
        } = input;
        let line = |label, amount, note: &str| CostLine {
            label,
            amount,
            per: Per::Minute,
            note: note.to_owned(),
        };
        let network = if input.to.is_some_and(is_us48) {
            line("Phone network", prices.us_network, "to most US numbers")
        } else {
            line("Phone network", None, "depends on the country")
        };
        let mut lines = vec![
            line(
                "Voice engine",
                prices.engine,
                "speech to text and Telnyx voices",
            ),
            line(
                "Model",
                input.token_prices.map(token_cost),
                &model_note(input),
            ),
            line("Voice API", prices.call_fee, ""),
            network,
        ];
        let voice = settings.voice_id();
        if !voice.is_empty() && !voice.to_lowercase().starts_with("telnyx.") {
            let amount = prices.voice(voice).map(|rate| rate * SPOKEN_CHARACTERS);
            let note = if amount.is_some() {
                "not a Telnyx voice"
            } else {
                "Telnyx lists no price for it"
            };
            lines.push(line("Voice", amount, note));
        }
        let engine = settings.telephony.get("noise_suppression");
        if let Some(engine) = engine.and_then(Value::as_str).filter(|e| *e != "disabled") {
            lines.push(line("Noise cancelling", prices.noise(engine), ""));
        }
        if settings.records_calls() {
            lines.push(line("Recording", prices.recording, ""));
        }
        if input.detects_voicemail {
            lines.push(CostLine {
                per: Per::Call,
                ..line("Voicemail check", prices.voicemail_check, "")
            });
        }
        let total = |per| {
            let amounts = lines.iter().filter(|line| line.per == per);
            amounts.filter_map(|line| line.amount).sum()
        };
        Self {
            per_minute: total(Per::Minute),
            per_call: total(Per::Call),
            lines,
        }
    }

    /// Telnyx bills whole minutes.
    pub fn call(&self, minutes: f64) -> f64 {
        self.per_call + self.per_minute * whole_minutes(minutes)
    }

    /// "About $0.07 a minute · $0.36 for 5 minutes", plus what the total leaves out.
    pub fn describe(&self, minutes: f64) -> String {
        let length = whole_minutes(minutes);
        let length_text = if length == 1.0 {
            "a minute".to_owned()
        } else {
            format!("{length} minutes")
        };
        let missing: Vec<String> = self
            .lines
            .iter()
            .filter(|line| line.amount.is_none())
            .map(|line| line.label.to_lowercase())
            .collect();
        let plus = if missing.is_empty() {
            String::new()
        } else {
            format!(", plus the {}", missing.join(" and "))
        };
        format!(
            "About {} a minute · {} for {length_text}{plus}",
            money(self.per_minute),
            money(self.call(length))
        )
    }
}

pub fn whole_minutes(minutes: f64) -> f64 {
    minutes.ceil().max(1.0)
}

/// Two decimals, or two significant digits under a cent.
pub fn money(value: f64) -> String {
    if value == 0.0 {
        "$0".into()
    } else if value >= 0.01 {
        format!("${value:.2}")
    } else {
        format!("${}", two_digits(value))
    }
}

/// `value` with two significant digits.
pub fn two_digits(value: f64) -> f64 {
    format!("{value:.1e}").parse().unwrap_or(value)
}

fn token_cost(prices: TokenPrices) -> f64 {
    let prompt = (1.0 - CACHED_SHARE) * prices.prompt + CACHED_SHARE * prices.cached;
    (PROMPT_TOKENS * prompt + COMPLETION_TOKENS * prices.completion) / 1_000_000.0
}

fn model_note(input: &CostInput) -> String {
    let Some(model) = input.model else {
        return String::new();
    };
    let owner = model.base_url.as_deref().map(provider_name);
    match (input.token_prices, owner) {
        (Some(_), Some(owner)) => format!("billed by {owner}"),
        (Some(_), None) => "at Telnyx's typical token use".into(),
        (None, Some(owner)) => format!("{owner} bills it and does not list prices"),
        (None, None) => "Telnyx lists no price for it".into(),
    }
}

#[cfg(test)]
mod tests;
