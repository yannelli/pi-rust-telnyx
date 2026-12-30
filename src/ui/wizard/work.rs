//! The requests to Telnyx: checking the key, and making the changes.

use tokio::sync::mpsc;

use super::fields::agent_rows;
use super::{Page, Update, Wizard};
use crate::config::{ApiKey, KeySource};
use crate::setup::{AgentChoice, ApplyEvent, SetupChoices};
use crate::telnyx::Telnyx;

impl Wizard {
    /// Checks the key with Telnyx and reads what the account has.
    pub(super) fn connect(&mut self) {
        let key = match self.env_key() {
            Some(key) => key.clone(),
            None => {
                self.error = self.key_field.error();
                if self.error.is_some() {
                    return;
                }
                ApiKey::new(self.key_field.text(), KeySource::File)
            }
        };
        self.stop_checking();
        self.error = None;
        let telnyx = self.telnyx(&key);
        let (attempt, updates) = (self.attempt, self.updates.clone());
        let task = tokio::spawn(async move {
            let choices = SetupChoices::load(&telnyx).await;
            let _ = updates.send(Update::Connected(attempt, choices));
        });
        self.checking = Some(task.abort_handle());
        self.input.key = Some(key);
    }

    fn telnyx(&self, key: &ApiKey) -> Telnyx {
        Telnyx::new(self.input.client.clone(), key, &self.input.config.base_url)
    }

    pub(super) fn apply(&mut self) {
        let Some(plan) = &mut self.plan else {
            return;
        };
        if plan.agent == AgentChoice::Create
            && let Some(created) = &self.created
        {
            plan.agent = AgentChoice::Existing(created.clone());
        }
        let plan = plan.clone();
        self.tasks.clear();
        self.go(Page::Apply);
        self.applying = true;

        let telnyx = self.telnyx(&plan.key);
        let (paths, config) = (self.input.paths.clone(), self.input.config.clone());
        let updates = self.updates.clone();
        let (events, mut progress) = mpsc::unbounded_channel();
        // Goes on when pi closes the panel, so a setup is never left half done.
        tokio::spawn(async move {
            let forward = updates.clone();
            let reports = async move {
                while let Some(event) = progress.recv().await {
                    let _ = forward.send(Update::Apply(event));
                }
            };
            let changes = async move { plan.apply(&telnyx, &paths, &config, &events).await };
            let (saved, ()) = tokio::join!(changes, reports);
            let _ = updates.send(Update::Applied(saved.map(drop)));
        });
    }

    pub(super) fn apply_update(&mut self, update: Update) {
        match update {
            Update::Connected(attempt, choices) if attempt == self.attempt => {
                self.checking = None;
                match choices {
                    Ok(choices) => {
                        let current = self.input.config.assistant_id.as_deref();
                        let (rows, selected) = agent_rows(&choices.assistants, current);
                        self.agents.set_rows(rows, None);
                        self.agents.select(&selected);
                        self.choices = choices;
                        self.go(Page::You);
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
            Update::Connected(..) => {}
            Update::Apply(ApplyEvent::Task(id, state)) => {
                self.tasks.retain(|(other, _)| *other != id);
                self.tasks.push((id, state));
            }
            Update::Apply(ApplyEvent::AgentReady(assistant)) => {
                let creates = self
                    .plan
                    .as_ref()
                    .is_some_and(|plan| plan.agent == AgentChoice::Create);
                if creates {
                    self.created = Some(assistant);
                }
            }
            Update::Applied(saved) => {
                self.applying = false;
                match saved {
                    Ok(()) => self.go(Page::Done),
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
        }
    }
}
