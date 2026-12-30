use pi_ext_sdk::style::{truncate, visible_width};
use pi_ext_sdk::{Key, KeyInput};

use super::keys::pressed;
use super::paint::Paint;

const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";
const MAX_BULLETS: usize = 24;
const SHOWN_OF_SECRET: usize = 4;

/// An error for a value, or `None` when it is valid.
pub type Validate = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
/// A note next to a valid value, such as the formatted number.
pub type Preview = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// A one-line text field. Keys and pasted text go in at the end.
#[derive(Default)]
pub struct TextField {
    label: String,
    value: String,
    placeholder: String,
    /// Shows bullets and the last four characters, for keys.
    secret: bool,
    validate: Option<Validate>,
    preview: Option<Preview>,
}

impl TextField {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    pub fn validate(
        mut self,
        check: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.validate = Some(Box::new(check));
        self
    }

    pub fn preview(
        mut self,
        note: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.preview = Some(Box::new(note));
        self
    }

    /// The value without spaces around it.
    pub fn text(&self) -> &str {
        self.value.trim()
    }

    pub fn error(&self) -> Option<String> {
        self.validate.as_ref().and_then(|check| check(self.text()))
    }

    pub fn is_valid(&self) -> bool {
        self.error().is_none()
    }

    /// Returns true when the key changed the value.
    pub fn key(&mut self, input: &KeyInput) -> bool {
        if input.data.contains(PASTE_START) {
            let pasted = input.data.replace(PASTE_START, "").replace(PASTE_END, "");
            self.insert(&pasted);
            return true;
        }
        if pressed(input, "backspace") {
            self.value.pop();
            return true;
        }
        if pressed(input, "ctrl+u") {
            self.value.clear();
            return true;
        }
        match &input.key {
            Key::Char(c) => self.value.push(*c),
            Key::Text(text) => self.insert(text),
            _ => return false,
        }
        true
    }

    fn insert(&mut self, text: &str) {
        self.value.extend(text.chars().filter(|c| !c.is_control()));
    }

    /// Two lines: the label with its status, then the value.
    pub fn draw(&self, paint: &Paint, focused: bool, width: usize) -> Vec<String> {
        let error = self.error().filter(|_| !self.text().is_empty());
        let note = self.preview.as_ref().and_then(|note| note(self.text()));
        let status = match (error, note) {
            (Some(error), _) => paint.error(&format!("  {error}")),
            (None, Some(note)) if !self.text().is_empty() => paint.success(&format!("  {note}")),
            _ => String::new(),
        };
        let label = if focused {
            paint.accent(&self.label)
        } else {
            paint.muted(&self.label)
        };
        let value = if self.value.is_empty() {
            paint.dim(if focused { &self.placeholder } else { "—" })
        } else if self.secret {
            mask(&self.value)
        } else {
            tail(&self.value, width.saturating_sub(4).max(4))
        };
        let (prompt, cursor) = if focused {
            (paint.accent("› "), paint.accent("▏"))
        } else {
            ("  ".into(), String::new())
        };
        vec![
            truncate(&format!("{label}{status}"), width),
            truncate(&format!("{prompt}{value}{cursor}"), width),
        ]
    }
}

fn mask(value: &str) -> String {
    let count = value.chars().count();
    if count <= SHOWN_OF_SECRET {
        return "•".repeat(count);
    }
    let hidden = count - SHOWN_OF_SECRET;
    let shown: String = value.chars().skip(hidden).collect();
    format!("{}{shown}", "•".repeat(hidden.min(MAX_BULLETS)))
}

/// The end of the text that fits, so the cursor stays in view.
fn tail(text: &str, room: usize) -> String {
    if visible_width(text) <= room {
        return text.to_owned();
    }
    let mut start = text.len();
    for (at, _) in text.char_indices().rev() {
        if visible_width(&text[at..]) >= room {
            break;
        }
        start = at;
    }
    format!("…{}", &text[start..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::{key, typed};
    use pi_ext_sdk::style::strip;

    fn text(field: &TextField) -> String {
        let lines = field.draw(&Paint::default(), true, 60);
        lines.iter().map(|line| strip(line) + "\n").collect()
    }

    #[test]
    fn types_pastes_deletes_and_clears() {
        let mut field = TextField::new("Name");
        assert!(field.key(&typed("A")) && field.key(&typed("d")));
        field.key(&typed("\x1b[200~a Lovelace\n\x1b[201~"));
        assert_eq!(field.text(), "Ada Lovelace");
        field.key(&key("backspace"));
        assert_eq!(field.text(), "Ada Lovelac");
        field.key(&typed("\x15"));
        assert_eq!(field.text(), "");
        assert!(!field.key(&key("enter")));
    }

    #[test]
    fn one_backspace_deletes_a_whole_emoji() {
        let mut field = TextField::new("Name").value("Hi 👋");
        field.key(&key("backspace"));
        assert_eq!(field.value, "Hi ");
    }

    #[test]
    fn masks_secrets_but_shows_the_last_four_characters() {
        let field = TextField::new("API key")
            .value("KEY0123456789abcd")
            .secret();
        assert!(text(&field).contains("•••abcd"));
        assert!(!text(&field).contains("KEY0123"));
    }

    #[test]
    fn shows_the_error_or_the_preview() {
        let field = |value: &str| {
            TextField::new("Phone")
                .value(value)
                .validate(|value| (!value.starts_with('+')).then(|| "Add the country code.".into()))
                .preview(|value| Some(format!("✓ {value}")))
        };
        assert!(text(&field("555")).starts_with("Phone  Add the country code."));
        assert!(text(&field("+15551230000")).starts_with("Phone  ✓ +15551230000"));
    }

    #[test]
    fn long_values_show_their_end() {
        assert_eq!(tail("abcdefghij", 5), "…ghij");
        assert_eq!(tail("abc", 5), "abc");
    }
}
