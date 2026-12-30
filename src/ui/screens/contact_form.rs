use pi_ext_sdk::KeyInput;

use crate::phone::{OWNER_ALIASES, format_number, parse_e164};
use crate::ui::card::Hint;
use crate::ui::field::TextField;
use crate::ui::keys::pressed;
use crate::ui::screen::{Cx, Screen, Step};

const MAX_NAME: usize = 30;

/// Add or edit one contact.
pub struct ContactForm {
    /// The name before the edit.
    original: Option<String>,
    fields: [TextField; 2],
    focus: usize,
    error: Option<String>,
}

impl ContactForm {
    pub fn new(cx: &Cx, name: Option<String>) -> Self {
        let contacts = cx.config.contacts.clone();
        let number = name.as_deref().and_then(|name| contacts.get(name));
        let number = number.map(format_number).unwrap_or_default();
        let original = name.clone();
        let check_name = move |name: &str| {
            if name.is_empty() {
                return Some("Enter a name.".to_owned());
            }
            if name.chars().count() > MAX_NAME {
                return Some(format!("Use {MAX_NAME} characters or fewer."));
            }
            if OWNER_ALIASES.contains(&name.to_lowercase().as_str()) {
                return Some(format!("\"{name}\" means you. Pick another name."));
            }
            let (taken, _) = contacts.named(name)?;
            (Some(taken) != original.as_deref()).then(|| format!("{taken} is already a contact."))
        };
        let fields = [
            TextField::new("Name")
                .value(name.clone().unwrap_or_default())
                .placeholder("Grace")
                .validate(check_name),
            TextField::new("Phone number")
                .value(number)
                .placeholder("+1 555 987 0000")
                .validate(|number| {
                    let missing = parse_e164(number).is_none();
                    missing.then(|| "Use + and the country code.".into())
                })
                .preview(|number| Some(format!("✓ {}", format_number(&parse_e164(number)?)))),
        ];
        Self {
            original: name,
            fields,
            focus: 0,
            error: None,
        }
    }

    fn submit(&mut self, cx: &mut Cx) -> Step {
        if let Some(invalid) = self.fields.iter().position(|field| !field.is_valid()) {
            self.focus = invalid;
            self.error = self.fields[invalid].error();
            return Step::Stay;
        }
        let name = self.fields[0].text().to_owned();
        let Some(number) = parse_e164(self.fields[1].text()) else {
            return Step::Stay;
        };
        let renamed = self.original.take().filter(|original| *original != name);
        cx.save(format!("Saved {name}."), |config| {
            if let Some(original) = renamed {
                config.contacts.remove(&original);
            }
            config.contacts.set(&name, &number);
        });
        Step::Pop
    }
}

impl Screen for ContactForm {
    fn title(&self) -> String {
        match &self.original {
            Some(name) => format!("Edit {name}"),
            None => "New contact".into(),
        }
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let mut lines = Vec::new();
        for (index, field) in self.fields.iter().enumerate() {
            if index > 0 {
                lines.push(String::new());
            }
            lines.extend(field.draw(&cx.paint, index == self.focus, width));
        }
        if let Some(error) = &self.error {
            lines.push(String::new());
            lines.push(cx.paint.error(&format!("✕ {error}")));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        vec![("tab", "next field"), ("enter", "save"), ("esc", "cancel")]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        let moves = ["tab", "shift+tab", "down", "up"];
        if moves.iter().any(|name| pressed(input, name)) {
            self.focus = 1 - self.focus;
        } else if pressed(input, "enter") {
            return self.submit(cx);
        } else if self.fields[self.focus].key(input) {
            self.error = None;
        }
        Step::Stay
    }
}
