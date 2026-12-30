//! The start and the end of a session, and `/telnyx` outside the TUI.

use std::time::Duration;

use serde_json::{Value, json};

use super::pi::{Pi, configured};
use super::support::plain;
use super::telnyx::{MockTelnyx, World};
use crate::app::Environment;
use crate::config::CallConfig;
use crate::history::History;

fn background_call() -> Value {
    json!({ "purpose": "the release", "tldr": "The build passed.", "background": true })
}

#[tokio::test(start_paused = true)]
async fn a_new_user_gets_one_notice() {
    let mut pi = Pi::start("tui", World::default(), None).await;
    assert!(
        pi.notice()
            .await
            .starts_with("pi-telnyx is installed. pi can now call you")
    );
    assert!(History::new(&pi.paths).load().unwrap().welcomed);
    pi.event("session_start", json!({})).await;
    assert!(!pi.has_seen("ui.notify"));
    assert!(pi.telnyx.world().requests.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_start_with_a_finished_setup_asks_pi_for_nothing() {
    for mode in ["tui", "rpc", "print"] {
        let pi = Pi::start(mode, World::default(), Some(configured())).await;
        assert_eq!(pi.seen, [], "{mode}");
        assert!(pi.telnyx.world().requests.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_broken_settings_file_is_a_warning() {
    let telnyx = MockTelnyx::start(World::default()).await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("ext")).unwrap();
    std::fs::write(dir.path().join("ext/telnyx.json"), "{ nope").unwrap();
    let mut pi = Pi::open("tui", telnyx, dir, Environment::default()).await;
    let notice = pi.notice().await;
    assert!(notice.starts_with("pi-telnyx: "), "{notice}");
    assert!(notice.contains("is not valid JSON"), "{notice}");
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_session_leaves_background_calls_running() {
    let mut pi = Pi::tui(World::default()).await;
    pi.tool("phone_call", background_call()).await.unwrap();
    pi.wait_for("ui.setWidget").await;
    pi.event("session_shutdown", json!({})).await;
    assert_eq!(
        pi.notice().await,
        "Stopped following the call with Ada. Its transcript is in the Telnyx portal."
    );
    let widget = pi.wait_for("ui.setWidget").await;
    assert_eq!(widget["lines"], Value::Null);
    pi.run_for(Duration::from_secs(1)).await;
    let polls = pi.telnyx.world().requests.len();
    pi.run_for(Duration::from_secs(30)).await;
    assert_eq!(pi.telnyx.world().requests.len(), polls);
    assert!(pi.telnyx.world().sent("POST", "/actions/hangup").is_empty());
    assert!(!pi.has_seen("session.sendMessage"));
}

#[tokio::test(start_paused = true)]
async fn quitting_waits_for_a_hangup_in_progress() {
    let config = CallConfig {
        ask_pi: true,
        ..configured()
    };
    let mut world = World::default();
    world.asks("ask-1", "Which region?");
    let mut pi = Pi::start("tui", world, Some(config)).await;
    let params = json!({ "purpose": "the release", "tldr": "The build passed." });
    pi.tool("phone_call", params).await.unwrap();
    pi.event("agent_end", json!({ "aborted": true })).await;
    pi.event("session_shutdown", json!({})).await;
    let id = pi.request("shutdown", json!({})).await;
    pi.result(id).await;
    assert_eq!(pi.telnyx.world().sent("POST", "/actions/hangup").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn completes_subcommands() {
    let mut pi = Pi::tui(World::default()).await;
    let params = json!({ "name": "telnyx", "prefix": "se" });
    let id = pi.request("command.complete", params).await;
    let items = pi.result(id).await["result"].clone();
    let names: Vec<&Value> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["value"])
        .collect();
    assert_eq!(names, ["setup", "settings"]);
    let params = json!({ "name": "telnyx", "prefix": "nope" });
    let id = pi.request("command.complete", params).await;
    assert_eq!(pi.result(id).await["result"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_subcommand_lists_the_known_ones() {
    let mut pi = Pi::tui(World::default()).await;
    pi.command("dance now").await;
    assert_eq!(
        pi.notice().await,
        "Unknown subcommand \"dance\". Run /telnyx, or use setup, test, contacts, history, voice, model, incoming, cost, settings, hangup, status."
    );
}

#[tokio::test(start_paused = true)]
async fn status_is_text_for_rpc_clients() {
    let mut pi = Pi::start("rpc", World::default(), Some(configured())).await;
    pi.command("status").await;
    let status = pi.notice().await;
    let lines: Vec<&str> = status.lines().collect();
    assert!(lines[0].starts_with("Config: "));
    assert!(lines[1].starts_with("API key: ") && lines[1].ends_with("keys.json"));
    assert_eq!(
        lines[2..],
        [
            "Calls you: Ada +1 555-123-0000",
            "Calls from: +1 312-555-0100",
            "Contacts: Grace",
            "Confirm calls: unlisted · max 10 min · voicemail on",
            "Voice: Clara · noise cancelling · not recorded",
            "Ready. Voice agent assistant-1.",
        ]
    );

    pi.telnyx.world().assistants.clear();
    pi.command("").await;
    let status = pi.notice().await;
    assert!(
        status.ends_with("Not ready: The voice agent no longer exists in Telnyx. Run setup again.")
    );
}

#[tokio::test(start_paused = true)]
async fn the_test_call_tells_the_user_how_it_went() {
    let mut pi = Pi::start("rpc", World::default(), Some(configured())).await;
    let id = pi.command("test").await;
    pi.result(id).await;
    assert_eq!(
        pi.notice().await,
        "Calling Ada (+1 555-123-0000). Pick up to meet Pi."
    );
    let status = pi.wait_for("ui.setStatus").await;
    assert_eq!(status["key"], "telnyx-live");
    assert_eq!(status["text"], "Calling 0:00 Ada");
    {
        let mut world = pi.telnyx.world();
        world.says("user", "Loud and clear.");
        world.ended = true;
    }
    assert_eq!(pi.notice().await, "Call to Ada: completed (0:42)");
    while pi.wait_for("ui.setStatus").await["text"] != Value::Null {}
    assert!(!pi.has_seen("session.sendMessage"));
}

#[tokio::test(start_paused = true)]
async fn hangup_ends_a_background_call_and_reports_it_as_hung_up() {
    let mut pi = Pi::tui(World::default()).await;
    pi.command("hangup").await;
    assert_eq!(pi.notice().await, "No calls in progress.");

    pi.tool("phone_call", background_call()).await.unwrap();
    pi.command("hangup").await;
    assert_eq!(pi.notice().await, "Hanging up on Ada.");
    pi.telnyx.world().ended = true;
    let message = pi.wait_for("session.sendMessage").await;
    assert_eq!(message["details"]["record"]["outcome"], "hung_up");
    let calls = History::new(&pi.paths).load().unwrap().calls;
    assert_eq!(calls[0].record.outcome, Some(crate::call::Outcome::HungUp));
}

#[tokio::test(start_paused = true)]
async fn draws_the_rows_of_a_call() {
    let mut pi = Pi::tui(World::default()).await;
    let draw = async |pi: &mut Pi, method: &str, params: Value| {
        let id = pi.request(method, params).await;
        let answer = pi.result(id).await["result"]["lines"].clone();
        let lines: Vec<String> = serde_json::from_value(answer).unwrap();
        plain(&lines)
    };
    let args = json!({ "to": "Grace", "purpose": "staging", "questions": ["a?", "b?"] });
    let params = json!({ "toolName": "phone_call", "args": args, "width": 80 });
    let row = draw(&mut pi, "render.toolCall", params).await;
    assert_eq!(row, "phone_call → Grace · staging · 2 questions");

    let args = json!({ "message": "Ten minutes.", "call_id": "v3:call" });
    let params = json!({ "toolName": "phone_reply", "args": args, "width": 80 });
    let row = draw(&mut pi, "render.toolCall", params).await;
    assert_eq!(row, "phone_reply → \"Ten minutes.\"");

    let record = json!({
        "callId": "c", "to": "+15551230000", "toName": "Ada", "questions": [], "startedAt": "",
        "outcome": "completed", "durationSecs": 42,
        "transcript": [{ "speaker": "callee", "text": "Yes." }],
    });
    let details = json!({ "record": record, "agentName": "Pi" });
    let result = json!({ "content": [], "details": details });
    let params = json!({ "toolName": "phone_call", "result": result, "options": {}, "width": 80 });
    let row = draw(&mut pi, "render.toolResult", params).await;
    assert_eq!(
        row,
        "✓ Call completed · 0:42\nAda: Yes.\nctrl+o for the full transcript"
    );

    let message = json!({ "content": "text", "details": details });
    let params = json!({ "customType": "telnyx-call", "message": message, "options": { "expanded": true }, "width": 80 });
    let row = draw(&mut pi, "render.message", params).await;
    assert!(row.starts_with(" phone_call · background call\n ✓ Call completed · 0:42"));
    assert!(row.ends_with(" Transcript\n Ada: Yes."), "{row}");
}
