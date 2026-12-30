use serde_json::{Value, json};

use super::body::models_body;
use super::catalog::{read_provider_models, read_telnyx_models};
use super::*;
use crate::telnyx::AssistantModels;

const OPENROUTER: &str = "https://openrouter.ai/api/v1";

fn models(fields: Value) -> AssistantModels {
    let object = |key: &str| fields.get(key).and_then(Value::as_object).cloned();
    AssistantModels {
        model: crate::json::text(&fields, "model"),
        llm_api_key_ref: crate::json::text(&fields, "llm_api_key_ref"),
        external_llm: object("external_llm"),
        fallback_config: object("fallback_config"),
    }
}

fn on_telnyx(id: &str) -> ModelChoice {
    ModelChoice {
        id: id.into(),
        ..ModelChoice::default()
    }
}

fn external(id: &str, url: &str, key: ModelKey) -> ModelChoice {
    ModelChoice {
        id: id.into(),
        base_url: Some(url.into()),
        key,
        prices: None,
    }
}

fn body(before: Value, main: Option<ModelChoice>, backup: Option<ModelChoice>) -> Value {
    Value::Object(models_body(&models(before), &ModelDraft { main, backup }))
}

fn ids(models: &[Model]) -> Vec<&str> {
    models.iter().map(|model| model.id.as_str()).collect()
}

#[test]
fn puts_recommended_telnyx_models_first_and_drops_embeddings() {
    let prices = json!({ "prompt": "1.35", "cached_prompt": "0.27", "completion": "4.5", "unit": "1M_tokens" });
    let models = read_telnyx_models(&[
        json!({ "id": "openai/gpt-4o", "owned_by": "OpenAI", "task": "text-generation" }),
        json!({ "id": "thenlper/gte-large", "owned_by": "Telnyx", "task": "feature-extraction" }),
        json!({ "id": "zai-org/GLM-5.2", "owned_by": "Telnyx", "task": "text-generation" }),
        json!({ "id": "zai-org/GLM-5.3-Flash", "owned_by": "Telnyx", "recommended_for_assistants": true, "pricing": prices }),
    ]);
    assert_eq!(
        ids(&models),
        ["zai-org/GLM-5.3-Flash", "zai-org/GLM-5.2", "openai/gpt-4o"]
    );
    let expected = TokenPrices {
        prompt: 1.35,
        cached: 0.27,
        completion: 4.5,
    };
    assert_eq!(models[0].prices, Some(expected));
}

#[test]
fn keeps_provider_models_that_can_use_tools_with_prices_per_million_tokens() {
    let prices = json!({ "prompt": "0.000001", "completion": "0.000005" });
    let models = read_provider_models(
        &[
            json!({ "id": "anthropic/claude", "supported_parameters": ["tools"], "pricing": prices }),
            json!({ "id": "some/writer", "supported_parameters": ["temperature"] }),
            json!({ "id": "gpt-4o-transcribe" }),
        ],
        "OpenRouter",
    );
    assert_eq!(ids(&models), ["anthropic/claude"]);
    let prices = models[0].prices.unwrap();
    assert_eq!(
        [prices.prompt, prices.cached, prices.completion].map(f64::round),
        [1.0, 1.0, 5.0]
    );
}

#[test]
fn takes_only_public_https_endpoints() {
    assert_eq!(public_url_error(OPENROUTER), None);
    assert_eq!(public_url_error("https://172.32.0.1/v1"), None);
    for url in [
        "http://api.example.com/v1",
        "https://localhost/v1",
        "https://192.168.1.4/v1",
        "https://172.16.0.1/v1",
        "https://[::1]/v1",
        "https://printer.local/v1",
        "https://key@api.example.com/v1",
        "api.example.com",
    ] {
        assert!(public_url_error(url).is_some(), "{url}");
    }
}

#[test]
fn switches_to_a_custom_endpoint_and_clears_what_the_old_one_used() {
    let before = json!({ "model": "openai/gpt-4o", "llm_api_key_ref": "openai-key" });
    let choice = external("x/y", OPENROUTER, ModelKey::Stored("router".into()));
    assert_eq!(
        body(before, Some(choice), None),
        json!({
            "external_llm": { "model": "x/y", "base_url": OPENROUTER, "llm_api_key_ref": "router", "authentication_method": "token" },
            "llm_api_key_ref": null,
        })
    );
}

#[test]
fn switches_back_and_never_sends_one_providers_headers_to_another() {
    let before = json!({
        "model": "zai-org/GLM-5.2",
        "external_llm": { "model": "x/y", "base_url": OPENROUTER, "extra_headers": { "x-team": "a" }, "api_type": null },
    });
    assert_eq!(
        body(before.clone(), Some(on_telnyx("zai-org/GLM-5.2")), None),
        json!({ "model": "zai-org/GLM-5.2", "external_llm": null })
    );
    let renamed = external("x/z", OPENROUTER, ModelKey::None);
    assert_eq!(
        body(before.clone(), Some(renamed), None),
        json!({ "external_llm": { "model": "x/z", "base_url": OPENROUTER, "extra_headers": { "x-team": "a" } } })
    );
    let moved = external("x/z", "https://api.example.com/v1", ModelKey::None);
    let moved = body(before, Some(moved), None);
    assert_eq!(moved["external_llm"]["extra_headers"], Value::Null);
    assert_eq!(moved["external_llm"].as_object().unwrap().len(), 3);
}

