//! Whether pi can call, and the steps up to a ringing phone.

use std::time::Duration;

use pi_ext_sdk::CancellationToken;
use serde_json::json;
use tokio::time::Instant;

use super::ask::set_ask_tool;
use super::brief::Script;
use super::{CallBrief, CallRecord};
use crate::assistant::ASSISTANT_NAME;
use crate::config::{ApiKey, CallConfig};
use crate::error::{Error, Result};
use crate::json::{Object, without_nulls};
use crate::phone::Target;
use crate::telnyx::{Assistant, DialRequest, Telnyx};
use crate::time::iso_now;

/// A finished setup: everything a call needs.
#[derive(Debug, Clone)]
pub struct Ready {
    pub config: CallConfig,
    pub assistant_id: String,
    pub texml_app_id: String,
    pub from: String,
    pub telnyx: Telnyx,
}

/// What setup still has to save before pi can call.
pub fn missing_setup(config: &CallConfig, key: Option<&ApiKey>) -> Vec<&'static str> {
    [
        (key.is_none(), "an API key"),
        (config.assistant_id.is_none(), "a voice agent"),
        (config.texml_app_id.is_none(), "a TeXML application"),
        (config.from.is_none(), "a caller ID number"),
    ]
    .into_iter()
    .filter_map(|(missing, what)| missing.then_some(what))
    .collect()
}

impl Ready {
    /// Says what setup still has to do when something is missing.
    pub fn new(config: CallConfig, key: Option<&ApiKey>, client: &reqwest::Client) -> Result<Self> {
        let saved = (
            key,
            config.assistant_id.clone(),
            config.texml_app_id.clone(),
            config.from.clone(),
        );
        let (Some(key), Some(assistant_id), Some(texml_app_id), Some(from)) = saved else {
            return Err(Error::new(format!(
                "Phone calls are not set up: missing {}. Ask the user to run /telnyx setup.",
                missing_setup(&config, key).join(", ")
            )));
        };
        Ok(Self {
            telnyx: Telnyx::new(client.clone(), key, &config.base_url),
            assistant_id,
            texml_app_id,
            from,
            config,
        })
    }

    pub fn ring(&self) -> Duration {
        Duration::from_secs(self.config.ring_seconds.into())
    }

    pub fn time_limit(&self) -> Duration {
        Duration::from_secs(u64::from(self.config.max_minutes) * 60)
    }
}

/// A call that Telnyx accepted.
#[derive(Debug, Clone)]
pub struct Placed {
    pub record: CallRecord,
    /// Before the dial, since Telnyx creates the conversation after it.
    pub started: Instant,
}

/// Places the call. `cancel` stops it until the dial is sent and not after, since a dial without an
/// answer could still ring with no call id to hang up.
pub async fn dial(
    ready: &Ready,
    target: &Target,
    brief: &CallBrief,
    may_ask_pi: bool,
    cancel: &CancellationToken,
) -> Result<Placed> {
    let prepared = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(cancelled()),
        prepared = prepare(ready) => prepared?,
    };
    if cancel.is_cancelled() {
        return Err(cancelled());
    }

    let config = &ready.config;
    let can_ask_pi = may_ask_pi && config.ask_pi && prepared.ask_warning.is_none();
    let script = Script {
        brief,
        agent_name: &config.agent_name,
        owner_name: config.owner.name.as_deref(),
        callee_name: target.name.as_deref(),
        callee_is_owner: target.is_owner,
        max_minutes: config.max_minutes,
        recorded: prepared.recorded,
        notices: config.into(),
        can_ask_pi,
    };
    let (started, started_at) = (Instant::now(), iso_now());
    let call_id = ready
        .telnyx
        .dial(&DialRequest {
            texml_app_id: &ready.texml_app_id,
            assistant_id: &ready.assistant_id,
            from: &ready.from,
            to: &target.number,
            variables: script.variables(),
            time_limit: ready.time_limit(),
            ring: ready.ring(),
            detect_voicemail: config.voicemail,
        })
        .await?;
    let warnings: Vec<String> = [
        prepared.limit_warning,
        prepared.ask_warning.filter(|_| may_ask_pi),
    ]
    .into_iter()
    .flatten()
    .collect();
    let record = CallRecord {
        call_id,
        to: target.number.clone(),
        to_name: target.name.clone(),
        from: ready.from.clone(),
        questions: brief.questions.clone(),
        started_at,
        ended_at: None,
        outcome: None,
        end_reason: None,
        duration_secs: None,
        conversation_id: None,
        recorded: prepared.recorded,
        asks_pi: can_ask_pi,
        asks: Vec::new(),
        transcript: Vec::new(),
        warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
    };
    Ok(Placed { record, started })
}

fn cancelled() -> Error {
    Error::new("The call was cancelled before dialing.")
}

struct Prepared {
    /// Read for every call, since recording can also be turned on in the Telnyx portal.
    recorded: bool,
    limit_warning: Option<String>,
    ask_warning: Option<String>,
}

/// Brings the assistant in line with the settings here. A failure limits the call but does not stop
/// it.
async fn prepare(ready: &Ready) -> Result<Prepared> {
    let assistant = ready
        .telnyx
        .assistant(&ready.assistant_id)
        .await?
        .ok_or_else(|| {
            Error::new("the voice agent no longer exists. Ask the user to run /telnyx setup.")
        })?;
    let limit_warning = sync_time_limit(ready, &assistant).await;
    let ask_warning = set_ask_tool(&ready.telnyx, &assistant, ready.config.ask_pi)
        .await
        .err()
        .map(|error| {
            let reason = error.sentence();
            format!("The voice agent could not ask pi questions on this call: {reason}")
        });
    Ok(Prepared {
        recorded: assistant.records_calls(),
        limit_warning,
        ask_warning,
    })
}

const TELNYX_DEFAULT_LIMIT_SECS: f64 = 1_800.0;

/// The assistant's own limit also ends calls that pi places. On an assistant with other jobs it only
/// ever goes up.
async fn sync_time_limit(ready: &Ready, assistant: &Assistant) -> Option<String> {
    let telephony = &assistant.settings.telephony;
    let stored = telephony
        .get("time_limit_secs")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(TELNYX_DEFAULT_LIMIT_SECS);
    let wanted = ready.time_limit().as_secs();
    let too_short = stored < wanted as f64;
    let differs = if assistant.name == ASSISTANT_NAME {
        stored != wanted as f64
    } else {
        too_short
    };
    if !differs {
        return None;
    }
    let mut settings: Object = without_nulls(telephony);
    settings.insert("time_limit_secs".into(), json!(wanted));
    let update = json!({ "telephony_settings": settings });
    let error = ready
        .telnyx
        .update_assistant(&assistant.id, &update)
        .await
        .err()?;
    too_short.then(|| {
        format!(
            "Telnyx ends this call after {} minutes: {}",
            (stored / 60.0).round(),
            error.sentence()
        )
    })
}

/// A Telnyx failure as the agent should read it. A rejected key points at setup instead of the raw
/// response.
pub fn explain_failure(error: &Error, doing: &str) -> String {
    if error.is_rejected_key() {
        return format!(
            "Telnyx rejected the API key while {doing}. Ask the user to fix TELNYX_API_KEY if it is set, or to run /telnyx setup."
        );
    }
    format!("Telnyx failed while {doing}: {error}")
}
