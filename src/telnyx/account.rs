//! Phone numbers, TeXML applications, and stored provider keys.

use serde_json::{Value, json};

use super::http::{Telnyx, into_list, segment, unwrap_data};
use crate::error::Result;
use crate::json::{Object, number, object, text, without_nulls};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhoneNumber {
    pub id: String,
    pub phone_number: String,
    /// The application that its calls go to.
    pub connection_id: Option<String>,
    pub connection_name: Option<String>,
}

impl PhoneNumber {
    fn read(item: &Value) -> Option<Self> {
        Some(Self {
            id: text(item, "id")?,
            phone_number: text(item, "phone_number")?,
            connection_id: text(item, "connection_id"),
            connection_name: text(item, "connection_name"),
        })
    }
}

/// The TeXML application of an assistant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TexmlApp {
    id: String,
    friendly_name: Value,
    voice_url: Value,
    inbound: Object,
}

impl TexmlApp {
    /// How many people can be on the line at once. `None` for no limit.
    pub fn channel_limit(&self) -> Option<u32> {
        number(self.inbound.get("channel_limit")).map(|limit| limit as u32)
    }
}

/// The voice settings of a phone number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NumberVoice {
    pub inbound_call_screening: Option<String>,
}

impl Telnyx {
    pub async fn phone_numbers(&self) -> Result<Vec<PhoneNumber>> {
        let query = [("page[size]", "250")];
        let body = self.get("/phone_numbers", &query).await?;
        let items = into_list(body);
        Ok(items.iter().filter_map(PhoneNumber::read).collect())
    }

    /// The id of one number. The filter takes digits only, and also matches parts of longer numbers.
    pub async fn phone_number_id(&self, e164: &str) -> Result<Option<String>> {
        let digits: String = e164.chars().filter(char::is_ascii_digit).collect();
        let query = [("filter[phone_number]", digits.as_str())];
        let body = self.get("/phone_numbers", &query).await?;
        let mut numbers = into_list(body).into_iter();
        let found = numbers.find(|item| item.get("phone_number").is_some_and(|n| n == e164));
        Ok(found.and_then(|item| text(&item, "id")))
    }

    /// Routes calls to the number to an application.
    pub async fn assign_number(&self, number_id: &str, connection_id: &str) -> Result<()> {
        let path = format!("/phone_numbers/{}", segment(number_id));
        self.patch(&path, &json!({ "connection_id": connection_id }))
            .await
            .map(drop)
    }

    pub async fn number_voice(&self, number_id: &str) -> Result<NumberVoice> {
        let body = self.get(&number_voice_path(number_id), &[]).await?;
        Ok(NumberVoice {
            inbound_call_screening: text(&unwrap_data(body), "inbound_call_screening"),
        })
    }

    pub async fn set_call_screening(&self, number_id: &str, screening: &str) -> Result<()> {
        let body = json!({ "inbound_call_screening": screening });
        self.patch(&number_voice_path(number_id), &body)
            .await
            .map(drop)
    }

    pub async fn texml_app(&self, id: &str) -> Result<TexmlApp> {
        let app = unwrap_data(self.get(&app_path(id), &[]).await?);
        let field = |key: &str| app.get(key).cloned().unwrap_or_default();
        Ok(TexmlApp {
            id: id.to_owned(),
            friendly_name: field("friendly_name"),
            voice_url: field("voice_url"),
            inbound: object(&app, "inbound"),
        })
    }

    /// The update needs the name and the voice URL, even when they stay the same.
    pub async fn set_channel_limit(&self, app: &TexmlApp, limit: Option<u32>) -> Result<()> {
        let mut inbound = without_nulls(&app.inbound);
        inbound.insert("channel_limit".into(), json!(limit));
        let body = json!({
            "friendly_name": app.friendly_name,
            "voice_url": app.voice_url,
            "inbound": inbound,
        });
        self.patch(&app_path(&app.id), &body).await.map(drop)
    }

    /// The names of the provider keys in Telnyx. It never returns the keys.
    pub async fn stored_keys(&self) -> Result<Vec<String>> {
        let secrets = self.get_all("/integration_secrets", &[]).await?;
        Ok(secrets
            .iter()
            .filter_map(|secret| text(secret, "identifier"))
            .collect())
    }

    pub async fn store_key(&self, name: &str, key: &str) -> Result<()> {
        let body = json!({ "identifier": name, "type": "bearer", "token": key });
        let stored = self.post("/integration_secrets", &body).await;
        stored.map(drop).map_err(|error| error.hiding(key))
    }
}

fn number_voice_path(number_id: &str) -> String {
    format!("/phone_numbers/{}/voice", segment(number_id))
}

fn app_path(id: &str) -> String {
    format!("/texml_applications/{}", segment(id))
}
