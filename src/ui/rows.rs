//! The rows of `phone_call` and `phone_reply`, and the message of a background call.

use pi_ext_sdk::{Host, MessageRender, ToolCallRender, ToolResultRender};
use serde::Deserialize;
use serde_json::Value;

use super::Look;
use super::paint::{Paint, Tone};
use super::text::{single_line, wrap_styled};
use crate::call::{CallDetails, CallRecord, Outcome, Phase, Speaker, TranscriptLine, clock};

const RECAP_LINES: usize = 4;

pub async fn draw_call(look: &Look, host: &Host, request: ToolCallRender) -> Vec<String> {
    let paint = look.paint(host).await;
    wrap_styled(&call_header(&paint, &request.args), request.width)
}

pub async fn draw_reply(look: &Look, host: &Host, request: ToolCallRender) -> Vec<String> {
    let paint = look.paint(host).await;
    let message = request.args.get("message").and_then(Value::as_str);
    let quote = format!("\"{}\"", single_line(message.unwrap_or_default()));
    let title = paint.tone(Tone::ToolTitle, &paint.bold("phone_reply"));
    let row = format!("{title} {} {}", paint.accent("→"), paint.italic(&quote));
    wrap_styled(&row, request.width)
}

/// Live progress, a question from the call, or the finished call.
pub async fn draw_result(look: &Look, host: &Host, request: ToolResultRender) -> Vec<String> {
    let paint = look.paint(host).await;
    let details = read_details(request.result.get("details"));
    let expanded = request.options.expanded;
    let text = if request.options.is_partial {
        progress_text(&paint, &details)
    } else if details.record.is_none() && !details.declined {
        let tone = if request.context.is_error {
            Tone::Error
        } else {
            Tone::Muted
        };
        paint.tone(tone, &request.text())
    } else {
        let hint = expand_hint(look, host, expanded).await;
        result_text(&paint, &details, expanded, hint)
    };
    wrap_styled(&text, request.width)
}

/// A background call reports back as a message, drawn like the tool's own result.
pub async fn draw_message(look: &Look, host: &Host, request: MessageRender) -> Vec<String> {
    let paint = look.paint(host).await;
    let expanded = request.options.expanded;
    let details = read_details(request.message.get("details"));
    let title = paint.tone(Tone::ToolTitle, &paint.bold("phone_call"));
    let header = format!("{title} {}", paint.dim("· background call"));
    let body = if details.record.is_some() {
        let hint = expand_hint(look, host, expanded).await;
        result_text(&paint, &details, expanded, hint)
    } else {
        let content = request.message.get("content").and_then(Value::as_str);
        content.unwrap_or_default().to_owned()
    };
    let room = request.width.saturating_sub(2).max(1);
    wrap_styled(&format!("{header}\n{body}"), room)
        .into_iter()
        .map(|line| format!(" {line}"))
        .collect()
}

fn read_details(details: Option<&Value>) -> CallDetails {
    details
        .and_then(|details| CallDetails::deserialize(details).ok())
        .unwrap_or_default()
}

async fn expand_hint(look: &Look, host: &Host, expanded: bool) -> Option<String> {
    if expanded {
        return None;
    }
    let key = look.expand_key(host).await?;
    Some(format!("{key} for the full transcript"))
}

/// phone_call → who · why · how many questions
fn call_header(paint: &Paint, args: &Value) -> String {
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(single_line);
    let to = text("to").unwrap_or_default();
    let to = if to.trim().is_empty() {
        "me"
    } else {
        to.trim()
    };
    let mut parts = vec![paint.accent(&format!("→ {to}"))];
    if let Some(purpose) = text("purpose").filter(|purpose| !purpose.is_empty()) {
        parts.push(paint.muted(&purpose));
    }
    let questions = args.get("questions").and_then(Value::as_array);
    match questions.map_or(0, Vec::len) {
        0 => {}
        1 => parts.push(paint.dim("1 question")),
        count => parts.push(paint.dim(&format!("{count} questions"))),
    }
    if args.get("background") == Some(&Value::Bool(true)) {
        parts.push(paint.dim("in the background"));
    }
    let title = paint.tone(Tone::ToolTitle, &paint.bold("phone_call"));
    format!("{title} {}", parts.join(&paint.dim(" · ")))
}

