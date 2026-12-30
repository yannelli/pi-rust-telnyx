use std::collections::HashMap;

use pi_ext_sdk::KeyInput;
use serde_json::Value;

use super::cost::CostSummary;
use super::draft::{Mode, shared_note};
use super::settings::Direction;
use super::text_form::TextForm;
use super::voice_picker::VoicePicker;
use crate::account::Account;
use crate::error::Result;
use crate::json::same;
use crate::models::read_models;
use crate::telnyx::{Assistant, AssistantSettings};
use crate::ui::card::Hint;
use crate::ui::field::TextField;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Load, Screen, Step};
use crate::voice::{VoiceSetting, changed_settings, save_settings, voice_model};

struct Editor {
    assistant: Assistant,
    draft: AssistantSettings,
}

impl From<Assistant> for Editor {
    fn from(assistant: Assistant) -> Self {
        Self {
            draft: assistant.settings.clone(),
            assistant,
        }
    }
}

impl Editor {
    fn changes(&self) -> Vec<VoiceSetting> {
        changed_settings(&self.assistant.settings, &self.draft)
    }
}

/// The voice agent's own settings. Changes collect in a draft and go to Telnyx together.
pub struct VoiceScreen {
    account: Account,
    list: ListView<VoiceSetting>,
    state: Load<Editor>,
    cost: CostSummary,
    /// Names for voice ids that end in a UUID, once Telnyx has listed the voices.
    names: HashMap<String, String>,
    mode: Mode,
}

impl VoiceScreen {
    pub fn new(account: Account) -> Self {
        Self {
            account,
            list: ListView::new(9),
            state: Load::Loading,
            cost: CostSummary::default(),
            names: HashMap::new(),
            mode: Mode::Editing,
        }
    }

    fn write(&mut self, setting: VoiceSetting, value: Value) {
        if let Some(editor) = self.state.ready_mut() {
            setting.write(&mut editor.draft, value);
        }
    }

    fn load(&self, cx: &Cx) {
        let account = self.account.clone();
        let work = async move { account.assistant().await };
        cx.run(work, |screen: &mut Self, cx, loaded: Result<Assistant>| {
            screen.state = loaded.map(Editor::from).into();
            screen.name_voices(cx);
            Step::Stay
        });
    }

    /// Without names the ids show, and the voice picker reports the error.
    fn name_voices(&self, cx: &Cx) {
        let account = self.account.clone();
        let work = async move { account.voices().await };
        cx.run(work, |screen: &mut Self, _, voices| {
            let voices = voices.unwrap_or_default();
            let names = voices
                .iter()
                .map(|voice| (voice.id.clone(), voice.name.clone()));
            screen.names = names.collect();
            Step::Stay
        });
    }

    fn save(&mut self, cx: &Cx, leave: bool) {
        let Some(editor) = self.state.ready() else {
            return;
        };
        self.mode = Mode::Saving;
        let (telnyx, config) = (self.account.telnyx.clone(), cx.config.clone());
        let (assistant, draft) = (editor.assistant.clone(), editor.draft.clone());
        let work = async move { save_settings(&telnyx, &config, &assistant, &draft).await };
        cx.run(
            work,
            move |screen: &mut Self, cx, saved: Result<Assistant>| {
                screen.mode = Mode::Editing;
                match saved {
                    Ok(assistant) => {
                        screen.state = Load::Ready(assistant.into());
                        cx.show_notice("Saved to Telnyx. The next call uses it.", Tone::Success);
                        if leave { Step::Pop } else { Step::Stay }
                    }
                    Err(error) => {
                        cx.show_notice(format!("Not saved: {error}"), Tone::Error);
                        Step::Stay
                    }
                }
            },
        );
    }

    fn describe(&self, draft: &AssistantSettings, setting: VoiceSetting) -> String {
        let id = draft.voice_id();
        match self.names.get(id) {
            Some(name) if setting == VoiceSetting::Voice => {
                format!("{name} · {}", voice_model(id))
            }
            _ => setting.describe(draft),
        }
    }

    fn changes(&self) -> Vec<VoiceSetting> {
        self.state.ready().map(Editor::changes).unwrap_or_default()
    }

    fn rows(&self, editor: &Editor) -> Vec<Row<VoiceSetting>> {
        let changes = editor.changes();
        let mut group = None;
        VoiceSetting::ALL
            .into_iter()
            .filter(|setting| setting.applies(&editor.draft))
            .map(|setting| {
                let starts_group = group.replace(setting.group()) != Some(setting.group());
                Row::new(setting, setting.label())
                    .detail(self.describe(&editor.draft, setting))
                    .heading(starts_group.then(|| setting.group().title()))
                    .changed(changes.contains(&setting))
            })
            .collect()
    }

