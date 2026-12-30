use serde_json::{Map, Value, json};

/// Names to E.164 numbers, in the order of the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contacts(Vec<(String, String)>);

impl Contacts {
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, number)| (name.as_str(), number.as_str()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.iter()
            .find_map(|(other, number)| (other == name).then_some(number))
    }

    /// The contact with this name in any case.
    pub fn named(&self, name: &str) -> Option<(&str, &str)> {
        let wanted = name.to_lowercase();
        self.iter()
            .find(|(other, _)| other.to_lowercase() == wanted)
    }

    pub fn with_number(&self, number: &str) -> Option<&str> {
        self.iter()
            .find_map(|(name, other)| (other == number).then_some(name))
    }

    pub fn set(&mut self, name: &str, number: &str) {
        match self.0.iter_mut().find(|(other, _)| other == name) {
            Some((_, stored)) => *stored = number.to_owned(),
            None => self.0.push((name.to_owned(), number.to_owned())),
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.0.retain(|(other, _)| other != name);
    }

    pub(super) fn to_json(&self) -> Value {
        let entries: Map<String, Value> = self
            .iter()
            .map(|(name, number)| (name.to_owned(), json!(number)))
            .collect();
        Value::Object(entries)
    }
}
