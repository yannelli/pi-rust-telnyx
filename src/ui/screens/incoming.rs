use pi_ext_sdk::KeyInput;
use serde_json::Value;

use super::settings::Direction;
use crate::account::Account;
use crate::assistant::ASSISTANT_NAME;
use crate::error::Result;
use crate::incoming::{Incoming, IncomingSettings, SpamPolicy};
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Load, Screen, Step};
use crate::ui::text::wrap;

const LIMITS: [Option<u32>; 6] = [Some(1), Some(2), Some(3), Some(5), Some(10), None];
const SPAM: [(SpamPolicy, &str); 3] = [
    (SpamPolicy::Disabled, "not checked"),
    (SpamPolicy::FlagCalls, "labeled"),
    (SpamPolicy::RejectCalls, "turned away"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    AtOnce,
    Spam,
    WebCalls,
    SayOwner,
}

impl Setting {
    const ALL: [Self; 4] = [Self::AtOnce, Self::Spam, Self::WebCalls, Self::SayOwner];

    fn label(self) -> &'static str {
        match self {
            Self::AtOnce => "Calls at once",
            Self::Spam => "Spam calls",
            Self::WebCalls => "Calls from websites",
            Self::SayOwner => "Say your name",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::AtOnce => {
                "Telnyx turns away callers past this limit. One keeps a flood of calls from running up your bill."
            }
            Self::Spam => {
                "Telnyx checks each caller and can label or turn away likely fraud. It charges a monthly fee per number for this."
            }
            Self::WebCalls => {
                "Lets anyone who has the voice agent's id talk to it from a web page, at your cost. Leave it off unless you use the Telnyx widget."
            }
            Self::SayOwner => {
                "Callers hear whose assistant this is. Off, strangers learn nothing about you."
            }
        }
    }

    fn value(self, settings: &IncomingSettings) -> String {
        let yes_no = |yes: bool| if yes { "yes" } else { "no" }.to_owned();
        match self {
            Self::AtOnce => settings
                .at_once
                .map_or("no limit".into(), |limit| limit.to_string()),
            Self::Spam => {
                let found = SPAM.iter().find(|(policy, _)| *policy == settings.spam);
                found.map_or("", |(_, label)| label).into()
            }
            Self::WebCalls => yes_no(settings.web_calls),
            Self::SayOwner => yes_no(settings.say_owner),
        }
    }

    fn step(self, settings: &mut IncomingSettings, step: Direction) {
        match self {
            Self::AtOnce => {
                let at = LIMITS.iter().position(|limit| *limit == settings.at_once);
                settings.at_once = LIMITS[step.index_after(at.unwrap_or_default(), LIMITS.len())];
            }
            Self::Spam => {
                let at = SPAM.iter().position(|(policy, _)| *policy == settings.spam);
                settings.spam = SPAM[step.index_after(at.unwrap_or_default(), SPAM.len())].0;
            }
            Self::WebCalls => settings.web_calls = !settings.web_calls,
            Self::SayOwner => settings.say_owner = !settings.say_owner,
        }
    }
}

struct Editor {
    incoming: Incoming,
    draft: IncomingSettings,
}

impl From<Incoming> for Editor {
    fn from(incoming: Incoming) -> Self {
        Self {
            draft: incoming.settings.clone(),
            incoming,
        }
    }
}

impl Editor {
    fn is_changed(&self, setting: Setting) -> bool {
        setting.value(&self.draft) != setting.value(&self.incoming.settings)
    }

    fn changes(&self) -> usize {
        let all = Setting::ALL.into_iter();
        all.filter(|setting| self.is_changed(*setting)).count()
    }
}

/// What happens when someone calls the voice agent's number.
pub struct IncomingScreen {
    account: Account,
    list: ListView<Setting>,
    state: Load<Editor>,
    saving: bool,
}

impl IncomingScreen {
    pub fn new(account: Account) -> Self {
        Self {
            account,
            list: ListView::new(6),
            state: Load::Loading,
            saving: false,
        }
    }

    /// Reads the settings from Telnyx. After a failed save, `draft` keeps what the user picked.
    fn load(&self, cx: &Cx, draft: Option<IncomingSettings>) {
        let (telnyx, config) = (self.account.telnyx.clone(), cx.config.clone());
        let work = async move { Incoming::load(&telnyx, &config).await };
        cx.run(work, |screen: &mut Self, _, loaded: Result<Incoming>| {
            screen.saving = false;
            screen.state = loaded.map(Editor::from).into();
            if let (Some(editor), Some(draft)) = (screen.state.ready_mut(), draft) {
                editor.draft = draft;
            }
            Step::Stay
        });
    }

