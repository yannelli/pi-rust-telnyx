//! Follows a call by polling, since callbacks need a public URL. The rules are in
//! `docs/telnyx-api.md`.

use std::time::Duration;

use tokio::time::Instant;

use super::ask::read_asks;
use super::conversations::{Claims, transcript};
use super::stop::{Stop, StopSignal};
use super::{CallRecord, Outcome, Phase, Placed, Progress};
use crate::error::Result;
use crate::telnyx::{CallStatus, Quality, Telnyx};
use crate::time::{iso_minutes_ago, iso_now};

#[derive(Debug, Clone, Copy)]
pub struct Timings {
    pub poll: Duration,
    /// Between polls while the voice agent may ask pi something, since a person is waiting.
    pub ask_poll: Duration,
    /// How long after the ring timeout a call may take to connect.
    pub answer_grace: Duration,
    /// How long to look for a conversation after the call ended. Telnyx lists new ones late.
    pub end_grace: Duration,
    /// How long to wait for the quality record after the call ended.
    pub quality_grace: Duration,
    /// Added to the ring time and the time limit before pi stops following.
    pub deadline_slack: Duration,
    pub hangup_timeout: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(2_500),
            ask_poll: Duration::from_secs(1),
            answer_grace: Duration::from_secs(45),
            end_grace: Duration::from_secs(8),
            quality_grace: Duration::from_secs(20),
            deadline_slack: Duration::from_secs(120),
            hangup_timeout: Duration::from_secs(3),
        }
    }
}

const MAX_CONSECUTIVE_FAILURES: u32 = 5;
/// Until the call ends, the quality record is read on every fourth poll.
const QUALITY_EVERY: u32 = 4;
/// The conversation search compares Telnyx's clock with ours, so it starts a minute early.
const CLOCK_SKEW_MINUTES: i64 = 1;

pub struct Watch {
    pub telnyx: Telnyx,
    pub assistant_id: String,
    pub ring: Duration,
    pub limit: Duration,
    pub claims: Claims,
    pub stop: StopSignal,
    pub timings: Timings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    Ended(Box<CallRecord>),
    /// pi stopped following. The call may go on.
    Left,
}

/// What the polls have found so far.
struct Seen {
    record: CallRecord,
    status: Option<CallStatus>,
    quality: Option<Quality>,
    /// When a poll first saw that the call had ended.
    ended: Option<Instant>,
    polls: u32,
}

