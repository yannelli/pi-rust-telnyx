use pi_ext_sdk::KeyInput;

use super::text_form::TextForm;
use crate::config::{CallConfig, ConfirmPolicy};
use crate::ui::card::Hint;
use crate::ui::field::TextField;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};

const MINUTES: [u32; 6] = [3, 5, 10, 15, 30, 60];
const RING_SECONDS: [u32; 4] = [20, 30, 45, 60];
const MAX_NAME: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    ConfirmCalls,
    MaxMinutes,
    RingSeconds,
    Voicemail,
    DiscloseAi,
    AnnounceRecording,
    KeepHistory,
    AskPi,
    AgentName,
}

impl Setting {
    const ALL: [Self; 9] = [
        Self::ConfirmCalls,
        Self::MaxMinutes,
        Self::RingSeconds,
        Self::Voicemail,
        Self::DiscloseAi,
        Self::AnnounceRecording,
        Self::KeepHistory,
        Self::AskPi,
        Self::AgentName,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::ConfirmCalls => "Ask before calling",
            Self::MaxMinutes => "Longest call",
            Self::RingSeconds => "Ring for",
            Self::Voicemail => "Detect voicemail",
            Self::DiscloseAi => "AI disclosure",
            Self::AnnounceRecording => "Recording notice",
            Self::KeepHistory => "Keep recent calls",
            Self::AskPi => "Ask pi during calls",
            Self::AgentName => "Voice agent's name",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::ConfirmCalls => {
                "Who pi may call without asking you. Asking before new numbers lets pi call you and your contacts freely."
            }
            Self::MaxMinutes => "Telnyx ends a call at this length.",
            Self::RingSeconds => "How long the phone rings before the call counts as not answered.",
            Self::Voicemail => {
                "Detects answering machines and leaves a short message instead of asking the questions."
            }
            Self::DiscloseAi => "Introduces the voice agent as an AI assistant in the greeting.",
            Self::AnnounceRecording => {
                "Says “This call is recorded” in the greeting when recording is on. Change recording itself in /telnyx voice."
            }
            Self::KeepHistory => {
                "Keeps recent calls and their transcripts on this machine in an owner-only file, for Recent calls."
            }
            Self::AskPi => {
                "During a call, the voice agent can ask pi what it does not know and pass on the answer. pi gets a phone_reply tool and answers in a sentence or two."
            }
            Self::AgentName => "The name the voice agent gives on calls.",
        }
    }

    fn value(self, config: &CallConfig) -> String {
        let on_off = |on: bool| if on { "on" } else { "off" }.to_owned();
        match self {
            Self::ConfirmCalls => describe_confirm(config.confirm_calls).into(),
            Self::MaxMinutes => format!("{} min", config.max_minutes),
            Self::RingSeconds => format!("{} s", config.ring_seconds),
            Self::Voicemail => on_off(config.voicemail),
            Self::DiscloseAi => on_off(config.disclose_ai),
            Self::AnnounceRecording => on_off(config.announce_recording),
            Self::KeepHistory => on_off(config.keep_history),
            Self::AskPi => on_off(config.ask_pi),
            Self::AgentName => config.agent_name.clone(),
        }
    }

    fn step(self, config: &mut CallConfig, step: Direction) {
        let flip = |on: &mut bool| *on = !*on;
        match self {
            Self::ConfirmCalls => {
                let all = ConfirmPolicy::ALL;
                let at = all
                    .iter()
                    .position(|policy| *policy == config.confirm_calls);
                config.confirm_calls = all[step.index_after(at.unwrap_or_default(), all.len())];
            }
            Self::MaxMinutes => config.max_minutes = cycle(&MINUTES, config.max_minutes, step),
            Self::RingSeconds => {
                config.ring_seconds = cycle(&RING_SECONDS, config.ring_seconds, step);
            }
            Self::Voicemail => flip(&mut config.voicemail),
            Self::DiscloseAi => flip(&mut config.disclose_ai),
            Self::AnnounceRecording => flip(&mut config.announce_recording),
            Self::KeepHistory => flip(&mut config.keep_history),
            Self::AskPi => flip(&mut config.ask_pi),
            Self::AgentName => {}
        }
    }
}

pub fn describe_confirm(policy: ConfirmPolicy) -> &'static str {
    match policy {
        ConfirmPolicy::Unlisted => "asks before new numbers",
        ConfirmPolicy::Always => "asks before every call",
        ConfirmPolicy::Never => "never asks",
    }
}

