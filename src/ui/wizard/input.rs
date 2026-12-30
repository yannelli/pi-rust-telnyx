//! What the keys do on each step.

use pi_ext_sdk::KeyInput;

use super::fields::{AgentRow, number_rows};
use super::{Page, Wizard, WizardResult};
use crate::assistant::{Readiness, readiness};
use crate::phone::parse_e164;
use crate::setup::{AgentChoice, SetupPlan};
use crate::ui::keys::pressed;
use crate::ui::list::ListEvent;

impl Wizard {
    pub(super) fn key(&mut self, input: &KeyInput) -> Option<WizardResult> {
        let back = pressed(input, "escape");
        let enter = pressed(input, "enter");
        if self.checking.is_some() {
            if back {
                self.stop_checking();
            }
            return None;
        }
        // The changes are on their way to Telnyx.
        if self.applying {
            return None;
        }
        let leave = if self.page == Page::Done {
            WizardResult::Finished
        } else {
            WizardResult::Left
        };
        if pressed(input, "ctrl+c") {
            return Some(leave);
        }
        match self.page {
            Page::Welcome if enter => self.go(Page::Key),
            Page::Welcome if back => return Some(leave),
            Page::Welcome => {}
            Page::Key if back => self.go(Page::Welcome),
            Page::Key if enter => self.connect(),
            Page::Key => {
                if self.env_key().is_none() && self.key_field.key(input) {
                    self.error = None;
                }
            }
            Page::You if back => self.go(Page::Key),
            Page::You => self.key_on_you(input, enter),
            Page::Agent => self.key_on_agent(input, enter, back),
            Page::Number if back => self.go(Page::Agent),
            Page::Number => {
                if self.numbers.key(input, &self.keys) == Some(ListEvent::Selected) {
                    self.review();
                }
            }
            Page::Review if back => self.go(Page::Number),
            Page::Apply if back => self.go(Page::Review),
            Page::Review | Page::Apply => {
                if enter {
                    self.apply();
                }
            }
            Page::Done if enter => return Some(WizardResult::CallMe),
            Page::Done if back => return Some(leave),
            Page::Done if pressed(input, "v") => return Some(WizardResult::ChooseVoice),
            Page::Done => {}
        }
        None
    }

    fn key_on_you(&mut self, input: &KeyInput, enter: bool) {
        let count = self.you.len();
        if pressed(input, "tab") || pressed(input, "down") {
            self.focus = (self.focus + 1) % count;
        } else if pressed(input, "shift+tab") || pressed(input, "up") {
            self.focus = (self.focus + count - 1) % count;
        } else if enter {
            let Some(invalid) = self.you.iter().position(|field| !field.is_valid()) else {
                return self.go(Page::Agent);
            };
            if self.you[self.focus].is_valid() && self.focus < count - 1 {
                self.focus += 1;
                self.error = None;
            } else {
                self.focus = invalid;
                self.error = self.you[invalid].error();
            }
        } else if self.you[self.focus].key(input) {
            self.error = None;
        }
    }

    fn key_on_agent(&mut self, input: &KeyInput, enter: bool, back: bool) {
        if self.takeover.is_some() {
            if enter {
                self.pick_number();
            } else if back {
                self.takeover = None;
            }
            return;
        }
        if back {
            return self.go(Page::You);
        }
        if self.agents.key(input, &self.keys) != Some(ListEvent::Selected) {
            return;
        }
        let id = match self.agents.selected() {
            Some(AgentRow::Existing(id)) => id.clone(),
            Some(AgentRow::Create) => {
                self.agent = AgentChoice::Create;
                return self.pick_number();
            }
            None => return,
        };
        let mut assistants = self.choices.assistants.iter();
        let Some(assistant) = assistants.find(|assistant| assistant.id == id) else {
            return;
        };
        let name = &assistant.name;
        match readiness(assistant) {
            Readiness::NoPhoneLine => {
                self.error = Some(format!(
                    "\"{name}\" has no phone line. Turn on telephony for it in the Telnyx portal, or pick another."
                ));
            }
            Readiness::NeedsUpdate => {
                self.takeover = Some(format!(
                    "pi will replace the instructions and greeting of \"{name}\" with its call script. Its voice, model, and tools stay."
                ));
                self.agent = AgentChoice::Existing(Box::new(assistant.clone()));
            }
            Readiness::Ready => {
                self.agent = AgentChoice::Existing(Box::new(assistant.clone()));
                self.pick_number();
            }
        }
    }

    fn pick_number(&mut self) {
        let from = self.input.config.from.as_deref();
        let (rows, selected) = number_rows(&self.choices.numbers, self.agent.app_id(), from);
        self.numbers.set_rows(rows, None);
        if let Some(selected) = selected {
            self.numbers.select(&selected);
        }
        self.go(Page::Number);
    }

    fn review(&mut self) {
        let selected = self.numbers.selected();
        let mut numbers = self.choices.numbers.iter();
        let number = numbers.find(|number| Some(&number.id) == selected).cloned();
        let [name, phone, agent_name] = &self.you;
        if let (Some(key), Some(number), Some(owner_number)) =
            (self.input.key.clone(), number, parse_e164(phone.text()))
        {
            self.plan = Some(SetupPlan {
                key,
                owner_name: name.text().to_owned(),
                owner_number,
                agent_name: agent_name.text().to_owned(),
                agent: self.agent.clone(),
                number,
            });
            self.go(Page::Review);
        }
    }
}
