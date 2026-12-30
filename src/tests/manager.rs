//! `/telnyx` in the TUI: home, contacts, recent calls, and settings.

use serde_json::{Value, json};

use super::pi::{Pi, configured};
use super::support::record;
use super::telnyx::{World, fail};
use crate::call::{Outcome, Speaker, TranscriptLine};
use crate::config::CallConfig;
use crate::history::{CallEntry, History};

/// A finished call to Ada, as Recent calls keeps it.
fn entry(recorded: bool) -> CallEntry {
    let mut record = record("v3:call-1");
    record.outcome = Some(Outcome::Completed);
    record.duration_secs = Some(134);
    record.recorded = recorded;
    record.transcript = [
        (Speaker::Agent, "Hi Ada, it's Pi. Got a minute?"),
        (Speaker::Callee, "Sure. Ship it Friday."),
    ]
    .map(|(speaker, text)| TranscriptLine {
        speaker,
        text: text.into(),
        at: None,
    })
    .into();
    CallEntry {
        record,
        purpose: "the Friday release".into(),
    }
}

/// Opens `/telnyx <page>` and waits until it shows `text`.
async fn open(pi: &mut Pi, page: &str, text: &str) -> (u64, String) {
    let id = pi.command(page).await;
    let screen = pi.screen(text).await;
    (id, screen)
}

