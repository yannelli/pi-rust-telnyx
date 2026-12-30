//! The voice agent's own settings, as `/telnyx voice` edits them.

mod audio;
mod filters;
mod names;
mod service;
mod settings;

pub use filters::{Facet, VoiceFilter};
pub use names::{summarize, voice_model};
pub use service::{delete_recording, play_recording, play_sample, save_settings};
pub use settings::{VoiceSetting, changed_settings};