/// One line while the call runs.
fn progress_text(paint: &Paint, details: &CallDetails) -> String {
    let Some(record) = &details.record else {
        return paint.dim("Dialing…");
    };
    let who = paint.bold(&single_line(&record.who()));
    let time = paint.dim(&clock(details.elapsed_secs.unwrap_or_default()));
    match details.phase {
        Some(Phase::Connected) => {
            let said = record.transcript.last().map(|line| {
                let speaker = match line.speaker {
                    Speaker::Callee => "they said",
                    Speaker::Agent => "agent said",
                };
                format!(" {} {}", paint.muted(speaker), quoted(paint, &line.text))
            });
            let live = paint.success("● Live");
            format!("{live} {time} {who}{}", said.unwrap_or_default())
        }
        Some(Phase::Ended) => format!(
            "{} {time} {}",
            paint.muted("■ Ended"),
            paint.muted("collecting the transcript…")
        ),
        Some(Phase::Dialing) | None => format!(
            "{} {time} {who} {}",
            paint.accent("◌ Calling"),
            paint.dim("ringing…")
        ),
    }
}

fn quoted(paint: &Paint, text: &str) -> String {
    paint.italic(&format!("\"{}\"", single_line(text)))
}

/// The outcome, then the recap or, expanded, the questions and the whole transcript.
fn result_text(
    paint: &Paint,
    details: &CallDetails,
    expanded: bool,
    hint: Option<String>,
) -> String {
    if details.declined {
        return paint.muted("Not called. You declined.");
    }
    let Some(record) = &details.record else {
        return String::new();
    };
    let who = paint.bold(&single_line(&record.who()));
    if let Some(question) = &details.question {
        return format!(
            "{} {who} {} {}",
            paint.success("● Live"),
            paint.muted("asks"),
            quoted(paint, question)
        );
    }
    if details.background && record.outcome.is_none() {
        return format!(
            "{} Calling {who} in the background. {}",
            paint.accent("↗"),
            paint.muted("The transcript arrives as a message.")
        );
    }

    let mut lines = vec![facts(paint, record)];
    if let Some(warning) = &record.warning {
        lines.push(paint.warning(&format!("! {}", single_line(warning))));
    }
    if let Some(saved) = &details.saved_contact {
        lines.push(paint.muted(&single_line(saved)));
    }
    let agent = details.agent_name.as_deref().unwrap_or("Agent");
    let say = |line: &TranscriptLine| {
        let speaker = match line.speaker {
            Speaker::Agent => paint.accent(&single_line(agent)),
            Speaker::Callee => {
                let callee = record.callee_first_name().unwrap_or("Them");
                paint.success(&single_line(callee))
            }
        };
        format!("{speaker}{} {}", paint.dim(":"), single_line(&line.text))
    };

    if expanded {
        if !record.questions.is_empty() {
            lines.extend([String::new(), paint.muted("Questions")]);
            let numbered = record.questions.iter().enumerate();
            lines.extend(numbered.map(|(index, question)| {
                let number = paint.accent(&format!("{}.", index + 1));
                format!("{number} {}", single_line(question))
            }));
        }
        if !record.transcript.is_empty() {
            lines.extend([String::new(), paint.muted("Transcript")]);
            lines.extend(record.transcript.iter().map(say));
        }
        return lines.join("\n");
    }

    let earlier = record.transcript.len().saturating_sub(RECAP_LINES);
    if earlier > 0 {
        let noun = if earlier == 1 { "line" } else { "lines" };
        lines.push(paint.dim(&format!("… {earlier} earlier {noun}")));
    }
    lines.extend(record.transcript[earlier..].iter().map(say));
    if let Some(hint) = hint {
        lines.push(paint.dim(&hint));
    }
    lines.join("\n")
}

/// How the call went, how long it took, and why it ended.
fn facts(paint: &Paint, record: &CallRecord) -> String {
    let (tone, text) = match record.outcome {
        Some(Outcome::Completed) => (Tone::Success, "✓ Call completed"),
        Some(Outcome::NoResponse) => (Tone::Warning, "! Nobody spoke, probably voicemail"),
        Some(Outcome::NotAnswered) => (Tone::Warning, "! Not answered"),
        Some(Outcome::HungUp) => (Tone::Muted, "■ Hung up from pi"),
        Some(Outcome::TimedOut) => (Tone::Error, "✕ Still running at the deadline"),
        None => (Tone::Accent, "… In progress"),
    };
    let mut facts = vec![paint.bold(&paint.tone(tone, text))];
    if let Some(secs) = record.duration_secs {
        facts.push(paint.muted(&clock(secs)));
    }
    let reason = match record.end_reason.as_deref() {
        Some("assistant_hangup") => "the voice agent hung up",
        Some("user_hangup") => "they hung up",
        Some("timeout") => "silence or the time limit",
        Some("transfer") => "transferred",
        Some("error") => "a Telnyx error",
        _ => "",
    };
    if !reason.is_empty() {
        facts.push(paint.muted(reason));
    }
    facts.join(&paint.dim(" · "))
}

#[cfg(test)]
mod tests;
