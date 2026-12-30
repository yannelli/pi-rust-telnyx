//! Fixtures that the unit tests share.

use std::sync::{Arc, mpsc};

use pi_ext_sdk::{Key, KeyInput, style};
use reqwest::dns::{Name, Resolve, Resolving};
use serde_json::{Value, json};

use crate::call::CallRecord;
use crate::telnyx::Assistant;

/// Looks up no names, so a test reaches this machine and nothing else.
struct NoNames;

impl Resolve for NoNames {
    fn resolve(&self, name: Name) -> Resolving {
        let error = format!("tests do not look up {}", name.as_str());
        Box::pin(async move { Err(error.into()) })
    }
}

pub fn client() -> reqwest::Client {
    let client = reqwest::Client::builder().no_proxy();
    client.dns_resolver(Arc::new(NoNames)).build().unwrap()
}

/// Stops paused time while a request runs. Otherwise it jumps to the next timer, such as the timeout
/// of that request, whenever the test waits for the network.
pub fn hold_clock() -> mpsc::Sender<()> {
    let (release, released) = mpsc::channel::<()>();
    tokio::task::spawn_blocking(move || {
        let _ = released.recv();
    });
    release
}

/// A named key as the terminal sends it.
pub fn key(name: &str) -> KeyInput {
    let data = key_data(name);
    KeyInput {
        key: Key::parse(data),
        data: data.into(),
        id: Some(name.into()),
    }
}

pub fn key_data(name: &str) -> &'static str {
    match name {
        "up" => "\x1b[A",
        "down" => "\x1b[B",
        "right" => "\x1b[C",
        "left" => "\x1b[D",
        "enter" => "\r",
        "escape" => "\x1b",
        "tab" => "\t",
        "shift+tab" => "\x1b[Z",
        "backspace" => "\x7f",
        "ctrl+f" => "\x06",
        "ctrl+u" => "\x15",
        "ctrl+c" => "\x03",
        other => panic!("no data for key {other}"),
    }
}

/// Typed or pasted text.
pub fn typed(data: &str) -> KeyInput {
    KeyInput {
        key: Key::parse(data),
        data: data.into(),
        id: None,
    }
}

/// The lines without styles.
pub fn plain(lines: &[String]) -> String {
    let lines: Vec<String> = lines.iter().map(|line| style::strip(line)).collect();
    lines.join("\n")
}

/// A call to Ada that was just placed.
pub fn record(call_id: &str) -> CallRecord {
    let fields = json!({
        "callId": call_id,
        "to": "+15551230000",
        "toName": "Ada Lovelace",
        "from": "+13125550100",
        "questions": ["Ship on Friday?"],
        "startedAt": "2026-12-27T10:00:00.000Z",
        "transcript": [],
    });
    serde_json::from_value(fields).unwrap()
}

/// The voice agent as setup leaves it.
pub fn assistant_json() -> Value {
    json!({
        "id": "assistant-1",
        "name": "pi-telnyx voice agent",
        "instructions": "{{call_instructions}}",
        "greeting": "{{call_greeting}}",
        "model": "zai-org/GLM-5.3-Flash",
        "version_id": "version-1",
        "dynamic_variables": {},
        "voice_settings": { "voice": "Telnyx.Ultra.Clara" },
        "telephony_settings": {
            "default_texml_app_id": "app-1",
            "noise_suppression": "aicoustics",
            "noise_suppression_config": { "family": "quail", "size": "vf", "enhancement_level": 0.8 },
            "recording_settings": { "enabled": false },
            "time_limit_secs": 600,
            "user_idle_timeout_secs": 40,
        },
        "transcription": { "model": "deepgram/flux", "language": "en" },
        "interruption_settings": {},
        "tools": [],
    })
}

pub fn assistant() -> Assistant {
    Assistant::read(&assistant_json()).unwrap()
}
