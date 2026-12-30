use pi_ext_sdk::KeyInput;

use super::cost::CostSummary;
use super::draft::{Mode, shared_note};
use super::model_flow::model_picker;
use crate::account::Account;
use crate::error::Result;
use crate::models::{ModelChoice, ModelDraft, Slot, read_models, save_models};
use crate::telnyx::Assistant;
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Load, Screen, Step};

fn label(slot: Slot) -> &'static str {
    match slot {
        Slot::Main => "Main model",
        Slot::Backup => "Backup model",
    }
}

fn help(slot: Slot) -> &'static str {
    match slot {
        Slot::Main => {
            "The language model that decides what to say. A faster model leaves shorter pauses."
        }
        Slot::Backup => {
            "Takes over when the main model's provider is down, so the call keeps going."
        }
    }
}

fn name(choice: Option<&ModelChoice>) -> String {
    choice.map_or("none".into(), ModelChoice::name)
}

struct Editor {
    assistant: Assistant,
    draft: ModelDraft,
}

impl From<Assistant> for Editor {
    fn from(assistant: Assistant) -> Self {
        Self {
            draft: read_models(&assistant.models),
            assistant,
        }
    }
}

impl Editor {
    fn changes(&self) -> Vec<Slot> {
        self.draft
            .changes_from(&read_models(&self.assistant.models))
    }
}

/// The voice agent's language models. Changes collect in a draft and go to Telnyx together.
pub struct ModelScreen {
    account: Account,
    list: ListView<Slot>,
    state: Load<Editor>,
    cost: CostSummary,
    mode: Mode,
}

impl ModelScreen {
    pub fn new(account: Account) -> Self {
        Self {
            account,
            list: ListView::new(4),
            state: Load::Loading,
            cost: CostSummary::default(),
            mode: Mode::Editing,
        }
    }

    pub fn choose(&mut self, slot: Slot, choice: ModelChoice) {
        if let Some(editor) = self.state.ready_mut() {
            editor.draft.set(slot, Some(choice));
        }
    }

    fn load(&self, cx: &Cx) {
        let account = self.account.clone();
        let work = async move { account.assistant().await };
        cx.run(work, |screen: &mut Self, _, loaded: Result<Assistant>| {
            screen.state = loaded.map(Editor::from).into();
            Step::Stay
        });
    }

    fn load_costs(&self, cx: &Cx) {
        CostSummary::load(cx, &self.account, |screen: &mut Self| &mut screen.cost);
    }

    fn save(&mut self, cx: &Cx, leave: bool) {
        let Some(editor) = self.state.ready() else {
            return;
        };
        self.mode = Mode::Saving;
        let telnyx = self.account.telnyx.clone();
        let (assistant, draft) = (editor.assistant.clone(), editor.draft.clone());
        let work = async move { save_models(&telnyx, &assistant, draft).await };
        cx.run(work, move |screen: &mut Self, cx, (draft, saved)| {
            screen.mode = Mode::Editing;
            match saved {
                Ok(assistant) => {
                    screen.state = Load::Ready(assistant.into());
                    // The new model's provider may have a price list of its own.
                    screen.account.forget_costs();
                    screen.load_costs(cx);
                    cx.show_notice("Saved to Telnyx. The next call uses it.", Tone::Success);
                    if leave { Step::Pop } else { Step::Stay }
                }
                Err(error) => {
                    if let Some(editor) = screen.state.ready_mut() {
                        editor.draft = draft;
                    }
                    cx.show_notice(format!("Not saved: {error}"), Tone::Error);
                    Step::Stay
                }
            }
        });
    }

    fn selected(&self) -> Slot {
        self.list.selected().copied().unwrap_or(Slot::Main)
    }

    fn changes(&self) -> Vec<Slot> {
        self.state.ready().map(Editor::changes).unwrap_or_default()
    }

    fn pick(&mut self, cx: &Cx, slot: Slot) -> Step {
        let current = self
            .state
            .ready()
            .and_then(|editor| editor.draft.get(slot).cloned());
        let screen = cx.current();
        Step::push(model_picker(
            label(slot),
            self.account.clone(),
            current,
            move |choice| {
                Step::answer(screen, move |screen: &mut Self, _| {
                    screen.choose(slot, choice);
                })
            },
        ))
    }
}

impl Screen for ModelScreen {
    fn title(&self) -> String {
        "Model".into()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.load(cx);
        self.load_costs(cx);
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        self.mode.badge(cx, self.changes().len())
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let paint = &cx.paint;
        let loading = "Reading the models from Telnyx…";
        if let Some(lines) = self.state.placeholder(cx, loading, width) {
            return lines;
        }
        let Some(editor) = self.state.ready() else {
            return Vec::new();
        };
        let changes = editor.changes();
        if self.mode == Mode::Leaving {
            let before = read_models(&editor.assistant.models);
            let mut lines = vec![paint.bold("Save these changes to Telnyx?"), String::new()];
            lines.extend(changes.iter().map(|slot| {
                format!(
                    "{} {} {} {}",
                    paint.muted(&format!("{}:", label(*slot))),
                    name(before.get(*slot)),
                    paint.dim("→"),
                    name(editor.draft.get(*slot))
                )
            }));
            return lines;
        }
        let rows = Slot::ALL.map(|slot| {
            let detail = match (slot, editor.draft.get(slot)) {
                (Slot::Main, None) => "Telnyx default".into(),
                (_, choice) => name(choice),
            };
            Row::new(slot, label(slot))
                .detail(detail)
                .changed(changes.contains(&slot))
        });
        self.list.set_rows(rows.into(), None);
        let mut lines = self.list.draw(paint, width);
        lines.push(String::new());
        lines.extend(paint.paragraph(Tone::Muted, help(self.selected()), width));
        let (settings, main) = (&editor.assistant.settings, editor.draft.main.as_ref());
        lines.extend(self.cost.draw(cx, settings, main, width));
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
        let mut hints = vec![("↑↓", "move"), ("enter", "choose")];
        let backup = self
            .state
            .ready()
            .is_some_and(|editor| editor.draft.backup.is_some());
        if backup && self.selected() == Slot::Backup {
            hints.push(("x", "remove"));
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
        let slot = self.selected();
        if pressed(input, "x") && slot == Slot::Backup {
            if let Some(editor) = self.state.ready_mut() {
                editor.draft.backup = None;
            }
            return Step::Stay;
        }
        if self.list.key(input, &cx.keys) == Some(ListEvent::Selected) {
            return self.pick(cx, slot);
        }
        Step::Stay
    }
}
