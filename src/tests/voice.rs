//! `/telnyx voice`

use serde_json::{Value, json};

use super::pi::Pi;
use super::telnyx::{World, fail};

fn world() -> World {
    let voice = |id: &str, name: &str, provider: &str, language: &str, gender: &str| json!({ "id": id, "name": name, "provider": provider, "language": language, "gender": gender });
    World {
        voices: vec![
            voice("Polly.Generative.Lucia", "Lucia", "aws", "es-ES", "Female"),
            voice(
                "Telnyx.KokoroTTS.am_adam",
                "Adam",
                "telnyx",
                "en-US",
                "Male",
            ),
            voice("Telnyx.Ultra.Clara", "Clara", "telnyx", "en-US", "Female"),
            voice("Telnyx.Ultra.Asher", "Asher", "telnyx", "en", "Male"),
        ],
        ..World::default()
    }
}

async fn open(world: World) -> Pi {
    let mut pi = Pi::tui(world).await;
    pi.command("voice").await;
    pi.screen("▸ Voice").await;
    pi.screen("About $").await;
    pi
}

fn saves(pi: &Pi) -> Vec<Value> {
    pi.telnyx.world().sent("POST", "/ai/assistants/assistant-1")
}

#[tokio::test(start_paused = true)]
async fn groups_the_settings_and_explains_the_selected_one() {
    let mut pi = open(world()).await;
    let screen = pi.screen("Who people hear").await;
    for expected in [
        "▸ Voice                  Clara · Telnyx Ultra",
        "Sound",
        "Noise cancelling       ai-coustics",
        "About $0.06 a minute",
    ] {
        assert!(screen.contains(expected), "{expected}\n{screen}");
    }
}

#[tokio::test(start_paused = true)]
async fn collects_changes_and_saves_them_once() {
    let mut pi = open(world()).await;
    pi.press(&["down", "right", "down", "right"]).await;
    let screen = pi.screen("● 2 unsaved").await;
    assert!(screen.contains("1.1×  ●"), "{screen}");
    assert!(saves(&pi).is_empty());
    pi.press(&["s"]).await;
    let screen = pi.screen("Saved to Telnyx. The next call uses it.").await;
    assert!(!screen.contains("unsaved"));
    let body = json!({ "voice_settings": {
        "voice": "Telnyx.Ultra.Clara", "voice_speed": 1.1, "expressive_mode": true,
    } });
    assert_eq!(saves(&pi), [body]);
}

