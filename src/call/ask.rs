//! Questions from the voice agent to pi while the person is on the line.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::telnyx::{Assistant, Message, Telnyx};

pub const ASK_TOOL: &str = "ask_pi";
const QUESTION: &str = "question_for_pi";
const DISPLAY_NAME: &str = "pi-telnyx: ask pi";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    pub question: String,
}

/// A webhook tool would need a public server. This one only sets a variable on Telnyx, and pi reads
/// the tool call from the live transcript. It is a shared tool, since an inline one means sending
/// the assistant's whole tool list.
fn definition() -> Value {
    json!({
        "type": "update_dynamic_variables",
        "display_name": DISPLAY_NAME,
        "update_dynamic_variables": {
            "name": ASK_TOOL,
            "description": "Ask the coding agent you are calling for one short question, or tell it something it should know now, while you stay on the line. The answer arrives a few seconds later as a system message.",
            "updatable_variables": [{
                "name": QUESTION,
                "type": "string",
                "description": "One self-contained question or message, in plain words, with everything needed to understand it."
            }]
        }
    })
}

/// Adds the tool to the assistant, or removes it.
pub(super) async fn set_ask_tool(telnyx: &Telnyx, assistant: &Assistant, on: bool) -> Result<()> {
    if assistant.tool_names.iter().any(|name| name == ASK_TOOL) == on {
        return Ok(());
    }
    let shared = telnyx.shared_tool_named(DISPLAY_NAME).await?;
    if !on {
        return match shared {
            Some(id) => telnyx.detach_tool(&assistant.id, &id).await,
            None => Ok(()),
        };
    }
    let id = match shared {
        Some(id) => id,
        None => telnyx
            .create_shared_tool(&definition())
            .await?
            .ok_or_else(|| Error::new("Telnyx created the tool but returned no id."))?,
    };
    telnyx.attach_tool(&assistant.id, &id).await
}

/// The questions in a transcript, oldest first.
pub(super) fn read_asks(messages: &[Message]) -> Vec<Ask> {
    messages
        .iter()
        .flat_map(|message| &message.tool_calls)
        .filter(|call| call.name == ASK_TOOL)
        .filter_map(|call| {
            Some(Ask {
                id: call.id.clone(),
                question: find_question(&call.arguments)?,
            })
        })
        .collect()
}

/// Telnyx does not document how the arguments are nested, so this looks for the variable at any
/// depth.
fn find_question(value: &Value) -> Option<String> {
    let fields = match value {
        Value::Array(items) => return items.iter().find_map(find_question),
        Value::Object(fields) => fields,
        _ => return None,
    };
    if let Some(Value::String(question)) = fields.get(QUESTION) {
        return one_line(question);
    }
    if fields.get("name").is_some_and(|name| name == QUESTION)
        && let Some(Value::String(question)) = fields.get("value")
    {
        return one_line(question);
    }
    fields.values().find_map(find_question)
}

fn one_line(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// What the voice agent hears from pi. The label keeps it apart from what the person says.
pub(super) fn answer_message(answer: &str) -> String {
    format!(
        "[Coding session] {}\nTell them now, in your own words, in one or two short sentences.",
        one_line(answer).unwrap_or_default()
    )
}

pub(super) const NO_ANSWER: &str =
    "[Coding session] No answer yet. Say you will get back to them on it, and go on with the call.";

pub(super) const ASK_INSTRUCTIONS: &str = "# Your line to the coding session\n\
    The coding agent you are calling for is working right now, and the ask_pi tool reaches it during this call.\n\
    - Use it when they ask something the TLDR and background do not answer, or when they want something looked at or started now.\n\
    - First say you are checking, in a few words. Then call ask_pi once with one short question that makes sense on its own.\n\
    - The answer arrives as a system message that starts with [Coding session]. Until then, never guess the answer and never hang up. If they keep talking, keep the conversation going.\n\
    - Pass on only what the message says. If no answer comes, say you will get back to them.\n\
    - Never send passwords, codes, or card numbers through it.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telnyx::{Role, ToolCall};

    #[test]
    fn finds_the_question_however_the_arguments_are_nested() {
        let ask = |arguments: Value| {
            let call = ToolCall {
                id: "1".into(),
                name: ASK_TOOL.into(),
                arguments,
            };
            let message = Message {
                role: Role::Assistant,
                text: String::new(),
                at: None,
                tool_calls: vec![call],
            };
            read_asks(&[message]).pop().map(|ask| ask.question)
        };
        assert_eq!(
            ask(json!({ "question_for_pi": " Which\n region? " })).as_deref(),
            Some("Which region?")
        );
        assert_eq!(
            ask(json!({ "variables": { "question_for_pi": "A?" } })).as_deref(),
            Some("A?")
        );
        assert_eq!(
            ask(json!({ "updates": [{ "name": "question_for_pi", "value": "B?" }] })).as_deref(),
            Some("B?")
        );
        assert_eq!(ask(json!({})), None);
    }
}
