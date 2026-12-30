use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::body::{models_body, read_models};
use super::{ModelDraft, ModelKey, Slot, provider_name};
use crate::error::{Error, Result};
use crate::telnyx::{Assistant, Telnyx};

/// Saves both models in one update. The draft comes back with the names of stored keys in place of
/// pasted ones, also after a failure, so a retry does not store a key twice.
pub async fn save_models(
    telnyx: &Telnyx,
    assistant: &Assistant,
    mut draft: ModelDraft,
) -> (ModelDraft, Result<Assistant>) {
    let saved = save(telnyx, assistant, &mut draft).await;
    (draft, saved)
}

async fn save(telnyx: &Telnyx, assistant: &Assistant, draft: &mut ModelDraft) -> Result<Assistant> {
    store_new_keys(telnyx, draft).await?;
    let body = Value::Object(models_body(&assistant.models, draft));
    let saved = telnyx.update_assistant(&assistant.id, &body).await?;
    let now = read_models(&saved.models);
    let kept: Vec<&str> = Slot::ALL
        .into_iter()
        .filter(|slot| match (now.get(*slot), draft.get(*slot)) {
            (Some(now), Some(wanted)) => !now.is_same_model(wanted),
            (None, None) => false,
            _ => true,
        })
        .map(|slot| match slot {
            Slot::Main => "main",
            Slot::Backup => "backup",
        })
        .collect();
    if kept.is_empty() {
        return Ok(saved);
    }
    Err(Error::new(format!(
        "Telnyx kept the old {} model. Change it in the Telnyx portal.",
        kept.join(" and ")
    )))
}

/// Stores pasted keys on Telnyx as integration secrets, one per key.
async fn store_new_keys(telnyx: &Telnyx, draft: &mut ModelDraft) -> Result<()> {
    let mut choices: Vec<_> = [draft.main.as_mut(), draft.backup.as_mut()]
        .into_iter()
        .flatten()
        .filter(|choice| matches!(choice.key, ModelKey::New(_)))
        .collect();
    if choices.is_empty() {
        return Ok(());
    }
    let mut taken: HashSet<String> = telnyx.stored_keys().await?.into_iter().collect();
    let mut stored: HashMap<String, String> = HashMap::new();
    for choice in &mut choices {
        let ModelKey::New(key) = &choice.key else {
            continue;
        };
        let name = match stored.get(key.secret()) {
            Some(name) => name.clone(),
            None => {
                let owner = match &choice.base_url {
                    Some(url) => provider_name(url),
                    None => choice.id.split('/').next().unwrap_or_default().to_owned(),
                };
                let name = free_name(&format!("pi-telnyx-{owner}"), &taken);
                telnyx.store_key(&name, key.secret()).await?;
                taken.insert(name.clone());
                stored.insert(key.secret().to_owned(), name.clone());
                name
            }
        };
        choice.key = ModelKey::Stored(name);
    }
    Ok(())
}

fn free_name(wanted: &str, taken: &HashSet<String>) -> String {
    let words: Vec<String> = wanted
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let base = words.join("-");
    std::iter::once(base.clone())
        .chain((2..).map(|number| format!("{base}-{number}")))
        .find(|name| !taken.contains(name))
        .unwrap_or(base)
}
