//! What pi shows before it calls a number the user has not approved.

use pi_ext_sdk::{Host, KeyInput};
use serde_json::json;

use super::card::{Card, Hint, inner_width};
use super::field::TextField;
use super::keys::{SelectKeys, pressed};
use super::paint::{Paint, Tone};
use super::stage::{Stage, StageEvent};
use super::text::{single_line, wrap};
use super::{Look, is_tui};
use crate::call::CallBrief;
use crate::config::Contacts;
use crate::error::{Error, Result};
use crate::phone::Target;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmChoice {
    Call,
    /// Call, and save the number under this name.
    Save(String),
    Cancel,
}

#[derive(Debug, Clone, Copy)]
pub struct ConfirmRequest<'a> {
    pub target: &'a Target,
    pub brief: &'a CallBrief,
    pub contacts: &'a Contacts,
}

/// Shows the card in the TUI and a dialog elsewhere. A panel that pi closes is an error and never a
/// yes. Dropping the future takes the question down.
pub async fn confirm_call(
    host: &Host,
    look: &Look,
    request: ConfirmRequest<'_>,
) -> Result<ConfirmChoice> {
    if !is_tui(host) {
        return confirm_in_dialog(host, request).await;
    }
    let keys = look.keys(host).await;
    let mut card = ConfirmCard::new(request);
    let mut stage = Stage::open(host, look, |paint, width| card.draw(paint, width)).await?;
    loop {
        match stage.next().await {
            StageEvent::Key(input) => {
                if let Some(choice) = card.key(&input, &keys) {
                    stage.close().await;
                    return Ok(choice);
                }
            }
            StageEvent::Redraw => {}
            StageEvent::Closed => return Err(Error::new("The panel was closed.")),
        }
        stage.draw(|paint, width| card.draw(paint, width));
    }
}

const CALL: &str = "Call";
const CALL_AND_SAVE: &str = "Call and save as a contact";
const DO_NOT_CALL: &str = "Don't call";

async fn confirm_in_dialog(host: &Host, request: ConfirmRequest<'_>) -> Result<ConfirmChoice> {
    let ConfirmRequest { target, brief, .. } = request;
    let options: &[&str] = if target.listed {
        &[CALL, DO_NOT_CALL]
    } else {
        &[CALL, CALL_AND_SAVE, DO_NOT_CALL]
    };
    let params = json!({
        "title": format!("Call {}? {}", target.describe(), brief.purpose),
        "options": options,
        "blockedKind": "permission",
    });
    let picked: Option<String> = host.call_as("ui.select", params).await?;
    match picked.as_deref() {
        Some(CALL) => return Ok(ConfirmChoice::Call),
        Some(CALL_AND_SAVE) => {}
        _ => return Ok(ConfirmChoice::Cancel),
    }
    let suggested = target.name.as_deref();
    let Some(entered) = host
        .input("Save as", Some(suggested.unwrap_or("Name")))
        .await?
    else {
        return Ok(ConfirmChoice::Cancel);
    };
    // The user chose to call, so an empty name still calls and saves nothing.
    let name = Some(entered.trim())
        .filter(|name| !name.is_empty())
        .or(suggested);
    Ok(name.map_or(ConfirmChoice::Call, |name| {
        ConfirmChoice::Save(name.to_owned())
    }))
}

const LABEL: usize = 8;

struct ConfirmCard<'a> {
    request: ConfirmRequest<'a>,
    /// The contact name, while the user types it.
    naming: Option<TextField>,
}

impl<'a> ConfirmCard<'a> {
    fn new(request: ConfirmRequest<'a>) -> Self {
        Self {
            request,
            naming: None,
        }
    }

    fn name_field(&self) -> TextField {
        let contacts = self.request.contacts.clone();
        TextField::new("Save as")
            .value(self.request.target.name.clone().unwrap_or_default())
            .placeholder("Grace")
            .validate(move |name| {
                if name.is_empty() {
                    return Some("Enter a name.".into());
                }
                let (taken, _) = contacts.named(name)?;
                Some(format!("{taken} is already a contact."))
            })
    }

    fn key(&mut self, input: &KeyInput, keys: &SelectKeys) -> Option<ConfirmChoice> {
        if let Some(name) = &mut self.naming {
            if pressed(input, "escape") {
                self.naming = None;
            } else if !pressed(input, "enter") {
                name.key(input);
            } else if name.is_valid() {
                return Some(ConfirmChoice::Save(name.text().to_owned()));
            }
            return None;
        }
        if keys.is_confirm(input) || pressed(input, "y") {
            return Some(ConfirmChoice::Call);
        }
        if keys.is_cancel(input) || pressed(input, "n") {
            return Some(ConfirmChoice::Cancel);
        }
        if pressed(input, "s") && !self.request.target.listed {
            self.naming = Some(self.name_field());
        }
        None
    }

    fn draw(&self, paint: &Paint, width: usize) -> Vec<String> {
        let ConfirmRequest { target, brief, .. } = self.request;
        let inner = inner_width(width);
        let room = inner.saturating_sub(LABEL).max(8);
        let mut body = labelled(paint, "About", &brief.purpose, room);
        body.extend(labelled(paint, "TLDR", &brief.tldr, room));
        body.extend(questions(paint, &brief.questions, room));
        body.push(String::new());
        let note = if target.listed {
            "You asked pi to confirm every call."
        } else {
            "This number is not you or a contact. The call reaches a real person and costs money."
        };
        body.extend(paint.paragraph(Tone::Muted, note, inner));
        if let Some(name) = &self.naming {
            body.push(String::new());
            body.extend(name.draw(paint, true, inner));
            if let Some(error) = name.error().filter(|_| !name.text().is_empty()) {
                body.push(paint.error(&format!("✕ {error}")));
            }
        }
        let card = Card {
            title: single_line(&format!("Call {}?", target.describe())),
            right: (!target.listed).then(|| paint.warning("not in contacts")),
            body,
            hints: self.hints(),
        };
        card.draw(paint, width)
    }

    fn hints(&self) -> Vec<Hint> {
        if self.naming.is_some() {
            return vec![("enter", "save and call"), ("esc", "back")];
        }
        let mut hints = vec![("enter", "call")];
        if !self.request.target.listed {
            hints.push(("s", "call and save contact"));
        }
        hints.push(("esc", "don't call"));
        hints
    }
}

/// A label, then the text wrapped next to it.
fn labelled(paint: &Paint, label: &str, text: &str, room: usize) -> Vec<String> {
    let lines = wrap(text, room).into_iter().enumerate();
    lines
        .map(|(index, line)| {
            let label = if index == 0 { label } else { "" };
            format!("{}{line}", paint.muted(&format!("{label:LABEL$}")))
        })
        .collect()
}

fn questions(paint: &Paint, questions: &[String], room: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, question) in questions.iter().enumerate() {
        for (part, line) in wrap(question, room - 3).into_iter().enumerate() {
            let label = if lines.is_empty() { "Ask" } else { "" };
            let number = if part == 0 {
                paint.accent(&format!("{}. ", index + 1))
            } else {
                "   ".into()
            };
            let label = paint.muted(&format!("{label:LABEL$}"));
            lines.push(format!("{label}{number}{line}"));
        }
    }
    lines
}

#[cfg(test)]
mod tests;
