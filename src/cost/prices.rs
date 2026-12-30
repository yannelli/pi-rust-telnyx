use serde_json::Value;

use crate::error::Result;
use crate::json::{number, text};
use crate::telnyx::Telnyx;

/// Telnyx's public prices in US dollars. A price that Telnyx does not list is `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PriceList {
    /// Speech to text, turn taking, and Telnyx-hosted voices, per minute.
    pub engine: Option<f64>,
    /// The voice API fee, per minute.
    pub call_fee: Option<f64>,
    /// The phone network for a US number, per minute.
    pub us_network: Option<f64>,
    pub recording: Option<f64>,
    /// Answering machine detection, per call.
    pub voicemail_check: Option<f64>,
    voice_api: Vec<Price>,
}

#[derive(Debug, Clone, PartialEq)]
struct Price {
    name: String,
    rate: f64,
}

impl PriceList {
    /// The catalog is public, and prices change without a release of this extension.
    pub async fn load(telnyx: &Telnyx) -> Result<Self> {
        let us = [("filter[country_iso]", "US")];
        let (voice_ai, voice_api, network) = tokio::try_join!(
            product(telnyx, "voice-ai", &[]),
            product(telnyx, "voice-api", &[]),
            product(telnyx, "elastic-sip-outbound", &us),
        )?;
        Ok(Self {
            engine: rate(&voice_ai, "features voice ai assistant - per minute"),
            call_fee: rate(&voice_api, "call control termination ai usage"),
            us_network: rate(&network, "united states 48"),
            recording: rate(&voice_api, "recording audio during an termination call"),
            voicemail_check: rate(&voice_api, "premium amd"),
            voice_api,
        })
    }

    /// A noise suppression engine, per minute.
    pub fn noise(&self, engine: &str) -> Option<f64> {
        let name = match engine {
            "aicoustics" => "aicoustics noise suppression",
            "krisp" => "krisp noise suppression",
            "deepfilternet" => "standard noise suppression",
            _ => return None,
        };
        rate(&self.voice_api, name)
    }

    /// A voice outside Telnyx, per character. Prices differ within a provider, so a voice without a
    /// clear match has none.
    pub fn voice(&self, voice_id: &str) -> Option<f64> {
        let name = voice_price_name(&voice_id.to_lowercase())?;
        let mut matches = self.voice_api.iter().filter(|price| price.is_named(name));
        let first = matches.clone().next();
        let for_assistants = |price: &&Price| {
            let mut words = price.name.split(|c: char| !c.is_alphanumeric());
            words.any(|word| word == "AI")
        };
        matches
            .find(for_assistants)
            .or(first)
            .map(|price| price.rate)
    }
}

impl Price {
    fn is_named(&self, name: &str) -> bool {
        self.name.to_lowercase().contains(name)
    }
}

fn rate(prices: &[Price], name: &str) -> Option<f64> {
    let found = prices.iter().find(|price| price.is_named(name));
    found.map(|price| price.rate)
}

fn voice_price_name(id: &str) -> Option<&'static str> {
    let (provider, voice) = id.split_once('.')?;
    Some(match provider {
        "aws" if voice.contains("generative") => "features generative text-to-speech",
        "aws" if voice.contains("neural") => "features neural text-to-speech",
        "azure" if voice.contains("hd") => "azure neural hd text-to-speech",
        "azure" if !voice.contains("mai") && voice.ends_with("neural") => {
            "azure neural standard text-to-speech"
        }
        "humain" => "humain text-to-speech",
        "inworld" if voice.contains("max") => "inworldmax text-to-speech",
        "inworld" if voice.contains("mini") => "inworldmini text-to-speech",
        "minimax" => "minimax text-to-speech",
        "resemble" => "resemble text-to-speech",
        "rime" => "rime text-to-speech",
        "soniox" => "soniox text-to-speech",
        _ => return None,
    })
}

async fn product(telnyx: &Telnyx, slug: &str, filter: &[(&str, &str)]) -> Result<Vec<Price>> {
    let path = format!("/pricing/products/{slug}");
    let items = telnyx.get_all(&path, filter).await?;
    let read = |item: &Value| {
        Some(Price {
            name: text(item, "name").or_else(|| text(item, "description"))?,
            rate: number(item.get("rate"))?,
        })
    };
    Ok(items.iter().filter_map(read).collect())
}
