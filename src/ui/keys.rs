//! Which key was pressed, with the user's own keys for moving in lists.

use std::collections::BTreeMap;

use pi_ext_sdk::{Key, KeyInput};

/// The keys that pi's lists use, from the user's `keybindings.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectKeys {
    up: Vec<String>,
    down: Vec<String>,
    confirm: Vec<String>,
    cancel: Vec<String>,
}

const UP: &str = "tui.select.up";
const DOWN: &str = "tui.select.down";
const CONFIRM: &str = "tui.select.confirm";
const CANCEL: &str = "tui.select.cancel";

impl Default for SelectKeys {
    fn default() -> Self {
        let keys = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        Self {
            up: keys(&["up"]),
            down: keys(&["down"]),
            confirm: keys(&["enter"]),
            cancel: keys(&["escape", "ctrl+c"]),
        }
    }
}

impl SelectKeys {
    pub const IDS: [&'static str; 4] = [UP, DOWN, CONFIRM, CANCEL];

    /// Reads the answer of `keybindings.get`, such as `{ "tui.select.cancel": "escape/ctrl+c" }`.
    pub fn from_bindings(bindings: &BTreeMap<String, String>) -> Self {
        let defaults = Self::default();
        let keys = |id: &str, default: Vec<String>| match bindings.get(id) {
            Some(text) => text
                .split('/')
                .filter(|key| !key.is_empty())
                .map(|key| key.replace("option+", "alt+"))
                .collect(),
            None => default,
        };
        Self {
            up: keys(UP, defaults.up),
            down: keys(DOWN, defaults.down),
            confirm: keys(CONFIRM, defaults.confirm),
            cancel: keys(CANCEL, defaults.cancel),
        }
    }

    pub fn is_up(&self, input: &KeyInput) -> bool {
        any(&self.up, input)
    }

    pub fn is_down(&self, input: &KeyInput) -> bool {
        any(&self.down, input)
    }

    pub fn is_confirm(&self, input: &KeyInput) -> bool {
        any(&self.confirm, input)
    }

    pub fn is_cancel(&self, input: &KeyInput) -> bool {
        any(&self.cancel, input)
    }
}

fn any(keys: &[String], input: &KeyInput) -> bool {
    keys.iter().any(|key| pressed(input, key))
}

/// Whether the key has this name, such as `escape`, `shift+tab`, or `s`. A letter must match in
/// case, so typing with caps lock never deletes anything.
pub fn pressed(input: &KeyInput, name: &str) -> bool {
    let mut chars = name.chars();
    if let (Some(letter), None) = (chars.next(), chars.next()) {
        return input.key == Key::Char(letter);
    }
    let by_id = input
        .id
        .as_ref()
        .is_some_and(|id| id.eq_ignore_ascii_case(name));
    by_id || input.key.is(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(data: &str, id: Option<&str>) -> KeyInput {
        KeyInput {
            key: Key::parse(data),
            data: data.into(),
            id: id.map(str::to_owned),
        }
    }

    #[test]
    fn reads_the_users_keys_and_keeps_the_defaults_of_the_rest() {
        let bindings = BTreeMap::from([
            (UP.to_owned(), "up/ctrl+p".to_owned()),
            (CANCEL.to_owned(), "option+x".to_owned()),
        ]);
        let keys = SelectKeys::from_bindings(&bindings);
        assert!(keys.is_up(&input("\x10", Some("ctrl+p"))));
        assert!(keys.is_up(&input("\x1b[A", None)));
        assert!(keys.is_cancel(&input("\x1bx", Some("alt+x"))));
        assert!(!keys.is_cancel(&input("\x1b", Some("escape"))));
        assert!(keys.is_confirm(&input("\r", Some("enter"))));
    }

    #[test]
    fn letters_match_in_case_and_names_do_not() {
        assert!(pressed(&input("d", Some("d")), "d"));
        assert!(!pressed(&input("D", Some("shift+d")), "d"));
        assert!(pressed(&input("\x1b[5~", Some("pageUp")), "pageup"));
        assert!(pressed(&input(" ", Some("space")), "space"));
    }
}
