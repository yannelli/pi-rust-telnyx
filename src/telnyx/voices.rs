use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

use super::http::{Telnyx, into_list, segment};
use crate::error::{Error, Result};
use crate::json::text;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Voice {
    /// What `voice_settings.voice` takes, such as `Telnyx.KokoroTTS.af_heart`.
    pub id: String,
    pub name: String,
    pub provider: String,
    pub language: Option<String>,
    pub accent: Option<String>,
    pub gender: Option<String>,
    /// Not in Telnyx's list as of 2026-12-26. Read when it appears.
    pub age: Option<String>,
}

impl Voice {
    fn read(item: &Value) -> Option<Self> {
        let id = text(item, "id")?;
        let provider = text(item, "provider")?;
        let prefix = format!("{}.", provider.to_lowercase());
        let full = if id.to_lowercase().starts_with(&prefix) {
            id.clone()
        } else {
            format!("{provider}.{id}")
        };
        Some(Self {
            id: full,
            name: text(item, "name").unwrap_or(id),
            provider,
            language: text(item, "language"),
            accent: text(item, "accent"),
            gender: text(item, "gender"),
            age: text(item, "age"),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub id: String,
    pub url: String,
}

impl Telnyx {
    /// ElevenLabs voices are missing, since Telnyx lists them only with an ElevenLabs key.
    pub async fn voices(&self) -> Result<Vec<Voice>> {
        let body = self.get("/text-to-speech/voices", &[]).await?;
        let items = body.get("voices").and_then(Value::as_array);
        Ok(items
            .into_iter()
            .flatten()
            .filter_map(Voice::read)
            .collect())
    }

    /// `words` as MP3.
    pub async fn speak(&self, voice: &str, words: &str) -> Result<Vec<u8>> {
        let body = json!({ "voice": voice, "text": words, "output_type": "base64_output" });
        let answer = self.post("/text-to-speech/speech", &body).await?;
        let audio = text(&answer, "base64_audio")
            .or_else(|| text(answer.get("data")?, "base64_audio"))
            .and_then(|audio| BASE64_STANDARD.decode(audio).ok());
        audio.ok_or_else(|| Error::new("Telnyx returned no audio for this voice."))
    }

    /// `None` until Telnyx has finished the file, and for a call that was not recorded.
    pub async fn recording(&self, call_id: &str) -> Result<Option<Recording>> {
        let query = [("filter[call_control_id]", call_id)];
        let body = self.get("/recordings", &query).await?;
        let read = |item: &Value| {
            let urls = item.get("download_urls")?;
            Some(Recording {
                id: text(item, "id")?,
                url: text(urls, "mp3").or_else(|| text(urls, "wav"))?,
            })
        };
        Ok(into_list(body).iter().find_map(read))
    }

    /// A recording that is already gone is not an error.
    pub async fn delete_recording(&self, id: &str) -> Result<()> {
        match self.delete(&format!("/recordings/{}", segment(id))).await {
            Err(error) if !error.is_not_found() => Err(error),
            _ => Ok(()),
        }
    }
}
