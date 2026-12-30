use pi_ext_sdk::KeyInput;

use super::transcript::TranscriptScreen;
use crate::call::{Outcome, clock};
use crate::history::History;
use crate::time::when;
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};

pub(super) fn outcome_tag(outcome: Option<Outcome>) -> (&'static str, Tone) {
    match outcome {
        Some(Outcome::Completed) => ("answered", Tone::Success),
        Some(Outcome::NoResponse) => ("voicemail", Tone::Warning),
        Some(Outcome::NotAnswered) => ("no answer", Tone::Warning),
        Some(Outcome::HungUp) => ("hung up", Tone::Muted),
        Some(Outcome::TimedOut) => ("timed out", Tone::Error),
        None => ("in progress", Tone::Accent),
    }
}

/// Recent calls, newest first.
pub struct HistoryScreen {
    /// By call id.
    list: ListView<String>,
    /// A second `c` deletes every call.
    armed: bool,
}

impl HistoryScreen {
    pub fn new(cx: &Cx) -> Self {
        let mut screen = Self {
            list: ListView::new(9),
            armed: false,
        };
        screen.refresh(cx);
        screen
    }

    fn refresh(&mut self, cx: &Cx) {
        let rows = cx.calls.iter().map(|entry| {
            let record = &entry.record;
            let length = record
                .duration_secs
                .map(|secs| format!(" · {}", clock(secs)))
                .unwrap_or_default();
            let when = when(&record.started_at);
            let (text, tone) = outcome_tag(record.outcome);
            Row::new(record.call_id.clone(), record.who())
                .detail(format!("{when}{length} · {}", entry.purpose))
                .tag(text, tone)
        });
        self.list.set_rows(rows.collect(), None);
    }

    fn clear(&mut self, cx: &mut Cx) {
        if !self.armed {
            self.armed = true;
            return;
        }
        self.armed = false;
        match History::new(&cx.paths).forget() {
            Ok(()) => {
                cx.calls.clear();
                self.refresh(cx);
                cx.show_notice("Deleted recent calls.", Tone::Success);
            }
            Err(error) => cx.show_notice(format!("Could not delete: {error}"), Tone::Error),
        }
    }
}

impl Screen for HistoryScreen {
    fn title(&self) -> String {
        "Recent calls".into()
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let mut lines = Vec::new();
        if !cx.config.keep_history {
            let off = "History is off. Turn it on in Settings to keep new calls.";
            lines.extend(cx.paint.paragraph(Tone::Warning, off, width));
            lines.push(String::new());
        }
        if cx.calls.is_empty() {
            let empty =
                "No calls yet. Ask pi to call you, or pick Call me now on the first screen.";
            lines.extend(cx.paint.paragraph(Tone::Muted, empty, width));
            return lines;
        }
        lines.extend(self.list.draw(&cx.paint, width));
        if self.armed {
            let warning = "Press c again to delete all recent calls.";
            lines.push(String::new());
            lines.extend(cx.paint.paragraph(Tone::Warning, warning, width));
        }
        lines
    }

    fn hints(&self, cx: &Cx) -> Vec<Hint> {
        if cx.calls.is_empty() {
            return vec![("esc", "back")];
        }
        vec![("enter", "transcript"), ("c", "clear all"), ("esc", "back")]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if pressed(input, "c") && !cx.calls.is_empty() {
            self.clear(cx);
            return Step::Stay;
        }
        self.armed = false;
        if self.list.key(input, &cx.keys) != Some(ListEvent::Selected) {
            return Step::Stay;
        }
        let selected = self.list.selected();
        let entry = cx
            .calls
            .iter()
            .find(|entry| Some(&entry.record.call_id) == selected);
        entry.map_or(Step::Stay, |entry| {
            Step::push(TranscriptScreen::new(entry.clone()))
        })
    }
}
