//! What happens on a call that the pi agent hears about.

use super::lines::lost_track;
use super::report::{question_text, report_text};
use super::{Ask, CallDetails, CallRecord, Line};
use crate::error::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineEvent {
    Question(Ask),
    Finished(Box<CallRecord>),
    /// pi lost track of the call. It may still be running.
    Failed(Error),
}

impl Line {
    /// What the agent reads about an event.
    pub fn describe(&self, event: &LineEvent) -> String {
        match event {
            LineEvent::Question(ask) => question_text(&self.record(), &ask.question, self.to_owner),
            LineEvent::Failed(error) => lost_track(error, &self.record()),
            LineEvent::Finished(record) => {
                let agent = self.info.agent_name.as_deref().unwrap_or("Agent");
                let report = report_text(record, agent);
                match &self.info.saved_contact {
                    Some(saved) => format!("{report}\n\n{saved}"),
                    None => report,
                }
            }
        }
    }

    /// A failure has no record, so its row shows the failure text instead of a call card.
    pub fn details(&self, event: &LineEvent) -> CallDetails {
        let (record, question) = match event {
            LineEvent::Question(ask) => (Some(self.record()), Some(ask.question.clone())),
            LineEvent::Finished(record) => (Some((**record).clone()), None),
            LineEvent::Failed(_) => (None, None),
        };
        CallDetails {
            record,
            question,
            ..self.info.clone()
        }
    }
}
