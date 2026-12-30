//! What the tools, the command, and the events share in one pi session.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use pi_ext_sdk::{Host, NotifyType, warn};
use tokio::sync::Mutex;

use crate::call::{Line, Lines, NewLine, Ready, missing_setup};
use crate::config::{ApiKey, CallConfig, Paths};
use crate::error::Result;
use crate::history::History;
use crate::tools::{REPLY_TOOL, phone_reply};
use crate::ui::{Look, is_tui, show_live_calls, tell};

/// What the extension reads from its environment, once.
#[derive(Clone, Default)]
pub struct Environment {
    /// `TELNYX_API_KEY`
    pub api_key: Option<String>,
    /// `PI_REDUCED_MOTION=1`: draw spinners and the waveform still.
    pub reduced_motion: bool,
}

impl Environment {
    pub fn from_process() -> Self {
        Self {
            api_key: std::env::var("TELNYX_API_KEY").ok(),
            reduced_motion: std::env::var("PI_REDUCED_MOTION").is_ok_and(|value| value == "1"),
        }
    }
}

#[derive(Default)]
pub struct App {
    environment: Environment,
    client: OnceLock<reqwest::Client>,
    pub look: Arc<Look>,
    pub lines: Arc<Lines>,
    /// Whether pi knows the `phone_reply` tool.
    reply_registered: Mutex<bool>,
    widget_runs: AtomicBool,
}

impl App {
    pub fn new(environment: Environment) -> Self {
        Self {
            environment,
            ..Self::default()
        }
    }

    pub fn is_still(&self) -> bool {
        self.environment.reduced_motion
    }

    /// One client for every request, made for the first one.
    pub fn client(&self) -> &reqwest::Client {
        #[cfg(not(test))]
        let new = reqwest::Client::new;
        #[cfg(test)]
        let new = crate::tests::support::client;
        self.client.get_or_init(new)
    }

    pub fn paths(&self, host: &Host) -> Paths {
        Paths::new(&host.agent_dir())
    }

    pub fn key(&self, paths: &Paths) -> Result<Option<ApiKey>> {
        ApiKey::load(paths, self.environment.api_key.as_deref())
    }

    /// The settings and the client for a call, or what setup still has to do.
    pub fn ready(&self, host: &Host) -> Result<Ready> {
        let paths = self.paths(host);
        let config = CallConfig::load(&paths)?;
        Ready::new(config, self.key(&paths)?.as_ref(), self.client())
    }

    /// Follows a placed call, with the live widget and the events that pi needs for it.
    pub async fn open_line(self: &Arc<Self>, host: &Host, new: NewLine) -> Arc<Line> {
        if !self.widget_runs.swap(true, Ordering::Relaxed) {
            tokio::spawn(show_live_calls(
                host.clone(),
                self.look.clone(),
                self.lines.live.clone(),
                self.is_still(),
            ));
        }
        let line = self.lines.open(host, new);
        // The payload holds the whole run, so pi sends it only once there was a call.
        if let Err(error) = host.subscribe_events(&["agent_end"]).await {
            warn!("cannot follow the agent's turns: {}", error.message());
        }
        line
    }

    /// Offers `phone_reply` only while the voice agent may ask pi things.
    pub async fn sync_reply_tool(self: &Arc<Self>, host: &Host) -> Result<()> {
        let mut registered = self.reply_registered.lock().await;
        // Read under the lock, so quick changes in Settings end with the last one.
        let wanted = CallConfig::load(&self.paths(host))?.ask_pi;
        if !*registered {
            if wanted {
                phone_reply::register(self, host).await?;
                *registered = true;
            }
            return Ok(());
        }
        let mut active = host.active_tools().await?;
        if active.iter().any(|name| name == REPLY_TOOL) == wanted {
            return Ok(());
        }
        if wanted {
            active.push(REPLY_TOOL.to_owned());
        } else {
            active.retain(|name| name != REPLY_TOOL);
        }
        Ok(host.set_active_tools(&active).await?)
    }

    pub async fn start_session(self: &Arc<Self>, host: &Host) {
        let started = async {
            self.sync_reply_tool(host).await?;
            self.welcome(host)
        };
        if let Err(error) = started.await {
            tell(host, NotifyType::Warning, format!("pi-telnyx: {error}"));
        }
    }

    /// One notice on the first interactive start before setup.
    fn welcome(&self, host: &Host) -> Result<()> {
        if !is_tui(host) {
            return Ok(());
        }
        let paths = self.paths(host);
        let history = History::new(&paths);
        let (config, key) = (CallConfig::load(&paths)?, self.key(&paths)?);
        let is_set_up = missing_setup(&config, key.as_ref()).is_empty();
        if is_set_up || history.load()?.welcomed {
            return Ok(());
        }
        tell(
            host,
            NotifyType::Info,
            "pi-telnyx is installed. pi can now call you with a TLDR and its questions. Run /telnyx to set it up in about two minutes.",
        );
        history.mark_welcomed()
    }

    /// Calls go on at Telnyx with their own time limit. Only pi stops following them.
    pub fn end_session(&self, host: &Host) {
        let left = self.lines.leave_all();
        if !left.is_empty() {
            let text = format!(
                "Stopped following the call with {}. Its transcript is in the Telnyx portal.",
                left.join(", ")
            );
            tell(host, NotifyType::Warning, text);
        }
    }
}
