//! `ext/telnyx/state.json`: recent calls and the first-run notice.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::call::CallRecord;
use crate::config::{Paths, read_json, write_private_json};
use crate::error::{Error, Result};

pub const HISTORY_LIMIT: usize = 50;

/// Two calls that end together must not drop each other's entry.
static UPDATES: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallEntry {
    pub record: CallRecord,
    pub purpose: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Saved {
    /// The first-run notice was shown.
    pub welcomed: bool,
    /// Newest first.
    pub calls: Vec<CallEntry>,
}

#[derive(Debug, Clone)]
pub struct History {
    path: PathBuf,
}

impl History {
    pub fn new(paths: &Paths) -> Self {
        Self {
            path: paths.state.clone(),
        }
    }

    pub fn load(&self) -> Result<Saved> {
        let Some(raw) = read_json(&self.path)? else {
            return Ok(Saved::default());
        };
        if !raw.is_object() {
            return Err(Error::new(format!(
                "{} must hold a JSON object.",
                self.path.display()
            )));
        }
        let entries = raw.get("calls").and_then(Value::as_array);
        Ok(Saved {
            welcomed: raw.get("welcomed") == Some(&Value::Bool(true)),
            calls: entries
                .into_iter()
                .flatten()
                .filter_map(|entry| CallEntry::deserialize(entry).ok())
                .collect(),
        })
    }

    pub fn remember(&self, entry: CallEntry) -> Result<()> {
        self.update(|saved| {
            saved
                .calls
                .retain(|other| other.record.call_id != entry.record.call_id);
            saved.calls.insert(0, entry);
            saved.calls.truncate(HISTORY_LIMIT);
        })
    }

    pub fn forget(&self) -> Result<()> {
        self.update(|saved| saved.calls.clear())
    }

    pub fn mark_welcomed(&self) -> Result<()> {
        self.update(|saved| saved.welcomed = true)
    }

    fn update(&self, change: impl FnOnce(&mut Saved)) -> Result<()> {
        let _guard = UPDATES.lock().unwrap_or_else(PoisonError::into_inner);
        let mut saved = self.load()?;
        change(&mut saved);
        write_private_json(
            &self.path,
            &json!({ "welcomed": saved.welcomed, "calls": saved.calls }),
        )
    }
}