#[test]
fn sets_and_removes_the_backup_without_touching_the_main_model() {
    let main = || Some(on_telnyx("zai-org/GLM-5.3-Flash"));
    let before = json!({ "model": "zai-org/GLM-5.3-Flash" });
    let backup = on_telnyx("zai-org/GLM-5.2");
    assert_eq!(
        body(before.clone(), main(), Some(backup)),
        json!({ "fallback_config": { "model": "zai-org/GLM-5.2" } })
    );
    assert_eq!(body(before, main(), None), json!({}));
    let with_backup = json!({ "model": "zai-org/GLM-5.3-Flash", "fallback_config": { "model": "zai-org/GLM-5.2" } });
    assert_eq!(
        body(with_backup, main(), None),
        json!({ "fallback_config": null })
    );
}

#[test]
fn reads_the_choices_back() {
    let draft = read_models(&models(json!({
        "model": "a/b",
        "external_llm": { "model": "x/y", "base_url": OPENROUTER, "llm_api_key_ref": "router" },
        "fallback_config": { "model": "a/b" },
    })));
    let main = draft.main.unwrap();
    assert_eq!(main.name(), "y · OpenRouter");
    assert_eq!(main.key, ModelKey::Stored("router".into()));
    assert_eq!(draft.backup.unwrap().name(), "b · Telnyx");
}

#[test]
fn a_pasted_key_stays_out_of_debug_output() {
    let choice = external(
        "x/y",
        OPENROUTER,
        ModelKey::New(NewKey::new("sk-or-secret")),
    );
    assert!(!format!("{choice:?}").contains("sk-or-secret"));
}

mod with_telnyx {
    use super::*;
    use crate::tests::support::assistant;
    use crate::tests::telnyx::{MockTelnyx, World, fail};

    #[tokio::test]
    async fn stores_one_pasted_key_under_a_free_name_and_uses_it_for_both_models() {
        let mock = MockTelnyx::start(World {
            keys: vec!["pi-telnyx-openrouter".into()],
            ..World::default()
        })
        .await;
        let key = || ModelKey::New(NewKey::new("sk-or-secret"));
        let draft = ModelDraft {
            main: Some(external("x/y", OPENROUTER, key())),
            backup: Some(external("x/z", OPENROUTER, key())),
        };
        let (draft, saved) = save_models(&mock.client(), &assistant(), draft).await;
        saved.unwrap();
        let world = mock.world();
        assert_eq!(
            world.sent("POST", "/integration_secrets"),
            [
                json!({ "identifier": "pi-telnyx-openrouter-2", "type": "bearer", "token": "sk-or-secret" })
            ]
        );
        let update = world.sent("POST", "/ai/assistants/assistant-1")[0].to_string();
        assert_eq!(update.matches("pi-telnyx-openrouter-2").count(), 2);
        assert!(!update.contains("sk-or-secret"));
        let stored = ModelKey::Stored("pi-telnyx-openrouter-2".into());
        assert_eq!(draft.main.unwrap().key, stored);
    }

    #[tokio::test]
    async fn a_retry_after_a_failed_save_does_not_store_the_key_twice() {
        let mut failed = false;
        let mock = MockTelnyx::start(World {
            first: Some(Box::new(move |request| {
                let fails = !failed && request.path.starts_with("/ai/assistants/");
                failed |= fails;
                fails.then(|| fail(503, "Service unavailable"))?
            })),
            ..World::default()
        })
        .await;
        let choice = external(
            "x/y",
            OPENROUTER,
            ModelKey::New(NewKey::new("sk-or-secret")),
        );
        let draft = ModelDraft {
            main: Some(choice),
            backup: None,
        };
        let (draft, saved) = save_models(&mock.client(), &assistant(), draft).await;
        saved.unwrap_err();
        let (_, saved) = save_models(&mock.client(), &assistant(), draft).await;
        saved.unwrap();
        assert_eq!(mock.world().sent("POST", "/integration_secrets").len(), 1);
    }

    #[tokio::test]
    async fn says_whose_key_was_rejected() {
        let mock = MockTelnyx::start(World {
            first: Some(Box::new(|_| fail(401, "No"))),
            ..World::default()
        })
        .await;
        let client = reqwest::Client::new();
        let key = NewKey::new("bad");
        let list = async |key| {
            let models = provider_models(&client, &mock.base_url, key).await;
            models.unwrap_err().to_string()
        };
        assert_eq!(list(Some(&key)).await, "127.0.0.1 rejected this key.");
        assert_eq!(
            list(None).await,
            "127.0.0.1 needs a key to list its models."
        );
    }
}
