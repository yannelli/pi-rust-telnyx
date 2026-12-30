//! `/telnyx setup` with plain dialogs, for RPC clients that cannot show the wizard.

use pi_ext_sdk::Host;
use tokio::sync::mpsc;

use super::{API_KEYS_URL, AgentChoice, BUY_NUMBER_URL, SetupChoices, SetupPlan};
use crate::assistant::{Readiness, readiness};
use crate::config::{ApiKey, CallConfig, KeySource, Paths};
use crate::error::{Error, Result};
use crate::phone::{format_number, parse_e164};
use crate::telnyx::{Assistant, PhoneNumber, Telnyx};

const CREATE: &str = "Create a new voice agent (recommended)";

/// Returns the saved config, or `None` when the user left a dialog.
pub async fn run_dialogs(
    host: &Host,
    client: &reqwest::Client,
    paths: &Paths,
    config: &CallConfig,
    stored: Option<ApiKey>,
) -> Result<Option<CallConfig>> {
    if !host.has_ui() {
        return Err(Error::new(format!(
            "/telnyx setup needs a UI. Edit {} instead.",
            paths.config.display()
        )));
    }
    let Some(key) = ask_key(host, stored).await? else {
        return Ok(None);
    };
    let telnyx = Telnyx::new(client.clone(), &key, &config.base_url);
    let choices = SetupChoices::load(&telnyx).await?;

    let owner_name = config.owner.name.as_deref();
    let Some(owner_name) = ask(host, "Your first name", owner_name).await? else {
        return Ok(None);
    };
    let phone = config.owner.number.as_deref().map(format_number);
    let title = "Your phone number, with country code";
    let Some(phone) = ask(host, title, phone.as_deref()).await? else {
        return Ok(None);
    };
    let owner_number = parse_e164(&phone).ok_or_else(|| {
        Error::new(format!(
            "\"{phone}\" is not a phone number with a country code, such as +1 555 123 4567."
        ))
    })?;
    let title = "The voice agent's name";
    let Some(agent_name) = ask(host, title, Some(&config.agent_name)).await? else {
        return Ok(None);
    };
    let Some(agent) = pick_agent(host, choices.assistants).await? else {
        return Ok(None);
    };
    let Some(number) = pick_number(host, choices.numbers).await? else {
        return Ok(None);
    };

    let plan = SetupPlan {
        key,
        owner_name,
        owner_number,
        agent_name,
        agent,
        number,
    };
    let summary: Vec<String> = plan
        .tasks()
        .into_iter()
        .map(|task| match task.note {
            Some(note) => format!("• {}. {note}", task.label),
            None => format!("• {}", task.label),
        })
        .collect();
    if !host
        .confirm("Set up phone calls?", &summary.join("\n"))
        .await?
    {
        return Ok(None);
    }
    // The dialogs show no progress.
    let (events, _) = mpsc::unbounded_channel();
    let saved = plan.apply(&telnyx, paths, config, &events).await?;
    let from = saved.from.as_deref().map(format_number).unwrap_or_default();
    host.notify_info(format!(
        "Phone calls are ready. {} calls from {from}. Run /telnyx test to try it.",
        saved.agent_name
    ))
    .await?;
    Ok(Some(saved))
}

async fn ask_key(host: &Host, stored: Option<ApiKey>) -> Result<Option<ApiKey>> {
    if let Some(key) = stored {
        if key.source == KeySource::Env {
            host.notify_info("Using TELNYX_API_KEY from the environment.")
                .await?;
            return Ok(Some(key));
        }
        let title = "Replace the saved Telnyx API key?";
        if !host.confirm(title, "Choose No to keep it.").await? {
            return Ok(Some(key));
        }
    }
    let title = format!("Telnyx API key ({API_KEYS_URL})");
    let options = pi_ext_sdk::InputOptions {
        placeholder: Some("KEY0123…".into()),
        secret: true,
        ..Default::default()
    };
    let entered = host.input_with(&title, options).await?.unwrap_or_default();
    let entered = entered.trim();
    Ok((!entered.is_empty()).then(|| ApiKey::new(entered, KeySource::File)))
}

/// An empty answer keeps the current value.
async fn ask(host: &Host, title: &str, current: Option<&str>) -> Result<Option<String>> {
    let title = match current {
        Some(current) => format!("{title} (Enter keeps {current})"),
        None => title.to_owned(),
    };
    let Some(answer) = host.input(&title, current).await? else {
        return Ok(None);
    };
    let answer = answer.trim();
    if answer.is_empty() {
        return Ok(current.map(str::to_owned));
    }
    Ok(Some(answer.to_owned()))
}

async fn pick_agent(host: &Host, assistants: Vec<Assistant>) -> Result<Option<AgentChoice>> {
    let mut labels = vec![CREATE.to_owned()];
    labels.extend(assistants.iter().map(|assistant| {
        let state = match readiness(assistant) {
            Readiness::Ready => "ready",
            Readiness::NeedsUpdate => "pi will update it",
            Readiness::NoPhoneLine => "no phone line",
        };
        format!("{} ({state})", assistant.name)
    }));
    let title = "Which Telnyx AI Assistant should make the calls?";
    let Some(index) = pick(host, title, &labels).await? else {
        return Ok(None);
    };
    let Some(assistant) = index
        .checked_sub(1)
        .and_then(|index| assistants.into_iter().nth(index))
    else {
        return Ok(Some(AgentChoice::Create));
    };
    if readiness(&assistant) == Readiness::NoPhoneLine {
        return Err(Error::new(format!(
            "\"{}\" has no phone line. Turn on telephony for it in the Telnyx portal.",
            assistant.name
        )));
    }
    Ok(Some(AgentChoice::Existing(Box::new(assistant))))
}

async fn pick_number(host: &Host, numbers: Vec<PhoneNumber>) -> Result<Option<PhoneNumber>> {
    if numbers.is_empty() {
        return Err(Error::new(format!(
            "Your Telnyx account has no phone numbers. Buy one at {BUY_NUMBER_URL}."
        )));
    }
    let labels: Vec<String> = numbers
        .iter()
        .map(|number| {
            let formatted = format_number(&number.phone_number);
            match &number.connection_name {
                Some(name) => format!("{formatted} (on {name})"),
                None => formatted,
            }
        })
        .collect();
    let picked = pick(host, "Which number should calls come from?", &labels).await?;
    Ok(picked.and_then(|index| numbers.into_iter().nth(index)))
}

async fn pick(host: &Host, title: &str, labels: &[String]) -> Result<Option<usize>> {
    let picked = host.select(title, labels).await?;
    Ok(picked.and_then(|picked| labels.iter().position(|label| *label == picked)))
}
