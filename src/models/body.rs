//! Model choices to and from the fields of an assistant.

use serde_json::{Value, json};

use super::{ModelChoice, ModelDraft, ModelKey, same_choice};
use crate::json::{Object, set_object, text, without_nulls};
use crate::telnyx::AssistantModels;

pub fn read_models(models: &AssistantModels) -> ModelDraft {
    let backup = models.fallback_config.clone().map(Value::Object);
    ModelDraft {
        main: read_choice(
            models.external_llm.as_ref(),
            models.model.clone(),
            models.llm_api_key_ref.clone(),
        ),
        backup: backup.and_then(|backup| {
            let external = set_object(&backup, "external_llm");
            let key = text(&backup, "llm_api_key_ref");
            read_choice(external.as_ref(), text(&backup, "model"), key)
        }),
    }
}

fn read_choice(
    external: Option<&Object>,
    model: Option<String>,
    key: Option<String>,
) -> Option<ModelChoice> {
    let stored = |name: Option<String>| name.map_or(ModelKey::None, ModelKey::Stored);
    if let Some(external) = external {
        let external = Value::Object(external.clone());
        if let (Some(id), Some(base_url)) = (text(&external, "model"), text(&external, "base_url"))
        {
            return Some(ModelChoice {
                id,
                base_url: Some(base_url),
                key: stored(text(&external, "llm_api_key_ref")),
                prices: None,
            });
        }
    }
    Some(ModelChoice {
        id: model?,
        base_url: None,
        key: stored(key),
        prices: None,
    })
}

/// Only the changed model fields. Null clears a field, since Telnyx keeps the value of a field that
/// is left out.
pub(super) fn models_body(before: &AssistantModels, draft: &ModelDraft) -> Object {
    let stored = read_models(before);
    let mut body = Object::new();
    if let Some(main) = &draft.main
        && !same_choice(stored.main.as_ref(), Some(main))
    {
        body = choice_body(main, before.external_llm.as_ref());
        if main.base_url.is_some() {
            if before.llm_api_key_ref.is_some() {
                body.insert("llm_api_key_ref".into(), Value::Null);
            }
        } else {
            if before.external_llm.is_some() {
                body.insert("external_llm".into(), Value::Null);
            }
            if before.llm_api_key_ref.is_some() && main.key == ModelKey::None {
                body.insert("llm_api_key_ref".into(), Value::Null);
            }
        }
    }
    if !same_choice(stored.backup.as_ref(), draft.backup.as_ref()) {
        let backup = draft.backup.as_ref().map(|backup| {
            let before = before.fallback_config.clone().map(Value::Object);
            let external = before.and_then(|before| set_object(&before, "external_llm"));
            choice_body(backup, external.as_ref())
        });
        body.insert("fallback_config".into(), json!(backup));
    }
    body
}

fn choice_body(choice: &ModelChoice, before: Option<&Object>) -> Object {
    let key = match &choice.key {
        ModelKey::Stored(name) => Some(name),
        ModelKey::None | ModelKey::New(_) => None,
    };
    let mut body = Object::new();
    let Some(base_url) = &choice.base_url else {
        body.insert("model".into(), json!(choice.id));
        if let Some(key) = key {
            body.insert("llm_api_key_ref".into(), json!(key));
        }
        return body;
    };
    let same_endpoint = |stored: &&Object| stored.get("base_url") == Some(&json!(base_url));
    // Headers and other options belong to one endpoint, so they stay only while the endpoint does.
    let mut external = before
        .filter(same_endpoint)
        .map(without_nulls)
        .unwrap_or_default();
    external.remove("llm_api_key_ref");
    let had_headers = before
        .and_then(|stored| stored.get("extra_headers"))
        .is_some_and(|headers| !headers.is_null());
    if had_headers && external.is_empty() {
        // Telnyx keeps headers that are left out, and the next provider must not get them.
        external.insert("extra_headers".into(), Value::Null);
    }
    external.insert("model".into(), json!(choice.id));
    external.insert("base_url".into(), json!(base_url));
    if let Some(key) = key {
        external.insert("llm_api_key_ref".into(), json!(key));
        external.insert("authentication_method".into(), json!("token"));
    }
    body.insert("external_llm".into(), Value::Object(external));
    body
}