    fn change(&mut self, cx: &Cx, setting: VoiceSetting, step: Direction) -> Step {
        let Some(editor) = self.state.ready_mut() else {
            return Step::Stay;
        };
        let screen = cx.current();
        let value = setting.value(&editor.draft);
        if setting == VoiceSetting::Voice {
            let current = value.as_str().unwrap_or_default().to_owned();
            let choose = move |voice: String| {
                Step::answer(screen, move |screen: &mut Self, _| {
                    screen.write(setting, voice.into());
                })
            };
            return Step::push(VoicePicker::new(self.account.clone(), current, choose));
        }
        if setting.is_text() {
            let field = TextField::new(setting.label()).value(value.as_str().unwrap_or_default());
            let form = TextForm::new(setting.label(), field, move |text, _| {
                let text = text.to_owned();
                Step::answer(screen, move |screen: &mut Self, _| {
                    screen.write(setting, text.into());
                })
            });
            return Step::push(form.help(setting.help()));
        }
        let choices = setting.choices();
        let at = choices
            .iter()
            .position(|choice| same(&choice.value, &value));
        // A value set elsewhere may not be in the list. Right then goes to the first choice, and
        // left to the last.
        let next = match (at, step) {
            (Some(at), _) => step.index_after(at, choices.len()),
            (None, Direction::Forward) => 0,
            (None, Direction::Back) => choices.len() - 1,
        };
        setting.write(&mut editor.draft, choices[next].value.clone());
        Step::Stay
    }
}

impl Screen for VoiceScreen {
    fn title(&self) -> String {
        "Voice and sound".into()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.load(cx);
        CostSummary::load(cx, &self.account, |screen: &mut Self| &mut screen.cost);
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        self.mode.badge(cx, self.changes().len())
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let paint = &cx.paint;
        let loading = "Reading the settings from Telnyx…";
        if let Some(lines) = self.state.placeholder(cx, loading, width) {
            return lines;
        }
        let Some(editor) = self.state.ready() else {
            return Vec::new();
        };
        if self.mode == Mode::Leaving {
            let mut lines = vec![paint.bold("Save these changes to Telnyx?"), String::new()];
            lines.extend(editor.changes().into_iter().map(|setting| {
                format!(
                    "{} {} {} {}",
                    paint.muted(&format!("{}:", setting.label())),
                    self.describe(&editor.assistant.settings, setting),
                    paint.dim("→"),
                    self.describe(&editor.draft, setting)
                )
            }));
            return lines;
        }
        let rows = self.rows(editor);
        self.list.set_rows(rows, None);
        let mut lines = self.list.draw(paint, width);
        if let Some(setting) = self.list.selected() {
            lines.push(String::new());
            lines.extend(paint.paragraph(Tone::Muted, setting.help(), width));
        }
        let model = read_models(&editor.assistant.models).main;
        lines.extend(self.cost.draw(cx, &editor.draft, model.as_ref(), width));
        lines.extend(shared_note(cx, &editor.assistant, width));
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        if let Some(hints) = self.state.placeholder_hints() {
            return hints;
        }
        if self.mode == Mode::Leaving {
            return Mode::leaving_hints();
        }
        let mut hints = vec![("↑↓", "move")];
        if self
            .list
            .selected()
            .is_some_and(|setting| setting.is_text())
        {
            hints.push(("enter", "edit"));
        } else {
            hints.push(("←→", "change"));
        }
        if !self.changes().is_empty() {
            hints.push(("s", "save"));
        }
        hints.push(("esc", "back"));
        hints
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        let cancel = cx.keys.is_cancel(input);
        let confirm = cx.keys.is_confirm(input);
        if self.mode == Mode::Saving {
            return Step::Stay;
        }
        if self.state.ready().is_none() {
            if matches!(self.state, Load::Failed(_)) && confirm {
                self.state = Load::Loading;
                self.load(cx);
            }
            return if cancel { Step::Pop } else { Step::Stay };
        }
        if self.mode == Mode::Leaving {
            if pressed(input, "d") {
                return Step::Pop;
            }
            if cancel {
                self.mode = Mode::Editing;
            } else if confirm {
                self.save(cx, true);
            }
            return Step::Stay;
        }
        let changed = !self.changes().is_empty();
        if cancel {
            if !changed {
                return Step::Pop;
            }
            self.mode = Mode::Leaving;
            return Step::Stay;
        }
        if pressed(input, "s") {
            if changed {
                self.save(cx, false);
            }
            return Step::Stay;
        }
        let Some(setting) = self.list.selected().copied() else {
            return Step::Stay;
        };
        let direction = Direction::of(input).or_else(|| {
            let event = self.list.key(input, &cx.keys);
            (event == Some(ListEvent::Selected)).then_some(Direction::Forward)
        });
        direction.map_or(Step::Stay, |step| self.change(cx, setting, step))
    }
}
