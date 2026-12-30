//! `<agentDir>/ext/telnyx.json` and the files next to it, in the format of pi-telnyx.

mod contacts;
mod files;
mod key;
mod parse;

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

pub use contacts::Contacts;
pub use files::{read_json, write_private_json};
pub use key::{ApiKey, KeySource};

use crate::error::Result;
use crate::phone::Owner;

pub const DEFAULT_BASE_URL: &str = "https://api.telnyx.com/v2";

/// When pi asks the user before it calls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ConfirmPolicy {
    Always,
    /// Before a number that is not the owner or a contact.
    #[default]
    Unlisted,
    Never,
}

impl ConfirmPolicy {
    pub const ALL: [Self; 3] = [Self::Unlisted, Self::Always, Self::Never];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Unlisted => "unlisted",
            Self::Never => "never",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallConfig {
    pub assistant_id: Option<String>,
    pub texml_app_id: Option<String>,
    /// The caller ID: a Telnyx number on the assistant's TeXML application.
    pub from: Option<String>,
    /// The name the voice agent gives itself on calls.
    pub agent_name: String,
    pub owner: Owner,
    pub contacts: Contacts,
    pub confirm_calls: ConfirmPolicy,
    pub max_minutes: u32,
    pub ring_seconds: u32,
    /// Detect answering machines and leave a short message.
    pub voicemail: bool,
    pub keep_history: bool,
    /// People who call the number hear whose assistant it is.
    pub say_owner: bool,
    /// The voice agent can ask pi questions during a call.
    pub ask_pi: bool,
    pub disclose_ai: bool,
    pub announce_recording: bool,
    pub base_url: String,
    /// The object as it was read, so saving keeps the keys this version does not know.
    pub(crate) stored: Map<String, Value>,
}

impl Default for CallConfig {
    fn default() -> Self {
        Self {
            assistant_id: None,
            texml_app_id: None,
            from: None,
            agent_name: "Pi".into(),
            owner: Owner::default(),
            contacts: Contacts::default(),
            confirm_calls: ConfirmPolicy::default(),
            max_minutes: 10,
            ring_seconds: 30,
            voicemail: true,
            keep_history: true,
            say_owner: false,
            ask_pi: false,
            disclose_ai: true,
            announce_recording: true,
            base_url: DEFAULT_BASE_URL.into(),
            stored: Map::new(),
        }
    }
}

impl CallConfig {
    pub fn load(paths: &Paths) -> Result<Self> {
        match read_json(&paths.config)? {
            Some(raw) => Self::parse(raw, &paths.config.display().to_string()),
            None => Ok(Self::default()),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        write_private_json(&paths.config, &self.to_json())
    }

    pub fn to_json(&self) -> Value {
        let mut out = self.stored.clone();
        set_text(&mut out, "assistantId", self.assistant_id.as_ref());
        set_text(&mut out, "texmlAppId", self.texml_app_id.as_ref());
        set_text(&mut out, "from", self.from.as_ref());
        out.insert("agentName".into(), json!(self.agent_name));
        let mut owner = match out.get_mut("owner").map(Value::take) {
            Some(Value::Object(owner)) => owner,
            _ => Map::new(),
        };
        set_text(&mut owner, "name", self.owner.name.as_ref());
        set_text(&mut owner, "number", self.owner.number.as_ref());
        out.insert("owner".into(), Value::Object(owner));
        out.insert("contacts".into(), self.contacts.to_json());
        out.insert("confirmCalls".into(), json!(self.confirm_calls.as_str()));
        out.insert("maxMinutes".into(), json!(self.max_minutes));
        out.insert("ringSeconds".into(), json!(self.ring_seconds));
        out.insert("voicemail".into(), json!(self.voicemail));
        out.insert("keepHistory".into(), json!(self.keep_history));
        out.insert("sayOwner".into(), json!(self.say_owner));
        out.insert("askPi".into(), json!(self.ask_pi));
        out.insert("discloseAI".into(), json!(self.disclose_ai));
        out.insert("announceRecording".into(), json!(self.announce_recording));
        out.insert("baseUrl".into(), json!(self.base_url));
        Value::Object(out)
    }
}

fn set_text(object: &mut Map<String, Value>, key: &str, value: Option<&String>) {
    match value {
        Some(value) => object.insert(key.into(), json!(value)),
        None => object.remove(key),
    };
}

/// The files under the agent directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config: PathBuf,
    pub keys: PathBuf,
    pub state: PathBuf,
}

impl Paths {
    pub fn new(agent_dir: &Path) -> Self {
        let ext = agent_dir.join("ext");
        Self {
            config: ext.join("telnyx.json"),
            keys: ext.join("telnyx").join("keys.json"),
            state: ext.join("telnyx").join("state.json"),
        }
    }
}
