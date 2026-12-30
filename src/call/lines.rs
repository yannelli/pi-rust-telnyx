//! The calls of this session: following them, reporting what no tool waits for, hanging up, and
//! saving them to Recent calls.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pi_ext_sdk::{CustomMessage, DeliverAs, Host, NotifyType};
use tokio::sync::mpsc;

use super::line::LineStart;
use super::{
    CallDetails, CallRecord, Claims, Followed, Line, LineEvent, LiveCall, LiveCalls, Outcome,
    Phase, Placed, Ready, Stop, Timings, Watch, explain_failure, summary_line,
};
use crate::MESSAGE_TYPE;
use crate::error::{Error, Result};
use crate::history::{CallEntry, History};
use crate::ui::tell;

/// Who reads the events that no tool waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// The pi agent, as messages.
    Agent,
    /// The user, as notifications. For the test call.
    User,
}

pub struct NewLine {
    pub placed: Placed,
    pub ready: Ready,
    pub history: History,
    pub audience: Audience,
    pub to_owner: bool,
    pub background: bool,
    /// Agent name, purpose, and the saved contact.
    pub info: CallDetails,
}

#[derive(Default)]
pub struct Lines {
    pub live: LiveCalls,
    claims: Claims,
    /// Calls that are live, or that ended and wait for a tool to read how.
    lines: Mutex<Vec<Arc<Line>>>,
}

impl Lines {
    fn lines(&self) -> MutexGuard<'_, Vec<Arc<Line>>> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Follows a placed call until it ends. Its events go to the tool that waits for them, or to
    /// `audience`.
    pub fn open(self: &Arc<Self>, host: &Host, new: NewLine) -> Arc<Line> {
        let NewLine { placed, ready, .. } = new;
        let purpose = new.info.purpose.clone().unwrap_or_default();
        self.live.start(LiveCall {
            call_id: placed.record.call_id.clone(),
            who: placed.record.who(),
            purpose: purpose.clone(),
            started: placed.started,
            phase: Phase::Dialing,
            last_line: None,
            background: new.background,
        });
        let (line, messages) = Line::new(LineStart {
            record: placed.record.clone(),
            to_owner: new.to_owner,
            background: new.background,
            info: new.info,
            telnyx: ready.telnyx.clone(),
        });
        self.lines().push(line.clone());

        let watch = Watch {
            ring: ready.ring(),
            limit: ready.time_limit(),
            telnyx: ready.telnyx,
            assistant_id: ready.assistant_id,
            claims: self.claims.clone(),
            stop: line.stop.clone(),
            timings: Timings::default(),
        };
        let history = ready.config.keep_history.then_some((new.history, purpose));
        tokio::spawn(
            self.clone()
                .follow(host.clone(), line.clone(), watch, placed, history),
        );
        tokio::spawn(
            self.clone()
                .deliver(host.clone(), line.clone(), messages, new.audience),
        );
        line
    }

    async fn follow(
        self: Arc<Self>,
        host: Host,
        line: Arc<Line>,
        watch: Watch,
        placed: Placed,
        history: Option<(History, String)>,
    ) {
        let followed = watch
            .follow(placed, |progress| {
                self.live.progress(&progress);
                line.update(progress);
            })
            .await;
        let event = match followed {
            Ok(Followed::Left) => None,
            Ok(Followed::Ended(mut record)) => {
                if line.was_hung_up() && record.outcome != Some(Outcome::TimedOut) {
                    record.outcome = Some(Outcome::HungUp);
                }
                if let Some((history, purpose)) = history {
                    let entry = CallEntry {
                        record: (*record).clone(),
                        purpose,
                    };
                    if let Err(error) = history.remember(entry) {
                        let text = format!("The call is not in Recent calls: {error}");
                        tell(&host, NotifyType::Warning, text);
                    }
                }
                Some(LineEvent::Finished(record))
            }
            Err(error) => Some(LineEvent::Failed(error)),
        };
        self.live.end(&line.call_id);
        match event {
            Some(event) => line.finish(event),
            None => self.close(&line),
        }
    }

    async fn deliver(
        self: Arc<Self>,
        host: Host,
        line: Arc<Line>,
        mut messages: mpsc::UnboundedReceiver<LineEvent>,
        audience: Audience,
    ) {
        while let Some(event) = messages.recv().await {
            let over = !matches!(event, LineEvent::Question(_));
            if over {
                self.close(&line);
            }
            match audience {
                Audience::Agent => tell_agent(&host, &line, &event).await,
                Audience::User => tell_user(&host, &line, &event),
            }
            if over {
                return;
            }
        }
    }

