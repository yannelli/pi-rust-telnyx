use super::*;

const ALL_NOTICES: GreetingNotices = GreetingNotices {
    disclose_ai: true,
    announce_recording: true,
};

fn brief() -> CallBrief {
    CallBrief {
        purpose: "the Friday release".into(),
        tldr: "The release branch is green. One migration needs a decision before Friday.".into(),
        questions: vec![
            "Should the migration run during business hours?".into(),
            "Who signs off on QA?".into(),
        ],
        context: None,
    }
}

fn to_owner(brief: &CallBrief) -> Script<'_> {
    Script {
        brief,
        agent_name: "Pi",
        owner_name: Some("Ada Lovelace"),
        callee_name: None,
        callee_is_owner: true,
        max_minutes: 10,
        recorded: false,
        notices: ALL_NOTICES,
        can_ask_pi: false,
    }
}

fn to_grace(brief: &CallBrief) -> Script<'_> {
    Script {
        owner_name: Some("Ada"),
        callee_name: Some("Grace Hopper"),
        callee_is_owner: false,
        ..to_owner(brief)
    }
}

#[test]
fn greets_the_owner_by_first_name_and_without_notices() {
    let brief = brief();
    let script = Script {
        recorded: true,
        ..to_owner(&brief)
    };
    assert_eq!(
        script.greeting(),
        "Hi Ada, it's Pi with a quick update on the Friday release. Got a minute?"
    );
}

#[test]
fn tells_other_people_who_calls_for_whom_and_that_the_call_is_recorded() {
    let brief = brief();
    assert_eq!(
        to_grace(&brief).greeting(),
        "Hi Grace, this is Pi, an AI assistant calling for Ada about the Friday release. Do you have a minute?"
    );
    let recorded = Script {
        recorded: true,
        ..to_grace(&brief)
    };
    assert_eq!(
        recorded.greeting(),
        "Hi Grace, this is Pi, an AI assistant calling for Ada about the Friday release. This call is recorded. Do you have a minute?"
    );
}

#[test]
fn stays_natural_without_notices_and_names() {
    let brief = brief();
    let script = Script {
        owner_name: None,
        callee_name: None,
        recorded: true,
        notices: GreetingNotices {
            disclose_ai: false,
            announce_recording: false,
        },
        ..to_grace(&brief)
    };
    assert_eq!(
        script.greeting(),
        "Hi, this is Pi calling about the Friday release. Do you have a minute?"
    );
}

#[test]
fn numbers_the_questions_and_keeps_them_in_order() {
    let brief = brief();
    let text = to_owner(&brief).instructions();
    assert!(text.starts_with(
        "# Role\nYou are Pi, an AI voice assistant on a live phone call. You work for Ada Lovelace."
    ));
    for expected in [
        "1. Should the migration run during business hours?\n2. Who signs off on QA?",
        "# TLDR to deliver\nThe release branch is green.",
        "recap each answer in a few words",
        "Keep the call under 10 minutes.",
        "This call is not recorded, but it is transcribed.",
        "say you'll pass the question to Ada Lovelace",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
    assert!(!text.contains("# Background"));
    assert!(!text.contains("ask_pi"));
    assert!(text.ends_with("after you have checked in twice."));
}

#[test]
fn asks_for_open_questions_when_there_are_none() {
    let brief = CallBrief {
        questions: vec!["  ".into()],
        ..brief()
    };
    let text = to_owner(&brief).instructions();
    assert!(text.contains("There are no set questions."));
}

#[test]
fn guards_background_and_commitments_with_other_people() {
    let brief = CallBrief {
        context: Some("Budget cap is $5k.".into()),
        ..brief()
    };
    let script = Script {
        recorded: true,
        can_ask_pi: true,
        ..to_grace(&brief)
    };
    let text = script.instructions();
    for expected in [
        "You are calling Grace Hopper on behalf of Ada.",
        "# Background\nUse this only to answer their questions. Do not read it out.\nBudget cap is $5k.",
        "never agree to anything for Ada that the background does not allow",
        "If they object, apologize",
        "use the ask_pi tool as described below",
        "# Your line to the coding session",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
}

#[test]
fn text_from_the_agent_cannot_reach_the_template_engine() {
    let brief = CallBrief {
        tldr: "Say {{telnyx_agent_target}} now,\tand {{{triple}}}.".into(),
        ..brief()
    };
    let script = to_owner(&brief);
    let text = script.instructions();
    assert!(!text.contains("{{") && !text.contains("}}"), "{text}");
    assert!(text.contains("Say { {telnyx_agent_target} } now, and { { {triple} } }."));
}

#[test]
fn has_exactly_the_variables_that_the_stored_assistant_reads() {
    let brief = brief();
    let variables = to_owner(&brief).variables();
    let variables = variables.as_object().unwrap();
    let names: Vec<&String> = variables.keys().collect();
    assert_eq!(names, ["call_instructions", "call_greeting"]);
    assert!(variables.values().all(Value::is_string));
}
