use std::collections::HashSet;

use super::*;
use crate::tests::support::assistant;
use crate::voice::names::{summarize, voice_name};

fn draft() -> AssistantSettings {
    assistant().settings
}

fn applying(draft: &AssistantSettings) -> Vec<VoiceSetting> {
    let all = VoiceSetting::ALL.into_iter();
    all.filter(|setting| setting.applies(draft)).collect()
}

#[test]
fn shows_what_telnyx_uses_for_unset_fields() {
    let empty = AssistantSettings::default();
    assert_eq!(VoiceSetting::Voice.describe(&empty), "Telnyx default");
    assert_eq!(VoiceSetting::Recording.describe(&empty), "on");
    assert_eq!(VoiceSetting::Noise.describe(&empty), "off");
    assert_eq!(summarize(&empty), "default voice · records calls");
    assert_eq!(
        summarize(&draft()),
        "Clara · noise cancelling · not recorded"
    );
}

#[test]
fn names_voices_by_model() {
    assert_eq!(voice_name("Telnyx.Ultra.Clara"), "Clara · Telnyx Ultra");
    assert_eq!(
        voice_name("Telnyx.Ultra.db6b0ed5-d5d3-463d-ae85-518a07d3c2b4"),
        "Telnyx Ultra voice"
    );
    assert_eq!(
        voice_name("minimax.speech-2.8-turbo.Goldie"),
        "Goldie · minimax speech-2.8-turbo"
    );
    assert_eq!(voice_name("Goldie"), "Goldie");
}

#[test]
fn offers_only_what_the_voice_the_engine_and_recording_support() {
    let mut draft = draft();
    let before = applying(&draft);
    assert!(before.contains(&VoiceSetting::Expressive));
    assert!(before.contains(&VoiceSetting::NoiseLevel));
    assert!(!before.contains(&VoiceSetting::Stability));
    assert!(!before.contains(&VoiceSetting::Redaction));

    VoiceSetting::Voice.write(&mut draft, json!("ElevenLabs.Default.abc"));
    VoiceSetting::Recording.write(&mut draft, json!(true));
    VoiceSetting::Noise.write(&mut draft, json!("krisp"));
    let after = applying(&draft);
    for setting in [
        VoiceSetting::Stability,
        VoiceSetting::ElevenKey,
        VoiceSetting::Redaction,
    ] {
        assert!(after.contains(&setting), "{setting:?}");
    }
    assert!(!after.contains(&VoiceSetting::Expressive));
    assert!(!after.contains(&VoiceSetting::NoiseLevel));
}

#[test]
fn drops_settings_that_the_new_voice_does_not_have() {
    let mut draft = draft();
    VoiceSetting::Speed.write(&mut draft, json!(1.2));
    VoiceSetting::Expressive.write(&mut draft, json!(true));
    VoiceSetting::Voice.write(&mut draft, json!("Telnyx.KokoroTTS.af_heart"));
    let voice = Value::Object(draft.voice);
    assert_eq!(voice, json!({ "voice": "Telnyx.KokoroTTS.af_heart" }));
}

#[test]
fn matches_the_noise_config_to_the_engine() {
    let mut draft = draft();
    VoiceSetting::Noise.write(&mut draft, json!("deepfilternet"));
    assert_eq!(
        draft.telephony["noise_suppression_config"],
        json!({ "mode": "advanced", "attenuation_limit": 100 })
    );
    VoiceSetting::Noise.write(&mut draft, json!("krisp"));
    assert!(!draft.telephony.contains_key("noise_suppression_config"));
}

#[test]
fn keeps_the_eager_threshold_at_or_below_the_turn_threshold() {
    let mut draft = draft();
    VoiceSetting::Patience.write(&mut draft, json!(0.6));
    assert_eq!(
        draft.transcription["settings"],
        json!({ "eot_threshold": 0.6, "eager_eot_threshold": 0.6 })
    );
    VoiceSetting::Patience.write(&mut draft, json!(0.9));
    assert_eq!(
        draft.transcription["settings"],
        json!({ "eot_threshold": 0.9, "eager_eot_threshold": 0.6 })
    );
    VoiceSetting::Transcriber.write(&mut draft, json!("deepgram/nova-3"));
    assert_eq!(draft.transcription["settings"], json!({}));
}

#[test]
fn counts_a_change_only_while_it_differs() {
    let before = draft();
    let mut draft = draft();
    VoiceSetting::CheckIn.write(&mut draft, json!(15));
    assert_eq!(changed_settings(&before, &draft), [VoiceSetting::CheckIn]);
    VoiceSetting::CheckIn.write(&mut draft, json!(10));
    assert_eq!(changed_settings(&before, &draft), []);
    // Telnyx may write a whole number with a fraction.
    VoiceSetting::CheckIn.write(&mut draft, json!(10.0));
    assert_eq!(changed_settings(&before, &draft), []);
}

#[test]
fn every_choice_has_a_label_of_its_own_and_every_fallback_is_a_choice() {
    let empty = AssistantSettings::default();
    for setting in VoiceSetting::ALL {
        let choices = setting.choices();
        assert_eq!(choices.is_empty(), setting.is_text(), "{setting:?}");
        let labels: HashSet<&String> = choices.iter().map(|choice| &choice.label).collect();
        assert_eq!(labels.len(), choices.len(), "{setting:?}");
        let fallback = setting.fallback();
        let is_choice = choices.iter().any(|choice| same(&choice.value, &fallback));
        assert!(is_choice || setting.is_text(), "{setting:?}");
        assert_ne!(setting.describe(&empty), "custom", "{setting:?}");
    }
}

#[test]
fn an_empty_text_removes_the_field() {
    let mut draft = draft();
    VoiceSetting::Keyterms.write(&mut draft, json!("Telnyx, pi"));
    assert_eq!(VoiceSetting::Keyterms.describe(&draft), "Telnyx, pi");
    VoiceSetting::Keyterms.write(&mut draft, json!(""));
    assert_eq!(draft.transcription["settings"], json!({}));
    assert_eq!(VoiceSetting::Keyterms.describe(&draft), "none");
}
