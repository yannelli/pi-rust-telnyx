//! `/telnyx setup`, as a wizard and as dialogs.

use serde_json::{Value, json};

use super::pi::{Pi, configured};
use super::support::assistant_json;
use super::telnyx::{KEY, MockTelnyx, World, fail};
use crate::app::Environment;
use crate::config::{ApiKey, CallConfig, KeySource};

fn voices() -> Vec<Value> {
    ["u-clara Clara", "u-asher Asher"]
        .map(|voice| {
            let (id, name) = voice.split_once(' ').unwrap();
            json!({ "id": format!("Telnyx.Ultra.{id}"), "name": name, "provider": "telnyx", "language": "en" })
        })
        .into()
}

/// An account with a number in use, a free one, and an assistant with another job.
fn world() -> World {
    let mut desk = assistant_json();
    desk["id"] = json!("assistant-desk");
    desk["name"] = json!("Front desk");
    desk["instructions"] = json!("Answer for Acme.");
    desk["greeting"] = json!("Hi, Acme here.");
    desk["dynamic_variables"] = json!({ "office_hours": "9 to 5" });
    World {
        assistants: vec![desk],
        voices: voices(),
        ..World::default()
    }
}

/// A pi that knows only where Telnyx is.
async fn new_user(mode: &'static str, world: World) -> Pi {
    let telnyx = MockTelnyx::start(world).await;
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::config::Paths::new(dir.path());
    let config = CallConfig {
        base_url: telnyx.base_url.clone(),
        ..CallConfig::default()
    };
    config.save(&paths).unwrap();
    let mut pi = Pi::open(mode, telnyx, dir, Environment::default()).await;
    pi.seen.clear();
    pi
}

/// Walks from the welcome page to the list of assistants.
async fn to_the_agents(pi: &mut Pi) -> u64 {
    let id = pi.command("setup").await;
    pi.screen("Nothing changes in your Telnyx account").await;
    pi.press(&["enter"]).await;
    pi.screen("Paste your Telnyx API key.").await;
    pi.press(&[KEY, "enter"]).await;
    pi.screen("About you").await;
    pi.press(&["Ada", "tab", "+1 555 123 0000"]).await;
    pi.screen("✓ +1 555-123-0000").await;
    // The agent's name is filled in, so Enter moves on.
    pi.press(&["enter"]).await;
    pi.screen("Which Telnyx AI Assistant should make the calls?")
        .await;
    id
}

