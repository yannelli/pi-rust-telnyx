use crate::assistant::{IncomingScript, new_assistant};
use crate::error::{Error, Result};
use crate::telnyx::{Assistant, Telnyx, Voice};

const PREFERRED_VOICE: &str = "Clara";
const MAX_ATTEMPTS: usize = 3;
/// English voices of Telnyx itself have a rank up to this.
const OWN_ENGLISH: u8 = 1;

/// English Telnyx Ultra voices first, then other Telnyx voices, then English from anyone else.
pub fn voice_rank(voice: &Voice) -> u8 {
    let language = voice.language.as_deref().unwrap_or_default();
    let base = language.split(['-', '_']).next().unwrap_or_default();
    let model = if voice.id.to_lowercase().starts_with("telnyx.ultra.") {
        0
    } else if voice.provider.eq_ignore_ascii_case("telnyx") {
        1
    } else {
        2
    };
    if base.eq_ignore_ascii_case("en") {
        model
    } else {
        model + 4
    }
}

/// The account's English Telnyx voices, best first.
fn setup_voices(mut voices: Vec<Voice>) -> Vec<Voice> {
    voices.retain(|voice| voice_rank(voice) <= OWN_ENGLISH);
    voices.sort_by_key(|voice| (voice_rank(voice), voice.name != PREFERRED_VOICE));
    voices
}

/// Creates the voice agent with a voice this account has. Telnyx documents voices that it then
/// rejects, so a rejected voice moves on to the next one, and last to the Telnyx default. A rejected
/// request creates nothing.
pub async fn create_voice_agent(
    telnyx: &Telnyx,
    script: &IncomingScript,
    max_minutes: u32,
) -> Result<Assistant> {
    let voices = match telnyx.voices().await {
        Ok(voices) => setup_voices(voices),
        // A key that cannot list voices can still create an agent.
        Err(error) if error.is_refusal() => Vec::new(),
        Err(error) => return Err(error),
    };
    for voice in voices.iter().take(MAX_ATTEMPTS) {
        let body = new_assistant(script, max_minutes, Some(&voice.id));
        match telnyx.create_assistant(&body).await {
            Err(error) if is_voice_rejection(&error) => {}
            created => return created,
        }
    }
    telnyx
        .create_assistant(&new_assistant(script, max_minutes, None))
        .await
}

fn is_voice_rejection(error: &Error) -> bool {
    let message = error.to_string().to_lowercase();
    let mut words = message.split(|c: char| !c.is_alphanumeric() && c != '_');
    error.is_invalid_value() && words.any(|word| word == "voice")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_english_telnyx_voices_with_clara_and_ultra_first() {
        let voice = |id: &str, name: &str, language: &str| Voice {
            id: id.into(),
            name: name.into(),
            provider: id.split('.').next().unwrap().to_lowercase(),
            language: Some(language.into()),
            ..Voice::default()
        };
        let voices = vec![
            voice("aws.Polly.Joanna", "Joanna", "en-US"),
            voice("Telnyx.KokoroTTS.af_heart", "Heart", "en-US"),
            voice("Telnyx.Ultra.u-sana", "Sana", "ur"),
            voice("Telnyx.Ultra.u-asher", "Asher", "en"),
            voice("Telnyx.Ultra.u-clara", "Clara", "en-US"),
        ];
        let names: Vec<String> = setup_voices(voices).into_iter().map(|v| v.name).collect();
        assert_eq!(names, ["Clara", "Asher", "Heart"]);
    }
}
