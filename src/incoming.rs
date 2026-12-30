//! What happens when someone calls the voice agent's number.

use serde_json::{Value, json};

use crate::assistant::{IncomingScript, has_briefable_greeting, incoming_greeting, says_owner};
use crate::call::GREETING_VARIABLE;
use crate::config::CallConfig;
use crate::error::{Error, Result};
use crate::json::without_nulls;
use crate::telnyx::{Assistant, Telnyx, TexmlApp};

/// What Telnyx does with a caller that looks like fraud.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpamPolicy {
    Disabled,
    FlagCalls,
    RejectCalls,
}

impl SpamPolicy {
    fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::FlagCalls => "flag_calls",
            Self::RejectCalls => "reject_calls",
        }
    }

    fn read(value: Option<&str>) -> Self {
        [Self::FlagCalls, Self::RejectCalls]
            .into_iter()
            .find(|policy| value == Some(policy.as_str()))
            .unwrap_or(Self::Disabled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingSettings {
    /// `None` for no limit.
    pub at_once: Option<u32>,
    pub spam: SpamPolicy,
    /// Anyone who knows the assistant's id can talk to it from a web page.
    pub web_calls: bool,
    /// Callers hear the owner's name.
    pub say_owner: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    pub assistant: Assistant,
    pub settings: IncomingSettings,
    app: TexmlApp,
    number_id: String,
}

impl Incoming {
    pub async fn load(telnyx: &Telnyx, config: &CallConfig) -> Result<Self> {
        let id = |id: &Option<String>| id.clone().unwrap_or_default();
        let (assistant_id, app_id, from) = (
            id(&config.assistant_id),
            id(&config.texml_app_id),
            id(&config.from),
        );
        let (assistant, app, number_id) = tokio::try_join!(
            telnyx.existing_assistant(&assistant_id),
            telnyx.texml_app(&app_id),
            telnyx.phone_number_id(&from),
        )?;
        let number_id = number_id.ok_or_else(|| {
            Error::new("The caller ID number is no longer in your Telnyx account. Run setup again.")
        })?;
        let screening = telnyx
            .number_voice(&number_id)
            .await?
            .inbound_call_screening;
        let web_calls = assistant
            .settings
            .telephony
            .get("supports_unauthenticated_web_calls");
        Ok(Self {
            settings: IncomingSettings {
                at_once: app.channel_limit(),
                spam: SpamPolicy::read(screening.as_deref()),
                web_calls: web_calls == Some(&Value::Bool(true)),
                say_owner: says_owner(&assistant),
            },
            assistant,
            app,
            number_id,
        })
    }

    /// Sends what changed, then reads everything back.
    pub async fn save(
        self,
        telnyx: &Telnyx,
        config: &CallConfig,
        next: IncomingSettings,
    ) -> Result<Self> {
        let before = &self.settings;
        if next.at_once != before.at_once {
            telnyx.set_channel_limit(&self.app, next.at_once).await?;
        }
        if next.spam != before.spam {
            telnyx
                .set_call_screening(&self.number_id, next.spam.as_str())
                .await?;
        }
        let mut body = json!({});
        if next.web_calls != before.web_calls {
            let mut telephony = without_nulls(&self.assistant.settings.telephony);
            telephony.insert(
                "supports_unauthenticated_web_calls".into(),
                json!(next.web_calls),
            );
            body["telephony_settings"] = Value::Object(telephony);
        }
        if next.say_owner != before.say_owner {
            let recorded = self.assistant.records_calls();
            let script = IncomingScript::new(config, recorded, next.say_owner);
            let variables = script.apply_to(&self.assistant.dynamic_variables);
            body["dynamic_variables"] = Value::Object(variables);
        }
        if body != json!({}) {
            telnyx.update_assistant(&self.assistant.id, &body).await?;
        }
        let saved = Self::load(telnyx, config).await?;
        if saved.settings != next {
            return Err(Error::new(
                "Telnyx did not take every change. The settings here show what it has now.",
            ));
        }
        Ok(saved)
    }
}

/// Caps how many people can be on the line at once, so a flood of calls cannot run up the bill.
pub async fn limit_incoming(telnyx: &Telnyx, app_id: &str, at_once: u32) -> Result<()> {
    let app = telnyx.texml_app(app_id).await?;
    telnyx.set_channel_limit(&app, Some(at_once)).await
}

/// Incoming calls use the greeting stored on Telnyx, also when pi is not running.
pub async fn sync_incoming_greeting(telnyx: &Telnyx, config: &CallConfig) -> Result<()> {
    let Some(assistant_id) = &config.assistant_id else {
        return Ok(());
    };
    let assistant = telnyx.existing_assistant(assistant_id).await?;
    if !has_briefable_greeting(&assistant) {
        return Err(Error::new("This voice agent uses its own greeting."));
    }
    let script = IncomingScript::new(config, assistant.records_calls(), says_owner(&assistant));
    let greeting = script.greeting();
    if incoming_greeting(&assistant) == greeting {
        return Ok(());
    }
    let mut variables = assistant.dynamic_variables.clone();
    variables.insert(GREETING_VARIABLE.into(), json!(greeting));
    let body = json!({ "dynamic_variables": variables });
    let updated = telnyx.update_assistant(&assistant.id, &body).await?;
    if incoming_greeting(&updated) != greeting {
        return Err(Error::new("Telnyx did not confirm the new greeting."));
    }
    Ok(())
}
