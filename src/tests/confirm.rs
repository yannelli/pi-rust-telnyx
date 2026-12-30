//! Who pi may call without asking.

use serde_json::{Value, json};

use super::pi::{Pi, configured};
use super::telnyx::World;
use crate::config::{CallConfig, ConfirmPolicy};

fn stranger() -> Value {
    json!({
        "to": "+15551230111",
        "purpose": "the release",
        "tldr": "The release is ready to ship.",
        "callee_name": "Lin",
    })
}

fn ended() -> World {
    World {
        ended: true,
        ..World::default()
    }
}

fn dials(pi: &Pi) -> usize {
    pi.telnyx.world().sent("POST", "/ai_calls/app-1").len()
}

#[tokio::test(start_paused = true)]
async fn an_unlisted_number_waits_for_the_user() {
    let mut pi = Pi::tui(ended()).await;
    let id = pi.call_tool("phone_call", stranger()).await;
    let screen = pi.screen("Call Lin (+1 555-123-0111)?").await;
    assert!(screen.contains("not in contacts"));
    assert!(screen.contains("The release is ready to ship."));
    assert!(pi.telnyx.world().requests.is_empty());
    pi.press(&["enter"]).await;
    pi.tool_result(id).await.unwrap();
    assert_eq!(dials(&pi), 1);
}

#[tokio::test(start_paused = true)]
async fn declining_is_a_result_and_not_a_call() {
    let mut pi = Pi::tui(ended()).await;
    let id = pi.call_tool("phone_call", stranger()).await;
    pi.screen("don't call").await;
    pi.press(&["escape"]).await;
    let result = pi.tool_result(id).await.unwrap();
    assert_eq!(result["details"]["declined"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("The user declined this call."));
    assert_eq!(dials(&pi), 0);
}

#[tokio::test(start_paused = true)]
async fn a_panel_that_pi_closes_is_never_a_yes() {
    let mut pi = Pi::tui(ended()).await;
    let id = pi.call_tool("phone_call", stranger()).await;
    pi.screen("don't call").await;
    pi.close_panel().await;
    let error = pi.tool_result(id).await.unwrap_err();
    assert_eq!(error, "The panel was closed.");
    assert_eq!(dials(&pi), 0);
}

#[tokio::test(start_paused = true)]
async fn stopping_pi_takes_the_question_down() {
    let mut pi = Pi::tui(ended()).await;
    let id = pi.call_tool("phone_call", stranger()).await;
    pi.screen("don't call").await;
    pi.cancel(id).await;
    let answer = pi.result(id).await;
    assert_eq!(answer["error"]["code"], -32800);
    assert!(!pi.panel_is_open());
    assert_eq!(dials(&pi), 0);
}

#[tokio::test(start_paused = true)]
async fn saving_the_contact_shows_in_the_result() {
    let mut pi = Pi::tui(ended()).await;
    let id = pi.call_tool("phone_call", stranger()).await;
    pi.screen("call and save contact").await;
    pi.press(&["s"]).await;
    pi.screen("Save as").await;
    pi.press(&["ctrl+u", "Linus", "enter"]).await;
    let result = pi.tool_result(id).await.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("Call to Linus (+1 555-123-0111)"),
        "{text}"
    );
    assert!(text.ends_with("Saved Linus as a contact."), "{text}");
    let saved = CallConfig::load(&pi.paths).unwrap();
    assert_eq!(saved.contacts.get("Linus"), Some("+15551230111"));
    assert_eq!(saved.contacts.get("Grace"), Some("+15559870000"));
}

#[tokio::test(start_paused = true)]
async fn without_a_dialog_a_stranger_is_refused() {
    let mut pi = Pi::start("print", ended(), Some(configured())).await;
    let error = pi.tool("phone_call", stranger()).await.unwrap_err();
    assert_eq!(
        error,
        "Calling Lin (+1 555-123-0111) needs the user's confirmation, and pi has no UI in this mode. Ask the user to save the number as a contact with /telnyx."
    );
    assert!(pi.telnyx.world().requests.is_empty());
}

#[tokio::test(start_paused = true)]
async fn rpc_clients_get_a_dialog() {
    let mut pi = Pi::start("rpc", ended(), Some(configured())).await;
    pi.answers.push_back(json!("Don't call"));
    let result = pi.tool("phone_call", stranger()).await.unwrap();
    assert_eq!(result["details"]["declined"], true);
    let dialog = pi.wait_for("ui.select").await;
    assert_eq!(dialog["title"], "Call Lin (+1 555-123-0111)? the release");
    assert_eq!(dialog["blockedKind"], "permission");
    assert_eq!(
        dialog["options"],
        json!(["Call", "Call and save as a contact", "Don't call"])
    );

    let answers = [json!("Call and save as a contact"), json!("  ")];
    pi.answers.extend(answers);
    let result = pi.tool("phone_call", stranger()).await.unwrap();
    assert_eq!(result["details"]["savedContact"], "Saved Lin as a contact.");
    assert_eq!(dials(&pi), 1);
}

#[tokio::test(start_paused = true)]
async fn always_asks_when_the_settings_say_so() {
    let config = CallConfig {
        confirm_calls: ConfirmPolicy::Always,
        ..configured()
    };
    let mut pi = Pi::start("tui", ended(), Some(config)).await;
    let mut params = stranger();
    params["to"] = json!("me");
    let id = pi.call_tool("phone_call", params).await;
    let screen = pi.screen("Call Ada (+1 555-123-0000)?").await;
    assert!(screen.contains("You asked pi to confirm every call."));
    assert!(!screen.contains("save contact"));
    pi.press(&["enter"]).await;
    pi.tool_result(id).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn emergency_numbers_are_not_numbers_pi_can_call() {
    let mut pi = Pi::tui(ended()).await;
    for to in ["911", "+911", "112"] {
        let mut params = stranger();
        params["to"] = json!(to);
        let error = pi.tool("phone_call", params).await.unwrap_err();
        assert!(error.contains("not a saved contact or an E.164 number"));
    }
    assert!(pi.telnyx.world().requests.is_empty());
}
