//! One call that pi placed and can still talk to.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;

use super::ask::{NO_ANSWER, answer_message};
use super::{Ask, CallDetails, CallRecord, LineEvent, Phase, Progress, Stop, StopSignal};
use crate::error::{Error, Result};
use crate::telnyx::Telnyx;

/// How long the person waits for pi before the voice agent moves on.
const ANSWER_WAIT: Duration = Duration::from_secs(25);

/// A question without an answer yet.
struct Pending {
    id: String,
    give_up: AbortHandle,
    /// pi has read it, so its next reply answers it.
    read: bool,
}

struct State {
    background: bool,
    open: bool,
    /// Events for a foreground call that no tool is waiting for yet.
    queue: VecDeque<LineEvent>,
    seen: HashSet<String>,
    /// Oldest first.
    pending: Vec<Pending>,
    waiter: Option<oneshot::Sender<LineEvent>>,
}

impl State {
    fn mark_read(&mut self, event: &LineEvent) {
        if let LineEvent::Question(ask) = event
            && let Some(question) = self.pending.iter_mut().find(|other| other.id == ask.id)
        {
            question.read = true;
        }
    }

    fn drop_pending(&mut self, id: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|other| other.id != id);
        self.pending.len() < before
    }
}

/// A foreground call hands its events to the tool that waits for them. Everything else goes to the
/// outbox, which reports to pi as messages.
pub struct Line {
    pub call_id: String,
    /// The callee is the user, not a third party.
    pub to_owner: bool,
    /// Goes with every result and message about the call.
    pub info: CallDetails,
    pub stop: StopSignal,
    telnyx: Telnyx,
    progress: watch::Sender<Progress>,
    outbox: mpsc::UnboundedSender<LineEvent>,
    hung_up_by_user: AtomicBool,
    state: Mutex<State>,
}

pub(super) struct LineStart {
    pub record: CallRecord,
    pub to_owner: bool,
    pub background: bool,
    pub info: CallDetails,
    pub telnyx: Telnyx,
}

