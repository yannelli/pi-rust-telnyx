//! What `/telnyx voice` and the recording keys in Recent calls do with Telnyx.

use std::time::Duration;

use pi_ext_sdk::Host;
use reqwest::Url;
use serde_json::{Value, json};

use super::audio::play;
use crate::assistant::IncomingScript;
use crate::config::CallConfig;
use crate::error::{Error, Result};
use crate::json::{same_object, without_nulls};
use crate::telnyx::{Assistant, AssistantSettings, Section, Telnyx, describe_transport_error};

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// The changed sections, whole, so fields pi does not show keep their values however Telnyx merges
/// them.
fn changed_sections(before: &AssistantSettings, draft: &AssistantSettings) -> Value {
    let mut body = json!({});
    for section in Section::ALL {
        if !same_object(before.section(section), draft.section(section)) {
            body[section.key()] = Value::Object(without_nulls(draft.section(section)));
        }
    }
    body
}

/// Saves every change in one update, since Telnyx keeps only the last 10 versions of an assistant.
pub async fn save_settings(
    telnyx: &Telnyx,
    config: &CallConfig,
    assistant: &Assistant,
    draft: &AssistantSettings,
) -> Result<Assistant> {
    let mut body = changed_sections(&assistant.settings, draft);
    if draft.records_calls() != assistant.records_calls() {
        let script = IncomingScript::new(config, draft.records_calls(), config.say_owner);
        let variables = script.apply_to(&assistant.dynamic_variables);
        body["dynamic_variables"] = Value::Object(variables);
    }
    telnyx.update_assistant(&assistant.id, &body).await
}

/// Speaks a sentence in the voice on this machine.
pub async fn play_sample(
    host: &Host,
    telnyx: &Telnyx,
    voice: &str,
    agent_name: &str,
) -> Result<()> {
    let words =
        format!("Hi, it's {agent_name}. The build passed, and I have one quick question for you.");
    play(host, &telnyx.speak(voice, &words).await?, "mp3").await
}

/// Plays a call's recording. False when Telnyx has none.
pub async fn play_recording(
    host: &Host,
    client: &reqwest::Client,
    telnyx: &Telnyx,
    call_id: &str,
) -> Result<bool> {
    let Some(recording) = telnyx.recording(call_id).await? else {
        return Ok(false);
    };
    let audio = download(client, &recording.url).await?;
    let is_wav = Url::parse(&recording.url).is_ok_and(|url| url.path().ends_with(".wav"));
    play(host, &audio, if is_wav { "wav" } else { "mp3" }).await?;
    Ok(true)
}

/// The link carries its own access token, so it gets no API key and stays out of errors.
async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    #[cfg(test)]
    let _clock = crate::tests::support::hold_clock();
    let failed = |error| {
        let reason = describe_transport_error(error, DOWNLOAD_TIMEOUT);
        Error::unreachable(format!("Could not download the recording: {reason}"))
    };
    let request = client.get(url).timeout(DOWNLOAD_TIMEOUT);
    let response = request.send().await.map_err(failed)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(Error::new(format!(
            "Telnyx answered {status} for the recording."
        )));
    }
    Ok(response.bytes().await.map_err(failed)?.to_vec())
}

/// Deletes a call's recording from Telnyx. False when there is none.
pub async fn delete_recording(telnyx: &Telnyx, call_id: &str) -> Result<bool> {
    match telnyx.recording(call_id).await? {
        Some(recording) => telnyx.delete_recording(&recording.id).await.map(|()| true),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Object;
    use crate::tests::support::assistant;
    use crate::voice::VoiceSetting;

    #[test]
    fn sends_changed_sections_whole_without_nulls_and_leaves_the_rest_out() {
        let mut stored = assistant().settings;
        stored
            .telephony
            .insert("greeting_delay_ms".into(), Value::Null);
        stored
            .telephony
            .insert("fallback_destination".into(), json!("+15550001111"));
        let mut draft = stored.clone();
        VoiceSetting::Recording.write(&mut draft, json!(true));
        VoiceSetting::Redaction.write(&mut draft, json!(["pci"]));

        let body = changed_sections(&stored, &draft);
        let sections: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(sections, ["telephony_settings"]);
        let telephony: &Object = body["telephony_settings"].as_object().unwrap();
        assert_eq!(telephony["fallback_destination"], "+15550001111");
        assert!(!telephony.contains_key("greeting_delay_ms"));
        assert_eq!(
            telephony["recording_settings"],
            json!({ "enabled": true, "redaction": ["pci"] })
        );
    }
}
