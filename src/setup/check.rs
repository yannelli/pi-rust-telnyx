use std::time::Duration;

use crate::assistant::{Readiness, readiness};
use crate::config::{ApiKey, CallConfig, KeySource, Paths};
use crate::error::Result;
use crate::phone::format_number;
use crate::telnyx::{Assistant, Telnyx};
use crate::voice::summarize;

/// A health check should not hold up the first screen.
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// The configured voice agent when pi can brief it, or what is wrong with it.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentCheck {
    Healthy(Box<Assistant>),
    Problem(String),
}

/// Checks the voice agent against Telnyx.
pub async fn check_agent(
    client: &reqwest::Client,
    config: &CallConfig,
    key: Option<&ApiKey>,
) -> Result<AgentCheck> {
    let problem = |text: &str| Ok(AgentCheck::Problem(text.into()));
    let Some(key) = key else {
        return problem("No API key. Run setup.");
    };
    let Some(assistant_id) = &config.assistant_id else {
        return problem("No voice agent. Run setup.");
    };
    let telnyx = Telnyx::new(client.clone(), key, &config.base_url).with_timeout(CHECK_TIMEOUT);
    let assistant = match telnyx.assistant(assistant_id).await {
        Err(error) if error.is_rejected_key() => {
            return problem(match key.source {
                KeySource::Env => "Telnyx rejected TELNYX_API_KEY.",
                KeySource::File => "Telnyx rejected the saved API key. Run setup again.",
            });
        }
        answer => answer?,
    };
    let Some(assistant) = assistant else {
        return problem("The voice agent no longer exists in Telnyx. Run setup again.");
    };
    match readiness(&assistant) {
        Readiness::Ready => Ok(AgentCheck::Healthy(Box::new(assistant))),
        Readiness::NoPhoneLine => {
            problem("The voice agent has no phone line. Turn on telephony for it in the portal.")
        }
        Readiness::NeedsUpdate => {
            problem("The voice agent's script was changed in Telnyx. Run setup again.")
        }
    }
}

/// `/telnyx status` as text, for hosts without the TUI.
pub async fn status_lines(
    client: &reqwest::Client,
    paths: &Paths,
    config: &CallConfig,
    key: Option<&ApiKey>,
) -> Result<Vec<String>> {
    let number = |number: &Option<String>, missing: &str| {
        number
            .as_deref()
            .map_or_else(|| missing.to_owned(), format_number)
    };
    let contacts: Vec<&str> = config.contacts.iter().map(|(name, _)| name).collect();
    let mut lines = vec![
        format!("Config: {}", paths.config.display()),
        match key.map(|key| key.source) {
            Some(KeySource::Env) => "API key: TELNYX_API_KEY".to_owned(),
            Some(KeySource::File) => format!("API key: {}", paths.keys.display()),
            None => "API key: missing".to_owned(),
        },
        format!(
            "Calls you: {} {}",
            config.owner.name.as_deref().unwrap_or("?"),
            number(&config.owner.number, "(no number)")
        ),
        format!("Calls from: {}", number(&config.from, "missing")),
        format!(
            "Contacts: {}",
            if contacts.is_empty() {
                "none".to_owned()
            } else {
                contacts.join(", ")
            }
        ),
        format!(
            "Confirm calls: {} · max {} min · voicemail {}",
            config.confirm_calls.as_str(),
            config.max_minutes,
            if config.voicemail { "on" } else { "off" }
        ),
    ];
    let complete = key.is_some()
        && config.assistant_id.is_some()
        && config.from.is_some()
        && config.owner.number.is_some();
    if !complete {
        lines.push("Not ready. Run /telnyx setup.".into());
        return Ok(lines);
    }
    match check_agent(client, config, key).await? {
        AgentCheck::Problem(problem) => lines.push(format!("Not ready: {problem}")),
        AgentCheck::Healthy(assistant) => {
            lines.push(format!("Voice: {}", summarize(&assistant.settings)));
            lines.push(format!("Ready. Voice agent {}.", assistant.id));
        }
    }
    Ok(lines)
}