impl Line {
    pub(super) fn new(start: LineStart) -> (Arc<Self>, mpsc::UnboundedReceiver<LineEvent>) {
        let (outbox, messages) = mpsc::unbounded_channel();
        let line = Self {
            call_id: start.record.call_id.clone(),
            to_owner: start.to_owner,
            info: start.info,
            stop: StopSignal::default(),
            telnyx: start.telnyx,
            progress: watch::Sender::new(Progress {
                phase: Phase::Dialing,
                elapsed_secs: 0,
                record: start.record,
            }),
            outbox,
            hung_up_by_user: AtomicBool::new(false),
            state: Mutex::new(State {
                background: start.background,
                open: true,
                queue: VecDeque::new(),
                seen: HashSet::new(),
                pending: Vec::new(),
                waiter: None,
            }),
        };
        (Arc::new(line), messages)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// False once the call has ended.
    pub fn is_open(&self) -> bool {
        self.state().open
    }

    pub fn is_background(&self) -> bool {
        self.state().background
    }

    /// The call as the last poll saw it.
    pub fn record(&self) -> CallRecord {
        self.progress.borrow().record.clone()
    }

    pub fn progress(&self) -> watch::Receiver<Progress> {
        self.progress.subscribe()
    }

    /// Takes one poll's findings, with the questions the voice agent asked since the last one.
    pub(super) fn update(self: &Arc<Self>, progress: Progress) {
        if progress.phase != Phase::Ended {
            self.hear(&progress.record.asks);
        }
        self.progress.send_replace(progress);
    }

    /// Every poll reads the whole transcript, so questions heard before are skipped.
    fn hear(self: &Arc<Self>, asks: &[Ask]) {
        for ask in asks {
            let mut state = self.state();
            if !state.seen.insert(ask.id.clone()) {
                continue;
            }
            state.pending.push(Pending {
                id: ask.id.clone(),
                give_up: self.give_up_later(ask.id.clone()),
                read: false,
            });
            drop(state);
            self.emit(LineEvent::Question(ask.clone()));
        }
    }

    /// Tells the voice agent to go on when pi takes too long.
    fn give_up_later(self: &Arc<Self>, id: String) -> AbortHandle {
        let line = Arc::downgrade(self);
        let task = tokio::spawn(async move {
            tokio::time::sleep(ANSWER_WAIT).await;
            let Some(line) = line.upgrade() else { return };
            if line.state().drop_pending(&id) {
                let _ = line
                    .telnyx
                    .add_system_message(&line.call_id, NO_ANSWER)
                    .await;
            }
        });
        task.abort_handle()
    }

    /// The call is over. Nobody waits for answers any more.
    pub(super) fn finish(&self, event: LineEvent) {
        let mut state = self.state();
        state.open = false;
        for question in state.pending.drain(..) {
            question.give_up.abort();
        }
        state.queue.clear();
        drop(state);
        self.emit(event);
    }

    /// Sends pi's words to the voice agent, which says them right away.
    pub async fn reply(&self, message: &str) -> Result<()> {
        let answered = {
            let state = self.state();
            if !state.open {
                return Err(Error::new("The call has ended, so they did not hear this."));
            }
            let question = state.pending.iter().find(|question| question.read);
            question.map(|question| (question.id.clone(), question.give_up.clone()))
        };
        self.telnyx
            .add_system_message(&self.call_id, &answer_message(message))
            .await?;
        if let Some((id, give_up)) = answered
            && self.state().drop_pending(&id)
        {
            give_up.abort();
        }
        Ok(())
    }

    /// The next question, or how the call ended.
    pub async fn next(&self) -> LineEvent {
        let answer = {
            let mut state = self.state();
            if let Some(event) = state.queue.pop_front() {
                state.mark_read(&event);
                return event;
            }
            let (waiter, answer) = oneshot::channel();
            state.waiter = Some(waiter);
            answer
        };
        match answer.await {
            Ok(event) => event,
            // Another tool call took over the wait.
            Err(_) => std::future::pending().await,
        }
    }

    /// The agent ended its turn without waiting for the call, so the rest arrives as messages.
    pub fn release(&self) {
        let mut state = self.state();
        let waiting = state.waiter.as_ref().is_some_and(|w| !w.is_closed());
        if state.background || waiting {
            return;
        }
        state.background = true;
        while let Some(event) = state.queue.pop_front() {
            state.mark_read(&event);
            let _ = self.outbox.send(event);
        }
    }

    /// The user stopped pi while the call was live. How it ended still reaches pi, with the next
    /// prompt when no tool is there to take it.
    pub fn hang_up(&self) {
        let mut state = self.state();
        if state.background {
            return;
        }
        state.background = state.waiter.as_ref().is_none_or(|w| w.is_closed());
        drop(state);
        self.stop.stop(Stop::HangUp);
    }

    /// Hangs up for `/telnyx hangup`. The poll then sees the call end like any other.
    pub(super) async fn hang_up_now(&self) -> Result<()> {
        // Set first: the poll can see the call end before this request returns.
        self.hung_up_by_user.store(true, Ordering::Release);
        let done = self.telnyx.hang_up(&self.call_id).await;
        if done.is_err() {
            self.hung_up_by_user.store(false, Ordering::Release);
        }
        done
    }

    pub(super) fn was_hung_up(&self) -> bool {
        self.hung_up_by_user.load(Ordering::Acquire)
    }

    fn emit(&self, event: LineEvent) {
        let mut state = self.state();
        let mut event = event;
        if let Some(waiter) = state.waiter.take() {
            state.mark_read(&event);
            match waiter.send(event) {
                Ok(()) => return,
                // pi dropped the tool call that waited.
                Err(unread) => {
                    state.background = true;
                    event = unread;
                }
            }
        }
        if state.background {
            state.mark_read(&event);
            let _ = self.outbox.send(event);
        } else {
            state.queue.push_back(event);
        }
    }
}

#[cfg(test)]
mod tests;
