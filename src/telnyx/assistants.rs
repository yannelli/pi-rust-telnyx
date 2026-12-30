use serde_json::Value;

use super::http::{Telnyx, into_list, segment, unwrap_data};
use crate::error::{Error, Result};
use crate::json::{Object, object, set_object, text};

/// A section of an assistant that `/telnyx voice` edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Voice,
    Telephony,
    Transcription,
    Interruption,
}

impl Section {
    pub const ALL: [Self; 4] = [
        Self::Voice,
        Self::Telephony,
        Self::Transcription,
        Self::Interruption,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Voice => "voice_settings",
            Self::Telephony => "telephony_settings",
            Self::Transcription => "transcription",
            Self::Interruption => "interruption_settings",
        }
    }
}

/// The sections as Telnyx returned them, since a changed section goes back whole.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssistantSettings {
    pub voice: Object,
    pub telephony: Object,
    pub transcription: Object,
    pub interruption: Object,
}

impl AssistantSettings {
    pub fn section(&self, section: Section) -> &Object {
        match section {
            Section::Voice => &self.voice,
            Section::Telephony => &self.telephony,
            Section::Transcription => &self.transcription,
            Section::Interruption => &self.interruption,
        }
    }

    pub fn section_mut(&mut self, section: Section) -> &mut Object {
        match section {
            Section::Voice => &mut self.voice,
            Section::Telephony => &mut self.telephony,
            Section::Transcription => &mut self.transcription,
            Section::Interruption => &mut self.interruption,
        }
    }

    /// Telnyx records assistant calls unless the assistant turns it off.
    pub fn records_calls(&self) -> bool {
        let recording = self.telephony.get("recording_settings");
        recording.and_then(|settings| settings.get("enabled")) != Some(&Value::Bool(false))
    }

    pub fn voice_id(&self) -> &str {
        self.voice
            .get("voice")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// The language model fields, as Telnyx returned them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssistantModels {
    pub model: Option<String>,
    pub llm_api_key_ref: Option<String>,
    pub external_llm: Option<Object>,
    pub fallback_config: Option<Object>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Assistant {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub greeting: Option<String>,
    /// The TeXML application that places its calls.
    pub texml_app_id: Option<String>,
    pub dynamic_variables: Object,
    pub settings: AssistantSettings,
    pub models: AssistantModels,
    /// The version that takes calls now. Quality records name the version they measured.
    pub version_id: Option<String>,
    /// The function names of its tools.
    pub tool_names: Vec<String>,
}

impl Assistant {
    pub fn records_calls(&self) -> bool {
        self.settings.records_calls()
    }

    pub fn read(item: &Value) -> Option<Self> {
        let id = text(item, "id")?;
        let settings = AssistantSettings {
            voice: object(item, Section::Voice.key()),
            telephony: object(item, Section::Telephony.key()),
            transcription: object(item, Section::Transcription.key()),
            interruption: object(item, Section::Interruption.key()),
        };
        let app = settings.telephony.get("default_texml_app_id");
        let tools = item.get("tools").and_then(Value::as_array);
        Some(Self {
            name: text(item, "name").unwrap_or_else(|| id.clone()),
            instructions: text(item, "instructions").unwrap_or_default(),
            greeting: text(item, "greeting"),
            texml_app_id: app
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            dynamic_variables: object(item, "dynamic_variables"),
            models: AssistantModels {
                model: text(item, "model"),
                llm_api_key_ref: text(item, "llm_api_key_ref"),
                external_llm: set_object(item, "external_llm"),
                fallback_config: set_object(item, "fallback_config"),
            },
            version_id: text(item, "version_id"),
            tool_names: tools.into_iter().flatten().filter_map(tool_name).collect(),
            settings,
            id,
        })
    }
}

/// A tool's function name sits under the key named by its type.
fn tool_name(tool: &Value) -> Option<String> {
    let kind = tool.get("type")?.as_str()?;
    text(tool.get(kind)?, "name")
}

impl Telnyx {
    pub async fn assistants(&self) -> Result<Vec<Assistant>> {
        let body = self.get("/ai/assistants", &[]).await?;
        let items = into_list(body);
        Ok(items.iter().filter_map(Assistant::read).collect())
    }

    pub async fn assistant(&self, id: &str) -> Result<Option<Assistant>> {
        match self.get(&assistant_path(id), &[]).await {
            Err(error) if error.is_not_found() => Ok(None),
            answer => Ok(Assistant::read(&unwrap_data(answer?))),
        }
    }

    /// The assistant that setup chose. An error when it is gone.
    pub async fn existing_assistant(&self, id: &str) -> Result<Assistant> {
        self.assistant(id).await?.ok_or_else(|| {
            Error::new("The voice agent no longer exists in Telnyx. Run setup again.")
        })
    }

    pub async fn create_assistant(&self, body: &Value) -> Result<Assistant> {
        let answer = unwrap_data(self.post("/ai/assistants", body).await?);
        Assistant::read(&answer)
            .ok_or_else(|| Error::new("Telnyx created the assistant but returned no id."))
    }

    /// Changes the fields in `body` and leaves the rest.
    pub async fn update_assistant(&self, id: &str, body: &Value) -> Result<Assistant> {
        let answer = unwrap_data(self.post(&assistant_path(id), body).await?);
        Assistant::read(&answer)
            .ok_or_else(|| Error::new("Telnyx updated the assistant but returned no id."))
    }

    pub async fn shared_tool_named(&self, display_name: &str) -> Result<Option<String>> {
        let tools = self.get_all("/ai/tools", &[]).await?;
        let found = tools.iter().find(|tool| {
            tool.get("display_name")
                .is_some_and(|name| name == display_name)
        });
        Ok(found.and_then(|tool| text(tool, "id")))
    }

    pub async fn create_shared_tool(&self, definition: &Value) -> Result<Option<String>> {
        let answer = unwrap_data(self.post("/ai/tools", definition).await?);
        Ok(text(&answer, "id"))
    }

    pub async fn attach_tool(&self, assistant_id: &str, tool_id: &str) -> Result<()> {
        self.put(&tool_path(assistant_id, tool_id)).await.map(drop)
    }

    pub async fn detach_tool(&self, assistant_id: &str, tool_id: &str) -> Result<()> {
        let path = tool_path(assistant_id, tool_id);
        self.delete(&path).await.map(drop)
    }
}

fn assistant_path(id: &str) -> String {
    format!("/ai/assistants/{}", segment(id))
}

fn tool_path(assistant_id: &str, tool_id: &str) -> String {
    format!(
        "{}/tools/{}",
        assistant_path(assistant_id),
        segment(tool_id)
    )
}
