//! The words after `/telnyx`.

use pi_ext_sdk::CompletionItem;

use crate::ui::Page;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subcommand {
    Setup,
    Test,
    Open(Page),
    Hangup,
    Status,
}

const SUBCOMMANDS: [(&str, Subcommand, &str); 11] = [
    (
        "setup",
        Subcommand::Setup,
        "Guided setup: key, voice agent, caller ID",
    ),
    ("test", Subcommand::Test, "Call yourself now"),
    (
        "contacts",
        Subcommand::Open(Page::Contacts),
        "Add, edit, or delete contacts",
    ),
    (
        "history",
        Subcommand::Open(Page::History),
        "Recent calls and their transcripts",
    ),
    (
        "voice",
        Subcommand::Open(Page::Voice),
        "Voice, noise cancelling, and recording",
    ),
    (
        "model",
        Subcommand::Open(Page::Model),
        "Main and backup language models",
    ),
    (
        "incoming",
        Subcommand::Open(Page::Incoming),
        "Limits and spam checks for people who call",
    ),
    (
        "cost",
        Subcommand::Open(Page::Cost),
        "Cost per minute and reply time",
    ),
    (
        "settings",
        Subcommand::Open(Page::Settings),
        "Confirmations, greetings, call length, voicemail, asking pi",
    ),
    ("hangup", Subcommand::Hangup, "Hang up a call in progress"),
    ("status", Subcommand::Status, "Check the setup"),
];

/// Names and descriptions, for completions and the describe document.
pub fn subcommands() -> impl Iterator<Item = (&'static str, &'static str)> {
    SUBCOMMANDS
        .into_iter()
        .map(|(name, _, description)| (name, description))
}

pub fn complete(prefix: &str) -> Option<Vec<CompletionItem>> {
    let prefix = prefix.trim().to_lowercase();
    let items: Vec<CompletionItem> = subcommands()
        .filter(|(name, _)| name.starts_with(&prefix))
        .map(|(name, description)| {
            CompletionItem::new(name)
                .label(name)
                .description(description)
        })
        .collect();
    (!items.is_empty()).then_some(items)
}

impl Subcommand {
    pub fn named(word: &str) -> Option<Self> {
        let found = SUBCOMMANDS.iter().find(|(name, ..)| *name == word);
        found.map(|(_, subcommand, _)| *subcommand)
    }
}
