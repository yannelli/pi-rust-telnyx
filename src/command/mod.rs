//! `/telnyx` and its subcommands.

mod subcommand;

use std::sync::Arc;

use pi_ext_sdk::{CancellationToken, CommandCtx, Host, NotifyType, Result};

pub use subcommand::{complete, subcommands};

use self::subcommand::Subcommand;
use crate::account::Account;
use crate::app::App;
use crate::call::{Audience, CallBrief, CallDetails, NewLine, dial, explain_failure};
use crate::config::{CallConfig, Paths};
use crate::error::Error;
use crate::history::History;
use crate::incoming::sync_incoming_greeting;
use crate::phone::resolve_target;
use crate::setup::{run_dialogs, status_lines};
use crate::telnyx::Telnyx;
use crate::ui::{
    ManagerAction, ManagerInput, Page, WizardInput, WizardResult, is_tui, open_manager,
    open_wizard, tell,
};

pub const NAME: &str = "telnyx";
pub const DESCRIPTION: &str = "Phone calls: manage, set up, test, or hang up";

/// Failures end up in a notification, since pi shows a failed command as a broken extension.
pub async fn run(app: Arc<App>, args: String, ctx: CommandCtx) -> Result<()> {
    let command = Command {
        paths: app.paths(ctx.host()),
        host: ctx.host().clone(),
        app,
    };
    let word = args.split_whitespace().next().unwrap_or_default();
    if let Err(error) = command.route(&word.to_lowercase()).await {
        tell(&command.host, NotifyType::Error, error.to_string());
    }
    Ok(())
}

struct Command {
    app: Arc<App>,
    host: Host,
    paths: Paths,
}

impl Command {
    async fn route(&self, word: &str) -> crate::error::Result<()> {
        match Subcommand::named(word) {
            Some(Subcommand::Test) => self.test_call().await,
            Some(Subcommand::Hangup) => self.hang_up().await,
            Some(Subcommand::Setup) if !is_tui(&self.host) => self.set_up_in_dialogs().await,
            _ if !is_tui(&self.host) => self.print_status().await,
            Some(Subcommand::Setup) => match self.set_up().await? {
                WizardResult::ChooseVoice => self.manage(Some(Page::Voice)).await,
                _ => Ok(()),
            },
            Some(Subcommand::Open(page)) => self.manage(Some(page)).await,
            Some(Subcommand::Status) => self.manage(None).await,
            None if word.is_empty() => self.manage(None).await,
            None => {
                let names: Vec<&str> = subcommands().map(|(name, _)| name).collect();
                let text = format!(
                    "Unknown subcommand \"{word}\". Run /telnyx, or use {}.",
                    names.join(", ")
                );
                tell(&self.host, NotifyType::Warning, text);
                Ok(())
            }
        }
    }

    /// The manager, opened again after setup or a hangup, so it shows how things are now.
    async fn manage(&self, first: Option<Page>) -> crate::error::Result<()> {
        let mut page = first;
        loop {
            match self.show_manager(page.take()).await? {
                ManagerAction::Close => return Ok(()),
                ManagerAction::TestCall => return self.test_call().await,
                ManagerAction::Setup => match self.set_up().await? {
                    WizardResult::CallMe => return Ok(()),
                    WizardResult::ChooseVoice => page = Some(Page::Voice),
                    WizardResult::Left | WizardResult::Finished => {}
                },
                ManagerAction::HangUp(call_id) => match self.app.lines.hang_up(&call_id).await {
                    Ok(()) => tell(&self.host, NotifyType::Info, "Hanging up."),
                    Err(error) => tell(&self.host, NotifyType::Warning, error.to_string()),
                },
            }
        }
    }

    async fn show_manager(&self, first: Option<Page>) -> crate::error::Result<ManagerAction> {
        let config = CallConfig::load(&self.paths)?;
        let key = self.app.key(&self.paths)?;
        let calls = History::new(&self.paths).load()?.calls;
        let account = match (&key, &config.assistant_id) {
            (Some(key), Some(assistant_id)) => {
                let client = self.app.client().clone();
                let telnyx = Telnyx::new(client.clone(), key, &config.base_url);
                Some(Account::new(telnyx, client, assistant_id.clone()))
            }
            _ => None,
        };
        let notices = |config: &CallConfig| (config.disclose_ai, config.announce_recording);
        let before = notices(&config);
        let telnyx = account.as_ref().map(|account| account.telnyx.clone());
        let input = ManagerInput {
            paths: self.paths.clone(),
            config,
            key,
            calls,
            account,
        };
        let (action, config) = open_manager(&self.host, &self.app, input, first).await?;
        if notices(&config) != before {
            self.update_incoming_greeting(telnyx, &config).await;
        }
        Ok(action)
    }

