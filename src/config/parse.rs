use reqwest::Url;
use serde_json::{Map, Value};

use super::{CallConfig, ConfirmPolicy, Contacts};
use crate::error::{Error, Result};
use crate::phone::{Owner, parse_e164};

/// Reads one settings object and names the file and the field in each error.
struct Fields<'a> {
    source: &'a str,
    raw: &'a Map<String, Value>,
}

impl CallConfig {
    pub fn parse(raw: Value, source: &str) -> Result<Self> {
        let Value::Object(raw) = raw else {
            return Err(Error::new(format!("{source} must hold a JSON object.")));
        };
        let defaults = Self::default();
        let fields = Fields { source, raw: &raw };
        Ok(Self {
            assistant_id: fields.text("assistantId")?,
            texml_app_id: fields.text("texmlAppId")?,
            from: fields.number("from")?,
            agent_name: fields.text("agentName")?.unwrap_or(defaults.agent_name),
            owner: fields.owner()?,
            contacts: fields.contacts()?,
            confirm_calls: fields.confirm_calls()?,
            max_minutes: fields.whole("maxMinutes", defaults.max_minutes, 1, 240)?,
            ring_seconds: fields.whole("ringSeconds", defaults.ring_seconds, 5, 120)?,
            voicemail: fields.flag("voicemail", defaults.voicemail)?,
            keep_history: fields.flag("keepHistory", defaults.keep_history)?,
            say_owner: fields.flag("sayOwner", defaults.say_owner)?,
            ask_pi: fields.flag("askPi", defaults.ask_pi)?,
            disclose_ai: fields.flag("discloseAI", defaults.disclose_ai)?,
            announce_recording: fields.flag("announceRecording", defaults.announce_recording)?,
            base_url: fields.base_url()?.unwrap_or(defaults.base_url),
            stored: raw,
        })
    }
}

impl Fields<'_> {
    fn invalid(&self, field: &str, expected: &str) -> Error {
        Error::new(format!("{}: \"{field}\" must be {expected}.", self.source))
    }

    fn text(&self, field: &str) -> Result<Option<String>> {
        match self.raw.get(field) {
            None => Ok(None),
            Some(Value::String(text)) if !text.trim().is_empty() => {
                Ok(Some(text.trim().to_owned()))
            }
            Some(_) => Err(self.invalid(field, "a non-empty string")),
        }
    }

    fn number(&self, field: &str) -> Result<Option<String>> {
        self.raw
            .get(field)
            .map(|value| self.e164(field, value))
            .transpose()
    }

    fn e164(&self, field: &str, value: &Value) -> Result<String> {
        value
            .as_str()
            .and_then(parse_e164)
            .ok_or_else(|| self.invalid(field, "an E.164 number"))
    }

    fn owner(&self) -> Result<Owner> {
        let Some(value) = self.raw.get("owner") else {
            return Ok(Owner::default());
        };
        let owner = value.as_object().ok_or_else(|| {
            self.invalid(
                "owner",
                r#"an object such as {"name": "Ada", "number": "+15551234567"}"#,
            )
        })?;
        let name = match owner.get("name") {
            None => None,
            Some(Value::String(name)) => Some(name.trim().to_owned()).filter(|n| !n.is_empty()),
            Some(_) => return Err(self.invalid("owner.name", "a string")),
        };
        let number = owner
            .get("number")
            .map(|value| self.e164("owner.number", value))
            .transpose()?;
        Ok(Owner { name, number })
    }

    fn contacts(&self) -> Result<Contacts> {
        let mut contacts = Contacts::default();
        let Some(value) = self.raw.get("contacts") else {
            return Ok(contacts);
        };
        let entries = value
            .as_object()
            .ok_or_else(|| self.invalid("contacts", "an object of names to E.164 numbers"))?;
        for (name, number) in entries {
            let field = format!("contacts.{name}");
            let number = self.e164(&field, number)?;
            if name.trim().is_empty() {
                return Err(self.invalid(&field, "an E.164 number"));
            }
            contacts.set(name.trim(), &number);
        }
        Ok(contacts)
    }

    fn confirm_calls(&self) -> Result<ConfirmPolicy> {
        let Some(value) = self.raw.get("confirmCalls") else {
            return Ok(ConfirmPolicy::default());
        };
        ConfirmPolicy::ALL
            .into_iter()
            .find(|policy| value == policy.as_str())
            .ok_or_else(|| self.invalid("confirmCalls", r#""always", "unlisted", or "never""#))
    }

    fn whole(&self, field: &str, default: u32, min: u32, max: u32) -> Result<u32> {
        let Some(value) = self.raw.get(field) else {
            return Ok(default);
        };
        value
            .as_f64()
            .filter(|n| n.fract() == 0.0 && (f64::from(min)..=f64::from(max)).contains(n))
            .map(|n| n as u32)
            .ok_or_else(|| self.invalid(field, &format!("a whole number from {min} to {max}")))
    }

    fn flag(&self, field: &str, default: bool) -> Result<bool> {
        match self.raw.get(field) {
            None => Ok(default),
            Some(Value::Bool(on)) => Ok(*on),
            Some(_) => Err(self.invalid(field, "true or false")),
        }
    }

    fn base_url(&self) -> Result<Option<String>> {
        match self.raw.get("baseUrl") {
            None => Ok(None),
            Some(Value::String(url)) if is_allowed_base_url(url) => {
                Ok(Some(url.trim_end_matches('/').to_owned()))
            }
            Some(_) => Err(self.invalid("baseUrl", "an https URL, or http on localhost")),
        }
    }
}

/// The API key travels in every request, so plain HTTP is allowed only for a local mock server.
pub fn is_allowed_base_url(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| match url.scheme() {
        "https" => true,
        "http" => matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    })
}