    fn save(&mut self, cx: &Cx) {
        let Some(editor) = self.state.ready() else {
            return;
        };
        self.saving = true;
        let (incoming, draft) = (editor.incoming.clone(), editor.draft.clone());
        let (telnyx, config, next) = (
            self.account.telnyx.clone(),
            cx.config.clone(),
            draft.clone(),
        );
        let work = async move { incoming.save(&telnyx, &config, next).await };
        cx.run(work, |screen: &mut Self, cx, saved: Result<Incoming>| {
            match saved {
                Ok(incoming) => {
                    screen.saving = false;
                    let say_owner = incoming.settings.say_owner;
                    screen.state = Load::Ready(incoming.into());
                    cx.save("Saved to Telnyx.", |config| config.say_owner = say_owner);
                }
                Err(error) => {
                    cx.show_notice(format!("Not saved: {error}"), Tone::Error);
                    // A failed save can leave some changes on Telnyx, so the next one starts from
                    // what is there now.
                    screen.load(cx, Some(draft));
                }
            }
            Step::Stay
        });
    }

    fn selected(&self) -> Setting {
        self.list.selected().copied().unwrap_or(Setting::AtOnce)
    }
}

impl Screen for IncomingScreen {
    fn title(&self) -> String {
        "Incoming calls".into()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.load(cx, None);
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        if self.saving {
            return Some(cx.paint.accent("saving…"));
        }
        let changes = self.state.ready().map_or(0, Editor::changes);
        (changes > 0).then(|| cx.paint.warning(&format!("● {changes} unsaved")))
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let loading = "Reading the settings from Telnyx…";
        if let Some(lines) = self.state.placeholder(cx, loading, width) {
            return lines;
        }
        let Some(editor) = self.state.ready() else {
            return Vec::new();
        };
        let rows = Setting::ALL.map(|setting| {
            Row::new(setting, setting.label())
                .detail(setting.value(&editor.draft))
                .changed(editor.is_changed(setting))
        });
        self.list.set_rows(rows.into(), None);

        let muted = |text: &str| cx.paint.paragraph(Tone::Muted, text, width);
        let intro = "Callers hear that this line only makes outgoing calls, then the voice agent hangs up. They never reach pi.";
        let mut lines = wrap(intro, width);
        lines.push(String::new());
        lines.extend(self.list.draw(&cx.paint, width));
        lines.push(String::new());
        lines.extend(muted(self.selected().help()));
        let assistant = &editor.incoming.assistant;
        if assistant.name != ASSISTANT_NAME {
            lines.push(String::new());
            let shared = format!(
                "These also apply to other calls \"{}\" takes.",
                assistant.name
            );
            lines.extend(muted(&shared));
        }
        let silence = assistant.settings.telephony.get("user_idle_timeout_secs");
        let silence = silence.and_then(Value::as_u64).unwrap_or(40);
        lines.push(String::new());
        lines.extend(muted(&format!(
            "Every call ends after {} minutes at most, or after {silence} seconds of silence.",
            cx.config.max_minutes
        )));
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        if let Some(hints) = self.state.placeholder_hints() {
            return hints;
        }
        let mut hints = vec![("↑↓", "move"), ("←→", "change")];
        if self
            .state
            .ready()
            .is_some_and(|editor| editor.changes() > 0)
        {
            hints.extend([("s", "save"), ("esc", "discard")]);
        } else {
            hints.push(("esc", "back"));
        }
        hints
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if self.saving {
            return Step::Stay;
        }
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if matches!(self.state, Load::Failed(_)) && cx.keys.is_confirm(input) {
            self.state = Load::Loading;
            self.load(cx, None);
            return Step::Stay;
        }
        let setting = self.selected();
        let Some(editor) = self.state.ready_mut() else {
            return Step::Stay;
        };
        if pressed(input, "s") {
            if editor.changes() > 0 {
                self.save(cx);
            }
        } else if let Some(direction) = Direction::of(input) {
            setting.step(&mut editor.draft, direction);
        } else if self.list.key(input, &cx.keys) == Some(ListEvent::Selected) {
            setting.step(&mut editor.draft, Direction::Forward);
        }
        Step::Stay
    }
}