#[tokio::test(start_paused = true)]
async fn home_shows_a_checklist_and_starts_on_the_test_call() {
    let mut pi = Pi::tui(World::default()).await;
    let (id, screen) = open(&mut pi, "", "assistant-1").await;
    for expected in [
        "● ready",
        "✓ Voice agent    Pi · assistant-1",
        "✓ Calls from     +1 312-555-0100",
        "✓ Calls you      Ada · +1 555-123-0000",
        "✓ API key        saved in an owner-only file",
        "▸ Call me now",
        "Voice and sound  Clara · noise cancelling · not recorded",
        "Model            GLM-5.3-Flash · Telnyx",
        "Settings         asks before new numbers · 10 min max",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
    assert!(screen.lines().all(|line| line.chars().count() <= 92));
    pi.press(&["enter"]).await;
    pi.result(id).await;
    assert_eq!(pi.telnyx.world().sent("POST", "/ai_calls/app-1").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn home_leads_with_setup_when_pi_is_not_set_up() {
    let mut pi = Pi::start("tui", World::default(), None).await;
    let (_, screen) = open(&mut pi, "", "○ not set up").await;
    assert!(screen.contains("✕ Calls from     not set up"));
    assert!(screen.contains("▸ Set up phone calls"));
    assert!(!screen.contains("Voice and sound"));
    pi.press(&["enter"]).await;
    pi.screen("Pi calls you, gives you a TLDR").await;
}

#[tokio::test(start_paused = true)]
async fn home_reports_a_voice_agent_that_no_longer_works() {
    type Break = fn(&mut World);
    let problems: [(Break, &str); 4] = [
        (
            |world| world.assistants.clear(),
            "The voice agent no longer exists in Telnyx.",
        ),
        (
            |world| world.assistants[0]["instructions"] = json!("Answer for Acme."),
            "The voice agent's script was changed in Telnyx.",
        ),
        (
            |world| world.assistants[0]["telephony_settings"] = json!({}),
            "The voice agent has no phone line.",
        ),
        (
            |world| world.first = Some(Box::new(|_| fail(401, "No"))),
            "Telnyx rejected the saved API key. Run setup again.",
        ),
    ];
    for (break_it, problem) in problems {
        let mut world = World::default();
        break_it(&mut world);
        let mut pi = Pi::tui(world).await;
        let (_, screen) = open(&mut pi, "", problem).await;
        assert!(screen.contains("✕ needs attention"), "{screen}");
        assert!(screen.contains("✕ Voice agent"), "{screen}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_live_call_can_be_hung_up_from_home() {
    let mut pi = Pi::tui(World::default()).await;
    let params = json!({ "to": "Grace", "purpose": "staging reset", "tldr": "Staging needs a reset.", "background": true });
    pi.tool("phone_call", params).await.unwrap();
    let (id, _) = open(&mut pi, "", "● LIVE").await;
    pi.press(&["up"]).await;
    let screen = pi.screen("▸ Hang up on Grace").await;
    assert!(screen.contains("Grace · staging reset"), "{screen}");
    pi.press(&["enter"]).await;
    assert_eq!(pi.notice().await, "Hanging up.");
    pi.telnyx.world().ended = true;
    // The manager is open again, and the call leaves it.
    let screen = pi.screen_without("LIVE").await;
    assert!(screen.contains("▸ Call me now"), "{screen}");
    pi.press(&["escape"]).await;
    pi.result(id).await;
}

#[tokio::test(start_paused = true)]
async fn escape_goes_back_and_then_closes() {
    let mut pi = Pi::tui(World::default()).await;
    let (id, _) = open(&mut pi, "contacts", "pi-telnyx › Contacts").await;
    pi.press(&["escape"]).await;
    pi.screen("Call me now").await;
    pi.press(&["escape"]).await;
    assert_eq!(pi.result(id).await["result"], Value::Null);
    assert!(!pi.panel_is_open());
}

#[tokio::test(start_paused = true)]
async fn adds_edits_and_deletes_contacts() {
    let mut pi = Pi::tui(World::default()).await;
    let (_, screen) = open(&mut pi, "contacts", "Grace").await;
    assert!(screen.contains("+1 555-987-0000"));
    assert!(screen.contains("pi calls these people without asking you first."));
    pi.press(&["enter"]).await;
    pi.screen("New contact").await;
    pi.press(&["Lin", "tab", "+44 20 7123 4567"]).await;
    pi.screen("✓ +442071234567").await;
    pi.press(&["enter"]).await;
    let screen = pi.screen("Saved Lin.").await;
    assert!(screen.contains("+442071234567"), "{screen}");
    let contacts = |pi: &Pi| CallConfig::load(&pi.paths).unwrap().contacts;
    assert_eq!(contacts(&pi).get("Lin"), Some("+442071234567"));

    // The cursor is on "Add a contact", and Grace comes first.
    pi.press(&["down", "enter"]).await;
    pi.screen("Edit Grace").await;
    pi.press(&[" H", "enter"]).await;
    pi.screen("Saved Grace H.").await;
    assert_eq!(contacts(&pi).get("Grace H"), Some("+15559870000"));
    assert_eq!(contacts(&pi).get("Grace"), None);

    pi.press(&["down", "d"]).await;
    let screen = pi.screen("again to delete").await;
    assert!(!screen.contains("Deleted"));
    pi.press(&["d"]).await;
    pi.screen("Deleted").await;
    assert_eq!(contacts(&pi).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_contact_cannot_have_a_name_that_means_someone_else() {
    let mut pi = Pi::tui(World::default()).await;
    open(&mut pi, "contacts", "Grace").await;
    pi.press(&["a", "me", "tab", "+15550001111", "enter"]).await;
    pi.screen("✕ \"me\" means you. Pick another name.").await;
    pi.press(&["ctrl+u", "GRACE", "enter"]).await;
    pi.screen("✕ Grace is already a contact.").await;
    let config = CallConfig::load(&pi.paths).unwrap();
    assert_eq!(config.contacts.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn opens_a_transcript_from_recent_calls() {
    let mut pi = Pi::tui(World::default()).await;
    let history = History::new(&pi.paths);
    history.remember(entry(false)).unwrap();
    let (_, screen) = open(&mut pi, "history", "2:14 · the Friday release").await;
    assert!(screen.contains("answered"));
    pi.press(&["enter"]).await;
    let screen = pi.screen("pi-telnyx › Ada Lovelace").await;
    for expected in [
        "1. Ship on Friday?",
        "Pi   Hi Ada, it's Pi. Got a minute?",
        "Ada  Sure. Ship it Friday.",
        "call v3:call-1",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
    assert!(!screen.contains("recording"), "nothing to play");
    pi.press(&["escape"]).await;
    pi.screen("pi-telnyx › Recent calls").await;
    pi.press(&["c"]).await;
    pi.screen("Press c again to delete all recent calls.").await;
    pi.press(&["c"]).await;
    let screen = pi.screen("Deleted recent calls.").await;
    assert!(screen.contains("No calls yet."));
    assert!(history.load().unwrap().calls.is_empty());
}

#[tokio::test(start_paused = true)]
async fn plays_a_recording_and_deletes_it_on_the_second_press() {
    let mut pi = Pi::tui(World::default()).await;
    let url = format!("{}/files/audio.mp3?token=secret", pi.telnyx.base_url);
    pi.telnyx.world().recordings = vec![json!({ "id": "r1", "download_urls": { "mp3": url } })];
    History::new(&pi.paths).remember(entry(true)).unwrap();
    open(&mut pi, "history", "answered").await;
    pi.press(&["enter"]).await;
    pi.screen("p play recording · x delete recording").await;

    // `which afplay` fails, `which ffplay` works, then the player runs.
    let output = |code: i32| json!({ "stdout": "", "stderr": "", "code": code, "killed": false });
    pi.answers.extend([output(1), output(0), output(0)]);
    pi.press(&["p"]).await;
    pi.screen("p stop").await;
    pi.screen("p play recording").await;
    let runs: Vec<Value> = pi
        .seen
        .extract_if(.., |(method, _)| method == "exec")
        .map(|(_, params)| params)
        .collect();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[2]["command"], "ffplay");
    let file = runs[2]["args"].as_array().unwrap().last().unwrap();
    let file = std::path::Path::new(file.as_str().unwrap());
    assert!(file.ends_with("audio.mp3"));
    assert!(!file.exists(), "the file is gone after playing");
    {
        let world = pi.telnyx.world();
        let mut downloads = world.requests.iter();
        let download = downloads.find(|r| r.path == "/files/audio.mp3").unwrap();
        assert_eq!(download.authorization, None);
    }

    let deletes = |pi: &Pi| pi.telnyx.world().sent("DELETE", "/recordings/r1").len();
    pi.press(&["x"]).await;
    pi.screen("Press x again to delete the recording").await;
    // Any other key takes the question back, and so does time.
    pi.press(&["down"]).await;
    pi.screen_without("Press x again").await;
    pi.press(&["x"]).await;
    pi.screen("Press x again").await;
    pi.screen_without("Press x again").await;
    assert_eq!(deletes(&pi), 0);
    pi.press(&["x"]).await;
    pi.screen("Press x again").await;
    pi.press(&["x"]).await;
    pi.screen("Deleted the recording.").await;
    assert_eq!(deletes(&pi), 1);
}

#[tokio::test(start_paused = true)]
async fn stopping_a_recording_stops_the_player() {
    let mut pi = Pi::tui(World::default()).await;
    History::new(&pi.paths).remember(entry(true)).unwrap();
    open(&mut pi, "history", "answered").await;
    pi.press(&["enter"]).await;
    pi.screen("p play recording").await;
    pi.press(&["p"]).await;
    pi.screen("Telnyx has no recording of this call yet.").await;
}

#[tokio::test(start_paused = true)]
async fn each_setting_saves_at_once() {
    let mut pi = Pi::tui(World::default()).await;
    let load = |pi: &Pi| CallConfig::load(&pi.paths).unwrap();
    open(&mut pi, "settings", "▸ Ask before calling").await;
    pi.press(&["right"]).await;
    pi.screen("asks before every call").await;
    assert_eq!(load(&pi).confirm_calls.as_str(), "always");
    pi.press(&["down", "left"]).await;
    let screen = pi.screen("5 min").await;
    assert!(screen.contains("Telnyx ends a call at this length."));
    assert_eq!(load(&pi).max_minutes, 5);
    pi.press(&["up", "right"]).await;
    let screen = pi.screen("never asks").await;
    assert!(screen.contains("careful"), "{screen}");

    pi.press(&["up", "enter"]).await;
    pi.screen("Voice agent's name").await;
    pi.press(&["ctrl+u", "enter"]).await;
    pi.screen("✕ Enter a name.").await;
    pi.press(&["Juno", "enter"]).await;
    pi.screen("Saved. The voice agent is now Juno.").await;
    assert_eq!(load(&pi).agent_name, "Juno");
}

#[tokio::test(start_paused = true)]
async fn asking_pi_offers_the_reply_tool_only_while_it_is_on() {
    let mut pi = Pi::tui(World::default()).await;
    open(&mut pi, "settings", "▸ Ask before calling").await;
    pi.press(&["up", "up", "right"]).await;
    pi.screen("Ask pi during calls  on").await;
    assert_eq!(pi.wait_for("register.tool").await["name"], "phone_reply");
    pi.press(&["right"]).await;
    let active = pi.wait_for("tools.setActive").await;
    assert_eq!(active["names"], json!(["phone_call"]));
    pi.press(&["right"]).await;
    let active = pi.wait_for("tools.setActive").await;
    assert_eq!(active["names"], json!(["phone_call", "phone_reply"]));
}

/// Turns both greeting notices off and closes the manager.
async fn turn_notices_off(pi: &mut Pi) {
    let (id, _) = open(pi, "settings", "▸ Ask before calling").await;
    pi.press(&["down", "down", "down", "down", "enter"]).await;
    pi.screen("▸ AI disclosure        off").await;
    pi.press(&["down", "left"]).await;
    pi.screen("▸ Recording notice     off").await;
    let changes = pi.telnyx.world().changes();
    assert_eq!(changes, [""; 0], "nothing before the manager closes");
    pi.press(&["escape", "escape"]).await;
    pi.result(id).await;
}

fn with_greeting() -> World {
    let mut world = World::default();
    world.assistants[0]["dynamic_variables"] = json!({
        "office": "9 to 5", "call_instructions": "Keep this.",
        "call_greeting": "Hi, this is Pi, an AI assistant. This call is recorded.",
    });
    world
}

#[tokio::test(start_paused = true)]
async fn both_notices_change_the_incoming_greeting_in_one_update() {
    let mut pi = Pi::tui(with_greeting()).await;
    turn_notices_off(&mut pi).await;
    let update = json!({ "dynamic_variables": {
        "office": "9 to 5", "call_instructions": "Keep this.",
        "call_greeting": "Hi, this is Pi. This line only makes outgoing calls.",
    } });
    let sent = pi.telnyx.world().sent("POST", "/ai/assistants/assistant-1");
    assert_eq!(sent, [update]);
    assert!(!pi.has_seen("ui.notify"));
}

#[tokio::test(start_paused = true)]
async fn a_failed_greeting_update_keeps_the_settings_and_says_so() {
    let mut world = with_greeting();
    world.first = Some(Box::new(|request| {
        (request.method == "POST").then(|| fail(422, "No"))?
    }));
    let mut pi = Pi::tui(world).await;
    turn_notices_off(&mut pi).await;
    let notice = pi.notice().await;
    assert!(
        notice.starts_with("Saved locally. Incoming greeting not updated: Telnyx 422"),
        "{notice}"
    );
    let config = CallConfig::load(&pi.paths).unwrap();
    assert!(!config.disclose_ai && !config.announce_recording);
}

#[tokio::test(start_paused = true)]
async fn every_page_fits_narrow_terminals() {
    let pages = [
        "contacts", "history", "voice", "model", "incoming", "cost", "settings",
    ];
    for page in pages {
        let mut pi = Pi::start("tui", World::default(), Some(configured())).await;
        History::new(&pi.paths).remember(entry(true)).unwrap();
        pi.command(page).await;
        pi.screen("esc").await;
        for width in [40, 60, 100] {
            pi.resize(width).await;
            pi.run_for(std::time::Duration::from_millis(100)).await;
            let widest = pi.widest();
            assert_eq!(widest, width.min(92), "{page} at {width}");
        }
    }
}