    /// Runs when the manager closes, since Telnyx keeps only ten versions of an assistant and both
    /// notices then go in one update.
    async fn update_incoming_greeting(&self, telnyx: Option<Telnyx>, config: &CallConfig) {
        let problem = match telnyx {
            Some(telnyx) => match sync_incoming_greeting(&telnyx, config).await {
                Ok(()) => return,
                Err(error) => {
                    format!("Saved locally. Incoming greeting not updated: {error}")
                }
            },
            None if config.assistant_id.is_some() => {
                "Saved locally. Updating the incoming greeting needs a Telnyx API key.".into()
            }
            None => return,
        };
        tell(&self.host, NotifyType::Warning, problem);
    }

    async fn set_up(&self) -> crate::error::Result<WizardResult> {
        let input = WizardInput {
            client: self.app.client().clone(),
            paths: self.paths.clone(),
            config: CallConfig::load(&self.paths)?,
            key: self.app.key(&self.paths)?,
            still: self.app.is_still(),
        };
        let result = open_wizard(&self.host, &self.app.look, input).await?;
        match result {
            WizardResult::CallMe => self.test_call().await?,
            WizardResult::Finished => tell(
                &self.host,
                NotifyType::Info,
                "Phone calls are ready. Ask pi to call you, or run /telnyx test.",
            ),
            WizardResult::Left | WizardResult::ChooseVoice => {}
        }
        Ok(result)
    }

    async fn set_up_in_dialogs(&self) -> crate::error::Result<()> {
        let config = CallConfig::load(&self.paths)?;
        let key = self.app.key(&self.paths)?;
        run_dialogs(&self.host, self.app.client(), &self.paths, &config, key)
            .await
            .map(drop)
    }

    async fn print_status(&self) -> crate::error::Result<()> {
        let config = CallConfig::load(&self.paths)?;
        let key = self.app.key(&self.paths)?;
        let lines = status_lines(self.app.client(), &self.paths, &config, key.as_ref()).await?;
        tell(&self.host, NotifyType::Info, lines.join("\n"));
        Ok(())
    }

    /// Calls the owner without blocking pi. The live widget shows the call.
    async fn test_call(&self) -> crate::error::Result<()> {
        let ready = self.app.ready(&self.host).map_err(|error| {
            let text = error.to_string();
            Error::new(text.replace("Ask the user to run", "Run"))
        })?;
        let target = resolve_target(None, &ready.config)?;
        let brief = CallBrief {
            purpose: "a test of phone calls from pi".into(),
            tldr: "This is a test call from the pi-telnyx extension. If you can hear me, calls from pi work.".into(),
            questions: vec!["Can you hear me clearly?".into()],
            context: None,
        };
        let never = CancellationToken::new();
        let placed = dial(&ready, &target, &brief, false, &never)
            .await
            .map_err(|error| Error::new(explain_failure(&error, "placing the test call")))?;
        let text = format!(
            "Calling {}. Pick up to meet {}.",
            target.describe(),
            ready.config.agent_name
        );
        tell(&self.host, NotifyType::Info, text);
        let new = NewLine {
            placed,
            ready,
            history: History::new(&self.paths),
            audience: Audience::User,
            to_owner: true,
            background: true,
            info: CallDetails {
                purpose: Some(brief.purpose),
                ..CallDetails::default()
            },
        };
        self.app.open_line(&self.host, new).await;
        Ok(())
    }

    async fn hang_up(&self) -> crate::error::Result<()> {
        let live = self.app.lines.live.list();
        let call = match live.as_slice() {
            [] => {
                tell(&self.host, NotifyType::Info, "No calls in progress.");
                return Ok(());
            }
            [call] => call,
            calls => {
                let labels: Vec<String> = calls
                    .iter()
                    .map(|call| format!("{} · {}", call.who, call.purpose))
                    .collect();
                let picked = self.host.select("Hang up which call?", &labels).await?;
                let picked = picked.and_then(|picked| labels.iter().position(|l| *l == picked));
                match picked {
                    Some(index) => &calls[index],
                    None => return Ok(()),
                }
            }
        };
        self.app.lines.hang_up(&call.call_id).await?;
        let text = format!("Hanging up on {}.", call.who);
        tell(&self.host, NotifyType::Info, text);
        Ok(())
    }
}
