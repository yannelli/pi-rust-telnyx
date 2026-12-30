//! Everything pi draws for this extension: the manager, the setup wizard, the confirm card, the
//! live widget, and the rows of the phone tools.

mod card;
mod confirm;
mod field;
mod keys;
mod list;
mod look;
mod manager;
mod paint;
mod rows;
mod screen;
mod screens;
mod stage;
mod text;
mod widget;
mod wizard;

use pi_ext_sdk::{Host, NotifyType};
use serde_json::json;

pub use confirm::{ConfirmChoice, ConfirmRequest, confirm_call};
pub use look::Look;
pub use manager::{ManagerAction, ManagerInput, Page, open_manager};
pub use rows::{draw_call, draw_message, draw_reply, draw_result};
pub use widget::show_live_calls;
pub use wizard::{WizardInput, WizardResult, open_wizard};

/// Shows a notification without waiting for pi. Modes without a UI get none.
pub fn tell(host: &Host, level: NotifyType, message: impl Into<String>) {
    if host.has_ui() {
        let params = json!({ "message": message.into(), "type": level });
        let _ = host.notify("ui.notify", params);
    }
}

/// Whether pi runs its own terminal UI. RPC clients get dialogs and a status line instead.
pub fn is_tui(host: &Host) -> bool {
    host.snapshot()
        .and_then(|snapshot| snapshot.mode.clone())
        .or_else(|| host.init().map(|init| init.mode))
        .is_some_and(|mode| mode == "tui")
}
