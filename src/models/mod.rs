//! The language models a voice agent can talk with, on Telnyx or behind another URL.

mod body;
mod catalog;
mod service;

use std::fmt;
use std::net::Ipv4Addr;

use reqwest::Url;

pub use body::read_models;
pub use catalog::{Model, TokenPrices, provider_models, telnyx_models};
pub use service::save_models;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    OpenRouter,
    OpenAi,
    Custom,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::OpenRouter, Self::OpenAi, Self::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Self::OpenRouter => "OpenRouter",
            Self::OpenAi => "OpenAI",
            Self::Custom => "Another provider",
        }
    }

    pub fn base_url(self) -> Option<&'static str> {
        match self {
            Self::OpenRouter => Some("https://openrouter.ai/api/v1"),
            Self::OpenAi => Some("https://api.openai.com/v1"),
            Self::Custom => None,
        }
    }

    /// The provider whose URL pi fills in.
    pub fn at(base_url: &str) -> Option<Self> {
        let base_url = base_url.trim_end_matches('/');
        Self::ALL
            .into_iter()
            .find(|provider| provider.base_url() == Some(base_url))
    }
}

/// A key the user pasted. `Debug` hides it.
#[derive(Clone, PartialEq, Eq)]
pub struct NewKey(String);

impl NewKey {
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    pub fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for NewKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NewKey([hidden])")
    }
}

/// How Telnyx signs in to a model's provider.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ModelKey {
    #[default]
    None,
    /// The name of an integration secret on Telnyx.
    Stored(String),
    /// Saving stores it on Telnyx.
    New(NewKey),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelChoice {
    pub id: String,
    /// Set for models outside Telnyx.
    pub base_url: Option<String>,
    pub key: ModelKey,
    pub prices: Option<TokenPrices>,
}

impl ModelChoice {
    /// `zai-org/GLM-5.3-Flash` as `GLM-5.3-Flash · Telnyx`.
    pub fn name(&self) -> String {
        let short = self.id.rsplit('/').next().unwrap_or(&self.id);
        let owner = match &self.base_url {
            Some(url) => provider_name(url),
            None => "Telnyx".into(),
        };
        format!("{short} · {owner}")
    }

    fn is_same_model(&self, other: &Self) -> bool {
        self.id == other.id && self.base_url == other.base_url
    }
}

/// Whether two choices make the same call. Prices do not count.
pub fn same_choice(a: Option<&ModelChoice>, b: Option<&ModelChoice>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.is_same_model(b) && a.key == b.key,
        (None, None) => true,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Main,
    /// Takes over when the main model's provider is down.
    Backup,
}

impl Slot {
    pub const ALL: [Self; 2] = [Self::Main, Self::Backup];
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelDraft {
    pub main: Option<ModelChoice>,
    pub backup: Option<ModelChoice>,
}

impl ModelDraft {
    pub fn get(&self, slot: Slot) -> Option<&ModelChoice> {
        match slot {
            Slot::Main => self.main.as_ref(),
            Slot::Backup => self.backup.as_ref(),
        }
    }

    pub fn set(&mut self, slot: Slot, choice: Option<ModelChoice>) {
        match slot {
            Slot::Main => self.main = choice,
            Slot::Backup => self.backup = choice,
        }
    }

    pub fn changes_from(&self, before: &Self) -> Vec<Slot> {
        Slot::ALL
            .into_iter()
            .filter(|slot| !same_choice(before.get(*slot), self.get(*slot)))
            .collect()
    }
}

pub fn provider_name(base_url: &str) -> String {
    if let Some(provider) = Provider::at(base_url) {
        return provider.name().to_owned();
    }
    let host = Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    host.unwrap_or_else(|| base_url.to_owned())
}

/// Telnyx calls the endpoint from its own servers, so it must be public.
pub fn public_url_error(value: &str) -> Option<&'static str> {
    let Ok(url) = Url::parse(value) else {
        return Some("Enter a full URL, such as https://api.example.com/v1.");
    };
    if url.scheme() != "https" {
        return Some("Use https. The API key travels with every request.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Some("Leave the key out of the URL. pi asks for it next.");
    }
    let host = url.host_str().unwrap_or_default();
    let private_ip = host.parse::<Ipv4Addr>().is_ok_and(|ip| {
        ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified()
    });
    let local = host.starts_with("localhost") || host.ends_with(".local") || host.starts_with('[');
    (private_ip || local).then_some("Telnyx cannot reach this address. Use a public one.")
}

#[cfg(test)]
mod tests;
