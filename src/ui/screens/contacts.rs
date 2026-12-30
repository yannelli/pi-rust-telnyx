use pi_ext_sdk::KeyInput;

use super::contact_form::ContactForm;
use crate::config::ConfirmPolicy;
use crate::phone::format_number;
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Add,
    Contact(String),
}

/// People that pi can call by name.
pub struct ContactsScreen {
    list: ListView<Item>,
    /// The contact that a second `d` deletes.
    armed: Option<String>,
}

impl ContactsScreen {
    pub fn new(cx: &Cx) -> Self {
        let mut screen = Self {
            list: ListView::new(9),
            armed: None,
        };
        screen.refresh(cx);
        screen
    }

    fn refresh(&mut self, cx: &Cx) {
        let mut contacts: Vec<(&str, &str)> = cx.config.contacts.iter().collect();
        contacts.sort_by_key(|(name, _)| name.to_lowercase());
        let mut rows = vec![Row::new(Item::Add, "+ Add a contact")];
        rows.extend(contacts.into_iter().map(|(name, number)| {
            Row::new(Item::Contact(name.to_owned()), name).detail(format_number(number))
        }));
        self.list.set_rows(rows, None);
    }

    fn delete(&mut self, cx: &mut Cx, name: String) {
        if self.armed.as_ref() != Some(&name) {
            self.armed = Some(name);
            return;
        }
        self.armed = None;
        cx.save(format!("Deleted {name}."), |config| {
            config.contacts.remove(&name);
        });
        self.refresh(cx);
    }
}

impl Screen for ContactsScreen {
    fn title(&self) -> String {
        "Contacts".into()
    }

    fn resume(&mut self, cx: &mut Cx) {
        self.refresh(cx);
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let intro = if cx.config.confirm_calls == ConfirmPolicy::Unlisted {
            "pi calls these people without asking you first. Anyone else needs your OK."
        } else {
            "Ask pi to call someone by name, such as \"call Grace\"."
        };
        let mut lines = cx.paint.paragraph(Tone::Muted, intro, width);
        lines.push(String::new());
        lines.extend(self.list.draw(&cx.paint, width));
        if let Some(name) = &self.armed {
            lines.push(String::new());
            let warning = format!("Press d again to delete {name}.");
            lines.push(cx.paint.warning(&warning));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        vec![
            ("enter", "edit"),
            ("a", "add"),
            ("d", "delete"),
            ("esc", "back"),
        ]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if pressed(input, "a") {
            return Step::push(ContactForm::new(cx, None));
        }
        let selected = self.list.selected().cloned();
        if pressed(input, "d")
            && let Some(Item::Contact(name)) = selected
        {
            self.delete(cx, name);
            return Step::Stay;
        }
        self.armed = None;
        if self.list.key(input, &cx.keys) != Some(ListEvent::Selected) {
            return Step::Stay;
        }
        match selected {
            Some(Item::Contact(name)) => Step::push(ContactForm::new(cx, Some(name))),
            Some(Item::Add) => Step::push(ContactForm::new(cx, None)),
            None => Step::Stay,
        }
    }
}
