use std::sync::Arc;

use pi_ext_sdk::{Host, Result, ToolCtx, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};

use super::wait::wait_on_line;
use super::{REPLY_TOOL, read_args};
use crate::app::App;
use crate::call::{CallDetails, explain_failure};
use crate::error::Error;

fn parameters() -> Value {
    json!({
        "type": "object",
        "required": ["message", "call_id"],
        "properties": {
            "message": {
                "type": "string",
                "description": "What to tell the person on the line: one or two short sentences, written to be spoken. No markdown, code, paths, or URLs.",
                "minLength": 1,
                "maxLength": 500
            },
            "call_id": {
                "type": "string",
                "description": "The call id from the question you are answering."
            }
        }
    })
}

fn spec() -> ToolSpec {
    let spec = ToolSpec::new(
        REPLY_TOOL,
        "Say something to the person on a live phone_call through the voice agent. Use it to answer a question the call sent you. For a call you are waiting on, it returns the next question or the finished transcript.",
    )
    .label("Phone reply")
    .prompt_snippet("Answer someone who is on a live phone call")
    .guideline("When a phone_call asks you something, a person is holding the phone. Call phone_reply right away, before any other work, with one or two short spoken sentences.")
    .guideline("For a live call question, skip long reasoning and searches. Make at most one quick lookup, and otherwise use phone_reply to say you will follow up.")
    .parameters(parameters())
    .execution_mode("sequential");
    // The renderers exist from the start, but the tool is registered only when asking pi is on.
    ToolSpec {
        render_call: true,
        render_result: true,
        ..spec
    }
}

pub async fn register(app: &Arc<App>, host: &Host) -> Result<()> {
    let app = app.clone();
    host.register_tool(spec(), move |args: Value, ctx| run(app.clone(), args, ctx))
        .await
}

#[derive(Debug, Deserialize)]
struct Args {
    message: String,
    call_id: String,
}

async fn run(app: Arc<App>, args: Value, ctx: ToolCtx) -> Result<ToolResult> {
    let args: Args = read_args(REPLY_TOOL, &parameters(), args)?;
    let line = app.lines.find(&args.call_id)?;
    let replied = tokio::select! {
        biased;
        // The wait below hangs up.
        () = ctx.cancelled() => Ok(()),
        replied = line.reply(&args.message) => replied,
    };
    match replied {
        Ok(()) if line.is_background() => {
            let text =
                "They are hearing it now. Another question or the transcript arrives as a message.";
            Ok(ToolResult::text(text).details(CallDetails::default()))
        }
        Err(error) if line.is_open() => {
            let doing = "sending your words to the call";
            Err(Error::new(explain_failure(&error, doing)).into())
        }
        Err(error) if line.is_background() => Err(error.into()),
        // Also when they hung up while pi was answering: the transcript is the useful part then.
        _ => wait_on_line(&app, &line, &ctx).await,
    }
}
