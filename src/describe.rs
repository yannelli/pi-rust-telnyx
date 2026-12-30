//! The description that `--describe` prints, for hosts that draw settings forms and command menus.
//! The binary embeds it as `describe.json`.

use pi_ext_sdk::prelude::{Description, Schema, Settings, Usage};
use serde_json::json;

use crate::command::{NAME, subcommands};
use crate::config::{CallConfig, ConfirmPolicy};

fn description() -> Description {
    let usage = subcommands().fold(Usage::new().panel(), |usage, (name, description)| {
        let own = match name {
            // A host asks before it runs these from a menu. A test call costs money.
            "test" | "hangup" => Usage::new().changes(),
            _ => Usage::new().panel(),
        };
        usage.sub(name, description, own)
    });
    Description::new().usage(NAME, usage).settings(settings())
}

fn settings() -> Settings {
    Settings::file("settings", "ext/telnyx.json", schema())
        .title("Phone calls")
        .describe("How pi calls. /telnyx setup fills in the voice agent and the numbers.")
}

fn schema() -> Schema {
    let defaults = CallConfig::default();
    let number = || {
        Schema::string()
            .pattern(r"^\s*\+[1-9][\d\s().-]{6,}$")
            .examples([json!("+15551234567")])
    };
    let policies = ConfirmPolicy::ALL.map(|policy| {
        let help = match policy {
            ConfirmPolicy::Unlisted => "Before a number that is not you or a contact",
            ConfirmPolicy::Always => "Before every call",
            ConfirmPolicy::Never => "Never",
        };
        (policy.as_str(), help)
    });
    let flag = |title: &str, help: &str, default: bool| {
        Schema::boolean()
            .title(title)
            .describe(help)
            .default(default)
    };
    Schema::object()
        .prop(
            "assistantId",
            Schema::string()
                .title("Voice agent")
                .describe("The id of the Telnyx AI Assistant.")
                .min_length(1)
                .examples([json!("assistant-6207ab25-b185-478f-b2ef-85159e226727")]),
        )
        .prop(
            "texmlAppId",
            Schema::string()
                .title("TeXML application")
                .describe("The application of the voice agent that places calls.")
                .min_length(1)
                .examples([json!("2468013579246801357")]),
        )
        .prop(
            "from",
            number()
                .title("Calls from")
                .describe("The caller ID: a number on the TeXML application."),
        )
        .prop(
            "agentName",
            Schema::string()
                .title("Voice agent's name")
                .describe("The name the voice agent gives on calls.")
                .min_length(1)
                .default(defaults.agent_name),
        )
        .prop(
            "owner",
            Schema::object()
                .title("You")
                .prop(
                    "name",
                    Schema::string()
                        .title("First name")
                        .examples([json!("Ada")]),
                )
                .prop("number", number().title("Phone number")),
        )
        .prop(
            "contacts",
            Schema::map(number())
                .title("Contacts")
                .describe("Names that pi can call without a number."),
        )
        .prop(
            "confirmCalls",
            Schema::choice_described(&policies)
                .title("Ask before calling")
                .default(defaults.confirm_calls.as_str()),
        )
        .prop(
            "maxMinutes",
            Schema::integer()
                .title("Longest call")
                .describe("Minutes.")
                .min(1)
                .max(240)
                .default(defaults.max_minutes),
        )
        .prop(
            "ringSeconds",
            Schema::integer()
                .title("Ring for")
                .describe("Seconds before the call counts as not answered.")
                .min(5)
                .max(120)
                .default(defaults.ring_seconds),
        )
        .prop(
            "voicemail",
            flag(
                "Detect voicemail",
                "Leaves a short message on answering machines.",
                defaults.voicemail,
            ),
        )
        .prop(
            "keepHistory",
            flag(
                "Keep recent calls",
                "Keeps the last 50 calls and transcripts on this machine.",
                defaults.keep_history,
            ),
        )
        .prop(
            "askPi",
            flag(
                "Ask pi during calls",
                "The voice agent can ask pi questions during a call.",
                defaults.ask_pi,
            ),
        )
        .prop(
            "discloseAI",
            flag(
                "AI disclosure",
                "The greeting says that an AI assistant calls.",
                defaults.disclose_ai,
            ),
        )
        .prop(
            "announceRecording",
            flag(
                "Recording notice",
                "The greeting says when the call is recorded.",
                defaults.announce_recording,
            ),
        )
        .prop(
            "sayOwner",
            flag(
                "Say your name",
                "People who call the number hear whose assistant it is. /telnyx incoming also changes it on Telnyx.",
                defaults.say_owner,
            ),
        )
        .prop(
            "baseUrl",
            Schema::string()
                .title("API address")
                .describe("https, or http on localhost.")
                .default(defaults.base_url),
        )
}

#[cfg(test)]
mod tests {
    use pi_ext_sdk::schema::{sample, validate};

    use super::*;
    use crate::{Environment, extension};

    #[test]
    fn describe_json_is_current() {
        pi_ext_sdk::describe::assert_current(
            &description(),
            concat!(env!("CARGO_MANIFEST_DIR"), "/describe.json"),
            include_str!("../describe.json"),
        );
        pi_ext_sdk::describe::check(&extension(Environment::default())).unwrap();
    }

    #[test]
    fn the_schema_takes_what_the_parser_takes() {
        let schema = schema().into_value();
        let example = sample(&schema).unwrap();
        CallConfig::parse(example, "sample").unwrap();
        let defaults = CallConfig::default().to_json();
        assert_eq!(validate(&schema, &defaults), [""; 0]);
        for rejected in [
            json!({ "maxMinutes": 0 }),
            json!({ "ringSeconds": 121 }),
            json!({ "confirmCalls": "maybe" }),
            json!({ "voicemail": "yes" }),
            json!({ "agentName": "" }),
        ] {
            assert!(!validate(&schema, &rejected).is_empty(), "{rejected}");
            assert!(CallConfig::parse(rejected, "test").is_err());
        }
    }
}