/// Which way a key moves through the values of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Back,
    Forward,
}

impl Direction {
    /// Left goes back. Right and space go forward.
    pub fn of(input: &KeyInput) -> Option<Self> {
        if pressed(input, "left") {
            Some(Self::Back)
        } else if pressed(input, "right") || pressed(input, "space") {
            Some(Self::Forward)
        } else {
            None
        }
    }

    /// The next of `count` places after `at`, around the ends.
    pub fn index_after(self, at: usize, count: usize) -> usize {
        match self {
            Self::Forward => (at + 1) % count,
            Self::Back => (at + count - 1) % count,
        }
    }
}

/// The value after `current`. A value that is not in the list moves to its neighbor.
fn cycle(values: &[u32], current: u32, step: Direction) -> u32 {
    let neighbor = match (values.iter().position(|value| *value == current), step) {
        (Some(at), _) => return values[step.index_after(at, values.len())],
        (None, Direction::Forward) => values.iter().find(|value| **value > current),
        (None, Direction::Back) => values.iter().rev().find(|value| **value < current),
    };
    let around = match step {
        Direction::Forward => values.first(),
        Direction::Back => values.last(),
    };
    neighbor.or(around).copied().unwrap_or(current)
}

/// Call settings. Each change saves at once.
pub struct SettingsScreen {
    list: ListView<Setting>,
}

impl SettingsScreen {
    pub fn new(cx: &Cx) -> Self {
        let mut screen = Self {
            list: ListView::new(9),
        };
        screen.refresh(cx);
        screen
    }

    fn refresh(&mut self, cx: &Cx) {
        let rows = Setting::ALL.map(|setting| {
            let row = Row::new(setting, setting.label()).detail(setting.value(&cx.config));
            let careless =
                setting == Setting::ConfirmCalls && cx.config.confirm_calls == ConfirmPolicy::Never;
            if careless {
                row.tag("careful", Tone::Warning)
            } else {
                row
            }
        });
        self.list.set_rows(rows.into(), None);
    }
}

impl Screen for SettingsScreen {
    fn title(&self) -> String {
        "Settings".into()
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        self.refresh(cx);
        let mut lines = self.list.draw(&cx.paint, width);
        if let Some(setting) = self.list.selected() {
            lines.push(String::new());
            lines.extend(cx.paint.paragraph(Tone::Muted, setting.help(), width));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        vec![
            ("↑↓", "move"),
            ("←→", "change"),
            ("enter", "change"),
            ("esc", "back"),
        ]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        let Some(setting) = self.list.selected().copied() else {
            return Step::Stay;
        };
        let direction = Direction::of(input).or_else(|| {
            let event = self.list.key(input, &cx.keys);
            (event == Some(ListEvent::Selected)).then_some(Direction::Forward)
        });
        match direction {
            None => Step::Stay,
            Some(_) if setting == Setting::AgentName => Step::push(name_form(cx)),
            Some(direction) => {
                cx.save("Saved.", |config| setting.step(config, direction));
                Step::Stay
            }
        }
    }
}

fn name_form(cx: &Cx) -> TextForm {
    let field = TextField::new("Name")
        .value(cx.config.agent_name.clone())
        .validate(|name| {
            if name.is_empty() {
                Some("Enter a name.".into())
            } else {
                let long = name.chars().count() > MAX_NAME;
                long.then(|| format!("Use {MAX_NAME} characters or fewer."))
            }
        });
    TextForm::new("Voice agent's name", field, |name, cx| {
        let message = format!("Saved. The voice agent is now {name}.");
        cx.save(message, |config| config.agent_name = name.to_owned());
        Step::Pop
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_values_and_moves_an_unlisted_value_to_its_neighbor() {
        use Direction::{Back, Forward};
        assert_eq!(cycle(&[3, 5, 10], 10, Forward), 3);
        assert_eq!(cycle(&[3, 5, 10], 3, Back), 10);
        assert_eq!(cycle(&[3, 5, 10, 15], 7, Forward), 10);
        assert_eq!(cycle(&[3, 5, 10, 15], 7, Back), 5);
        assert_eq!(cycle(&[3, 5, 10, 15], 45, Forward), 3);
        let mut config = CallConfig {
            confirm_calls: ConfirmPolicy::Never,
            ..CallConfig::default()
        };
        Setting::ConfirmCalls.step(&mut config, Forward);
        assert_eq!(config.confirm_calls, ConfirmPolicy::Unlisted);
    }
}
