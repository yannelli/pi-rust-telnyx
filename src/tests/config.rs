//! The files that pi-telnyx v0.2.1 wrote, and the ones this version writes.

use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::support::record;
use crate::config::{ApiKey, CallConfig, ConfirmPolicy, KeySource, Paths, write_private_json};
use crate::history::{CallEntry, HISTORY_LIMIT, History};

/// `ext/telnyx.json` as pi-telnyx v0.2.1 saved it, with a key of a later version.
const V0_2_1_CONFIG: &str = r#"{
  "agentName": "Pi",
  "owner": {
    "name": "Ada",
    "number": "+15551230000"
  },
  "contacts": {
    "Grace": "+15559870000"
  },
  "confirmCalls": "always",
  "maxMinutes": 15,
  "ringSeconds": 45,
  "voicemail": false,
  "keepHistory": true,
  "sayOwner": true,
  "askPi": true,
  "discloseAI": false,
  "announceRecording": false,
  "baseUrl": "https://api.telnyx.com/v2",
  "assistantId": "assistant-6207ab25-b185-478f-b2ef-85159e226727",
  "texmlAppId": "2468013579246801357",
  "from": "+13125550100",
  "laterSetting": { "kept": [1, 2.5] }
}
"#;

const V0_2_1_STATE: &str = r#"{
  "welcomed": true,
  "calls": [
    {
      "record": {
        "callId": "v3:abc",
        "to": "+15551230000",
        "toName": "Ada",
        "from": "+13125550100",
        "questions": ["Ship on Friday?"],
        "startedAt": "2026-12-26T14:02:00.000Z",
        "transcript": [
          { "speaker": "agent", "text": "Hi Ada.", "at": "2026-12-26T14:02:03Z" },
          { "speaker": "callee", "text": "Yes." }
        ],
        "recorded": true,
        "asksPi": true,
        "asks": [{ "id": "1", "question": "Which region?" }],
        "conversationId": "conv-1",
        "endedAt": "2026-12-26T14:04:14Z",
        "endReason": "assistant_hangup",
        "durationSecs": 134,
        "outcome": "completed"
      },
      "purpose": "the Friday release"
    },
    { "record": { "callId": 7 }, "purpose": "not an entry" }
  ]
}
"#;

fn paths() -> (TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path());
    (dir, paths)
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_setup_of_pi_telnyx_keeps_working_and_keeps_its_keys() {
    let (_dir, paths) = paths();
    write(&paths.config, V0_2_1_CONFIG);
    let mut config = CallConfig::load(&paths).unwrap();
    assert_eq!(config.owner.name.as_deref(), Some("Ada"));
    assert_eq!(config.contacts.get("Grace"), Some("+15559870000"));
    assert_eq!(config.confirm_calls, ConfirmPolicy::Always);
    assert_eq!((config.max_minutes, config.ring_seconds), (15, 45));
    assert!(!config.voicemail && !config.disclose_ai && !config.announce_recording);
    assert!(config.keep_history && config.say_owner && config.ask_pi);

    config.save(&paths).unwrap();
    let original: Value = serde_json::from_str(V0_2_1_CONFIG).unwrap();
    assert_eq!(read(&paths.config), original);

    config.contacts.set("Lin", "+442071234567");
    config.owner.name = None;
    config.save(&paths).unwrap();
    let saved = read(&paths.config);
    assert_eq!(saved["laterSetting"], json!({ "kept": [1, 2.5] }));
    assert_eq!(saved["owner"], json!({ "number": "+15551230000" }));
    assert_eq!(saved["contacts"]["Lin"], "+442071234567");
}

#[test]
fn recent_calls_of_pi_telnyx_stay() {
    let (_dir, paths) = paths();
    write(&paths.state, V0_2_1_STATE);
    let history = History::new(&paths);
    let saved = history.load().unwrap();
    assert!(saved.welcomed);
    assert_eq!(saved.calls.len(), 1);

    history
        .remember(CallEntry {
            record: record("v3:new"),
            purpose: "a second call".into(),
        })
        .unwrap();
    let calls = read(&paths.state)["calls"].clone();
    assert_eq!(calls[0]["purpose"], "a second call");
    let original: Value = serde_json::from_str(V0_2_1_STATE).unwrap();
    assert_eq!(calls[1], original["calls"][0]);
}

#[test]
fn an_entry_of_a_later_version_is_read_as_far_as_it_is_known() {
    let (_dir, paths) = paths();
    let mut state: Value = serde_json::from_str(V0_2_1_STATE).unwrap();
    state["calls"][0]["record"]["outcome"] = json!("transferred");
    state["calls"][0]["record"]["durationSecs"] = json!(133.6);
    write_private_json(&paths.state, &state).unwrap();
    let calls = History::new(&paths).load().unwrap().calls;
    assert_eq!(calls[0].record.outcome, None);
    assert_eq!(calls[0].record.duration_secs, Some(134));
}

#[test]
fn a_new_user_has_the_defaults() {
    let (_dir, paths) = paths();
    let config = CallConfig::load(&paths).unwrap();
    assert_eq!(
        config.to_json(),
        json!({
            "agentName": "Pi", "owner": {}, "contacts": {}, "confirmCalls": "unlisted",
            "maxMinutes": 10, "ringSeconds": 30, "voicemail": true, "keepHistory": true,
            "sayOwner": false, "askPi": false, "discloseAI": true, "announceRecording": true,
            "baseUrl": "https://api.telnyx.com/v2",
        })
    );
}

