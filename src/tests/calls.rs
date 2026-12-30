//! `phone_call` from the agent's side.

use std::time::Duration;

use serde_json::{Value, json};

use super::pi::{Pi, configured};
use super::telnyx::{KEY, World, fail};
use crate::config::{CallConfig, ConfirmPolicy};
use crate::history::History;

fn brief() -> Value {
    json!({ "purpose": "the release", "tldr": "The build passed and is ready to ship." })
}

fn with(mut params: Value, more: Value) -> Value {
    let more = more.as_object().unwrap().clone();
    params.as_object_mut().unwrap().extend(more);
    params
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

/// A call that ended before pi looked at it.
fn finished_call() -> World {
    let mut world = World {
        ended: true,
        ..World::default()
    };
    world.says("assistant", "Ship on Friday. Right?");
    world.says("user", "Yes, ship it.");
    world
}

#[tokio::test(start_paused = true)]
async fn calls_the_owner_and_returns_the_transcript() {
    let mut pi = Pi::tui(finished_call()).await;
    let params = with(brief(), json!({ "questions": ["Ship on Friday?"] }));
    let result = pi.tool("phone_call", params).await.unwrap();

    let report = text(&result);
    assert!(
        report.starts_with("Call to Ada (+1 555-123-0000): completed. Length 0:42. It ended because the voice agent hung up."),
        "{report}"
    );
    assert!(report.contains("Questions:\n1. Ship on Friday?"));
    assert!(report.contains("Transcript:\nPi: Ship on Friday. Right?\nAda: Yes, ship it."));
    let details = &result["details"];
    assert_eq!(details["agentName"], "Pi");
    assert_eq!(details["purpose"], "the release");
    assert_eq!(details["record"]["callId"], "v3:call");
    assert_eq!(details["record"]["outcome"], "completed");
    assert_eq!(details["record"]["durationSecs"], 42);

    {
        let world = pi.telnyx.world();
        let dialed = &world.sent("POST", "/texml/ai_calls/app-1")[0];
        assert_eq!(dialed["From"], "+13125550100");
        assert_eq!(dialed["To"], "+15551230000");
        assert_eq!(dialed["AIAssistantId"], "assistant-1");
        assert_eq!(dialed["TimeLimit"], 600);
        assert_eq!(dialed["Timeout"], 30);
        assert_eq!(dialed["MachineDetection"], "Enable");
        assert_eq!(dialed["AsyncAmd"], true);
        assert_eq!(dialed["DetectionMode"], "Premium");
        let bearer = format!("Bearer {KEY}");
        let mut keys = world.requests.iter().map(|r| r.authorization.as_ref());
        assert!(keys.all(|key| key == Some(&bearer)));
    }
    let calls = History::new(&pi.paths).load().unwrap().calls;
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].purpose, "the release");
}

