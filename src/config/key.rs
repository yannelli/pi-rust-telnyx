use std::fmt;
use std::sync::Arc;

use serde_json::{Value, json};

use super::{Paths, read_json, write_private_json};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// `TELNYX_API_KEY`
    Env,
    /// `ext/telnyx/keys.json`
    File,
}

/// The Telnyx API key. `Debug` hides it, so a log cannot leak it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey {
    secret: Arc<str>,
    pub source: KeySource,
}

impl ApiKey {
    pub fn new(secret: &str, source: KeySource) -> Self {
        Self {
            secret: secret.trim().into(),
            source,
        }
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// The environment wins over the file, so a shell can override the saved key.
    pub fn load(paths: &Paths, from_env: Option<&str>) -> Result<Option<Self>> {
        if let Some(key) = from_env.filter(|key| !key.trim().is_empty()) {
            return Ok(Some(Self::new(key, KeySource::Env)));
        }
        let Some(raw) = read_json(&paths.keys)? else {
            return Ok(None);
        };
        match raw.get("apiKey").and_then(Value::as_str) {
            Some(key) if !key.trim().is_empty() => Ok(Some(Self::new(key, KeySource::File))),
            _ => Err(Error::new(format!(
                r#"{} must be {{"apiKey": "KEY..."}}."#,
                paths.keys.display()
            ))),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        write_private_json(&paths.keys, &json!({ "apiKey": self.secret() }))
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiKey")
            .field("secret", &"[hidden]")
            .field("source", &self.source)
            .finish()
    }
}
