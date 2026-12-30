//! What a manager screen is, and what the screens share.

use std::any::Any;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use pi_ext_sdk::{Host, KeyInput};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::card::Hint;
use super::keys::SelectKeys;
use super::manager::ManagerAction;
use super::paint::{Paint, Tone};
use crate::account::Account;
use crate::app::App;
use crate::config::{ApiKey, CallConfig, Paths};
use crate::error::Error;
use crate::history::CallEntry;

const NOTICE_TIME: Duration = Duration::from_millis(3_500);

/// One screen of the manager. The manager draws after every key and every update.
pub trait Screen: Any + Send {
    fn title(&self) -> String;

    /// Right side of the card's top border.
    fn right(&self, _cx: &Cx) -> Option<String> {
        None
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String>;

    fn hints(&self, cx: &Cx) -> Vec<Hint>;

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step;

    /// Runs once, when the screen opens.
    fn start(&mut self, _cx: &mut Cx) {}

    /// Runs when the screen above it closes.
    fn resume(&mut self, _cx: &mut Cx) {}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenId(pub(super) u32);

/// Work for one screen, typed again when it runs.
pub type Change = Box<dyn FnOnce(&mut dyn Screen, &mut Cx) -> Step + Send>;

pub enum Step {
    Stay,
    Push(Box<dyn Screen>),
    /// Back to the screen below.
    Pop,
    /// Back to a screen further down, with an answer for it.
    Return {
        to: ScreenId,
        change: Change,
    },
    Close(ManagerAction),
}

impl Step {
    pub fn push(screen: impl Screen) -> Self {
        Self::Push(Box::new(screen))
    }

    /// Closes every screen above `to` and hands it an answer.
    pub fn answer<S: Screen>(
        to: ScreenId,
        change: impl FnOnce(&mut S, &mut Cx) + Send + 'static,
    ) -> Self {
        let change = for_screen(move |screen: &mut S, cx: &mut Cx| {
            change(screen, cx);
            Step::Stay
        });
        Self::Return { to, change }
    }
}

fn for_screen<S: Screen>(change: impl FnOnce(&mut S, &mut Cx) -> Step + Send + 'static) -> Change {
    Box::new(move |screen, cx| {
        let screen: &mut dyn Any = screen;
        match screen.downcast_mut::<S>() {
            Some(screen) => change(screen, cx),
            None => Step::Stay,
        }
    })
}

pub enum Update {
    /// A task of this screen finished.
    Screen(ScreenId, Change),
    Notice(String, Tone),
}

/// A running task that stops when it is dropped.
#[derive(Debug)]
pub struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct Notice {
    pub text: String,
    pub tone: Tone,
    pub until: Instant,
}

pub struct Cx {
    pub host: Host,
    pub app: Arc<App>,
    pub paths: Paths,
    pub config: CallConfig,
    pub key: Option<ApiKey>,
    /// Recent calls, newest first.
    pub calls: Vec<CallEntry>,
    /// `None` until setup has saved a key and a voice agent.
    pub account: Option<Account>,
    pub keys: SelectKeys,
    pub paint: Paint,
    /// One line under the body, for a few seconds.
    pub notice: Option<Notice>,
    pub(super) screen: ScreenId,
    pub(super) updates: mpsc::UnboundedSender<Update>,
}

impl Cx {
    /// The screen that is handling a key or an update.
    pub fn current(&self) -> ScreenId {
        self.screen
    }

    pub fn show_notice(&mut self, text: impl Into<String>, tone: Tone) {
        self.notice = Some(Notice {
            text: text.into(),
            tone,
            until: Instant::now() + NOTICE_TIME,
        });
    }

    /// Runs `work` and hands its result to the current screen, if that is still open then.
    pub fn start<S, T>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut S, &mut Cx, T) -> Step + Send + 'static,
    ) -> Task
    where
        S: Screen,
        T: Send + 'static,
    {
        Task(self.spawn(work, then))
    }

    /// Like [`Self::start`], for work that goes on when the user leaves the screen.
    pub fn run<S, T>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut S, &mut Cx, T) -> Step + Send + 'static,
    ) where
        S: Screen,
        T: Send + 'static,
    {
        drop(self.spawn(work, then));
    }

    fn spawn<S, T>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut S, &mut Cx, T) -> Step + Send + 'static,
    ) -> JoinHandle<()>
    where
        S: Screen,
        T: Send + 'static,
    {
        let (screen, updates) = (self.screen, self.updates.clone());
        tokio::spawn(async move {
            let result = work.await;
            let change = for_screen(move |screen: &mut S, cx: &mut Cx| then(screen, cx, result));
            let _ = updates.send(Update::Screen(screen, change));
        })
    }

    /// Runs `work` and shows what it returns, on whichever screen is open then.
    pub fn run_and_tell(&self, work: impl Future<Output = (String, Tone)> + Send + 'static) {
        let updates = self.updates.clone();
        tokio::spawn(async move {
            let (text, tone) = work.await;
            let _ = updates.send(Update::Notice(text, tone));
        });
    }

    /// Changes the settings, saves them, and says so.
    pub fn save(&mut self, message: impl Into<String>, change: impl FnOnce(&mut CallConfig)) {
        let asked_pi = self.config.ask_pi;
        change(&mut self.config);
        match self.config.save(&self.paths) {
            Ok(()) => self.show_notice(message, Tone::Success),
            Err(error) => self.show_notice(could_not_save(&error), Tone::Error),
        }
        if self.config.ask_pi != asked_pi {
            let (app, host, updates) = (self.app.clone(), self.host.clone(), self.updates.clone());
            tokio::spawn(async move {
                if let Err(error) = app.sync_reply_tool(&host).await {
                    let _ = updates.send(Update::Notice(could_not_save(&error), Tone::Error));
                }
            });
        }
    }
}

fn could_not_save(error: &Error) -> String {
    format!("Could not save: {error}")
}

/// Something a screen reads from Telnyx when it opens.
#[derive(Debug, Clone, PartialEq)]
pub enum Load<T> {
    Loading,
    Failed(String),
    Ready(T),
}

impl<T> From<crate::error::Result<T>> for Load<T> {
    fn from(result: crate::error::Result<T>) -> Self {
        match result {
            Ok(value) => Self::Ready(value),
            Err(error) => Self::Failed(error.to_string()),
        }
    }
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    pub fn ready_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    /// The body while there is nothing to show yet.
    pub fn placeholder(&self, cx: &Cx, loading: &str, width: usize) -> Option<Vec<String>> {
        match self {
            Self::Loading => Some(cx.paint.paragraph(Tone::Muted, loading, width)),
            Self::Failed(error) => Some(cx.paint.paragraph(Tone::Error, error, width)),
            Self::Ready(_) => None,
        }
    }

    /// The keys while there is nothing to show yet.
    pub fn placeholder_hints(&self) -> Option<Vec<Hint>> {
        match self {
            Self::Loading => Some(vec![("esc", "back")]),
            Self::Failed(_) => Some(vec![("enter", "try again"), ("esc", "back")]),
            Self::Ready(_) => None,
        }
    }
}