#[tokio::test(start_paused = true)]
async fn walks_from_welcome_to_a_saved_setup_and_a_test_call() {
    let mut pi = new_user("tui", world()).await;
    let id = to_the_agents(&mut pi).await;
    let screen = pi.screen("▸ Create a new voice agent").await;
    assert!(screen.contains("pi will update it"), "{screen}");
    assert!(screen.contains("●●●○○ 3/5"), "{screen}");
    pi.press(&["enter"]).await;
    // It starts on a number that nothing else uses.
    let screen = pi.screen("▸ +1 312-555-0101").await;
    assert!(screen.contains("on Main IVR"), "{screen}");
    assert_eq!(pi.telnyx.world().changes(), [""; 0]);
    pi.press(&["up", "enter"]).await;
    let screen = pi.screen("When you press enter, pi will:").await;
    for expected in [
        "You            Ada · +1 555-123-0000",
        "1. Create the voice agent \"pi-telnyx voice agent\"",
        "2. Limit incoming calls to one at a time",
        "3. Route +1 312-555-0100 to the voice agent",
        "It now goes to Main IVR.",
        "4. Save settings and the key (owner-only files)",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
    assert_eq!(pi.telnyx.world().changes(), [""; 0]);
    pi.press(&["enter"]).await;
    pi.screen("✓ Phone calls are ready.").await;
    assert_eq!(
        pi.telnyx.world().changes(),
        [
            "POST /ai/assistants",
            "PATCH /texml_applications/app-1",
            "PATCH /phone_numbers/n1",
        ]
    );
    {
        let created = &pi.telnyx.world().sent("POST", "/ai/assistants")[0];
        assert_eq!(created["voice_settings"]["voice"], "Telnyx.Ultra.u-clara");
        assert_eq!(
            created["dynamic_variables"]["call_greeting"],
            "Hi, this is Pi, an AI assistant. This line only makes outgoing calls."
        );
        let telephony = &created["telephony_settings"];
        assert_eq!(telephony["recording_settings"], json!({ "enabled": false }));
        assert_eq!(telephony["supports_unauthenticated_web_calls"], false);
        assert_eq!(telephony["time_limit_secs"], 600);
    }
    let config = CallConfig::load(&pi.paths).unwrap();
    assert_eq!(config.assistant_id.as_deref(), Some("assistant-new"));
    assert_eq!(config.from.as_deref(), Some("+13125550100"));
    assert_eq!(config.owner.number.as_deref(), Some("+15551230000"));
    let key = ApiKey::load(&pi.paths, None).unwrap().unwrap();
    assert_eq!(key.secret(), KEY);

    pi.press(&["enter"]).await;
    pi.result(id).await;
    assert_eq!(
        pi.notice().await,
        "Calling Ada (+1 555-123-0000). Pick up to meet Pi."
    );
}

#[tokio::test(start_paused = true)]
async fn a_retry_after_a_failure_never_creates_a_second_voice_agent() {
    let mut world = world();
    let mut failed = false;
    world.first = Some(Box::new(move |request| {
        let fails = !failed && request.path == "/phone_numbers/n2";
        failed |= fails;
        fails.then(|| fail(500, "server error"))?
    }));
    let mut pi = new_user("tui", world).await;
    to_the_agents(&mut pi).await;
    pi.press(&["enter"]).await;
    pi.screen("▸ +1 312-555-0101").await;
    pi.press(&["enter"]).await;
    pi.screen("Review").await;
    pi.press(&["enter"]).await;
    let screen = pi.screen("✕ Telnyx 500").await;
    assert!(
        screen.contains("✕ Route +1 312-555-0101 to the voice agent"),
        "{screen}"
    );
    assert!(screen.contains("enter retry"), "{screen}");
    assert_eq!(
        CallConfig::load(&pi.paths).unwrap().assistant_id,
        None,
        "nothing is saved yet"
    );
    pi.press(&["enter"]).await;
    pi.screen("Phone calls are ready.").await;
    assert_eq!(pi.telnyx.world().sent("POST", "/ai/assistants").len(), 1);
    let config = CallConfig::load(&pi.paths).unwrap();
    assert_eq!(config.assistant_id.as_deref(), Some("assistant-new"));
    assert_eq!(config.from.as_deref(), Some("+13125550101"));

    pi.press(&["v"]).await;
    pi.screen("pi-telnyx › Voice and sound").await;
}

#[tokio::test(start_paused = true)]
async fn asks_before_it_takes_over_an_assistant() {
    let mut pi = new_user("tui", world()).await;
    to_the_agents(&mut pi).await;
    pi.press(&["down", "enter"]).await;
    pi.screen("pi will replace the instructions and greeting of \"Front desk\"")
        .await;
    pi.press(&["enter"]).await;
    pi.screen("Caller ID").await;
    pi.press(&["enter"]).await;
    let screen = pi.screen("Let pi brief \"Front desk\" for each call").await;
    assert!(
        screen.contains("Its instructions and greeting become pi's call script."),
        "{screen}"
    );
    pi.press(&["enter"]).await;
    pi.screen("Phone calls are ready.").await;
    let world = pi.telnyx.world();
    let update = &world.sent("POST", "/ai/assistants/assistant-desk")[0];
    assert_eq!(update["instructions"], "{{call_instructions}}");
    assert_eq!(update["greeting"], "{{call_greeting}}");
    assert_eq!(update["dynamic_variables"]["office_hours"], "9 to 5");
    assert!(update.get("tools").is_none());
}

#[tokio::test(start_paused = true)]
async fn a_rejected_key_stays_on_the_key_step() {
    let mut world = world();
    world.first = Some(Box::new(|_| fail(401, "Authentication failed")));
    let mut pi = new_user("tui", world).await;
    pi.command("setup").await;
    pi.screen("enter start").await;
    pi.press(&["enter", "short", "enter"]).await;
    pi.screen("That looks too short for a Telnyx API key.")
        .await;
    assert!(pi.telnyx.world().requests.is_empty());
    pi.press(&["ctrl+u", KEY, "enter"]).await;
    let screen = pi.screen("✕ Telnyx rejected this key.").await;
    assert!(screen.contains("Connect Telnyx"), "{screen}");
}

#[tokio::test(start_paused = true)]
async fn uses_the_key_from_the_environment_and_does_not_save_it() {
    let telnyx = MockTelnyx::start(world()).await;
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::config::Paths::new(dir.path());
    let config = CallConfig {
        base_url: telnyx.base_url.clone(),
        ..configured()
    };
    config.save(&paths).unwrap();
    let environment = Environment {
        api_key: Some("KEY-from-env-1234".into()),
        reduced_motion: true,
    };
    let mut pi = Pi::open("tui", telnyx, dir, environment).await;
    pi.command("setup").await;
    pi.screen("enter start").await;
    pi.press(&["enter"]).await;
    pi.screen("Using TELNYX_API_KEY from your environment.")
        .await;
    pi.press(&["enter"]).await;
    pi.screen("About you").await;
    pi.press(&["enter", "enter"]).await;
    pi.screen("▸ +1 312-555-0100").await;
    pi.press(&["enter"]).await;
    pi.screen("the key stays in TELNYX_API_KEY").await;
    pi.press(&["enter"]).await;
    pi.screen("Phone calls are ready.").await;
    assert!(!pi.paths.keys.exists());
    let world = pi.telnyx.world();
    let mut keys = world.requests.iter().map(|r| r.authorization.as_deref());
    assert!(keys.all(|key| key == Some("Bearer KEY-from-env-1234")));
}

#[tokio::test(start_paused = true)]
async fn points_at_the_missing_field() {
    let mut pi = new_user("tui", world()).await;
    pi.command("setup").await;
    pi.screen("enter start").await;
    pi.press(&["enter", KEY, "enter"]).await;
    pi.screen("About you").await;
    pi.press(&["tab", "tab", "enter"]).await;
    let screen = pi.screen("✕ Enter your first name.").await;
    assert!(screen.contains("About you"), "{screen}");
}

#[tokio::test(start_paused = true)]
async fn leaves_without_a_change() {
    let mut pi = new_user("tui", world()).await;
    let id = pi.command("setup").await;
    pi.screen("esc close").await;
    pi.press(&["escape"]).await;
    pi.result(id).await;
    assert!(!pi.has_seen("ui.notify"));
    assert!(pi.telnyx.world().requests.is_empty());
}

#[tokio::test(start_paused = true)]
async fn moves_on_from_voices_that_telnyx_rejects() {
    let mut world = world();
    world.first = Some(Box::new(|request| {
        let voice = request.body.pointer("/voice_settings/voice")?.as_str()?;
        fail(400, &format!("Voice {voice} not found"))
    }));
    let mock = MockTelnyx::start(world).await;
    let created = |mock: &MockTelnyx| -> Vec<Option<String>> {
        let bodies = mock.world().sent("POST", "/ai/assistants");
        let voice = |body: &Value| Some(body.pointer("/voice_settings/voice")?.as_str()?.into());
        bodies.iter().map(voice).collect()
    };
    let script = crate::assistant::IncomingScript::new(&configured(), false, false);
    crate::setup::create_voice_agent(&mock.client(), &script, 10)
        .await
        .unwrap();
    assert_eq!(
        created(&mock),
        [
            Some("Telnyx.Ultra.u-clara".into()),
            Some("Telnyx.Ultra.u-asher".into()),
            None
        ]
    );

    // A key that cannot list voices gets the Telnyx default.
    let mut world = self::world();
    world.first = Some(Box::new(|request| {
        (request.path == "/text-to-speech/voices").then(|| fail(403, "Forbidden"))?
    }));
    let mock = MockTelnyx::start(world).await;
    crate::setup::create_voice_agent(&mock.client(), &script, 10)
        .await
        .unwrap();
    assert_eq!(created(&mock), [None]);

    // Any other rejection stops.
    let mut world = self::world();
    world.first = Some(Box::new(|request| {
        (request.method == "POST").then(|| fail(422, "Invalid model"))?
    }));
    let mock = MockTelnyx::start(world).await;
    let error = crate::setup::create_voice_agent(&mock.client(), &script, 10).await;
    assert!(error.unwrap_err().to_string().contains("Invalid model"));
    assert_eq!(created(&mock).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn rpc_clients_set_up_with_dialogs() {
    let mut pi = new_user("rpc", world()).await;
    pi.answers.extend([
        json!(KEY),
        json!("Ada"),
        json!("+1 555 123 0000"),
        json!(""),
        json!("Create a new voice agent (recommended)"),
        json!("+1 312-555-0101"),
        json!(true),
    ]);
    let id = pi.command("setup").await;
    assert_eq!(
        pi.notice().await,
        "Phone calls are ready. Pi calls from +1 312-555-0101. Run /telnyx test to try it."
    );
    pi.result(id).await;
    let key = pi.wait_for("ui.input").await;
    assert_eq!(key["secret"], true);
    let summary = pi.wait_for("ui.confirm").await;
    let summary = summary["message"].as_str().unwrap();
    assert!(summary.starts_with("• Create the voice agent"), "{summary}");
    let config = CallConfig::load(&pi.paths).unwrap();
    assert_eq!(config.agent_name, "Pi");
    assert_eq!(config.from.as_deref(), Some("+13125550101"));
    let saved = ApiKey::load(&pi.paths, None).unwrap().unwrap();
    assert_eq!(saved.source, KeySource::File);
}
