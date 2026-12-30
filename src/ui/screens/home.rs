use pi_ext_sdk::KeyInput;

use super::settings::describe_confirm;
use crate::call::Phase;
use crate::config::KeySource;
use crate::error::Result;
use crate::models::read_models;
use crate::phone::format_number;
use crate::setup::{AgentCheck, PORTAL_URL, check_agent};
use crate::telnyx::Assistant;
use crate::ui::card::{Hint, bad, labelled, ok};
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::manager::{ManagerAction, Page};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};
use crate::ui::text::{link, single_line};
use crate::ui::widget::elapsed;
use crate::voice::summarize;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Setup,
    TestCall,
    HangUp(String),
    Open(Page),
}

/// Setup health, live calls, and the way into the other screens.
pub struct HomeScreen {
    menu: ListView<Item>,
    /// `None` while Telnyx is asked.
    check: Option<AgentCheck>,
    placed: bool,
}

impl Default for HomeScreen {
    fn default() -> Self {
        Self {
            menu: ListView::new(10),
            check: None,
            placed: false,
        }
    }
}

fn is_set_up(cx: &Cx) -> bool {
    let config = &cx.config;
    config.assistant_id.is_some()
        && config.texml_app_id.is_some()
        && config.from.is_some()
        && config.owner.number.is_some()
        && cx.key.is_some()
}

impl HomeScreen {
    fn check(&self, cx: &Cx) {
        if !is_set_up(cx) {
            return;
        }
        let (client, config, key) = (cx.app.client().clone(), cx.config.clone(), cx.key.clone());
        let work = async move { check_agent(&client, &config, key.as_ref()).await };
        cx.run(work, |screen: &mut Self, _, check: Result<AgentCheck>| {
            let failed = |error: crate::error::Error| AgentCheck::Problem(error.to_string());
            screen.check = Some(check.unwrap_or_else(failed));
            Step::Stay
        });
    }

    fn problem(&self) -> Option<&str> {
        match &self.check {
            Some(AgentCheck::Problem(problem)) => Some(problem),
            _ => None,
        }
    }

    fn assistant(&self) -> Option<&Assistant> {
        match &self.check {
            Some(AgentCheck::Healthy(assistant)) => Some(assistant),
            _ => None,
        }
    }

    fn health(&self, cx: &Cx) -> Vec<String> {
        let (paint, config) = (&cx.paint, &cx.config);
        let mark = |good: bool| if good { ok(paint) } else { bad(paint) };
        let missing = || paint.muted("not set up");
        let agent = match (&config.assistant_id, &self.check, self.problem()) {
            (None, ..) => missing(),
            (_, _, Some(problem)) => paint.error(problem),
            (_, None, _) => {
                let note = paint.dim("· checking with Telnyx…");
                format!("{} {note}", config.agent_name)
            }
            (Some(id), ..) => format!("{} {}", config.agent_name, paint.dim(&format!("· {id}"))),
        };
        let owner = config.owner.number.as_deref().map(|number| {
            let name = config.owner.name.as_deref().unwrap_or("you");
            format!("{name} · {}", format_number(number))
        });
        let key = match cx.key.as_ref().map(|key| key.source) {
            Some(KeySource::Env) => "TELNYX_API_KEY".to_owned(),
            Some(KeySource::File) => "saved in an owner-only file".to_owned(),
            None => paint.muted("missing"),
        };
        let agent_ok = config.assistant_id.is_some() && self.problem().is_none();
        let from = config.from.as_deref().map(format_number);
        vec![
            labelled(paint, &mark(agent_ok), "Voice agent", &agent),
            labelled(
                paint,
                &mark(from.is_some()),
                "Calls from",
                &from.unwrap_or_else(missing),
            ),
            labelled(
                paint,
                &mark(owner.is_some()),
                "Calls you",
                &owner.unwrap_or_else(missing),
            ),
            labelled(paint, &mark(cx.key.is_some()), "API key", &key),
        ]
    }