#[tokio::test(start_paused = true)]
async fn shows_progress_and_the_widget_while_the_call_runs() {
    let mut pi = Pi::tui(World::default()).await;
    let id = pi.call_tool("phone_call", brief()).await;
    let first = pi.wait_for("tool.update").await;
    assert_eq!(
        first["partial"]["content"][0]["text"],
        "Calling Ada (+1 555-123-0000) · 0:00"
    );
    let widget = pi.wait_for("ui.setWidget").await;
    assert_eq!(widget["key"], "telnyx-live");
    let line = pi_ext_sdk::style::strip(widget["lines"][0].as_str().unwrap());
    assert!(line.contains("CALLING 0:00  Ada · the release"), "{line}");

    pi.telnyx.world().says("user", "Sure.");
    loop {
        let update = pi.wait_for("tool.update").await;
        if update["partial"]["details"]["phase"] == "connected" {
            let shown = update["partial"]["content"][0]["text"].as_str().unwrap();
            assert!(shown.starts_with("On the call with Ada"), "{shown}");
            break;
        }
    }
    pi.telnyx.world().ended = true;
    pi.tool_result(id).await.unwrap();
    // The last call takes the widget with it.
    let gone = pi.wait_for("ui.setWidget").await;
    assert_eq!(gone["lines"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn a_background_call_returns_at_once_and_reports_as_a_message() {
    let mut pi = Pi::tui(World::default()).await;
    let params = with(brief(), json!({ "to": "grace", "background": true }));
    let result = pi.tool("phone_call", params).await.unwrap();
    assert_eq!(
        text(&result),
        "Calling Grace (+1 555-987-0000) now (call id v3:call). The transcript arrives as a message when the call ends. Keep working, and do not call them again meanwhile."
    );
    assert_eq!(result["details"]["background"], true);

    {
        let mut world = pi.telnyx.world();
        world.says("user", "Ship Friday.");
        world.ended = true;
    }
    let message = pi.wait_for("session.sendMessage").await;
    assert_eq!(message["customType"], "telnyx-call");
    assert_eq!(message["deliverAs"], "followUp");
    assert_eq!(message["triggerTurn"], true);
    assert_eq!(message["display"], true);
    assert!(
        message["content"]
            .as_str()
            .unwrap()
            .contains("Ship Friday.")
    );
    assert_eq!(message["details"]["record"]["outcome"], "completed");
    assert_eq!(pi.telnyx.world().sent("POST", "/ai_calls/app-1").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn esc_hangs_up_and_returns_what_was_said() {
    let mut world = World::default();
    world.says("user", "Hello?");
    let mut pi = Pi::tui(world).await;
    let id = pi.call_tool("phone_call", brief()).await;
    pi.until(|world| !world.sent("GET", "/messages").is_empty())
        .await;
    pi.cancel(id).await;
    let result = pi.tool_result(id).await.unwrap();
    assert!(text(&result).contains("stopped from pi before it finished."));
    assert!(text(&result).contains("Ada: Hello?"));
    assert_eq!(result["details"]["record"]["outcome"], "hung_up");
    assert_eq!(pi.telnyx.world().sent("POST", "/actions/hangup").len(), 1);
    assert!(!pi.has_seen("session.sendMessage"));
}

#[tokio::test(start_paused = true)]
async fn stopping_pi_while_it_prepares_a_call_does_not_dial() {
    let mut pi = Pi::tui(World::default()).await;
    let id = pi.call_tool("phone_call", brief()).await;
    pi.cancel(id).await;
    pi.tool_result(id).await.unwrap_err();
    pi.run_for(Duration::from_secs(5)).await;
    assert!(pi.telnyx.world().sent("POST", "/ai_calls/app-1").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_dial_on_its_way_is_hung_up_when_pi_stops() {
    let mut pi = Pi::tui(World::default()).await;
    let id = pi.call_tool("phone_call", brief()).await;
    pi.until(|world| !world.sent("POST", "/ai_calls/app-1").is_empty())
        .await;
    pi.cancel(id).await;
    let result = pi.tool_result(id).await.unwrap();
    assert_eq!(result["details"]["record"]["outcome"], "hung_up");
    assert_eq!(pi.telnyx.world().sent("POST", "/actions/hangup").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_dial_is_reported_and_never_repeated() {
    let world = World {
        first: Some(Box::new(|request| {
            (request.path.contains("ai_calls")).then(|| fail(500, "Server error"))?
        })),
        ..World::default()
    };
    let mut pi = Pi::tui(world).await;
    let error = pi.tool("phone_call", brief()).await.unwrap_err();
    assert!(
        error.starts_with(
            "Telnyx failed while placing the call to Ada (+1 555-123-0000): Telnyx 500"
        ),
        "{error}"
    );
    pi.run_for(Duration::from_secs(60)).await;
    assert_eq!(pi.telnyx.world().sent("POST", "/ai_calls/app-1").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_key_points_at_setup() {
    let world = World {
        first: Some(Box::new(|_| fail(401, "Authentication failed"))),
        ..World::default()
    };
    let mut pi = Pi::tui(world).await;
    let error = pi.tool("phone_call", brief()).await.unwrap_err();
    assert!(
        error.contains("Telnyx rejected the API key while placing the call to Ada"),
        "{error}"
    );
}

#[tokio::test(start_paused = true)]
async fn losing_track_of_a_call_says_where_its_transcript_is() {
    let world = World {
        first: Some(Box::new(|request| {
            (request.path == "/calls/v3:call").then(|| fail(403, "Forbidden"))?
        })),
        ..World::default()
    };
    let mut pi = Pi::tui(world).await;
    let error = pi.tool("phone_call", brief()).await.unwrap_err();
    let next = "run /telnyx setup. The call may still be running.";
    assert!(error.contains(next), "{error}");
    assert!(error.contains("(call id v3:call)"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_voice_agent_that_is_gone_is_not_dialed() {
    let world = World {
        assistants: Vec::new(),
        ..World::default()
    };
    let mut pi = Pi::tui(world).await;
    let error = pi.tool("phone_call", brief()).await.unwrap_err();
    assert!(
        error.ends_with("the voice agent no longer exists. Ask the user to run /telnyx setup."),
        "{error}"
    );
    assert_eq!(pi.telnyx.world().changes(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn says_what_setup_still_has_to_do() {
    let mut pi = Pi::start("print", World::default(), None).await;
    let error = pi.tool("phone_call", brief()).await.unwrap_err();
    assert_eq!(
        error,
        "Phone calls are not set up: missing an API key, a voice agent, a TeXML application, a caller ID number. Ask the user to run /telnyx setup."
    );
}

#[tokio::test(start_paused = true)]
async fn rejects_arguments_outside_the_schema() {
    let mut pi = Pi::tui(World::default()).await;
    for params in [
        json!({ "purpose": "x" }),
        with(brief(), json!({ "questions": vec!["Is it ok?"; 9] })),
        with(brief(), json!({ "background": "yes" })),
    ] {
        let error = pi.tool("phone_call", params).await.unwrap_err();
        assert!(error.starts_with("Invalid phone_call request"), "{error}");
    }
    assert!(pi.telnyx.world().requests.is_empty());
}

/// The greeting and the instructions of a call to Grace, and whether pi marked it as recorded.
async fn script(
    recording: Value,
    disclose_ai: bool,
    announce_recording: bool,
) -> (String, String, bool) {
    let mut world = finished_call();
    world.assistants[0]["telephony_settings"]["recording_settings"] = recording;
    let config = CallConfig {
        disclose_ai,
        announce_recording,
        ..configured()
    };
    let mut pi = Pi::start("print", world, Some(config)).await;
    let params = with(brief(), json!({ "to": "Grace" }));
    let result = pi.tool("phone_call", params).await.unwrap();
    let dialed = pi.telnyx.world().sent("POST", "/ai_calls/app-1").remove(0);
    let variable = |name: &str| {
        let variables = &dialed["AIAssistantDynamicVariables"];
        variables[name].as_str().unwrap().to_owned()
    };
    let recorded = result["details"]["record"]["recorded"] == true;
    (
        variable("call_greeting"),
        variable("call_instructions"),
        recorded,
    )
}

#[tokio::test(start_paused = true)]
async fn the_greeting_says_the_call_is_recorded_when_telnyx_will_record_it() {
    for recording in [Value::Null, json!({}), json!({ "enabled": true })] {
        let (greeting, _, recorded) = script(recording, true, true).await;
        assert_eq!(
            greeting,
            "Hi Grace, this is Pi, an AI assistant calling for Ada about the release. This call is recorded. Do you have a minute?"
        );
        assert!(recorded);
    }
    let (greeting, _, recorded) = script(json!({ "enabled": false }), true, true).await;
    assert!(!greeting.contains("recorded"));
    assert!(!recorded);
}

#[tokio::test(start_paused = true)]
async fn each_notice_can_be_off_but_direct_questions_get_an_honest_answer() {
    for (disclose_ai, announce_recording) in [(true, false), (false, true), (false, false)] {
        let on = json!({ "enabled": true });
        let (greeting, instructions, recorded) = script(on, disclose_ai, announce_recording).await;
        assert_eq!(greeting.contains("an AI assistant"), disclose_ai);
        assert_eq!(
            greeting.contains("This call is recorded."),
            announce_recording
        );
        assert!(recorded);
        assert!(instructions.contains("If they ask whether you are an AI, say yes."));
        assert!(instructions.contains("This call is recorded. If they ask, say so."));
    }
}

#[tokio::test(start_paused = true)]
async fn the_assistants_own_time_limit_follows_the_setting() {
    let mut world = finished_call();
    world.assistants[0]["telephony_settings"]["time_limit_secs"] = json!(1800);
    world.assistants[0]["telephony_settings"]["fallback_destination"] = Value::Null;
    let mut pi = Pi::tui(world).await;
    pi.tool("phone_call", brief()).await.unwrap();
    let update = pi.telnyx.world().sent("POST", "/ai/assistants/assistant-1");
    let telephony = &update[0]["telephony_settings"];
    assert_eq!(telephony["time_limit_secs"], 600);
    assert_eq!(telephony["default_texml_app_id"], "app-1");
    assert!(telephony.get("fallback_destination").is_none());

    // On an assistant with other jobs the limit only goes up, and a failure is a warning.
    let mut world = finished_call();
    world.assistants[0]["name"] = json!("Front desk");
    world.assistants[0]["telephony_settings"]["time_limit_secs"] = json!(120);
    world.first = Some(Box::new(|request| {
        (request.method == "POST" && request.path == "/ai/assistants/assistant-1")
            .then(|| fail(422, "No"))?
    }));
    let mut pi = Pi::tui(world).await;
    let result = pi.tool("phone_call", brief()).await.unwrap();
    assert!(
        text(&result).contains("Warning: Telnyx ends this call after 2 minutes: Telnyx 422"),
        "{}",
        text(&result)
    );
}

#[tokio::test(start_paused = true)]
async fn history_can_be_off() {
    let config = CallConfig {
        keep_history: false,
        confirm_calls: ConfirmPolicy::Never,
        ..configured()
    };
    let mut pi = Pi::start("print", finished_call(), Some(config)).await;
    let params = with(
        brief(),
        json!({ "to": "+15550001111", "callee_name": "Lin" }),
    );
    let result = pi.tool("phone_call", params).await.unwrap();
    assert!(text(&result).starts_with("Call to Lin (+1 555-000-1111): completed."));
    assert!(!pi.paths.state.exists());
}
