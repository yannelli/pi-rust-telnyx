//! The whole extension against a scripted pi and a local stand-in for Telnyx. Time is paused, so a
//! call of minutes takes milliseconds.

mod ask_pi;
mod calls;
mod client;
mod config;
mod confirm;
mod incoming;
mod manager;
mod model;
mod pi;
mod session;
mod setup;
pub mod support;
pub mod telnyx;
mod voice;
mod watch;