#[test]
fn an_invalid_file_is_an_error_with_its_path_and_field() {
    let (_dir, paths) = paths();
    let path = paths.config.display().to_string();
    for (text, reason) in [
        ("{ nope", "is not valid JSON"),
        ("[]", "must hold a JSON object."),
        (
            r#"{ "contacts": { "Grace": "555-987-0000" } }"#,
            r#""contacts.Grace" must be an E.164 number."#,
        ),
        (
            r#"{ "maxMinutes": 0 }"#,
            r#""maxMinutes" must be a whole number from 1 to 240."#,
        ),
        (
            r#"{ "ringSeconds": 30.5 }"#,
            r#""ringSeconds" must be a whole number from 5 to 120."#,
        ),
        (
            r#"{ "discloseAI": "false" }"#,
            r#""discloseAI" must be true or false."#,
        ),
        (
            r#"{ "confirmCalls": "maybe" }"#,
            r#""confirmCalls" must be "always", "unlisted", or "never"."#,
        ),
        (
            r#"{ "agentName": " " }"#,
            r#""agentName" must be a non-empty string."#,
        ),
        (
            r#"{ "owner": "Ada" }"#,
            r#""owner" must be an object such as"#,
        ),
    ] {
        write(&paths.config, text);
        let error = CallConfig::load(&paths).unwrap_err().to_string();
        assert!(error.contains(&path) && error.contains(reason), "{error}");
    }
}

#[test]
fn plain_http_is_allowed_only_on_this_machine() {
    let load = |url: &str| CallConfig::parse(json!({ "baseUrl": url }), "settings");
    for url in [
        "https://api.telnyx.com/v2",
        "https://api-sandbox.telnyx.com/v2/",
        "http://127.0.0.1:9000/v2",
        "http://localhost:9000",
        "http://[::1]:9000",
    ] {
        let config = load(url).unwrap();
        assert_eq!(config.base_url, url.trim_end_matches('/'));
    }
    for url in [
        "http://api.telnyx.com/v2",
        "http://localhost.example.com",
        "ftp://localhost",
        "not a url",
    ] {
        let error = load(url).unwrap_err().to_string();
        assert_eq!(
            error,
            r#"settings: "baseUrl" must be an https URL, or http on localhost."#
        );
    }
}

#[test]
fn the_key_file_is_private_and_the_environment_wins() {
    let (_dir, paths) = paths();
    assert_eq!(ApiKey::load(&paths, None).unwrap(), None);
    ApiKey::new("  KEY-saved  ", KeySource::File)
        .save(&paths)
        .unwrap();
    assert_eq!(read(&paths.keys), json!({ "apiKey": "KEY-saved" }));
    let saved = ApiKey::load(&paths, Some(" ")).unwrap().unwrap();
    assert_eq!(
        (saved.secret(), saved.source),
        ("KEY-saved", KeySource::File)
    );
    let env = ApiKey::load(&paths, Some("KEY-env ")).unwrap().unwrap();
    assert_eq!((env.secret(), env.source), ("KEY-env", KeySource::Env));
    assert!(!format!("{env:?}").contains("KEY-env"));

    write(&paths.keys, r#"{ "apiKey": "" }"#);
    let error = ApiKey::load(&paths, None).unwrap_err().to_string();
    assert!(
        error.ends_with(r#"must be {"apiKey": "KEY..."}."#),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn files_are_readable_only_by_their_owner() {
    let (_dir, paths) = paths();
    ApiKey::new("KEY-saved", KeySource::File)
        .save(&paths)
        .unwrap();
    History::new(&paths).mark_welcomed().unwrap();
    CallConfig::default().save(&paths).unwrap();
    for path in [&paths.keys, &paths.state, &paths.config] {
        assert_eq!(mode(path), 0o600, "{}", path.display());
    }
    assert_eq!(mode(paths.keys.parent().unwrap()), 0o700);
}

#[test]
fn saving_leaves_no_temporary_file() {
    let (_dir, paths) = paths();
    CallConfig::default().save(&paths).unwrap();
    CallConfig::default().save(&paths).unwrap();
    let files = std::fs::read_dir(paths.config.parent().unwrap()).unwrap();
    assert_eq!(files.count(), 1);
}

#[test]
fn history_keeps_the_newest_calls_once() {
    let (_dir, paths) = paths();
    let history = History::new(&paths);
    let remember = |call_id: &str, purpose: &str| {
        let entry = CallEntry {
            record: record(call_id),
            purpose: purpose.into(),
        };
        history.remember(entry).unwrap();
    };
    remember("a", "first");
    remember("b", "second");
    remember("a", "first, again");
    let purposes = || -> Vec<String> {
        let calls = history.load().unwrap().calls;
        calls.into_iter().map(|entry| entry.purpose).collect()
    };
    assert_eq!(purposes(), ["first, again", "second"]);

    std::thread::scope(|scope| {
        for index in 0..HISTORY_LIMIT + 5 {
            scope.spawn(move || remember(&format!("n{index}"), "bulk"));
        }
    });
    let calls = history.load().unwrap().calls;
    assert_eq!(calls.len(), HISTORY_LIMIT);
    assert!(calls.iter().all(|entry| entry.purpose == "bulk"));

    history.mark_welcomed().unwrap();
    history.forget().unwrap();
    let saved = history.load().unwrap();
    assert!(saved.welcomed && saved.calls.is_empty());
}

#[test]
fn a_state_file_that_is_not_an_object_is_an_error() {
    let (_dir, paths) = paths();
    write(&paths.state, "[]");
    let error = History::new(&paths).load().unwrap_err().to_string();
    assert!(error.ends_with("must hold a JSON object."), "{error}");
}
