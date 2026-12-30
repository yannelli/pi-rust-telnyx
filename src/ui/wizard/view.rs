//! What each step of the setup wizard shows.

use super::{Page, Wizard};
use crate::phone::format_number;
use crate::setup::{API_KEYS_URL, BUY_NUMBER_URL, SIGN_UP_URL, SetupPlan, TaskState};
use crate::ui::card::{Hint, bad, labelled, ok, spinner};
use crate::ui::paint::{Paint, Tone};
use crate::ui::text::{link, wrap};

impl Wizard {
    pub(super) fn page_title(&self) -> &'static str {
        match self.page {
            Page::Welcome => "Set up phone calls",
            Page::Key => "Connect Telnyx",
            Page::You => "About you",
            Page::Agent => "Voice agent",
            Page::Number => "Caller ID",
            Page::Review => "Review",
            Page::Apply => "Setting up",
            Page::Done => "Ready",
        }
    }

    pub(super) fn hints(&self) -> Vec<Hint> {
        if self.checking.is_some() {
            return vec![("esc", "stop")];
        }
        let choose = vec![("↑↓", "choose"), ("enter", "select"), ("esc", "back")];
        match self.page {
            Page::Welcome => vec![("enter", "start"), ("esc", "close")],
            Page::Key => vec![("enter", "check key"), ("esc", "back")],
            Page::You => vec![
                ("tab", "next field"),
                ("enter", "continue"),
                ("esc", "back"),
            ],
            Page::Agent if self.takeover.is_some() => {
                vec![("enter", "use it"), ("esc", "pick another")]
            }
            Page::Agent => choose,
            Page::Number if self.choices.numbers.is_empty() => vec![("esc", "back")],
            Page::Number => choose,
            Page::Review => vec![("enter", "set up"), ("esc", "back")],
            Page::Apply if self.error.is_some() => vec![("enter", "retry"), ("esc", "back")],
            Page::Apply => Vec::new(),
            Page::Done => vec![
                ("enter", "call me now"),
                ("v", "choose a voice"),
                ("esc", "finish"),
            ],
        }
    }

    pub(super) fn body(&self, paint: &Paint, width: usize) -> Vec<String> {
        let mut lines = self.page_body(paint, width);
        if self.checking.is_some() {
            lines.push(String::new());
            let checking = "Checking your key with Telnyx…";
            lines.push(format!("{} {checking}", spinner(paint, self.tick)));
        }
        if let Some(error) = &self.error {
            lines.push(String::new());
            for (index, line) in wrap(error, width - 2).iter().enumerate() {
                let mark = if index == 0 { bad(paint) } else { " ".into() };
                lines.push(format!("{mark} {}", paint.error(line)));
            }
        }
        lines
    }

    fn page_body(&self, paint: &Paint, width: usize) -> Vec<String> {
        match self.page {
            Page::Welcome => welcome(paint, width),
            Page::Key => self.key_body(paint, width),
            Page::You => {
                let question = "How should the voice agent greet you, and where should it call?";
                let mut lines = wrap(question, width);
                for (index, field) in self.you.iter().enumerate() {
                    lines.push(String::new());
                    lines.extend(field.draw(paint, index == self.focus, width));
                }
                lines
            }
            Page::Agent => {
                let question = "Which Telnyx AI Assistant should make the calls?";
                let mut lines = wrap(question, width);
                lines.push(String::new());
                lines.extend(self.agents.draw(paint, width));
                if let Some(note) = &self.takeover {
                    lines.push(String::new());
                    for (index, line) in wrap(note, width - 2).iter().enumerate() {
                        let mark = if index == 0 {
                            paint.warning("!")
                        } else {
                            " ".into()
                        };
                        lines.push(format!("{mark} {line}"));
                    }
                }
                lines
            }
            Page::Number => self.number_body(paint, width),
            Page::Review => self
                .plan
                .as_ref()
                .map_or_else(Vec::new, |plan| review(plan, paint, width)),
            Page::Apply => self
                .plan
                .as_ref()
                .map_or_else(Vec::new, |plan| self.task_lines(plan, paint)),
            Page::Done => self
                .plan
                .as_ref()
                .map_or_else(Vec::new, |plan| done(plan, paint, width)),
        }
    }

    fn key_body(&self, paint: &Paint, width: usize) -> Vec<String> {
        if self.env_key().is_some() {
            let name = paint.bold("TELNYX_API_KEY");
            let mut lines = vec![
                format!("{} Using {name} from your environment.", ok(paint)),
                String::new(),
            ];
            let next = "Press enter to check it with Telnyx.";
            lines.extend(paint.paragraph(Tone::Muted, next, width));
            return lines;
        }
        let mut lines = vec!["Paste your Telnyx API key.".to_owned(), String::new()];
        lines.extend(self.key_field.draw(paint, true, width));
        lines.push(String::new());
        let note =
            "pi keeps it in an owner-only file on this machine. TELNYX_API_KEY overrides it.";
        lines.extend(paint.paragraph(Tone::Muted, note, width));
        lines.push(paint.accent(&link("Open portal: API Keys ↗", API_KEYS_URL)));
        lines
    }

    fn number_body(&self, paint: &Paint, width: usize) -> Vec<String> {
        if self.choices.numbers.is_empty() {
            let none = "Your Telnyx account has no phone numbers yet.";
            return vec![
                format!("{} {none}", bad(paint)),
                String::new(),
                paint.accent(&link("Buy a number in the portal ↗", BUY_NUMBER_URL)),
                paint.muted("Then run /telnyx setup again."),
            ];
        }
        let question = "Which number should calls come from? People see it as the caller ID.";
        let mut lines = wrap(question, width);
        lines.push(String::new());
        lines.extend(self.numbers.draw(paint, width));
        lines
    }

    fn task_lines(&self, plan: &SetupPlan, paint: &Paint) -> Vec<String> {
        let line = |task: crate::setup::SetupTask| {
            let mut states = self.tasks.iter();
            let state = states
                .find(|(id, _)| *id == task.id)
                .map(|(_, state)| state);
            let label = task.label;
            match state {
                None => format!("  {} {}", paint.dim("○"), paint.muted(&label)),
                Some(TaskState::Running) => format!("  {} {label}", spinner(paint, self.tick)),
                Some(TaskState::Done) => format!("  {} {label}", ok(paint)),
                Some(TaskState::Failed) => format!("  {} {label}", bad(paint)),
                Some(TaskState::Skipped) => {
                    let note = paint.muted("· not set, try again under Incoming calls");
                    format!("  {} {label} {note}", paint.warning("!"))
                }
            }
        };
        plan.tasks().into_iter().map(line).collect()
    }
}

