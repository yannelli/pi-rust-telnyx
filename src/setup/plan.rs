use tokio::sync::mpsc;

use super::voices::create_voice_agent;
use crate::assistant::{ASSISTANT_NAME, IncomingScript, Readiness, briefing_fields, readiness};
use crate::config::{ApiKey, CallConfig, KeySource, Paths};
use crate::error::{Error, Result};
use crate::incoming::limit_incoming;
use crate::phone::{Owner, format_number};
use crate::telnyx::{Assistant, PhoneNumber, Telnyx};

/// What the account has to pick from.
#[derive(Debug, Clone, Default)]
pub struct SetupChoices {
    pub numbers: Vec<PhoneNumber>,
    pub assistants: Vec<Assistant>,
}

impl SetupChoices {
    /// Checks the key and lists the numbers and assistants.
    pub async fn load(telnyx: &Telnyx) -> Result<Self> {
        let loaded = tokio::try_join!(telnyx.phone_numbers(), telnyx.assistants());
        let (numbers, assistants) = loaded.map_err(|error| {
            if error.is_rejected_key() {
                Error::new("Telnyx rejected this key. Copy a new one from the portal.")
            } else {
                error
            }
        })?;
        Ok(Self {
            numbers,
            assistants,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AgentChoice {
    Create,
    Existing(Box<Assistant>),
}

impl AgentChoice {
    pub fn label(&self) -> &str {
        match self {
            Self::Create => ASSISTANT_NAME,
            Self::Existing(assistant) => &assistant.name,
        }
    }

    pub fn app_id(&self) -> Option<&str> {
        match self {
            Self::Create => None,
            Self::Existing(assistant) => assistant.texml_app_id.as_deref(),
        }
    }
}

/// Everything the user picked. Telnyx and the config change only when it is applied.
#[derive(Debug, Clone)]
pub struct SetupPlan {
    pub key: ApiKey,
    pub owner_name: String,
    pub owner_number: String,
    pub agent_name: String,
    pub agent: AgentChoice,
    pub number: PhoneNumber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskId {
    Agent,
    Protect,
    Route,
    Save,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Done,
    Failed,
    /// Failed without stopping the setup.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupTask {
    pub id: TaskId,
    pub label: String,
    /// A consequence to read before applying, such as a number that moves off another app.
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ApplyEvent {
    Task(TaskId, TaskState),
    /// The voice agent exists and pi can brief it. A retry reuses it instead of creating another.
    AgentReady(Box<Assistant>),
}

impl SetupPlan {
    /// The steps that `apply` runs, worded for the review.
    pub fn tasks(&self) -> Vec<SetupTask> {
        let task = |id, label: String, note: Option<String>| SetupTask { id, label, note };
        let mut tasks = Vec::new();
        match &self.agent {
            AgentChoice::Create => {
                let label = format!("Create the voice agent \"{ASSISTANT_NAME}\"");
                tasks.push(task(TaskId::Agent, label, None));
                let label = "Limit incoming calls to one at a time".to_owned();
                tasks.push(task(TaskId::Protect, label, None));
            }
            AgentChoice::Existing(assistant) => {
                let name = &assistant.name;
                let update = readiness(assistant) == Readiness::NeedsUpdate;
                let label = if update {
                    format!("Let pi brief \"{name}\" for each call")
                } else {
                    format!("Use the voice agent \"{name}\"")
                };
                let notes: Vec<&str> = [
                    (update, "Its instructions and greeting become pi's call script. Its voice, model, and tools stay."),
                    (assistant.records_calls(), "It records calls. You can change that later under Voice and sound."),
                ]
                .into_iter()
                .filter_map(|(applies, note)| applies.then_some(note))
                .collect();
                let note = (!notes.is_empty()).then(|| notes.join(" "));
                tasks.push(task(TaskId::Agent, label, note));
            }
        }
        if self.agent.app_id().is_none()
            || self.number.connection_id.as_deref() != self.agent.app_id()
        {
            let number = format_number(&self.number.phone_number);
            let note = match &self.number.connection_name {
                Some(name) => {
                    format!("It now goes to {name}. Calls to it will reach the voice agent.")
                }
                None => "Calls to it will reach the voice agent.".to_owned(),
            };
            let label = format!("Route {number} to the voice agent");
            tasks.push(task(TaskId::Route, label, Some(note)));
        }
        let label = match self.key.source {
            KeySource::Env => "Save settings (the key stays in TELNYX_API_KEY)",
            KeySource::File => "Save settings and the key (owner-only files)",
        };
        tasks.push(task(TaskId::Save, label.to_owned(), None));
        tasks
    }

    /// Makes the changes and reports each step. Returns the saved config.
    pub async fn apply(
        &self,
        telnyx: &Telnyx,
        paths: &Paths,
        config: &CallConfig,
        events: &mpsc::UnboundedSender<ApplyEvent>,
    ) -> Result<CallConfig> {
        let report = |id, state| {
            let _ = events.send(ApplyEvent::Task(id, state));
        };
        let tasks = self.tasks();
        let has = |id| tasks.iter().any(|task| task.id == id);

        report(TaskId::Agent, TaskState::Running);
        let agent = self.voice_agent(telnyx, config).await;
        report(TaskId::Agent, outcome(&agent));
        let (assistant, app_id) = agent?;
        let _ = events.send(ApplyEvent::AgentReady(Box::new(assistant.clone())));

        if has(TaskId::Protect) {
            report(TaskId::Protect, TaskState::Running);
            // Calls work without the limit, and Incoming calls can set it later.
            let state = match limit_incoming(telnyx, &app_id, 1).await {
                Ok(()) => TaskState::Done,
                Err(_) => TaskState::Skipped,
            };
            report(TaskId::Protect, state);
        }
        if has(TaskId::Route) {
            report(TaskId::Route, TaskState::Running);
            let routed = if self.number.connection_id.as_ref() == Some(&app_id) {
                Ok(())
            } else {
                telnyx.assign_number(&self.number.id, &app_id).await
            };
            report(TaskId::Route, outcome(&routed));
            routed?;
        }

        report(TaskId::Save, TaskState::Running);
        let saved = self.save(paths, config, assistant.id, app_id);
        report(TaskId::Save, outcome(&saved));
        saved
    }

    /// The voice agent, ready to take a brief, and its TeXML application.
    async fn voice_agent(
        &self,
        telnyx: &Telnyx,
        config: &CallConfig,
    ) -> Result<(Assistant, String)> {
        let script = |recorded| IncomingScript {
            agent_name: self.agent_name.clone(),
            owner_name: config.say_owner.then(|| self.owner_name.clone()),
            notices: config.into(),
            recorded,
        };
        let mut assistant = match &self.agent {
            AgentChoice::Create => {
                create_voice_agent(telnyx, &script(false), config.max_minutes).await?
            }
            AgentChoice::Existing(assistant) => {
                if readiness(assistant) == Readiness::NeedsUpdate {
                    let fields = briefing_fields(assistant, &script(assistant.records_calls()));
                    telnyx.update_assistant(&assistant.id, &fields).await?
                } else {
                    (**assistant).clone()
                }
            }
        };
        if assistant.texml_app_id.is_none()
            && let Some(current) = telnyx.assistant(&assistant.id).await?
        {
            assistant = current;
        }
        let app_id = assistant.texml_app_id.clone().ok_or_else(|| {
            Error::new(format!(
                "\"{}\" has no phone line. Turn on telephony for it in the Telnyx portal, then try again.",
                assistant.name
            ))
        })?;
        Ok((assistant, app_id))
    }

    fn save(
        &self,
        paths: &Paths,
        config: &CallConfig,
        assistant_id: String,
        app_id: String,
    ) -> Result<CallConfig> {
        let next = CallConfig {
            assistant_id: Some(assistant_id),
            texml_app_id: Some(app_id),
            from: Some(self.number.phone_number.clone()),
            owner: Owner {
                name: Some(self.owner_name.clone()),
                number: Some(self.owner_number.clone()),
            },
            agent_name: self.agent_name.clone(),
            ..config.clone()
        };
        if self.key.source == KeySource::File {
            self.key.save(paths)?;
        }
        next.save(paths)?;
        Ok(next)
    }
}

fn outcome<T>(result: &Result<T>) -> TaskState {
    match result {
        Ok(_) => TaskState::Done,
        Err(_) => TaskState::Failed,
    }
}
