//! Which Telnyx conversation belongs to a call, and what it says.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use super::{Speaker, TranscriptLine};
use crate::telnyx::{Conversation, Message, Role};

/// Conversations that calls of this session have used, so a later call to the same number never
/// shows an older transcript.
#[derive(Debug, Clone, Default)]
pub struct Claims(Arc<Mutex<HashSet<String>>>);

impl Claims {
    /// Takes the conversation Telnyx tagged with this call id, else the newest one that no other
    /// call has and that is not tagged with another call.
    pub fn take(&self, candidates: Vec<Conversation>, call_id: &str) -> Option<String> {
        let mut claimed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tagged = |item: &&Conversation| item.call_id.as_deref() == Some(call_id);
        let free = |item: &&Conversation| {
            !claimed.contains(&item.id)
                && !item
                    .call_id
                    .as_deref()
                    .is_some_and(|tag| is_other_call(tag, call_id))
        };
        let picked = candidates
            .iter()
            .find(tagged)
            .or_else(|| candidates.iter().find(free))?;
        claimed.insert(picked.id.clone());
        Some(picked.id.clone())
    }
}

/// Two ids of one format, such as `v3:abc`, can be compared. Another format proves nothing.
fn is_other_call(tag: &str, call_id: &str) -> bool {
    tag != call_id && version(tag).is_some() && version(tag) == version(call_id)
}

fn version(id: &str) -> Option<&str> {
    let (version, _) = id.split_once(':')?;
    let digits = version.strip_prefix('v')?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(version)
}

pub(super) fn transcript(messages: &[Message]) -> Vec<TranscriptLine> {
    messages
        .iter()
        .filter(|message| !message.text.is_empty())
        .filter_map(|message| {
            let speaker = match message.role {
                Role::User => Speaker::Callee,
                Role::Assistant => Speaker::Agent,
                Role::Tool => return None,
            };
            Some(TranscriptLine {
                speaker,
                text: message.text.clone(),
                at: message.at.clone(),
            })
        })
        .collect()
}
