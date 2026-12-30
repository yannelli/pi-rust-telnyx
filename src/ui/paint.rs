use std::sync::Arc;

use pi_ext_sdk::{Theme, style};

/// The theme tokens this extension draws with. Every pi theme defines them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Muted,
    Dim,
    Success,
    Warning,
    Error,
    Text,
    BorderAccent,
    ToolTitle,
}

impl Tone {
    fn token(self) -> &'static str {
        match self {
            Self::Accent => "accent",
            Self::Muted => "muted",
            Self::Dim => "dim",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Text => "text",
            Self::BorderAccent => "borderAccent",
            Self::ToolTitle => "toolTitle",
        }
    }
}

/// Styles text with pi's theme. The default draws plain text.
#[derive(Debug, Clone, Default)]
pub struct Paint(Arc<Theme>);

impl Paint {
    pub fn new(theme: Theme) -> Self {
        Self(Arc::new(theme))
    }

    pub fn tone(&self, tone: Tone, text: &str) -> String {
        self.0.fg(tone.token(), text)
    }

    pub fn accent(&self, text: &str) -> String {
        self.tone(Tone::Accent, text)
    }

    pub fn muted(&self, text: &str) -> String {
        self.tone(Tone::Muted, text)
    }

    pub fn dim(&self, text: &str) -> String {
        self.tone(Tone::Dim, text)
    }

    pub fn success(&self, text: &str) -> String {
        self.tone(Tone::Success, text)
    }

    pub fn warning(&self, text: &str) -> String {
        self.tone(Tone::Warning, text)
    }

    pub fn error(&self, text: &str) -> String {
        self.tone(Tone::Error, text)
    }

    pub fn bold(&self, text: &str) -> String {
        style::bold(text)
    }

    pub fn italic(&self, text: &str) -> String {
        style::italic(text)
    }

    /// `text` wrapped to `width`, each line in `tone`.
    pub fn paragraph(&self, tone: Tone, text: &str, width: usize) -> Vec<String> {
        super::text::wrap(text, width)
            .iter()
            .map(|line| self.tone(tone, line))
            .collect()
    }
}