    /// The live call with this id. Never a guess, since the words would reach the wrong person.
    pub fn find(&self, call_id: &str) -> Result<Arc<Line>> {
        let lines = self.lines();
        if let Some(line) = lines.iter().find(|line| line.call_id == call_id) {
            return Ok(line.clone());
        }
        if lines.is_empty() {
            return Err(Error::new(
                "That call has ended, so they did not hear this. No other call is live.",
            ));
        }
        let live: Vec<String> = lines
            .iter()
            .map(|line| format!("{} ({})", line.call_id, line.record().who()))
            .collect();
        Err(Error::new(format!(
            "No live call has this id, so nobody heard this. Live calls: {}.",
            live.join(", ")
        )))
    }

    /// Someone read how the call ended.
    pub fn close(&self, line: &Line) {
        self.lines().retain(|other| other.call_id != line.call_id);
    }

    /// The agent finished its turn. Calls it no longer waits on report as messages, or end when the
    /// user stopped it.
    pub fn release(&self, stopped_by_user: bool) {
        for line in self.lines().iter() {
            if stopped_by_user {
                line.hang_up();
                continue;
            }
            line.release();
            if line.is_background() {
                self.live.move_to_background(&line.call_id);
            }
        }
    }

    /// Stops following background calls at the end of the session. Returns who is still on one. The
    /// calls themselves go on.
    pub fn leave_all(&self) -> Vec<String> {
        self.lines().retain(|line| {
            if line.is_background() {
                line.stop.stop(Stop::Leave);
            }
            line.stop.reason() != Some(Stop::Leave)
        });
        let calls = self.live.list();
        calls
            .into_iter()
            .filter(|call| call.background)
            .map(|call| call.who)
            .collect()
    }

    /// Waits for hangups in progress, so quitting pi right after Esc still ends the call.
    pub async fn finish_hangups(&self) {
        let stopping: Vec<String> = self
            .lines()
            .iter()
            .filter(|line| line.stop.reason() == Some(Stop::HangUp))
            .map(|line| line.call_id.clone())
            .collect();
        let gone = |calls: &Vec<LiveCall>| !calls.iter().any(|c| stopping.contains(&c.call_id));
        let _ = self.live.subscribe().wait_for(gone).await;
    }

    /// Hangs up a live call. The line that follows it reports the end.
    pub async fn hang_up(&self, call_id: &str) -> Result<()> {
        let line = self
            .lines()
            .iter()
            .find(|line| line.call_id == call_id && line.is_open())
            .cloned()
            .ok_or_else(|| Error::new("That call already ended."))?;
        line.hang_up_now().await
    }
}

/// A question cuts in after the current step, since someone is waiting. When the user stopped pi to
/// end the call, the result waits for their next prompt.
async fn tell_agent(host: &Host, line: &Line, event: &LineEvent) {
    let message = CustomMessage::new(MESSAGE_TYPE, line.describe(event))
        .display(true)
        .details(line.details(event));
    let message = if line.stop.reason() == Some(Stop::HangUp) {
        let problem = match event {
            LineEvent::Finished(record) => record.warning.clone(),
            LineEvent::Failed(error) => Some(lost_track(error, &line.record())),
            LineEvent::Question(_) => None,
        };
        match problem {
            Some(problem) => tell(host, NotifyType::Error, problem),
            None => {
                let text = format!("Hung up on {}.", line.record().who());
                tell(host, NotifyType::Info, text);
            }
        }
        message.deliver_as(DeliverAs::NextTurn)
    } else {
        let deliver_as = match event {
            LineEvent::Question(_) => DeliverAs::Steer,
            LineEvent::Finished(_) | LineEvent::Failed(_) => DeliverAs::FollowUp,
        };
        message.deliver_as(deliver_as).trigger_turn(true)
    };
    if let Err(error) = host.send_message(message).await {
        let text = format!("pi-telnyx could not report the call: {}", error.message());
        tell(host, NotifyType::Error, text);
    }
}

fn tell_user(host: &Host, line: &Line, event: &LineEvent) {
    match event {
        LineEvent::Finished(record) => {
            let level = if record.outcome == Some(Outcome::Completed) {
                NotifyType::Info
            } else {
                NotifyType::Warning
            };
            tell(host, level, summary_line(record));
        }
        LineEvent::Failed(error) => {
            tell(host, NotifyType::Error, lost_track(error, &line.record()));
        }
        LineEvent::Question(_) => {}
    }
}

/// What to say when following a call failed. The call itself may still be running.
pub(super) fn lost_track(error: &Error, record: &CallRecord) -> String {
    let doing = format!("following the call to {}", record.who());
    let failure = Error::new(explain_failure(error, &doing)).sentence();
    format!(
        "{failure} The call may still be running. Its transcript is in the Telnyx portal under AI Assistants, Conversations (call id {}).",
        record.call_id
    )
}