impl Watch {
    /// Polls until the call ends, and fills in the record's outcome and transcript.
    pub async fn follow(
        self,
        call: Placed,
        mut on_progress: impl FnMut(Progress),
    ) -> Result<Followed> {
        let started = call.started;
        let answer_deadline = started + self.ring + self.timings.answer_grace;
        let hard_deadline = started + self.ring + self.limit + self.timings.deadline_slack;
        let mut seen = Seen {
            record: call.record,
            status: None,
            quality: None,
            ended: None,
            polls: 0,
        };
        let mut failures = 0;
        let mut report = |phase, record: &CallRecord| {
            on_progress(Progress {
                phase,
                elapsed_secs: started.elapsed().as_secs_f64().round() as u64,
                record: record.clone(),
            });
        };

        report(Phase::Dialing, &seen.record);
        loop {
            let polled = tokio::select! {
                biased;
                reason = self.stop.stopped() => return Ok(self.stopped(reason, seen.record).await),
                polled = self.poll(&mut seen) => polled,
            };
            match polled {
                Ok(()) => failures = 0,
                Err(error) => {
                    failures += 1;
                    if !error.is_transient() || failures >= MAX_CONSECUTIVE_FAILURES {
                        return Err(error);
                    }
                }
            }

            report(seen.phase(), &seen.record);
            if let Some(outcome) = self.outcome(&seen, answer_deadline, hard_deadline) {
                return Ok(Followed::Ended(Box::new(seen.finish(outcome))));
            }

            seen.polls += 1;
            let asking = seen.record.asks_pi && seen.record.conversation_id.is_some();
            let pause = if asking {
                self.timings.ask_poll
            } else {
                self.timings.poll
            };
            tokio::select! {
                biased;
                reason = self.stop.stopped() => return Ok(self.stopped(reason, seen.record).await),
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    async fn poll(&self, seen: &mut Seen) -> Result<()> {
        seen.status = self.telnyx.call_status(&seen.record.call_id).await?;
        let ended = seen.status.as_ref().is_some_and(CallStatus::has_ended);
        if ended {
            seen.ended.get_or_insert_with(Instant::now);
        }
        if seen.record.conversation_id.is_none() {
            let since = iso_minutes_ago(&seen.record.started_at, CLOCK_SKEW_MINUTES);
            let found = self
                .telnyx
                .conversations(&self.assistant_id, &seen.record.to, &since)
                .await?;
            seen.record.conversation_id = self.claims.take(found, &seen.record.call_id);
        }
        let Some(conversation) = seen.record.conversation_id.clone() else {
            return Ok(());
        };
        // Quality first: once it exists the call is over, so the messages read after it are complete.
        let due = ended || seen.status.is_none() || seen.polls % QUALITY_EVERY == QUALITY_EVERY - 1;
        let quality = if due {
            self.telnyx.quality(&conversation).await?
        } else {
            None
        };
        let messages = self.telnyx.messages(&conversation).await?;
        seen.record.transcript = transcript(&messages);
        if seen.record.asks_pi {
            seen.record.asks = read_asks(&messages);
        }
        seen.quality = quality;
        Ok(())
    }

    fn outcome(&self, seen: &Seen, answer: Instant, hard: Instant) -> Option<Outcome> {
        let connected = seen.record.conversation_id.is_some();
        let answered = if seen.record.callee_spoke() {
            Outcome::Completed
        } else {
            Outcome::NoResponse
        };
        if seen.quality.is_some() {
            return Some(answered);
        }
        if let Some(ended) = seen.ended {
            if !connected && ended.elapsed() >= self.timings.end_grace {
                return Some(Outcome::NotAnswered);
            }
            if connected && ended.elapsed() >= self.timings.quality_grace {
                return Some(answered);
            }
        }
        let alive = seen.status.as_ref().is_some_and(|status| status.is_alive);
        let now = Instant::now();
        if !connected && !alive && now >= answer {
            return Some(Outcome::NotAnswered);
        }
        (now >= hard).then_some(Outcome::TimedOut)
    }

    async fn stopped(&self, reason: Stop, mut record: CallRecord) -> Followed {
        if reason == Stop::Leave {
            return Followed::Left;
        }
        let limit = self.timings.hangup_timeout;
        let failure = match tokio::time::timeout(limit, self.telnyx.hang_up(&record.call_id)).await
        {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.to_string()),
            Err(_) => Some(format!("no answer within {}s", limit.as_secs())),
        };
        if let Some(reason) = failure {
            record.warning = Some(format!(
                "The hangup request failed ({reason}). The call may still be live until Telnyx's time limit ends it."
            ));
        }
        record.outcome = Some(Outcome::HungUp);
        record.ended_at = Some(iso_now());
        Followed::Ended(Box::new(record))
    }
}

impl Seen {
    fn phase(&self) -> Phase {
        if self.record.conversation_id.is_none() {
            Phase::Dialing
        } else if self.quality.is_some() || self.ended.is_some() {
            Phase::Ended
        } else {
            Phase::Connected
        }
    }

    fn finish(self, outcome: Outcome) -> CallRecord {
        let Seen {
            mut record,
            status,
            quality,
            ..
        } = self;
        let status = status.unwrap_or_default();
        let quality = quality.unwrap_or_default();
        record.ended_at = Some(quality.ended_at.or(status.end_time).unwrap_or_else(iso_now));
        record.end_reason = quality.end_reason;
        record.duration_secs = quality
            .duration_ms
            .map(|ms| (ms / 1000.0).round() as u64)
            .or(status.duration_secs);
        record.outcome = Some(outcome);
        record
    }
}
