//! Guided setup: what the user picks, the changes it makes, and whether it still holds.

mod check;
mod dialogs;
mod plan;
mod voices;

pub use check::{AgentCheck, check_agent, status_lines};
pub use dialogs::run_dialogs;
pub use plan::{AgentChoice, ApplyEvent, SetupChoices, SetupPlan, SetupTask, TaskId, TaskState};
#[cfg(test)]
pub use voices::create_voice_agent;
pub use voices::voice_rank;

pub const API_KEYS_URL: &str = "https://portal.telnyx.com/#/app/api-keys";
pub const BUY_NUMBER_URL: &str = "https://portal.telnyx.com/#/app/numbers/search-numbers";
pub const PORTAL_URL: &str = "https://portal.telnyx.com/#/app/ai/assistants";
pub const SIGN_UP_URL: &str = "https://telnyx.com/sign-up";
