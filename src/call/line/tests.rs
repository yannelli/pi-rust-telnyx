use tokio::time::Instant;

use super::*;
use crate::tests::support::record;
use crate::tests::telnyx::{CALL, MockTelnyx, World, fail};

struct Fixture {
    telnyx: MockTelnyx,
    line: Arc<Line>,
    messages: mpsc::UnboundedReceiver<LineEvent>,
}

impl Fixture {
    async fn new(background: bool, world: World) -> Self {
        let telnyx = MockTelnyx::start(world).await;
        let (line, messages) = Line::new(LineStart {
            record: record(CALL),
            to_owner: true,
            background,
            info: CallDetails::default(),
            telnyx: telnyx.client(),
        });
        Self {
            telnyx,
            line,
            messages,
        }
    }

    fn heard(&self) -> Vec<String> {
        let sent = self
            .telnyx
            .world()
            .sent("POST", "/ai_assistant_add_messages");
        let text = |body: &serde_json::Value| body["messages"][0]["content"].to_string();
        sent.iter().map(text).collect()
    }

    async fn wait_until_heard(&self, count: usize) {
        while self.heard().len() < count {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

fn ask(id: &str) -> Ask {
    Ask {
        id: id.into(),
        question: format!("Question {id}?"),
    }
}

fn finished() -> LineEvent {
    LineEvent::Finished(Box::new(record(CALL)))
}

#[tokio::test(start_paused = true)]
async fn an_answer_settles_only_the_question_that_pi_has_read() {
    let started = Instant::now();
    let call = Fixture::new(false, World::default()).await;
    call.line.hear(&[ask("1"), ask("2")]);
    assert_eq!(call.line.next().await, LineEvent::Question(ask("1")));
    call.line.reply("The first one.").await.unwrap();
    assert_eq!(call.heard().len(), 1);
    // Nobody has read the second question, so the voice agent still moves on from it.
    call.wait_until_heard(2).await;
    assert!(started.elapsed() >= ANSWER_WAIT);
    assert!(call.heard()[1].contains("No answer yet"));
}

#[tokio::test(start_paused = true)]
async fn a_question_stays_open_when_its_answer_could_not_be_sent() {
    let world = World {
        first: Some(Box::new(|request| {
            let answer = request.body.to_string().contains("The first one.");
            answer.then(|| fail(503, "Service unavailable"))?
        })),
        ..World::default()
    };
    let call = Fixture::new(false, world).await;
    call.line.hear(&[ask("1")]);
    call.line.next().await;
    call.line.reply("The first one.").await.unwrap_err();
    call.wait_until_heard(2).await;
    assert!(call.heard()[1].contains("No answer yet"));
}

#[tokio::test(start_paused = true)]
async fn each_question_is_asked_once() {
    let mut call = Fixture::new(true, World::default()).await;
    call.line.hear(&[ask("1")]);
    call.line.hear(&[ask("1"), ask("2")]);
    call.line.finish(finished());
    let mut events = Vec::new();
    while let Ok(event) = call.messages.try_recv() {
        events.push(event);
    }
    let expected = [
        LineEvent::Question(ask("1")),
        LineEvent::Question(ask("2")),
        finished(),
    ];
    assert_eq!(events, expected);
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_call_drops_open_questions() {
    let call = Fixture::new(false, World::default()).await;
    call.line.hear(&[ask("1")]);
    call.line.finish(finished());
    assert_eq!(call.line.next().await, finished());
    tokio::time::sleep(ANSWER_WAIT * 2).await;
    assert!(call.heard().is_empty());
    let error = call.line.reply("Too late").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "The call has ended, so they did not hear this."
    );
}

#[tokio::test(start_paused = true)]
async fn an_event_goes_out_as_a_message_when_pi_dropped_the_waiting_tool() {
    let mut call = Fixture::new(false, World::default()).await;
    let waiting = tokio::time::timeout(Duration::from_secs(1), call.line.next());
    waiting.await.unwrap_err();
    call.line.finish(finished());
    assert_eq!(call.messages.try_recv().unwrap(), finished());
}

#[tokio::test(start_paused = true)]
async fn releasing_a_call_sends_what_it_has_and_everything_after() {
    let mut call = Fixture::new(false, World::default()).await;
    call.line.hear(&[ask("1")]);
    assert!(call.messages.try_recv().is_err());
    call.line.release();
    assert!(call.line.is_background());
    assert_eq!(
        call.messages.try_recv().unwrap(),
        LineEvent::Question(ask("1"))
    );
    call.line.hang_up();
    assert_eq!(
        call.line.stop.reason(),
        None,
        "Esc does not end a background call"
    );
}
