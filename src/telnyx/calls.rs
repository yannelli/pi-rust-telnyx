use std::time::Duration;

use serde_json::{Value, json};

use super::http::{Telnyx, segment, unwrap_data};
use crate::error::{Error, Result};
use crate::json::{number, text};

pub struct DialRequest<'a> {
    pub texml_app_id: &'a str,
    pub assistant_id: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    /// The dynamic variables with this call's script.
    pub variables: Value,
    pub time_limit: Duration,
    pub ring: Duration,
    pub detect_voicemail: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallStatus {
    pub is_alive: bool,
    pub end_time: Option<String>,
    pub duration_secs: Option<u64>,
}

impl CallStatus {
    pub fn has_ended(&self) -> bool {
        !self.is_alive && self.end_time.is_some()
    }
}

impl Telnyx {
    /// Rings the phone. Returns the call control id.
    pub async fn dial(&self, request: &DialRequest<'_>) -> Result<String> {
        let mut body = json!({
            "From": request.from,
            "To": request.to,
            "AIAssistantId": request.assistant_id,
            "AIAssistantDynamicVariables": request.variables,
            "TimeLimit": request.time_limit.as_secs(),
            "Timeout": request.ring.as_secs(),
        });
        if request.detect_voicemail {
            body["MachineDetection"] = json!("Enable");
            body["AsyncAmd"] = json!(true);
            body["DetectionMode"] = json!("Premium");
        }
        let path = format!("/texml/ai_calls/{}", segment(request.texml_app_id));
        let answer = unwrap_data(self.post(&path, &body).await?);
        text(&answer, "call_sid")
            .ok_or_else(|| Error::new("Telnyx accepted the call but returned no call_sid."))
    }

    /// `None` when Telnyx does not know the call, yet or any more.
    pub async fn call_status(&self, call_id: &str) -> Result<Option<CallStatus>> {
        let answer = match self.get(&call_path(call_id, ""), &[]).await {
            Err(error) if error.is_unknown_call() => return Ok(None),
            answer => unwrap_data(answer?),
        };
        Ok(Some(CallStatus {
            is_alive: answer.get("is_alive") == Some(&Value::Bool(true)),
            end_time: text(&answer, "end_time"),
            duration_secs: answer
                .get("call_duration")
                .filter(|value| value.is_number())
                .and_then(|value| number(Some(value)))
                .map(|secs| secs.round() as u64),
        }))
    }

    /// A call that already ended is not an error.
    pub async fn hang_up(&self, call_id: &str) -> Result<()> {
        let path = call_path(call_id, "/actions/hangup");
        match self.post(&path, &json!({})).await {
            Err(error) if !error.is_unknown_call() => Err(error),
            _ => Ok(()),
        }
    }

    /// The voice agent reacts to the message right away.
    pub async fn add_system_message(&self, call_id: &str, content: &str) -> Result<()> {
        let path = call_path(call_id, "/actions/ai_assistant_add_messages");
        let body = json!({
            "messages": [{ "role": "system", "content": content }],
            "trigger_response": true,
        });
        self.post(&path, &body).await.map(drop)
    }
}

fn call_path(call_id: &str, rest: &str) -> String {
    format!("/calls/{}{rest}", segment(call_id))
}
