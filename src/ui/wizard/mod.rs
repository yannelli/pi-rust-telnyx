//! Guided setup: the key, the user, the voice agent, the caller ID, a review, then the changes.

mod fields;
mod input;
mod view;
mod work;

use std::time::Duration;

use pi_ext_sdk::Host;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use self::fields::{AgentRow, key_field, you_fields};
use super::Look;
use super::card::{Card, inner_width, steps};
use super::field::TextField;
use super::keys::SelectKeys;
use super::list::ListView;
use super::paint::Paint;
use super::stage::{Stage, StageEvent};
use crate::config::{ApiKey, CallConfig, KeySource, Paths};
use crate::error::Result;
use crate::setup::{AgentChoice, ApplyEvent, SetupChoices, SetupPlan, TaskId, TaskState};
use crate::telnyx::Assistant;

const FRAME: Duration = Duration::from_millis(90);

pub struct WizardInput {
    pub client: reqwest::Client,
    pub paths: Paths,
    pub config: CallConfig,
    /// A key from the environment is used as it is. A saved one fills in the field.
    pub key: Option<ApiKey>,
    /// Draw the spinner still.
    pub still: bool,
}

/// How the wizard ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardResult {
    /// The user left before the end.
    Left,
    Finished,
    CallMe,
    ChooseVoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Key,
    You,
    Agent,
    Number,
    Review,
    Apply,
    Done,
}

/// The pages that count as steps.
const NUMBERED: [Page; 5] = [
    Page::Key,
    Page::You,
    Page::Agent,
    Page::Number,
    Page::Review,
];

enum Update {
    /// With the number of the attempt, since the user can stop one and start another.
    Connected(u32, Result<SetupChoices>),
    Apply(ApplyEvent),
    Applied(Result<()>),
}

struct Wizard {
    input: WizardInput,
    keys: SelectKeys,
    updates: mpsc::UnboundedSender<Update>,
    page: Page,
    tick: usize,
    error: Option<String>,
    /// The request that checks the key.
    checking: Option<AbortHandle>,
    attempt: u32,
    applying: bool,
    key_field: TextField,
    you: [TextField; 3],
    focus: usize,
    choices: SetupChoices,
    agents: ListView<AgentRow>,
    /// Asks before pi rewrites an assistant that exists.
    takeover: Option<String>,
    agent: AgentChoice,
    /// By number id.
    numbers: ListView<String>,
    plan: Option<SetupPlan>,
    /// The voice agent that a failed attempt created. A retry uses it, so it never makes a second one.
    created: Option<Box<Assistant>>,
    tasks: Vec<(TaskId, TaskState)>,
}

pub async fn open_wizard(host: &Host, look: &Look, input: WizardInput) -> Result<WizardResult> {
    let (updates, mut inbox) = mpsc::unbounded_channel();
    let mut wizard = Wizard::new(input, look.keys(host).await, updates);
    let mut stage = Stage::open(host, look, |paint, width| wizard.draw(paint, width)).await?;
    let result = loop {
        let busy = wizard.checking.is_some() || wizard.applying;
        let result = tokio::select! {
            event = stage.next() => match event {
                StageEvent::Key(input) => wizard.key(&input),
                StageEvent::Redraw => None,
                StageEvent::Closed => Some(WizardResult::Left),
            },
            Some(update) = inbox.recv() => {
                wizard.apply_update(update);
                None
            }
            () = tokio::time::sleep(FRAME), if busy && !wizard.input.still => {
                wizard.tick += 1;
                None
            }
        };
        if let Some(result) = result {
            break result;
        }
        stage.draw(|paint, width| wizard.draw(paint, width));
    };
    wizard.stop_checking();
    stage.close().await;
    Ok(result)
}

impl Wizard {
    fn new(input: WizardInput, keys: SelectKeys, updates: mpsc::UnboundedSender<Update>) -> Self {
        let saved = input
            .key
            .as_ref()
            .filter(|key| key.source == KeySource::File);
        Self {
            key_field: key_field(saved),
            you: you_fields(&input.config),
            input,
            keys,
            updates,
            page: Page::Welcome,
            tick: 0,
            error: None,
            checking: None,
            attempt: 0,
            applying: false,
            focus: 0,
            choices: SetupChoices::default(),
            agents: ListView::new(7),
            takeover: None,
            agent: AgentChoice::Create,
            numbers: ListView::new(7),
            plan: None,
            created: None,
            tasks: Vec::new(),
        }
    }

    fn env_key(&self) -> Option<&ApiKey> {
        let key = self.input.key.as_ref()?;
        (key.source == KeySource::Env).then_some(key)
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        self.error = None;
        self.takeover = None;
    }

    fn stop_checking(&mut self) {
        if let Some(request) = self.checking.take() {
            request.abort();
        }
        self.attempt += 1;
    }

    fn draw(&self, paint: &Paint, width: usize) -> Vec<String> {
        let step = NUMBERED.iter().position(|page| *page == self.page);
        let right = match (step, self.page) {
            (Some(at), _) => {
                let (at, count) = (at + 1, NUMBERED.len());
                let place = paint.dim(&format!("{at}/{count}"));
                Some(format!("{} {place}", steps(paint, at, count)))
            }
            (None, Page::Done) => Some(paint.success("✓ done")),
            (None, _) => None,
        };
        let card = Card {
            title: format!("pi-telnyx · {}", self.page_title()),
            right,
            body: self.body(paint, inner_width(width)),
            hints: self.hints(),
        };
        card.draw(paint, width)
    }
}
