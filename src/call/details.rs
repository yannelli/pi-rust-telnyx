use serde::{Deserialize, Serialize};

use super::{CallRecord, Phase};

/// The `details` of every phone tool result, update, and message, in the shape of pi-telnyx.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CallDetails {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// The contact saved from the confirm card, or why saving failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_contact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<CallRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<Phase>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_secs: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub declined: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    /// What the person on the line is asking pi.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
}
