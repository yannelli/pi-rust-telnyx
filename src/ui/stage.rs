//! One open panel. It sends lines to pi only when they changed.

use pi_ext_sdk::{Host, KeyInput, Panel, PanelEvent};
use serde_json::Value;
use tokio::sync::watch;

use super::Look;
use super::paint::Paint;
use crate::error::Result;

const DEFAULT_WIDTH: usize = 80;

pub struct Stage {
    panel: Panel,
    paints: watch::Receiver<Paint>,
    width: usize,
    shown: Vec<String>,
}

pub enum StageEvent {
    Key(KeyInput),
    /// The width or the theme changed.
    Redraw,
    /// pi closed the panel. That is never an answer from the user.
    Closed,
}

impl Stage {
    /// Opens a panel with what `draw` returns for the theme and the width of the terminal.
    pub async fn open(
        host: &Host,
        look: &Look,
        draw: impl FnOnce(&Paint, usize) -> Vec<String>,
    ) -> Result<Self> {
        let paints = look.paints(host).await;
        let terminal = host.snapshot().and_then(|snapshot| snapshot.terminal_width);
        let width = terminal.map_or(DEFAULT_WIDTH, |width| width as usize);
        let shown = draw(&paints.borrow(), width);
        let panel = host.panel(shown.clone()).open().await?;
        Ok(Self {
            panel,
            paints,
            width,
            shown,
        })
    }

    /// Safe to cancel.
    pub async fn next(&mut self) -> StageEvent {
        tokio::select! {
            event = self.panel.next_event() => match event {
                PanelEvent::Key(_) => match self.panel.last_input() {
                    Some(input) => StageEvent::Key(input.clone()),
                    None => StageEvent::Redraw,
                },
                PanelEvent::Resize(width) => {
                    self.width = width.max(1);
                    StageEvent::Redraw
                }
                PanelEvent::Closed => StageEvent::Closed,
            },
            Ok(()) = self.paints.changed() => StageEvent::Redraw,
        }
    }

    pub fn draw(&mut self, draw: impl FnOnce(&Paint, usize) -> Vec<String>) {
        let lines = draw(&self.paints.borrow_and_update(), self.width);
        if lines != self.shown {
            let _ = self.panel.set_lines(lines.clone());
            self.shown = lines;
        }
    }

    /// Closes the panel and waits until pi has taken it down.
    pub async fn close(self) {
        let _ = self.panel.close(Value::Null).await;
    }
}
