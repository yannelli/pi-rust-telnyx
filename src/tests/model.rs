//! `/telnyx model`

use serde_json::{Value, json};

use super::pi::Pi;
use super::telnyx::World;

const OPENROUTER: &str = "https://openrouter.ai/api/v1";

fn world() -> World {
    let prices = json!({ "prompt": "1.35", "cached_prompt": "0.27", "completion": "4.5", "unit": "1M_tokens" });
    World {
        models: vec![
            json!({ "id": "openai/gpt-4o", "owned_by": "OpenAI", "task": "text-generation" }),
            json!({ "id": "zai-org/GLM-5.2", "owned_by": "Telnyx", "task": "text-generation" }),
            json!({ "id": "zai-org/GLM-5.3-Flash", "owned_by": "Telnyx", "recommended_for_assistants": true, "pricing": prices }),
        ],
        keys: vec!["my-openai".into()],
        ..World::default()
    }
}

async fn open(world: World) -> Pi {
    let mut pi = Pi::tui(world).await;
    pi.command("model").await;
    pi.screen("▸ Main model").await;
    pi
}

fn saves(pi: &Pi) -> Vec<Value> {
    pi.telnyx.world().sent("POST", "/ai/assistants/assistant-1")
}

#[tokio::test(start_paused = true)]
async fn picks_a_telnyx_model_and_shows_the_cost_before_saving() {
    let mut pi = open(world()).await;
    let screen = pi.screen("About $").await;
    assert!(screen.contains("GLM-5.3-Flash · Telnyx"), "{screen}");
    assert!(
        screen.contains("About $0.07 a minute · $0.34 for 5 minutes"),
        "{screen}"
    );
    pi.press(&["enter"]).await;
    let screen = pi.screen("6 of 6").await;
    for expected in [
        "With your own key",
        "OpenRouter             https://openrouter.ai/api/v1",
        "▸ zai-org/GLM-5.3-Flash",
        "$1.35 in · $4.50 out per 1M tokens  recommended",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
    pi.press(&["down", "enter"]).await;
    pi.screen("GLM-5.2 · Telnyx  ●").await;
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;
    assert_eq!(saves(&pi), [json!({ "model": "zai-org/GLM-5.2" })]);
}

#[tokio::test(start_paused = true)]
async fn a_model_of_another_company_needs_its_key() {
    let mut pi = open(world()).await;
    pi.press(&["enter"]).await;
    pi.screen("6 of 6").await;
    pi.press(&["gpt", "enter"]).await;
    pi.screen("pi-telnyx › OpenAI key").await;
    pi.screen("my-openai").await;
    pi.press(&["down", "down", "enter"]).await;
    pi.screen("gpt-4o · Telnyx  ●").await;
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;
    let body = json!({ "model": "openai/gpt-4o", "llm_api_key_ref": "my-openai" });
    assert_eq!(saves(&pi), [body]);
}

/// The models come from a provider that this mock plays, under a URL that Telnyx could reach.
#[tokio::test(start_paused = true)]
async fn a_pasted_key_is_stored_on_telnyx_and_never_shown() {
    let mut pi = open(world()).await;
    pi.press(&["down", "enter"]).await;
    pi.screen("6 of 6").await;
    pi.press(&["Another", "enter"]).await;
    pi.screen("Base URL").await;
    pi.press(&["http://localhost/v1", "enter"]).await;
    pi.screen("Use https. The API key travels with every request.")
        .await;
    // Nothing answers at this address, so the list fails and the id is typed.
    pi.press(&["ctrl+u", "https://models.invalid/v1/", "enter"])
        .await;
    pi.screen("Stored in Telnyx").await;
    pi.press(&["enter"]).await;
    pi.screen("Paste the whole key.").await;
    pi.press(&["sk-or-0123456789"]).await;
    let screen = pi.screen("•••").await;
    assert!(!screen.contains("sk-or"), "{screen}");
    pi.press(&["enter"]).await;
    pi.screen("models.invalid model").await;
    pi.screen("You can still type the model's id.").await;
    pi.press(&["x/fast"]).await;
    pi.screen("▸ Use \"x/fast\"").await;
    pi.press(&["enter"]).await;
    pi.screen("fast · models.invalid  ●").await;
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;

    let world = pi.telnyx.world();
    assert_eq!(
        world.sent("POST", "/integration_secrets"),
        [
            json!({ "identifier": "pi-telnyx-models-invalid", "type": "bearer", "token": "sk-or-0123456789" })
        ]
    );
    let body = json!({ "fallback_config": { "external_llm": {
        "model": "x/fast", "base_url": "https://models.invalid/v1",
        "llm_api_key_ref": "pi-telnyx-models-invalid", "authentication_method": "token",
    } } });
    assert_eq!(world.sent("POST", "/ai/assistants/assistant-1"), [body]);
}

#[tokio::test(start_paused = true)]
async fn starts_on_the_key_the_model_already_uses_and_removes_a_backup() {
    let mut world = world();
    world.keys = vec!["another".into(), "my-openai".into()];
    world.assistants[0]["external_llm"] =
        json!({ "model": "x/fast", "base_url": OPENROUTER, "llm_api_key_ref": "my-openai" });
    world.assistants[0]["fallback_config"] = json!({ "model": "zai-org/GLM-5.2" });
    let mut pi = open(world).await;
    let screen = pi.screen("fast · OpenRouter").await;
    assert!(screen.contains("GLM-5.2 · Telnyx"), "{screen}");
    pi.press(&["enter"]).await;
    pi.screen("6 of 6").await;
    pi.press(&["enter", "enter"]).await;
    pi.screen("▸ my-openai").await;
    pi.press(&["escape", "escape", "escape", "down", "x"]).await;
    pi.screen("Backup model  none  ●").await;
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;
    assert_eq!(saves(&pi), [json!({ "fallback_config": null })]);
}

#[tokio::test(start_paused = true)]
async fn says_so_when_telnyx_keeps_the_old_model() {
    let mut world = world();
    world.first = Some(Box::new(|request| {
        let keeps = request.method == "POST" && request.path.starts_with("/ai/assistants/");
        keeps.then(|| super::telnyx::ok(super::support::assistant_json()))?
    }));
    let mut pi = open(world).await;
    pi.press(&["enter"]).await;
    pi.screen("6 of 6").await;
    pi.press(&["down", "enter", "s"]).await;
    let screen = pi
        .screen("Not saved: Telnyx kept the old main model.")
        .await;
    assert!(screen.contains("● 1 unsaved"), "{screen}");
}
