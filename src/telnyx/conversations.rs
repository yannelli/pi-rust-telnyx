use serde_json::Value;

use super::http::{Telnyx, into_list, segment, total_pages, unwrap_data};
use crate::error::Result;
use crate::json::{number, text};

const MAX_MESSAGE_PAGES: u32 = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    /// The call it belongs to, when Telnyx tagged it.
    pub call_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: Role,
    /// Empty when the message only calls tools.
    pub text: String,
    pub at: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Telnyx writes this record when the call ends.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quality {
    pub end_reason: Option<String>,
    pub ended_at: Option<String>,
    pub duration_ms: Option<f64>,
}

impl Telnyx {
    /// Conversations of the assistant with one number since `since`, newest first. A new call can
    /// take a few seconds to appear.
    pub async fn conversations(
        &self,
        assistant_id: &str,
        to: &str,
        since: &str,
    ) -> Result<Vec<Conversation>> {
        let query = [
            ("metadata->assistant_id", &*format!("eq.{assistant_id}")),
            ("metadata->telnyx_end_user_target", &*format!("eq.{to}")),
            ("created_at", &*format!("gte.{since}")),
            ("order", "created_at.desc"),
            ("limit", "20"),
        ];
        let body = self.get("/ai/conversations", &query).await?;
        let read = |item: Value| {
            Some(Conversation {
                id: text(&item, "id")?,
                call_id: text(item.get("metadata")?, "call_control_id"),
            })
        };
        Ok(into_list(body).into_iter().filter_map(read).collect())
    }

    /// Every page of messages, oldest first.
    pub async fn messages(&self, conversation_id: &str) -> Result<Vec<Message>> {
        let path = format!("/ai/conversations/{}/messages", segment(conversation_id));
        let mut messages = Vec::new();
        for page in 1..=MAX_MESSAGE_PAGES {
            let number = page.to_string();
            let query = [("page[size]", "100"), ("page[number]", number.as_str())];
            let body = self.get(&path, &query).await?;
            let last = page >= total_pages(&body);
            messages.extend(into_list(body).iter().filter_map(Message::read));
            if last {
                break;
            }
        }
        messages.sort_by(|a, b| a.at.cmp(&b.at));
        Ok(messages)
    }

    /// `None` until the call has ended.
    pub async fn quality(&self, conversation_id: &str) -> Result<Option<Quality>> {
        let path = format!("/ai/conversations/{}/quality", segment(conversation_id));
        let answer = match self.get(&path, &[]).await {
            Err(error) if error.is_not_found() => return Ok(None),
            answer => unwrap_data(answer?),
        };
        let quality = Quality {
            end_reason: text(&answer, "end_reason"),
            ended_at: text(&answer, "ended_at"),
            duration_ms: answer.get("duration_ms").and_then(Value::as_f64),
        };
        let written = quality.end_reason.is_some() || quality.ended_at.is_some();
        Ok(written.then_some(quality))
    }
}

impl Message {
    fn read(item: &Value) -> Option<Self> {
        let role = match item.get("role")?.as_str()? {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            _ => return None,
        };
        let words = text(item, "text").unwrap_or_default().trim().to_owned();
        let calls = item.get("tool_calls").and_then(Value::as_array);
        let tool_calls: Vec<ToolCall> = calls
            .into_iter()
            .flatten()
            .filter_map(ToolCall::read)
            .collect();
        (!words.is_empty() || !tool_calls.is_empty()).then(|| Self {
            role,
            text: words,
            at: text(item, "sent_at").or_else(|| text(item, "created_at")),
            tool_calls,
        })
    }
}

impl ToolCall {
    fn read(item: &Value) -> Option<Self> {
        let call = item.get("function")?;
        let arguments = match call.get("arguments") {
            Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or_default(),
            Some(arguments) => arguments.clone(),
            None => Value::Null,
        };
        Some(Self {
            id: text(item, "id")?,
            name: text(call, "name")?,
            arguments,
        })
    }
}

/// One call's reply times, for `/telnyx cost`.
impl Telnyx {
    pub(crate) async fn reply_times(&self, assistant_id: &str) -> Result<Vec<Value>> {
        let query = [("assistant_id", assistant_id), ("page[size]", "20")];
        let body = self.get("/ai/conversations/quality", &query).await?;
        let measured = |item: &Value| number(item.get("response_latency_p50_ms")).is_some();
        Ok(into_list(body).into_iter().filter(measured).collect())
    }
}
