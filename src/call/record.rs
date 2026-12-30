//! What pi knows about one call. `state.json` and the `details` of tool results hold it in the
//! field names of pi-telnyx.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::Ask;
use crate::phone::format_number;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Dialing,
    Connected,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The callee spoke at least once.
    Completed,
    /// The call connected but the callee never spoke: voicemail or silence.
    NoResponse,
    /// Busy, no answer, rejected, or failed before anyone picked up.
    NotAnswered,
    /// The agent or the user stopped the call.
    HungUp,
    /// The call outlived the time pi follows it.
    TimedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speaker {
    Agent,
    Callee,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptLine {
    pub speaker: Speaker,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    pub call_id: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_name: Option<String>,
    #[serde(default)]
    pub from: String,
    pub questions: Vec<String>,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_outcome"
    )]
    pub outcome: Option<Outcome>,
    /// Telnyx's word for how the call ended, such as `user_hangup`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "whole_seconds"
    )]
    pub duration_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// Telnyx was set to record the call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recorded: bool,
    /// The voice agent can ask pi questions on this call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks_pi: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<Ask>,
    pub transcript: Vec<TranscriptLine>,
    /// Something the reader must know, such as a hangup that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

impl CallRecord {
    /// The contact name, or the formatted number.
    pub fn who(&self) -> String {
        self.to_name
            .clone()
            .unwrap_or_else(|| format_number(&self.to))
    }

    pub fn callee_first_name(&self) -> Option<&str> {
        self.to_name.as_deref()?.split_whitespace().next()
    }

    pub fn callee_spoke(&self) -> bool {
        self.transcript
            .iter()
            .any(|line| line.speaker == Speaker::Callee)
    }
}

/// A newer version may add outcomes. The rest of its entry is still worth showing.
fn known_outcome<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Outcome>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(Outcome::deserialize(value).ok())
}

fn whole_seconds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_f64().map(|secs| secs.round() as u64))
}

/// Where a call is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub elapsed_secs: u64,
    pub record: CallRecord,
}
