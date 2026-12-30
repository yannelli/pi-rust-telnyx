mod contact_form;
mod contacts;
mod cost;
mod draft;
mod history;
mod home;
mod incoming;
mod model;
mod model_flow;
mod pick;
mod settings;
mod text_form;
mod transcript;
mod voice;
mod voice_filter;
mod voice_picker;

pub use home::HomeScreen;

use super::Page;
use super::screen::{Cx, Screen};

/// `None` for a page that needs a finished setup.
pub fn open(page: Page, cx: &Cx) -> Option<Box<dyn Screen>> {
    let account = || cx.account.clone();
    Some(match page {
        Page::Contacts => Box::new(contacts::ContactsScreen::new(cx)),
        Page::History => Box::new(history::HistoryScreen::new(cx)),
        Page::Settings => Box::new(settings::SettingsScreen::new(cx)),
        Page::Voice => Box::new(voice::VoiceScreen::new(account()?)),
        Page::Model => Box::new(model::ModelScreen::new(account()?)),
        Page::Incoming => Box::new(incoming::IncomingScreen::new(account()?)),
        Page::Cost => Box::new(cost::CostScreen::new(account()?)),
    })
}