#[tokio::test(start_paused = true)]
async fn asks_before_dropping_changes_and_can_save_on_the_way_out() {
    let mut pi = open(world()).await;
    pi.press(&["down", "left", "escape"]).await;
    let screen = pi.screen("Save these changes to Telnyx?").await;
    assert!(screen.contains("Speed: normal → 0.9×"), "{screen}");
    pi.press(&["escape"]).await;
    pi.screen("● 1 unsaved").await;
    pi.press(&["escape", "enter"]).await;
    pi.screen("Call me now").await;
    assert_eq!(saves(&pi).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn keeps_the_changes_when_telnyx_rejects_them() {
    let mut world = world();
    world.first = Some(Box::new(|request| {
        (request.method == "POST").then(|| fail(422, "voice_speed"))?
    }));
    let mut pi = open(world).await;
    pi.press(&["down", "right", "s"]).await;
    let screen = pi.screen("Not saved: Telnyx 422").await;
    assert!(screen.contains("● 1 unsaved"), "{screen}");
}

#[tokio::test(start_paused = true)]
async fn turning_recording_on_tells_people_who_call_the_number() {
    let mut pi = open(world()).await;
    pi.move_to("Record calls").await;
    pi.press(&["left"]).await;
    pi.screen("Silence in recordings").await;
    pi.press(&["s"]).await;
    pi.screen("Saved to Telnyx.").await;
    let body = &saves(&pi)[0];
    assert_eq!(
        body["telephony_settings"]["recording_settings"],
        json!({ "enabled": true })
    );
    assert_eq!(
        body["dynamic_variables"]["call_greeting"],
        "Hi, this is Pi, an AI assistant. This call is recorded. This line only makes outgoing calls."
    );
}

#[tokio::test(start_paused = true)]
async fn warns_when_the_voice_agent_also_serves_other_calls() {
    let mut world = world();
    world.assistants[0]["name"] = json!("Front desk");
    let mut pi = open(world).await;
    pi.screen("These also apply to other calls \"Front desk\" takes.")
        .await;
}

#[tokio::test(start_paused = true)]
async fn offers_a_retry_when_the_settings_cannot_be_read() {
    let mut pi = Pi::tui(world()).await;
    pi.telnyx.world().first = Some(Box::new(|_| fail(503, "Service unavailable")));
    pi.command("voice").await;
    let screen = pi.screen("Telnyx 503").await;
    assert!(screen.contains("enter try again"), "{screen}");
    pi.telnyx.world().first = None;
    pi.press(&["enter"]).await;
    pi.screen("▸ Voice").await;
}

#[tokio::test(start_paused = true)]
async fn searches_plays_and_picks_a_voice() {
    let mut pi = open(world()).await;
    pi.press(&["enter"]).await;
    let screen = pi.screen("4 of 4").await;
    assert!(
        screen.contains("▸ Clara  Telnyx Ultra · en-US · female  in use"),
        "{screen}"
    );
    let place = |name: &str| screen.find(name).unwrap();
    assert!(
        place("Asher") < place("Adam"),
        "Ultra voices come first\n{screen}"
    );
    pi.press(&["ultra male"]).await;
    let screen = pi.screen("1 of 4").await;
    assert!(screen.contains("▸ Asher"), "{screen}");

    let output = json!({ "stdout": "", "stderr": "", "code": 0, "killed": false });
    pi.answers.extend([output.clone(), output]);
    pi.press(&["tab"]).await;
    pi.screen("tab stop").await;
    pi.screen("tab hear it").await;
    let speech = &pi.telnyx.world().sent("POST", "/text-to-speech/speech")[0];
    assert_eq!(speech["voice"], "Telnyx.Ultra.Asher");
    assert_eq!(
        speech["text"],
        "Hi, it's Pi. The build passed, and I have one quick question for you."
    );
    pi.press(&["enter"]).await;
    pi.screen("Asher · Telnyx Ultra  ●").await;
}

#[tokio::test(start_paused = true)]
async fn closing_the_picker_stops_the_sample() {
    let mut pi = open(world()).await;
    pi.press(&["enter"]).await;
    pi.screen("4 of 4").await;
    // The answer to `which` never comes, so the sample is still starting.
    pi.hold_exec = true;
    pi.press(&["tab"]).await;
    pi.wait_for("exec").await;
    pi.press(&["escape"]).await;
    pi.wait_for("$/cancelRequest").await;
    pi.screen("Who people hear").await;
}

#[tokio::test(start_paused = true)]
async fn filters_voices_by_what_telnyx_returned() {
    let mut pi = open(world()).await;
    pi.press(&["enter"]).await;
    pi.screen("4 of 4").await;
    pi.press(&["ctrl+f"]).await;
    pi.screen("4 voices").await;
    pi.press(&["right"]).await;
    let screen = pi.screen("3 voices").await;
    assert!(screen.contains("▸ Language  English"), "{screen}");
    pi.press(&["down", "enter"]).await;
    pi.screen("pi-telnyx › Gender").await;
    pi.press(&["female", "enter"]).await;
    pi.screen("1 voice").await;
    pi.press(&["down"]).await;
    pi.screen("Telnyx does not list ages.").await;
    pi.press(&["escape"]).await;
    let screen = pi.screen("1 of 4").await;
    assert!(screen.contains("Only  English · female"), "{screen}");
    assert!(screen.contains("▸ Clara"), "{screen}");
    pi.press(&["ctrl+f"]).await;
    pi.screen("c clear").await;
    pi.press(&["c", "escape"]).await;
    pi.screen("4 of 4").await;
}
