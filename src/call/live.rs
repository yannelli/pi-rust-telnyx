use tokio::sync::watch;
use tokio::time::Instant;

use super::{Phase, Progress, TranscriptLine};

/// A call in progress, as the widget and `/telnyx` show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCall {
    pub call_id: String,
    /// The contact name, or the formatted number.
    pub who: String,
    pub purpose: String,
    pub started: Instant,
    pub phase: Phase,
    pub last_line: Option<TranscriptLine>,
    /// Background calls stop with `/telnyx hangup`. Foreground calls stop with Esc.
    pub background: bool,
}

/// The calls in progress in this pi process. Subscribers wake only when something changed.
#[derive(Debug, Clone)]
pub struct LiveCalls(watch::Sender<Vec<LiveCall>>);

impl Default for LiveCalls {
    fn default() -> Self {
        Self(watch::Sender::new(Vec::new()))
    }
}

impl LiveCalls {
    pub fn start(&self, call: LiveCall) {
        self.0.send_modify(|calls| calls.push(call));
    }

    pub fn progress(&self, progress: &Progress) {
        self.change(&progress.record.call_id, |call| {
            call.phase = progress.phase;
            call.last_line = progress.record.transcript.last().cloned();
        });
    }

    /// Esc no longer stops this call.
    pub fn move_to_background(&self, call_id: &str) {
        self.change(call_id, |call| call.background = true);
    }

    pub fn end(&self, call_id: &str) {
        self.0.send_if_modified(|calls| {
            let before = calls.len();
            calls.retain(|call| call.call_id != call_id);
            calls.len() != before
        });
    }

    pub fn list(&self) -> Vec<LiveCall> {
        self.0.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Vec<LiveCall>> {
        self.0.subscribe()
    }

    fn change(&self, call_id: &str, change: impl FnOnce(&mut LiveCall)) {
        self.0.send_if_modified(|calls| {
            let Some(call) = calls.iter_mut().find(|call| call.call_id == call_id) else {
                return false;
            };
            let before = call.clone();
            change(call);
            *call != before
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::Speaker;
    use crate::tests::support::record;

    fn call() -> LiveCall {
        LiveCall {
            call_id: "v3:call-1".into(),
            who: "Ada".into(),
            purpose: "release".into(),
            started: Instant::now(),
            phase: Phase::Dialing,
            last_line: None,
            background: false,
        }
    }

    #[tokio::test]
    async fn wakes_on_start_change_and_end_but_not_on_an_unchanged_poll() {
        let calls = LiveCalls::default();
        let mut changes = calls.subscribe();
        calls.start(call());
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();

        let mut progress = Progress {
            phase: Phase::Dialing,
            elapsed_secs: 2,
            record: record("v3:call-1"),
        };
        calls.progress(&progress);
        assert!(!changes.has_changed().unwrap());

        progress.phase = Phase::Connected;
        progress.record.transcript.push(TranscriptLine {
            speaker: Speaker::Callee,
            text: "Hi".into(),
            at: None,
        });
        calls.progress(&progress);
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();

        calls.end("v3:call-1");
        assert!(changes.has_changed().unwrap());
        assert!(calls.list().is_empty());
    }
}
