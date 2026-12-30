//! `/telnyx incoming` and `/telnyx cost`

use serde_json::json;

use super::pi::{Pi, configured};
use super::telnyx::{World, fail};
use crate::config::CallConfig;

async fn open(page: &str, world: World, text: &str) -> Pi {
    let mut pi = Pi::tui(world).await;
    pi.command(page).await;
    pi.screen(text).await;
    pi
}

/// Two numbers of which one contains the other.
fn world() -> World {
    let mut world = World::default();
    let longer = json!({ "id": "n0", "phone_number": "+131255501001" });
    world.numbers.insert(0, longer);
    world
}

#[tokio::test(start_paused = true)]
async fn sends_only_what_changed_and_keeps_the_applications_other_fields() {
    let mut pi = open("incoming", world(), "▸ Calls at once").await;
    let screen = pi.screen("no limit").await;
    for expected in [
        "They never reach pi.",
        "Spam calls           not checked",
        "Every call ends after 10 minutes at most, or after 40 seconds of silence.",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
    pi.press(&["right"]).await;
    let screen = pi.screen("● 1 unsaved").await;
    assert!(screen.contains("Calls at once        1  ●"), "{screen}");
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;
    let world = pi.telnyx.world();
    assert_eq!(world.changes(), ["PATCH /texml_applications/app-1"]);
    let body = json!({
        "friendly_name": "ai-app", "voice_url": "https://api.telnyx.com/x",
        "inbound": { "sip_subdomain": "ada", "channel_limit": 1 },
    });
    assert_eq!(world.sent("PATCH", "/app-1"), [body]);
}

#[tokio::test(start_paused = true)]
async fn changes_screening_web_calls_and_the_script_for_callers() {
    let mut world = world();
    world.assistants[0]["dynamic_variables"] = json!({ "office": "9 to 5" });
    let mut pi = open("incoming", world, "▸ Calls at once").await;
    pi.press(&["down", "left", "down", "right", "down", "right"])
        .await;
    let screen = pi.screen("● 3 unsaved").await;
    assert!(screen.contains("turned away  ●"), "{screen}");
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;
    {
        let world = pi.telnyx.world();
        assert_eq!(
            world.sent("PATCH", "/phone_numbers/n1/voice"),
            [json!({ "inbound_call_screening": "reject_calls" })]
        );
        let update = &world.sent("POST", "/ai/assistants/assistant-1")[0];
        let web_calls = &update["telephony_settings"]["supports_unauthenticated_web_calls"];
        assert_eq!(web_calls, true);
        let variables = &update["dynamic_variables"];
        assert_eq!(variables["office"], "9 to 5");
        assert_eq!(
            variables["call_greeting"],
            "Hi, this is Pi, an AI assistant for Ada. This line only makes outgoing calls."
        );
    }
    assert!(CallConfig::load(&pi.paths).unwrap().say_owner);
}

#[tokio::test(start_paused = true)]
async fn shows_what_a_failed_save_left_behind() {
    let mut world = world();
    world.first = Some(Box::new(|request| {
        (request.method == "PATCH" && request.path.ends_with("/voice")).then(|| fail(422, "No"))?
    }));
    let mut pi = open("incoming", world, "▸ Calls at once").await;
    pi.press(&["right", "right", "down", "right", "s"]).await;
    pi.screen("Not saved: Telnyx 422").await;
    // The limit is on Telnyx now, and the screening is still to be saved.
    let screen = pi.screen("● 1 unsaved").await;
    assert!(
        screen.contains("Spam calls           labeled  ●"),
        "{screen}"
    );
    assert_eq!(pi.telnyx.world().app["inbound"]["channel_limit"], 2);
}

#[tokio::test(start_paused = true)]
async fn a_number_that_left_the_account_is_an_error() {
    let world = World {
        numbers: Vec::new(),
        ..World::default()
    };
    let text = "The caller ID number is no longer in your Telnyx account.";
    open("incoming", world, text).await;
}

fn with_prices() -> World {
    let prices = json!({ "prompt": "1.35", "cached_prompt": "0.27", "completion": "4.5", "unit": "1M_tokens" });
    World {
        models: vec![
            json!({ "id": "zai-org/GLM-5.3-Flash", "owned_by": "Telnyx", "pricing": prices }),
        ],
        ..World::default()
    }
}

#[tokio::test(start_paused = true)]
async fn breaks_the_cost_down_and_measures_the_reply_time() {
    let mut pi = open("cost", with_prices(), "Voice engine").await;
    let screen = pi.screen("A minute").await;
    for expected in [
        "Voice engine       $0.05          speech to text and Telnyx voices",
        "Model              $0.0065        at Telnyx's typical token use",
        "Phone network      $0.005         to most US numbers",
        "Noise cancelling   $0.003",
        "Voicemail check    $0.0065 a call",
        "A minute           about $0.07",
        "A 5-minute call    about $0.34",
        "Replies in about 1.1 s, 1.9 s at the slow end (1 call with these settings)",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
    pi.press(&["t"]).await;
    pi.screen("Test from this computer: model 0.0 s + voice 0.0 s.")
        .await;
    let world = pi.telnyx.world();
    let chat = &world.sent("POST", "/ai/openai/chat/completions")[0];
    assert_eq!(chat["model"], "zai-org/GLM-5.3-Flash");
    assert_eq!(chat["max_tokens"], 1);
}

#[tokio::test(start_paused = true)]
async fn names_what_the_total_leaves_out() {
    let mut world = with_prices();
    world.assistants[0]["external_llm"] =
        json!({ "model": "gpt", "base_url": "https://api.openai.com/v1" });
    let mut config = configured();
    config.owner.number = Some("+4915112345678".into());
    let mut pi = Pi::start("tui", world, Some(config)).await;
    pi.command("cost").await;
    let screen = pi.screen("OpenAI bills it and does not list prices").await;
    assert!(screen.contains("depends on the country"), "{screen}");
    pi.press(&["t"]).await;
    pi.screen("The test works with a model on Telnyx").await;
}

#[tokio::test(start_paused = true)]
async fn prices_that_cannot_be_read_can_be_tried_again() {
    let mut world = with_prices();
    world.first = Some(Box::new(|request| {
        (request.path.starts_with("/pricing/")).then(|| fail(500, "Server error"))?
    }));
    let mut pi = open("cost", world, "Telnyx 500").await;
    pi.telnyx.world().first = None;
    pi.press(&["enter"]).await;
    pi.screen("A minute").await;
}
