use std::time::Duration;

use serde_json::Value;

use super::{NewKey, provider_name};
use crate::error::{Error, Result};
use crate::json::{number, text};
use crate::telnyx::{Telnyx, describe_transport_error};

const PROVIDER_TIMEOUT: Duration = Duration::from_secs(15);

/// US dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TokenPrices {
    pub prompt: f64,
    pub cached: f64,
    pub completion: f64,
}

impl TokenPrices {
    /// `keys` are the fields for the prompt, cached prompt, and completion price.
    fn read(prices: &Value, keys: [&str; 3], scale: f64) -> Option<Self> {
        let price = |key: &str| number(prices.get(key)).map(|price| price * scale);
        let [prompt, cached, completion] = keys.map(price);
        let (prompt, completion) = (prompt?, completion?);
        (prompt >= 0.0 && completion >= 0.0).then(|| Self {
            prompt,
            cached: cached.unwrap_or(prompt),
            completion,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub id: String,
    /// Telnyx for models on its own GPUs, else the company behind the model.
    pub owner: String,
    pub recommended: bool,
    pub prices: Option<TokenPrices>,
}

impl Model {
    pub fn runs_on_telnyx(&self) -> bool {
        self.owner.eq_ignore_ascii_case("telnyx")
    }
}

/// The models of the account that can hold a conversation, Telnyx's recommendations first.
pub async fn telnyx_models(telnyx: &Telnyx) -> Result<Vec<Model>> {
    let body = telnyx.get("/ai/openai/models", &[]).await?;
    Ok(read_telnyx_models(items(&body)))
}

fn items(body: &Value) -> &[Value] {
    let items = body.get("data").and_then(Value::as_array);
    items.map_or(&[], Vec::as_slice)
}

pub(super) fn read_telnyx_models(items: &[Value]) -> Vec<Model> {
    let read = |item: &Value| {
        let talks = item
            .get("task")
            .is_none_or(|task| task == "text-generation");
        let pricing = item.get("pricing").unwrap_or(&Value::Null);
        let per_million = pricing.get("unit").is_none_or(|unit| unit == "1M_tokens");
        let keys = ["prompt", "cached_prompt", "completion"];
        talks.then_some(())?;
        Some(Model {
            id: text(item, "id")?,
            owner: text(item, "owned_by").unwrap_or_else(|| "Telnyx".into()),
            recommended: item.get("recommended_for_assistants") == Some(&Value::Bool(true)),
            prices: TokenPrices::read(pricing, keys, 1.0).filter(|_| per_million),
        })
    };
    let mut models: Vec<Model> = items.iter().filter_map(read).collect();
    models.sort_by_cached_key(|model| {
        (
            !model.recommended,
            model.owner != "Telnyx",
            model.id.to_lowercase(),
        )
    });
    models
}

/// The provider's own list, as OpenAI-compatible providers serve it. Some need a key for it.
pub async fn provider_models(
    client: &reqwest::Client,
    base_url: &str,
    key: Option<&NewKey>,
) -> Result<Vec<Model>> {
    #[cfg(test)]
    let _clock = crate::tests::support::hold_clock();
    let owner = provider_name(base_url);
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let mut request = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(PROVIDER_TIMEOUT);
    if let Some(key) = key {
        request = request.bearer_auth(key.secret());
    }
    let failed = |error| {
        let reason = describe_transport_error(error, PROVIDER_TIMEOUT);
        Error::unreachable(format!("Could not reach {owner}: {reason}"))
    };
    let response = request.send().await.map_err(failed)?;
    let status = response.status().as_u16();
    match (status, key) {
        (401 | 403, Some(_)) => {
            return Err(Error::new(format!("{owner} rejected this key.")));
        }
        (401 | 403, None) => {
            return Err(Error::new(format!(
                "{owner} needs a key to list its models."
            )));
        }
        _ if !response.status().is_success() => {
            return Err(Error::new(format!(
                "{owner} answered {status} for its model list."
            )));
        }
        _ => {}
    }
    let body: Value = response.json().await.map_err(failed)?;
    Ok(read_provider_models(items(&body), &owner))
}

/// The chat models of an OpenAI-compatible list. OpenRouter adds prices per token.
pub(super) fn read_provider_models(items: &[Value], owner: &str) -> Vec<Model> {
    let read = |item: &Value| {
        let id = text(item, "id")?;
        can_talk(&id, item).then_some(())?;
        let pricing = item.get("pricing").unwrap_or(&Value::Null);
        let keys = ["prompt", "input_cache_read", "completion"];
        Some(Model {
            id,
            owner: owner.to_owned(),
            recommended: false,
            prices: TokenPrices::read(pricing, keys, 1_000_000.0),
        })
    };
    let mut models: Vec<Model> = items.iter().filter_map(read).collect();
    models.sort_by_cached_key(|model| model.id.to_lowercase());
    models
}

const NOT_FOR_CHAT: [&str; 15] = [
    "embed",
    "whisper",
    "tts",
    "transcribe",
    "dall-e",
    "image",
    "audio",
    "realtime",
    "moderation",
    "sora",
    "search",
    "instruct",
    "davinci",
    "babbage",
    "codex",
];

/// The voice agent hangs up with a tool, so a model that is known to lack tools is left out.
fn can_talk(id: &str, item: &Value) -> bool {
    if let Some(Value::Array(supported)) = item.get("supported_parameters") {
        return supported.iter().any(|parameter| parameter == "tools");
    }
    let id = id.to_lowercase();
    !NOT_FOR_CHAT.iter().any(|word| id.contains(word))
}
