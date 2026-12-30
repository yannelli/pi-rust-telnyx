//! `/telnyx`: a stack of screens in one card, with home at the bottom.

use std::sync::Arc;
use std::time::Duration;

use pi_ext_sdk::{Host, KeyInput};
use tokio::sync::mpsc;
use tokio::time::sleep_until;

use super::card::{Card, inner_width};
use super::keys::pressed;
use super::paint::Paint;
use super::screen::{Change, Cx, Screen, ScreenId, Step, Update};
use super::screens;
use super::stage::{Stage, StageEvent};
use crate::account::Account;
use crate::app::App;
use crate::config::{ApiKey, CallConfig, Paths};
use crate::error::Result;
use crate::history::CallEntry;

/// What the command does after the manager closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagerAction {
    Close,
    Setup,
    TestCall,
    HangUp(String),
}

/// The screens that open from home. `/telnyx` takes each one as a subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Contacts,
    History,
    Voice,
    Model,
    Incoming,
    Cost,
    Settings,
}

pub struct ManagerInput {
    pub paths: Paths,
    pub config: CallConfig,
    pub key: Option<ApiKey>,
    pub calls: Vec<CallEntry>,
    pub account: Option<Account>,
}

/// Runs the manager until it closes. Returns what to do next and the settings as they are now.
pub async fn open_manager(
    host: &Host,
    app: &Arc<App>,
    input: ManagerInput,
    first: Option<Page>,
) -> Result<(ManagerAction, CallConfig)> {
    let (updates, mut inbox) = mpsc::unbounded_channel();
    let mut live = app.lines.live.subscribe();
    let mut manager = Manager::new(Cx {
        host: host.clone(),
        app: app.clone(),
        paths: input.paths,
        config: input.config,
        key: input.key,
        calls: input.calls,
        account: input.account,
        keys: app.look.keys(host).await,
        paint: Paint::default(),
        notice: None,
        screen: ScreenId(0),
        updates,
    });
    manager.open(first);
    let mut stage = Stage::open(host, &app.look, |paint, width| manager.draw(paint, width)).await?;
    let action = loop {
        let calls_run = !live.borrow_and_update().is_empty();
        let notice_ends = manager.cx.notice.as_ref().map(|notice| notice.until);
        let action = tokio::select! {
            event = stage.next() => match event {
                StageEvent::Key(input) => manager.key(&input),
                StageEvent::Redraw => None,
                StageEvent::Closed => Some(ManagerAction::Close),
            },
            Some(update) = inbox.recv() => manager.apply(update),
            Ok(()) = live.changed() => None,
            // Live calls show a running clock.
            () = tokio::time::sleep(Duration::from_secs(1)), if calls_run => None,
            () = sleep_until(notice_ends.unwrap_or_else(tokio::time::Instant::now)),
                if notice_ends.is_some() =>
            {
                manager.cx.notice = None;
                None
            }
        };
        if let Some(action) = action {
            break action;
        }
        stage.draw(|paint, width| manager.draw(paint, width));
    };
    stage.close().await;
    Ok((action, manager.cx.config))
}

struct Manager {
    cx: Cx,
    stack: Vec<(ScreenId, Box<dyn Screen>)>,
    next_id: u32,
}

impl Manager {
    fn new(cx: Cx) -> Self {
        Self {
            cx,
            stack: Vec::new(),
            next_id: 0,
        }
    }

    fn open(&mut self, first: Option<Page>) {
        self.push(Box::new(screens::HomeScreen::default()));
        if let Some(screen) = first.and_then(|page| screens::open(page, &self.cx)) {
            self.push(screen);
        }
    }

    fn push(&mut self, screen: Box<dyn Screen>) {
        let id = ScreenId(self.next_id);
        self.next_id += 1;
        self.stack.push((id, screen));
        self.on_top(|screen, cx| screen.start(cx));
    }

    /// Runs `work` on the open screen.
    fn on_top<T>(&mut self, work: impl FnOnce(&mut dyn Screen, &mut Cx) -> T) -> Option<T> {
        let (id, screen) = self.stack.last_mut()?;
        self.cx.screen = *id;
        Some(work(screen.as_mut(), &mut self.cx))
    }

    fn key(&mut self, input: &KeyInput) -> Option<ManagerAction> {
        if pressed(input, "ctrl+c") {
            return Some(ManagerAction::Close);
        }
        let step = self.on_top(|screen, cx| screen.key(cx, input))?;
        self.take(step)
    }

    fn take(&mut self, step: Step) -> Option<ManagerAction> {
        match step {
            Step::Stay => None,
            Step::Push(screen) => {
                self.push(screen);
                None
            }
            Step::Pop if self.stack.len() == 1 => Some(ManagerAction::Close),
            Step::Pop => {
                self.stack.pop();
                self.on_top(|screen, cx| screen.resume(cx));
                None
            }
            Step::Return { to, change } => {
                while self.stack.len() > 1 && self.stack.last().is_some_and(|(id, _)| *id != to) {
                    self.stack.pop();
                }
                self.change_top(change)
            }
            Step::Close(action) => Some(action),
        }
    }

    fn change_top(&mut self, change: Change) -> Option<ManagerAction> {
        let step = self.on_top(|screen, cx| {
            let step = change(screen, cx);
            screen.resume(cx);
            step
        })?;
        self.take(step)
    }

    /// Hands a finished task to its screen. A screen under another one cannot close that one.
    fn apply(&mut self, update: Update) -> Option<ManagerAction> {
        let (id, change) = match update {
            Update::Notice(text, tone) => {
                self.cx.show_notice(text, tone);
                return None;
            }
            Update::Screen(id, change) => (id, change),
        };
        let index = self.stack.iter().position(|(other, _)| *other == id)?;
        let is_top = index + 1 == self.stack.len();
        self.cx.screen = id;
        let step = change(self.stack[index].1.as_mut(), &mut self.cx);
        if is_top { self.take(step) } else { None }
    }

    fn draw(&mut self, paint: &Paint, width: usize) -> Vec<String> {
        self.cx.paint = paint.clone();
        let nested = self.stack.len() > 1;
        let inner = inner_width(width);
        let card = self.on_top(|screen, cx| {
            let mut body = screen.body(cx, inner);
            if let Some(notice) = &cx.notice {
                body.push(String::new());
                body.extend(cx.paint.paragraph(notice.tone, &notice.text, inner));
            }
            Card {
                title: if nested {
                    format!("pi-telnyx › {}", screen.title())
                } else {
                    "pi-telnyx".into()
                },
                right: screen.right(cx),
                hints: screen.hints(cx),
                body,
            }
        });
        card.unwrap_or_default().draw(paint, width)
    }
}