    fn rows(&self, cx: &Cx) -> Vec<Row<Item>> {
        let config = &cx.config;
        let ready = is_set_up(cx);
        let mut rows = Vec::new();
        if !ready {
            rows.push(
                Row::new(Item::Setup, "Set up phone calls")
                    .detail("guided, about 2 minutes")
                    .tag("start here", Tone::Accent),
            );
        }
        for call in cx.app.lines.live.list() {
            let label = format!("Hang up on {}", call.who);
            rows.push(Row::new(Item::HangUp(call.call_id), label).tag("live", Tone::Error));
        }
        if ready {
            rows.push(Row::new(Item::TestCall, "Call me now").detail("a short test call"));
        }
        let page =
            |page, label: &str, detail: String| Row::new(Item::Open(page), label).detail(detail);
        let saved = format!("{} saved", config.contacts.len());
        rows.push(page(Page::Contacts, "Contacts", saved));
        let calls = match cx.calls.len() {
            0 => "none yet".to_owned(),
            count => count.to_string(),
        };
        rows.push(page(Page::History, "Recent calls", calls));
        if ready && cx.account.is_some() {
            rows.extend(self.agent_rows());
        }
        let settings = format!(
            "{} · {} min max",
            describe_confirm(config.confirm_calls),
            config.max_minutes
        );
        rows.push(page(Page::Settings, "Settings", settings));
        if ready {
            rows.push(
                Row::new(Item::Setup, "Run setup again")
                    .detail("change the key, voice agent, or number"),
            );
        }
        rows
    }

    fn agent_rows(&self) -> [Row<Item>; 4] {
        let voice = self.assistant().map_or_else(
            || "voice, noise cancelling, recording".to_owned(),
            |assistant| summarize(&assistant.settings),
        );
        let model = self.assistant().map_or_else(
            || "main and backup".to_owned(),
            |assistant| match read_models(&assistant.models).main {
                Some(main) => main.name(),
                None => "Telnyx default".into(),
            },
        );
        let row =
            |page, label: &str, detail: String| Row::new(Item::Open(page), label).detail(detail);
        [
            row(Page::Voice, "Voice and sound", voice),
            row(Page::Model, "Model", model),
            row(Page::Incoming, "Incoming calls", "limits and spam".into()),
            row(
                Page::Cost,
                "Cost and speed",
                "per minute and per call".into(),
            ),
        ]
    }

    /// Live calls come and go, so the rows are made again for every frame.
    fn refresh(&mut self, cx: &Cx) {
        let rows = self.rows(cx);
        self.menu.set_rows(rows, Some(&Item::Open(Page::Contacts)));
        if !self.placed {
            self.placed = true;
            let first = if is_set_up(cx) {
                Item::TestCall
            } else {
                Item::Setup
            };
            self.menu.select(&first);
        }
    }
}

impl Screen for HomeScreen {
    fn title(&self) -> String {
        "pi-telnyx".into()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.check(cx);
        self.refresh(cx);
    }

    /// The voice agent may have changed on the screen above.
    fn resume(&mut self, cx: &mut Cx) {
        self.check(cx);
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        Some(if !is_set_up(cx) {
            cx.paint.warning("○ not set up")
        } else if self.problem().is_some() {
            cx.paint.error("✕ needs attention")
        } else {
            cx.paint.success("● ready")
        })
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let paint = &cx.paint;
        let mut lines = self.health(cx);
        let live = cx.app.lines.live.list();
        if !live.is_empty() {
            lines.push(String::new());
        }
        for call in &live {
            let state = match call.phase {
                Phase::Dialing => paint.accent("◌ CALLING"),
                Phase::Connected => paint.success("● LIVE"),
                Phase::Ended => paint.muted("■ WRAPPING UP"),
            };
            lines.push(format!(
                "{state} {}  {} {}",
                paint.dim(&elapsed(call)),
                paint.bold(&single_line(&call.who)),
                paint.muted(&format!("· {}", single_line(&call.purpose)))
            ));
        }
        self.refresh(cx);
        lines.push(String::new());
        lines.extend(self.menu.draw(paint, width));
        lines.push(String::new());
        lines.push(paint.dim(&link("Telnyx portal ↗", PORTAL_URL)));
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        vec![("↑↓", "move"), ("enter", "open"), ("esc", "close")]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if self.menu.key(input, &cx.keys) != Some(ListEvent::Selected) {
            return Step::Stay;
        }
        match self.menu.selected() {
            Some(Item::Setup) => Step::Close(ManagerAction::Setup),
            Some(Item::TestCall) => Step::Close(ManagerAction::TestCall),
            Some(Item::HangUp(call_id)) => Step::Close(ManagerAction::HangUp(call_id.clone())),
            Some(Item::Open(page)) => super::open(*page, cx).map_or(Step::Stay, Step::Push),
            None => Step::Stay,
        }
    }
}
