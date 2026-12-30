use super::settings::noise_engine;
use crate::telnyx::AssistantSettings;

/// `Telnyx.Ultra.Clara` as `Clara · Telnyx Ultra`. A voice whose id ends in a UUID is `Telnyx Ultra
/// voice`.
pub fn voice_name(id: &str) -> String {
    let model = voice_model(id);
    let name = id.rsplit('.').next().unwrap_or(id);
    if model.is_empty() {
        name.to_owned()
    } else if is_uuid(name) {
        format!("{model} voice")
    } else {
        format!("{name} · {model}")
    }
}

/// `Telnyx.Ultra.Clara` as `Telnyx Ultra`. The model part may hold dots of its own, as in
/// `speech-2.8-turbo`.
pub fn voice_model(id: &str) -> String {
    let Some((provider, rest)) = id.split_once('.') else {
        return String::new();
    };
    match rest.rsplit_once('.') {
        Some((model, _)) => format!("{provider} {model}"),
        None => provider.to_owned(),
    }
}

fn is_uuid(name: &str) -> bool {
    let lengths: Vec<usize> = name.split('-').map(str::len).collect();
    lengths == [8, 4, 4, 4, 12] && name.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
}

/// One line for the first screen and `/telnyx status`.
pub fn summarize(settings: &AssistantSettings) -> String {
    let voice = settings.voice_id();
    let name = voice_name(voice);
    let mut parts = vec![if voice.is_empty() {
        "default voice"
    } else {
        name.split(" · ").next().unwrap_or(&name)
    }];
    if noise_engine(settings).is_some_and(|engine| engine != "disabled") {
        parts.push("noise cancelling");
    }
    parts.push(if settings.records_calls() {
        "records calls"
    } else {
        "not recorded"
    });
    parts.join(" · ")
}
