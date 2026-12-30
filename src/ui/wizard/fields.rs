//! What each step asks, filled in from the settings and the account.

use crate::assistant::{ASSISTANT_NAME, Readiness, readiness};
use crate::config::{ApiKey, CallConfig};
use crate::phone::{format_number, parse_e164};
use crate::telnyx::{Assistant, PhoneNumber};
use crate::ui::field::TextField;
use crate::ui::list::Row;
use crate::ui::paint::Tone;

const MIN_KEY_LENGTH: usize = 10;

pub(super) fn key_field(saved: Option<&ApiKey>) -> TextField {
    TextField::new("API key")
        .value(saved.map(ApiKey::secret).unwrap_or_default())
        .placeholder("KEY0123…")
        .secret()
        .validate(|key| {
            let short = key.chars().count() < MIN_KEY_LENGTH;
            short.then(|| "That looks too short for a Telnyx API key.".into())
        })
}

/// The user's first name, their phone number, and the voice agent's name.
pub(super) fn you_fields(config: &CallConfig) -> [TextField; 3] {
    let number = config.owner.number.as_deref().map(format_number);
    [
        TextField::new("Your first name")
            .value(config.owner.name.clone().unwrap_or_default())
            .placeholder("Ada")
            .validate(|name| required(name, "your first name", 40)),
        TextField::new("Your phone number")
            .value(number.unwrap_or_default())
            .placeholder("+1 555 123 4567")
            .validate(|number| {
                let missing = parse_e164(number).is_none();
                missing.then(|| "Use + and the country code, such as +1 555 123 4567.".into())
            })
            .preview(|number| Some(format!("✓ {}", format_number(&parse_e164(number)?)))),
        TextField::new("The voice agent's name")
            .value(config.agent_name.clone())
            .validate(|name| required(name, "a name", 30)),
    ]
}

fn required(value: &str, what: &str, max: usize) -> Option<String> {
    if value.is_empty() {
        Some(format!("Enter {what}."))
    } else if value.chars().count() > max {
        Some(format!("Use {max} characters or fewer."))
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AgentRow {
    Create,
    /// By assistant id.
    Existing(String),
}

/// "Create" first, then each assistant with whether pi can brief it. Selects the current agent, or
/// one that an earlier setup created.
pub(super) fn agent_rows(
    assistants: &[Assistant],
    current: Option<&str>,
) -> (Vec<Row<AgentRow>>, AgentRow) {
    let mut rows = vec![
        Row::new(AgentRow::Create, "Create a new voice agent")
            .detail("recommended")
            .tag("new", Tone::Accent),
    ];
    rows.extend(assistants.iter().map(|assistant| {
        let (state, tone) = match readiness(assistant) {
            Readiness::Ready => ("ready", Tone::Success),
            Readiness::NeedsUpdate => ("pi will update it", Tone::Warning),
            Readiness::NoPhoneLine => ("no phone line", Tone::Error),
        };
        let is_current = Some(assistant.id.as_str()) == current;
        Row::new(
            AgentRow::Existing(assistant.id.clone()),
            assistant.name.clone(),
        )
        .detail(if is_current { "current" } else { "" })
        .tag(state, tone)
    }));
    let is_current = |assistant: &&Assistant| Some(assistant.id.as_str()) == current;
    let is_ours = |assistant: &&Assistant| {
        assistant.name == ASSISTANT_NAME && readiness(assistant) == Readiness::Ready
    };
    let selected = assistants
        .iter()
        .find(is_current)
        .or_else(|| assistants.iter().find(is_ours))
        .map_or(AgentRow::Create, |assistant| {
            AgentRow::Existing(assistant.id.clone())
        });
    (rows, selected)
}

/// Each number with where its calls go now. Selects the saved caller ID, a number already on the
/// agent, or one that goes nowhere, so Enter does not take over a line in use.
pub(super) fn number_rows(
    numbers: &[PhoneNumber],
    app_id: Option<&str>,
    from: Option<&str>,
) -> (Vec<Row<String>>, Option<String>) {
    let on_agent =
        |number: &PhoneNumber| app_id.is_some() && number.connection_id.as_deref() == app_id;
    let rows = numbers
        .iter()
        .map(|number| {
            let row = Row::new(number.id.clone(), format_number(&number.phone_number));
            match &number.connection_name {
                _ if on_agent(number) => row.tag("on this voice agent", Tone::Success),
                Some(name) => row.tag(format!("on {name}"), Tone::Warning),
                None => row.tag("not routed yet", Tone::Muted),
            }
        })
        .collect();
    let mut all = numbers.iter();
    let preferred = all
        .clone()
        .find(|number| Some(number.phone_number.as_str()) == from)
        .or_else(|| all.clone().find(|number| on_agent(number)))
        .or_else(|| all.clone().find(|number| number.connection_id.is_none()))
        .or_else(|| all.next());
    (rows, preferred.map(|number| number.id.clone()))
}
