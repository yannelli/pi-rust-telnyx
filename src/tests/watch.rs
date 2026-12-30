//! How a call ends, for every way it can.

use std::time::Duration;

use tokio::time::Instant;

use super::support::record;
use super::telnyx::{CALL, MockTelnyx, World, fail};
use crate::call::{
    CallRecord, Claims, Followed, Outcome, Phase, Placed, Progress, Speaker, Stop, StopSignal,
    Timings, Watch,
};
use crate::error::Error;

const RING: Duration = Duration::from_secs(30);
const LIMIT: Duration = Duration::from_secs(600);

struct Following {
    telnyx: MockTelnyx,
    stop: StopSignal,
    asks_pi: bool,
    started: Instant,
}

impl Following {
    async fn new(world: World) -> Self {
        Self {
            telnyx: MockTelnyx::start(world).await,
            stop: StopSignal::default(),
            asks_pi: false,
            started: Instant::now(),
        }
    }

    /// Follows the call. `step` runs with each progress and changes the call on Telnyx.
    async fn run(&self, mut step: impl FnMut(&Progress, &mut World)) -> Result<Followed, Error> {
        let watch = Watch {
            telnyx: self.telnyx.client(),
            assistant_id: "assistant-1".into(),
            ring: RING,
            limit: LIMIT,
            claims: Claims::default(),
            stop: self.stop.clone(),
            timings: Timings::default(),
        };
        let mut call = Placed {
            record: record(CALL),
            started: self.started,
        };
        call.record.asks_pi = self.asks_pi;
        watch
            .follow(call, |progress| step(&progress, &mut self.telnyx.world()))
            .await
    }

    async fn ended(&self, step: impl FnMut(&Progress, &mut World)) -> CallRecord {
        match self.run(step).await.unwrap() {
            Followed::Ended(record) => *record,
            Followed::Left => panic!("pi left the call"),
        }
    }

    fn secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    fn polls(&self) -> usize {
        self.telnyx
            .world()
            .sent("GET", &format!("/calls/{CALL}"))
            .len()
    }
}

fn unanswered() -> World {
    World {
        answered: false,
        ..World::default()
    }
}

#[tokio::test(start_paused = true)]
async fn follows_a_call_from_ringing_to_the_end_and_keeps_the_transcript_in_order() {
    let call = Following::new(unanswered()).await;
    let mut phases = Vec::new();
    let record = call
        .ended(|progress, world| {
            if phases.last() != Some(&progress.phase) {
                phases.push(progress.phase);
            }
            match progress.elapsed_secs {
                5 => {
                    world.answered = true;
                    world.says("assistant", "Hi Ada, it's Pi. Got a minute?");
                    world.says("user", "Sure, go ahead.");
                    world.says("tool", "{\"ok\":true}");
                }
                10 => {
                    world.says("user", "Yes. Ship it Friday.");
                    world.messages.reverse();
                    world.ended = true;
                }
                _ => {}
            }
        })
        .await;

    assert_eq!(record.outcome, Some(Outcome::Completed));
    assert_eq!(record.end_reason.as_deref(), Some("assistant_hangup"));
    assert_eq!(record.duration_secs, Some(42));
    assert_eq!(record.conversation_id.as_deref(), Some("conv-1"));
    let said: Vec<(Speaker, &str)> = record
        .transcript
        .iter()
        .map(|line| (line.speaker, line.text.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (Speaker::Agent, "Hi Ada, it's Pi. Got a minute?"),
            (Speaker::Callee, "Sure, go ahead."),
            (Speaker::Callee, "Yes. Ship it Friday."),
        ]
    );
    assert_eq!(phases, [Phase::Dialing, Phase::Connected, Phase::Ended]);

    let world = call.telnyx.world();
    let mut searches = world.requests.iter();
    let search = searches.find(|r| r.path == "/ai/conversations").unwrap();
    assert_eq!(search.query["metadata->assistant_id"], "eq.assistant-1");
    assert_eq!(
        search.query["metadata->telnyx_end_user_target"],
        "eq.+15551230000"
    );
    assert_eq!(search.query["created_at"], "gte.2026-12-27T09:59:00.000Z");
}

#[tokio::test(start_paused = true)]
async fn a_call_that_ended_without_a_conversation_was_not_answered() {
    let world = World {
        ended: true,
        ..unanswered()
    };
    let call = Following::new(world).await;
    let record = call.ended(|_, _| {}).await;
    assert_eq!(record.outcome, Some(Outcome::NotAnswered));
    assert_eq!(record.conversation_id, None);
    // The first poll after 8 seconds, at one poll every 2.5 seconds.
    assert_eq!(call.secs(), 10);
}

