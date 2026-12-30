use std::sync::Arc;

use tokio::sync::watch;

/// Why pi stops following a call before the call ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// End the call too.
    HangUp,
    /// The session is over. The call goes on without pi.
    Leave,
}

/// Tells the task that follows a call to stop. The first reason wins.
#[derive(Debug, Clone)]
pub struct StopSignal(Arc<watch::Sender<Option<Stop>>>);

impl Default for StopSignal {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(None)))
    }
}

impl StopSignal {
    pub fn stop(&self, reason: Stop) {
        self.0.send_if_modified(|current| {
            let first = current.is_none();
            if first {
                *current = Some(reason);
            }
            first
        });
    }

    pub fn reason(&self) -> Option<Stop> {
        *self.0.borrow()
    }

    pub async fn stopped(&self) -> Stop {
        let mut reasons = self.0.subscribe();
        loop {
            if let Some(reason) = *reasons.borrow_and_update() {
                return reason;
            }
            if reasons.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}
