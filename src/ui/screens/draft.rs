//! What the screens share that collect changes to an assistant.

use crate::assistant::ASSISTANT_NAME;
use crate::telnyx::Assistant;
use crate::ui::card::Hint;
use crate::ui::paint::Tone;
use crate::ui::screen::Cx;

/// What a screen with a draft is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Editing,
    /// Asks whether to save before the screen closes.
    Leaving,
    Saving,
}

impl Mode {
    pub fn badge(self, cx: &Cx, changes: usize) -> Option<String> {
        if self == Self::Saving {
            return Some(cx.paint.accent("saving…"));
        }
        (changes > 0).then(|| cx.paint.warning(&format!("● {changes} unsaved")))
    }

    pub fn leaving_hints() -> Vec<Hint> {
        vec![("enter", "save"), ("d", "discard"), ("esc", "keep editing")]
    }
}

/// A reminder that an assistant pi did not create also serves other calls.
pub fn shared_note(cx: &Cx, assistant: &Assistant, width: usize) -> Vec<String> {
    if assistant.name == ASSISTANT_NAME {
        return Vec::new();
    }
    let note = format!(
        "These also apply to other calls \"{}\" takes.",
        assistant.name
    );
    let mut lines = vec![String::new()];
    lines.extend(cx.paint.paragraph(Tone::Muted, &note, width));
    lines
}