#[tokio::test(start_paused = true)]
async fn gives_up_when_telnyx_never_reports_the_call() {
    let world = World {
        first: Some(Box::new(|request| {
            (request.path.starts_with("/calls/")).then(|| fail(404, "Not found"))?
        })),
        ..unanswered()
    };
    let call = Following::new(world).await;
    let record = call.ended(|_, _| {}).await;
    assert_eq!(record.outcome, Some(Outcome::NotAnswered));
    // 30 seconds of ringing and 45 more to connect.
    assert_eq!(call.secs(), 75);
}

#[tokio::test(start_paused = true)]
async fn a_call_without_a_word_from_the_callee_has_no_response() {
    let mut world = World {
        ended: true,
        quality: false,
        ..World::default()
    };
    world.says("assistant", "Hi, it's Pi.");
    let call = Following::new(world).await;
    let record = call.ended(|_, _| {}).await;
    assert_eq!(record.outcome, Some(Outcome::NoResponse));
    assert_eq!(record.duration_secs, Some(66));
    // No quality record came within 20 seconds.
    assert_eq!(call.secs(), 20);
}

#[tokio::test(start_paused = true)]
async fn stops_following_two_minutes_after_the_time_limit() {
    let call = Following::new(World::default()).await;
    let record = call.ended(|_, _| {}).await;
    assert_eq!(record.outcome, Some(Outcome::TimedOut));
    assert_eq!(call.secs(), 750);
}

#[tokio::test(start_paused = true)]
async fn hanging_up_ends_the_call_and_keeps_what_was_said() {
    let mut world = World::default();
    world.says("user", "Hello?");
    let call = Following::new(world).await;
    let record = call
        .ended(|progress, _| {
            if progress.phase == Phase::Connected {
                call.stop.stop(Stop::HangUp);
            }
        })
        .await;
    assert_eq!(record.outcome, Some(Outcome::HungUp));
    assert_eq!(record.warning, None);
    assert_eq!(record.transcript.len(), 1);
    assert_eq!(call.telnyx.world().sent("POST", "/actions/hangup").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_hangup_warns_that_the_call_may_go_on() {
    let world = World {
        first: Some(Box::new(|request| {
            (request.path.ends_with("/hangup")).then(|| fail(500, "Server error"))?
        })),
        ..World::default()
    };
    let call = Following::new(world).await;
    let record = call.ended(|_, _| call.stop.stop(Stop::HangUp)).await;
    assert_eq!(record.outcome, Some(Outcome::HungUp));
    let warning = record.warning.unwrap();
    assert!(
        warning.starts_with("The hangup request failed (Telnyx 500"),
        "{warning}"
    );
    assert!(warning.ends_with("until Telnyx's time limit ends it."));
}

#[tokio::test(start_paused = true)]
async fn leaving_a_call_does_not_hang_up() {
    let call = Following::new(World::default()).await;
    let left = call.run(|_, _| call.stop.stop(Stop::Leave)).await.unwrap();
    assert_eq!(left, Followed::Left);
    assert_eq!(call.telnyx.world().changes(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn retries_four_failed_polls_in_a_row_but_not_five() {
    let failing = |count: usize| {
        let mut left = count;
        World {
            ended: true,
            first: Some(Box::new(move |_| {
                left = left.checked_sub(1)?;
                fail(503, "Service unavailable")
            })),
            ..World::default()
        }
    };
    let call = Following::new(failing(4)).await;
    assert_eq!(
        call.ended(|_, _| {}).await.outcome,
        Some(Outcome::NoResponse)
    );
    assert_eq!(call.polls(), 5);

    let call = Following::new(failing(5)).await;
    let error = call.run(|_, _| {}).await.unwrap_err();
    assert!(error.to_string().starts_with("Telnyx 503"), "{error}");
    assert_eq!(call.polls(), 5);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_key_fails_at_once() {
    let world = World {
        first: Some(Box::new(|_| fail(401, "Authentication failed"))),
        ..World::default()
    };
    let call = Following::new(world).await;
    let error = call.run(|_, _| {}).await.unwrap_err();
    assert!(error.is_rejected_key());
    assert_eq!(call.polls(), 1);
}

#[tokio::test(start_paused = true)]
async fn polls_every_second_while_the_voice_agent_may_ask_pi() {
    let mut call = Following::new(World::default()).await;
    call.asks_pi = true;
    let end = |progress: &Progress, world: &mut World| world.ended = progress.elapsed_secs >= 10;
    call.ended(end).await;
    assert_eq!(call.polls(), 12);

    let call = Following::new(World::default()).await;
    call.ended(end).await;
    assert_eq!(call.polls(), 6);
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_of_the_messages_does_not_cost_the_recap() {
    let mut failed = false;
    let mut world = World {
        ended: true,
        first: Some(Box::new(move |request| {
            let fails = !failed && request.path.ends_with("/messages");
            failed |= fails;
            fails.then(|| fail(503, "Service unavailable"))?
        })),
        ..World::default()
    };
    world.says("user", "Right. Bye.");
    let call = Following::new(world).await;
    let record = call.ended(|_, _| {}).await;
    assert_eq!(record.outcome, Some(Outcome::Completed));
}