fn welcome(paint: &Paint, width: usize) -> Vec<String> {
    let intro =
        "Pi calls you, gives you a TLDR, asks what it needs, and keeps working with your answers.";
    let mut lines = wrap(intro, width);
    lines.push(String::new());
    lines.push(paint.muted("You need:"));
    for (what, text, url) in [
        ("a Telnyx account", "telnyx.com/sign-up ↗", SIGN_UP_URL),
        ("an API key", "portal: API Keys ↗", API_KEYS_URL),
        (
            "one Telnyx phone number",
            "portal: Numbers ↗",
            BUY_NUMBER_URL,
        ),
    ] {
        lines.push(format!("  • {what:23} {}", paint.accent(&link(text, url))));
    }
    lines.push(String::new());
    let note = "Setup takes about two minutes. Nothing changes in your Telnyx account until you confirm the review.";
    lines.extend(paint.paragraph(Tone::Muted, note, width));
    lines
}

fn review(plan: &SetupPlan, paint: &Paint, width: usize) -> Vec<String> {
    let owner = format!(
        "{} · {}",
        plan.owner_name,
        format_number(&plan.owner_number)
    );
    let agent = format!("{}, on \"{}\"", plan.agent_name, plan.agent.label());
    let from = format_number(&plan.number.phone_number);
    let mut lines = vec![
        labelled(paint, " ", "You", &owner),
        labelled(paint, " ", "Voice agent", &agent),
        labelled(paint, " ", "Calls from", &from),
        String::new(),
        paint.muted("When you press enter, pi will:"),
    ];
    for (index, task) in plan.tasks().into_iter().enumerate() {
        let number = paint.accent(&format!("{}.", index + 1));
        lines.push(format!("  {number} {}", task.label));
        if let Some(note) = task.note {
            let note = wrap(&note, width.saturating_sub(7));
            lines.extend(
                note.iter()
                    .map(|line| format!("     {}", paint.warning(line))),
            );
        }
    }
    lines
}

fn done(plan: &SetupPlan, paint: &Paint, width: usize) -> Vec<String> {
    let mut lines = vec![
        format!("{} {}", ok(paint), paint.bold("Phone calls are ready.")),
        String::new(),
    ];
    let summary = format!(
        "{} calls you at {} from {}.",
        plan.agent_name,
        format_number(&plan.owner_number),
        format_number(&plan.number.phone_number)
    );
    lines.extend(wrap(&summary, width));
    lines.push(String::new());
    lines.push(paint.muted("Try asking pi:"));
    for example in [
        "\"Run the tests and call me if anything fails.\"",
        "\"Call me with a TLDR when the deploy is done.\"",
    ] {
        lines.push(format!("  {}", paint.italic(example)));
    }
    lines
}
