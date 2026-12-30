use std::sync::Arc;

use pi_ext_sdk::{CancellationToken, Host, Result, ToolCtx, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::wait::wait_on_line;
use super::{CALL_TOOL, read_args};
use crate::app::App;
use crate::call::{Audience, CallBrief, CallDetails, Line, NewLine, Ready, dial, explain_failure};
use crate::config::{CallConfig, ConfirmPolicy};
use crate::error::Error;
use crate::history::History;
use crate::phone::{Target, resolve_target};
use crate::ui::{ConfirmChoice, ConfirmRequest, confirm_call};

fn parameters() -> Value {
    json!({
        "type": "object",
        "required": ["purpose", "tldr"],
        "properties": {
            "to": {
                "type": "string",
                "description": "Who to call: \"me\" for the user (the default), a saved contact name, or an E.164 number such as +15551234567.",
                "maxLength": 40
            },
            "purpose": {
                "type": "string",
                "description": "What the call is about, completing \"calling about …\", such as \"the Friday release\". Under 8 words.",
                "minLength": 2,
                "maxLength": 120
            },
            "tldr": {
                "type": "string",
                "description": "What they need to know, written to be spoken: two or three short sentences, no lists or markdown.",
                "minLength": 10,
                "maxLength": 1500
            },
            "questions": {
                "type": "array",
                "items": { "type": "string", "minLength": 3, "maxLength": 300 },
                "description": "Questions to get answered, most important first. One ask per question, answerable by voice. At most 8.",
                "maxItems": 8
            },
            "context": {
                "type": "string",
                "description": "Facts the voice agent may use to answer their follow-up questions. Never read out.",
                "maxLength": 4000
            },
            "callee_name": {
                "type": "string",
                "description": "The name of the person you are calling, when they are not a saved contact.",
                "maxLength": 60
            },
            "background": {
                "type": "boolean",
                "description": "Return right after dialing and deliver the transcript as a message when the call ends. Default: wait for the call to end."
            }
        }
    })
}

pub fn spec() -> ToolSpec {
    ToolSpec::new(
        CALL_TOOL,
        "Place a real phone call through Telnyx. A voice agent greets the callee, gives your TLDR, asks your questions one at a time, recaps the answers, and hangs up. Returns the outcome and the transcript. Calls cost money and reach real people.",
    )
    .label("Phone call")
    .prompt_snippet("Call the user or a contact by phone to give a TLDR and get answers")
    .guideline("Use phone_call when the user asks you to call them or someone else, or when they asked to be called for decisions you cannot make alone.")
    .guideline("The phone_call voice agent knows only what you pass: put everything the callee needs in tldr, questions, and context.")
    .guideline("Keep phone_call questions few and voice-friendly, with one ask per question, and the most important first.")
    .guideline("After phone_call returns, report the answers to the user and act on them. Call the same person again only if the user asks.")
    .guideline("Never use phone_call to reach emergency services or to make calls the user did not ask for.")
    .parameters(parameters())
    // Parallel calls would stack confirm dialogs and ring several phones at once.
    .execution_mode("sequential")
}

#[derive(Debug, Deserialize)]
struct Args {
    to: Option<String>,
    purpose: String,
    tldr: String,
    #[serde(default)]
    questions: Vec<String>,
    context: Option<String>,
    callee_name: Option<String>,
    #[serde(default)]
    background: bool,
}

pub async fn run(app: Arc<App>, args: Value, ctx: ToolCtx) -> Result<ToolResult> {
    let args: Args = read_args(CALL_TOOL, &parameters(), args)?;
    let ready = app.ready(ctx.host())?;
    let mut target = resolve_target(args.to.as_deref(), &ready.config)?;
    let callee_name = args.callee_name.as_deref().map(str::trim);
    if let Some(name) = callee_name.filter(|name| !name.is_empty())
        && target.name.is_none()
    {
        target.name = Some(name.to_owned());
    }
    let brief = CallBrief {
        purpose: args.purpose,
        tldr: args.tldr,
        questions: args.questions,
        context: args.context,
    };
    let mut info = CallDetails {
        agent_name: Some(ready.config.agent_name.clone()),
        purpose: Some(brief.purpose.clone()),
        ..CallDetails::default()
    };

    match approve(&app, &ctx, &ready, &target, &brief).await? {
        ConfirmChoice::Call => {}
        ConfirmChoice::Save(name) => {
            info.saved_contact = Some(save_contact(&app, ctx.host(), &mut target, &name));
        }
        ConfirmChoice::Cancel => {
            let text = "The user declined this call. Do not call again unless they ask.";
            let declined = CallDetails {
                declined: true,
                ..info
            };
            return Ok(ToolResult::text(text).details(declined));
        }
    }

    let who = target.describe();
    let line = place(Placing {
        app: app.clone(),
        host: ctx.host().clone(),
        cancel: ctx.cancel_token().clone(),
        ready,
        target,
        brief,
        background: args.background,
        info,
    })
    .await?;
    if !line.is_background() {
        return wait_on_line(&app, &line, &ctx).await;
    }
    let record = line.record();
    let asks = if record.asks_pi {
        " If they ask you something, it arrives as a message: answer it at once with phone_reply and that call id."
    } else {
        ""
    };
    let text = format!(
        "Calling {who} now (call id {}). The transcript arrives as a message when the call ends.{asks} Keep working, and do not call them again meanwhile.",
        line.call_id
    );
    Ok(ToolResult::text(text).details(CallDetails {
        record: Some(record),
        background: true,
        ..line.info.clone()
    }))
}

/// Asks the user when the settings say so. Without a UI, such a call is refused.
async fn approve(
    app: &App,
    ctx: &ToolCtx,
    ready: &Ready,
    target: &Target,
    brief: &CallBrief,
) -> Result<ConfirmChoice> {
    let asks = match ready.config.confirm_calls {
        ConfirmPolicy::Always => true,
        ConfirmPolicy::Unlisted => !target.listed,
        ConfirmPolicy::Never => false,
    };
    if !asks {
        return Ok(ConfirmChoice::Call);
    }
    if !ctx.host().has_ui() {
        let text = format!(
            "Calling {} needs the user's confirmation, and pi has no UI in this mode. Ask the user to save the number as a contact with /telnyx.",
            target.describe()
        );
        return Err(Error::new(text).into());
    }
    let request = ConfirmRequest {
        target,
        brief,
        contacts: &ready.config.contacts,
    };
    tokio::select! {
        biased;
        () = ctx.cancelled() => Err(Error::new("The call was cancelled before dialing.").into()),
        choice = confirm_call(ctx.host(), &app.look, request) => Ok(choice?),
    }
}

/// Returns the sentence for the result, also when saving failed. The call goes on either way.
fn save_contact(app: &App, host: &Host, target: &mut Target, name: &str) -> String {
    let paths = app.paths(host);
    let saved = CallConfig::load(&paths).and_then(|mut config| {
        if let Some((taken, _)) = config.contacts.named(name) {
            return Err(Error::new(format!("{taken} already exists.")));
        }
        config.contacts.set(name, &target.number);
        config.save(&paths)
    });
    match saved {
        Ok(()) => {
            target.name = Some(name.to_owned());
            format!("Saved {name} as a contact.")
        }
        Err(error) => format!("Not saved as a contact: {error}"),
    }
}

struct Placing {
    app: Arc<App>,
    host: Host,
    cancel: CancellationToken,
    ready: Ready,
    target: Target,
    brief: CallBrief,
    background: bool,
    info: CallDetails,
}

/// Places the call in a task of its own. pi drops a cancelled tool call after a while, and a dial
/// that is on its way must still be hung up when its answer comes.
async fn place(placing: Placing) -> Result<Arc<Line>> {
    let (answer, placed) = oneshot::channel();
    tokio::spawn(async move {
        let _ = answer.send(placing.run().await.map(Unclaimed::new));
    });
    let unclaimed = placed
        .await
        .map_err(|_| Error::new("The call was cancelled before dialing."))??;
    Ok(unclaimed.claim())
}

impl Placing {
    async fn run(self) -> std::result::Result<Arc<Line>, Error> {
        let placed = dial(&self.ready, &self.target, &self.brief, true, &self.cancel).await;
        let placed = placed.map_err(|error| {
            if self.cancel.is_cancelled() {
                return error;
            }
            let doing = format!("placing the call to {}", self.target.describe());
            Error::new(explain_failure(&error, &doing))
        })?;
        let new = NewLine {
            placed,
            ready: self.ready,
            history: History::new(&self.app.paths(&self.host)),
            audience: Audience::Agent,
            to_owner: self.target.is_owner,
            background: self.background && !self.cancel.is_cancelled(),
            info: self.info,
        };
        Ok(self.app.open_line(&self.host, new).await)
    }
}

/// A live call that no tool waits for yet. It is hung up when nobody claims it.
struct Unclaimed(Option<Arc<Line>>);

impl Unclaimed {
    fn new(line: Arc<Line>) -> Self {
        Self(Some(line))
    }

    fn claim(mut self) -> Arc<Line> {
        self.0.take().expect("claimed once")
    }
}

impl Drop for Unclaimed {
    fn drop(&mut self) {
        if let Some(line) = self.0.take() {
            line.hang_up();
        }
    }
}
