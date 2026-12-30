use std::time::Duration;

use pi_ext_sdk::KeyInput;

use super::history::outcome_tag;
use crate::call::{Speaker, clock};
use crate::error::Result;
use crate::history::CallEntry;
use crate::phone::format_number;
use crate::time::when;
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::paint::{Paint, Tone};
use crate::ui::screen::{Cx, Screen, Step, Task};
use crate::ui::text::{single_line, wrap};
use crate::voice::{delete_recording, play_recording};

const PAGE: usize = 14;
/// How long the second press of `x` may take.
const DELETE_WINDOW: Duration = Duration::from_millis(3_500);

/// One call: facts, questions, and the transcript.
pub struct TranscriptScreen {
    entry: CallEntry,
    offset: usize,
    total: usize,
    playing: Option<Task>,
    /// Runs while a second `x` deletes the recording.
    armed: Option<Task>,
}

impl TranscriptScreen {
    pub fn new(entry: CallEntry) -> Self {
        Self {
            entry,
            offset: 0,
            total: 0,
            playing: None,
            armed: None,
        }
    }

    fn has_recording(&self, cx: &Cx) -> bool {
        self.entry.record.recorded && cx.account.is_some()
    }

    fn play(&mut self, cx: &Cx) {
        if self.playing.take().is_some() {
            return;
        }
        let Some(account) = cx.account.clone() else {
            return;
        };
        let (host, call_id) = (cx.host.clone(), self.entry.record.call_id.clone());
        let work =
            async move { play_recording(&host, &account.client, &account.telnyx, &call_id).await };
        let done = |screen: &mut Self, cx: &mut Cx, played: Result<bool>| {
            screen.playing = None;
            match played {
                Ok(true) => {}
                Ok(false) => {
                    cx.show_notice("Telnyx has no recording of this call yet.", Tone::Warning)
                }
                Err(error) => cx.show_notice(format!("Could not play it: {error}"), Tone::Error),
            }
            Step::Stay
        };
        self.playing = Some(cx.start(work, done));
    }

    fn delete(&mut self, cx: &Cx) {
        if self.armed.take().is_none() {
            let expire = |screen: &mut Self, _: &mut Cx, ()| {
                screen.armed = None;
                Step::Stay
            };
            self.armed = Some(cx.start(tokio::time::sleep(DELETE_WINDOW), expire));
            return;
        }
        let Some(account) = cx.account.clone() else {
            return;
        };
        let call_id = self.entry.record.call_id.clone();
        cx.run_and_tell(async move {
            match delete_recording(&account.telnyx, &call_id).await {
                Ok(true) => ("Deleted the recording.".into(), Tone::Success),
                Ok(false) => (
                    "Telnyx has no recording of this call.".into(),
                    Tone::Warning,
                ),
                Err(error) => (format!("Could not delete it: {error}"), Tone::Error),
            }
        });
    }
}

impl Screen for TranscriptScreen {
    fn title(&self) -> String {
        self.entry.record.who()
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        let (text, tone) = outcome_tag(self.entry.record.outcome);
        Some(cx.paint.tone(tone, text))
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let all = transcript_lines(&cx.paint, &self.entry, &cx.config.agent_name, width);
        self.total = all.len();
        self.offset = self.offset.min(self.total.saturating_sub(PAGE));
        let mut shown: Vec<String> = all.into_iter().skip(self.offset).take(PAGE).collect();
        if self.total > PAGE {
            let (start, end) = (self.offset + 1, self.offset + shown.len());
            let place = format!("lines {start}-{end} of {}", self.total);
            shown.push(String::new());
            shown.push(cx.paint.dim(&place));
        }
        if self.armed.is_some() {
            let warning = "Press x again to delete the recording from Telnyx.";
            shown.push(String::new());
            shown.extend(cx.paint.paragraph(Tone::Warning, warning, width));
        }
        shown
    }

    fn hints(&self, cx: &Cx) -> Vec<Hint> {
        let mut hints = Vec::new();
        if self.total > PAGE {
            hints.push(("↑↓", "scroll"));
        }
        if self.has_recording(cx) {
            let play = if self.playing.is_some() {
                "stop"
            } else {
                "play recording"
            };
            hints.extend([("p", play), ("x", "delete recording")]);
        }
        hints.push(("esc", "back"));
        hints
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if self.has_recording(cx) && pressed(input, "x") {
            self.delete(cx);
            return Step::Stay;
        }
        self.armed = None;
        if self.has_recording(cx) && pressed(input, "p") {
            self.play(cx);
        } else if cx.keys.is_up(input) {
            self.offset = self.offset.saturating_sub(1);
        } else if cx.keys.is_down(input) {
            self.offset += 1;
        } else if pressed(input, "pageup") {
            self.offset = self.offset.saturating_sub(PAGE);
        } else if pressed(input, "pagedown") {
            self.offset += PAGE;
        }
        Step::Stay
    }
}

fn transcript_lines(paint: &Paint, entry: &CallEntry, agent: &str, width: usize) -> Vec<String> {
    let record = &entry.record;
    let facts: Vec<String> = [
        Some(when(&record.started_at)).filter(|when| !when.is_empty()),
        record.duration_secs.map(clock),
        Some(format_number(&record.to)),
        record.recorded.then(|| "recorded".into()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut lines = vec![paint.muted(&facts.join(" · "))];
    lines.extend(
        wrap(&entry.purpose, width)
            .iter()
            .map(|line| paint.bold(line)),
    );

    if !record.questions.is_empty() {
        lines.extend([String::new(), paint.muted("Questions")]);
        for (index, question) in record.questions.iter().enumerate() {
            let parts = wrap(question, width.saturating_sub(5));
            for (part, line) in parts.iter().enumerate() {
                let number = if part == 0 {
                    paint.accent(&format!(" {}.", index + 1))
                } else {
                    "   ".into()
                };
                lines.push(format!("{number} {line}"));
            }
        }
    }

    lines.extend([String::new(), paint.muted("Transcript")]);
    if record.transcript.is_empty() {
        lines.push(paint.dim("Nothing was said on this call."));
    }
    let callee = record.callee_first_name().unwrap_or("Them");
    let longest = agent.chars().count().max(callee.chars().count());
    let indent = (longest + 2).min(12);
    for line in &record.transcript {
        let (name, label) = match line.speaker {
            Speaker::Agent => (agent, paint.accent(agent)),
            Speaker::Callee => (callee, paint.success(callee)),
        };
        let gap = indent.saturating_sub(name.chars().count()).max(1);
        let room = width.saturating_sub(indent).max(10);
        for (part, words) in wrap(&single_line(&line.text), room).iter().enumerate() {
            lines.push(if part == 0 {
                format!("{label}{}{words}", " ".repeat(gap))
            } else {
                format!("{}{words}", " ".repeat(indent))
            });
        }
    }
    if let Some(warning) = &record.warning {
        lines.push(String::new());
        lines.extend(paint.paragraph(Tone::Warning, &format!("! {warning}"), width));
    }
    lines.extend([
        String::new(),
        paint.dim(&format!("call {}", record.call_id)),
    ]);
    lines
}
