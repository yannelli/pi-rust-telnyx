use pi_ext_sdk::style::strip;
use serde_json::json;

use super::*;
use crate::tests::support::record;

fn line(speaker: Speaker, text: &str) -> TranscriptLine {
    TranscriptLine {
        speaker,
        text: text.into(),
        at: None,
    }
}

fn finished() -> CallDetails {
    let mut call = record("v3:call-1");
    call.outcome = Some(Outcome::Completed);
    call.duration_secs = Some(134);
    call.end_reason = Some("assistant_hangup".into());
    call.transcript = vec![
        line(Speaker::Agent, "Hi Ada, it's Pi. Got a minute?"),
        line(Speaker::Callee, "Sure."),
        line(Speaker::Agent, "Ship on Friday?"),
        line(Speaker::Callee, "Yes."),
        line(Speaker::Agent, "So: ship Friday. Right?"),
        line(Speaker::Callee, "Right.\nBye."),
    ];
    CallDetails {
        record: Some(call),
        agent_name: Some("Pi".into()),
        ..CallDetails::default()
    }
}

fn result(details: &CallDetails, expanded: bool, hint: Option<&str>) -> String {
    let hint = hint.map(str::to_owned);
    strip(&result_text(&Paint::default(), details, expanded, hint))
}

#[test]
fn sums_the_call_up_in_the_header() {
    let header = |args: Value| strip(&call_header(&Paint::default(), &args));
    let args =
        json!({ "to": "Grace", "purpose": "staging", "questions": ["a", "b"], "background": true });
    assert_eq!(
        header(args),
        "phone_call → Grace · staging · 2 questions · in the background"
    );
    assert_eq!(header(json!({})), "phone_call → me");
    assert_eq!(
        header(json!({ "questions": ["a"] })),
        "phone_call → me · 1 question"
    );
}

#[test]
fn shows_each_phase_while_the_call_runs() {
    let progress = |phase, elapsed_secs, details: CallDetails| {
        let details = CallDetails {
            phase,
            elapsed_secs: Some(elapsed_secs),
            ..details
        };
        strip(&progress_text(&Paint::default(), &details))
    };
    let ringing = CallDetails {
        record: Some(record("c")),
        ..CallDetails::default()
    };
    assert_eq!(
        progress(Some(Phase::Dialing), 4, ringing),
        "◌ Calling 0:04 Ada Lovelace ringing…"
    );
    assert_eq!(
        progress(Some(Phase::Connected), 75, finished()),
        "● Live 1:15 Ada Lovelace they said \"Right. Bye.\""
    );
    assert_eq!(
        progress(Some(Phase::Ended), 75, finished()),
        "■ Ended 1:15 collecting the transcript…"
    );
    assert_eq!(progress(None, 0, CallDetails::default()), "Dialing…");
}

#[test]
fn shows_the_recap_collapsed() {
    assert_eq!(
        result(&finished(), false, Some("ctrl+o for the full transcript")),
        "✓ Call completed · 2:14 · the voice agent hung up\n\
         … 2 earlier lines\n\
         Pi: Ship on Friday?\n\
         Ada: Yes.\n\
         Pi: So: ship Friday. Right?\n\
         Ada: Right. Bye.\n\
         ctrl+o for the full transcript"
    );
}

#[test]
fn shows_the_questions_and_everything_said_expanded() {
    let text = result(&finished(), true, None);
    assert!(text.contains("\n\nQuestions\n1. Ship on Friday?\n\nTranscript\nPi: Hi Ada, it's Pi."));
    assert!(!text.contains("earlier"));
}

#[test]
fn explains_calls_without_a_transcript() {
    let declined = CallDetails {
        declined: true,
        ..CallDetails::default()
    };
    assert_eq!(result(&declined, false, None), "Not called. You declined.");
    let started = CallDetails {
        record: Some(record("c")),
        background: true,
        ..CallDetails::default()
    };
    assert_eq!(
        result(&started, false, None),
        "↗ Calling Ada Lovelace in the background. The transcript arrives as a message."
    );
    let asked = CallDetails {
        question: Some("Which region?".into()),
        ..finished()
    };
    assert_eq!(
        result(&asked, false, None),
        "● Live Ada Lovelace asks \"Which region?\""
    );
}

#[test]
fn shows_a_warning_and_the_saved_contact() {
    let mut details = finished();
    details.saved_contact = Some("Saved Ada as a contact.".into());
    if let Some(record) = &mut details.record {
        record.warning = Some("The hangup request failed.".into());
    }
    let text = result(&details, false, None);
    assert!(text.contains("\n! The hangup request failed.\nSaved Ada as a contact.\n"));
}

#[test]
fn words_from_the_phone_cannot_draw_on_the_terminal() {
    let mut details = finished();
    if let Some(record) = &mut details.record {
        record.transcript = vec![line(Speaker::Callee, "\x1b[2Jcleared\x07")];
    }
    let text = result_text(&Paint::default(), &details, false, None);
    assert!(!text.contains("\x1b[2J") && !text.contains('\x07'));
}
