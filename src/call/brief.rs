//! The call script: what the voice agent says first, and its instructions for this call.

use serde_json::{Value, json};

use super::ask::{ASK_INSTRUCTIONS, ASK_TOOL};
use super::{GREETING_VARIABLE, INSTRUCTIONS_VARIABLE};
use crate::config::CallConfig;

/// What the pi agent wants from a call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallBrief {
    /// Completes "calling about …", for example "the Friday release".
    pub purpose: String,
    /// What the callee needs to know, as it should be said.
    pub tldr: String,
    pub questions: Vec<String>,
    /// Facts for answers to the callee's questions. Never read out.
    pub context: Option<String>,
}

/// Which notices the greeting has. The user can turn each one off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GreetingNotices {
    pub disclose_ai: bool,
    pub announce_recording: bool,
}

impl From<&CallConfig> for GreetingNotices {
    fn from(config: &CallConfig) -> Self {
        Self {
            disclose_ai: config.disclose_ai,
            announce_recording: config.announce_recording,
        }
    }
}

pub fn recording_notice(recorded: bool, notices: GreetingNotices) -> &'static str {
    if recorded && notices.announce_recording {
        " This call is recorded."
    } else {
        ""
    }
}

pub(super) struct Script<'a> {
    pub brief: &'a CallBrief,
    pub agent_name: &'a str,
    pub owner_name: Option<&'a str>,
    pub callee_name: Option<&'a str>,
    pub callee_is_owner: bool,
    pub max_minutes: u32,
    /// Whether Telnyx records the call, whatever the greeting says.
    pub recorded: bool,
    pub notices: GreetingNotices,
    /// The voice agent has the `ask_pi` tool on this call.
    pub can_ask_pi: bool,
}

impl Script<'_> {
    pub fn variables(&self) -> Value {
        json!({ INSTRUCTIONS_VARIABLE: self.instructions(), GREETING_VARIABLE: self.greeting() })
    }

    pub fn greeting(&self) -> String {
        let purpose = clean(&self.brief.purpose);
        let agent = self.agent_name;
        if self.callee_is_owner {
            let hi = hello(self.owner_name.or(self.callee_name));
            return format!("{hi}, it's {agent} with a quick update on {purpose}. Got a minute?");
        }
        let hi = hello(self.callee_name);
        let for_whom = self
            .owner_name
            .map(|owner| format!(" for {owner}"))
            .unwrap_or_default();
        let disclosure = if self.notices.disclose_ai {
            ", an AI assistant"
        } else {
            ""
        };
        let notice = recording_notice(self.recorded, self.notices);
        format!(
            "{hi}, this is {agent}{disclosure} calling{for_whom} about {purpose}.{notice} Do you have a minute?"
        )
    }

    pub fn instructions(&self) -> String {
        let owner = self.owner_name.unwrap_or("the person you work for");
        let mut sections = vec![
            self.role(owner),
            format!("# Why you are calling\n{}", clean(&self.brief.purpose)),
            format!("# TLDR to deliver\n{}", clean(&self.brief.tldr)),
            format!(
                "# Questions to get answered, in order\n{}",
                self.questions()
            ),
        ];
        let context = self.brief.context.as_deref().map(clean).unwrap_or_default();
        if !context.is_empty() {
            sections.push(format!(
                "# Background\nUse this only to answer their questions. Do not read it out.\n{context}"
            ));
        }
        if self.can_ask_pi {
            sections.push(ASK_INSTRUCTIONS.to_owned());
        }
        sections.push(self.conduct(owner));
        sections.push(self.style());
        sections.push(ENDING.to_owned());
        sections.join("\n\n")
    }

    fn role(&self, owner: &str) -> String {
        let role = if self.callee_is_owner {
            format!(
                "You work for {owner}. You are calling {owner} to brief them on your work and get the answers you need to keep going."
            )
        } else {
            let callee = self
                .callee_name
                .map_or_else(|| "the person who answered".to_owned(), clean);
            format!(
                "You are calling {callee} on behalf of {owner}. They may not know you, so be clear and respect their time."
            )
        };
        format!(
            "# Role\nYou are {}, an AI voice assistant on a live phone call. {role}",
            self.agent_name
        )
    }

    fn questions(&self) -> String {
        let questions: Vec<String> = self
            .brief
            .questions
            .iter()
            .map(|question| clean(question))
            .filter(|question| !question.is_empty())
            .enumerate()
            .map(|(index, question)| format!("{}. {question}", index + 1))
            .collect();
        if questions.is_empty() {
            return "There are no set questions. After the TLDR, ask if they have questions or anything to pass on.".into();
        }
        questions.join("\n")
    }

    fn conduct(&self, owner: &str) -> String {
        let unknown = if self.can_ask_pi {
            format!("use the {ASK_TOOL} tool as described below")
        } else {
            format!("say you'll pass the question to {owner}")
        };
        let (limits, pass_on) = if self.callee_is_owner {
            (String::new(), String::new())
        } else {
            (
                format!(
                    ", and never agree to anything for {owner} that the background does not allow"
                ),
                format!(" to {owner}"),
            )
        };
        [
            "# How to run the call".to_owned(),
            "1. Your greeting already asked if now is a good time. If it is not, ask when to call back, thank them, and end the call.".to_owned(),
            "2. Give the TLDR in your own words, in two or three short sentences. Then pause for a reaction.".to_owned(),
            "3. Ask the questions in order, one per turn, and wait for the full answer. If an answer is vague, ask one short follow-up, then move on. If they don't know, say that's fine and move on.".to_owned(),
            format!("4. If they ask you something, answer briefly from the TLDR and background. If the answer isn't there, {unknown}. Never guess{limits}."),
            "5. When the questions are done, recap each answer in a few words and ask if you got it right. Fix anything they correct. Include any new instructions or information they gave.".to_owned(),
            format!("6. Ask if there's anything else they want passed on{pass_on}. Then thank them once, say goodbye, and hang up."),
        ]
        .join("\n")
    }

    fn style(&self) -> String {
        let recording = if self.recorded {
            "- This call is recorded. If they ask, say so. If they object, apologize, say you will pass that on, and hang up."
        } else {
            "- This call is not recorded, but it is transcribed. Say so if they ask."
        };
        format!(
            "# Speaking style\n\
             - This is speech, not text. Use short, plain sentences, one or two per turn.\n\
             - No lists, markdown, emoji, or URLs. Say numbers, dates, and times the way people say them.\n\
             - Sound like a capable assistant: warm and direct, without filler or repeated thanks.\n\
             - Don't read back each answer as you go. Save it for the recap.\n\
             - If they interrupt, stop talking and listen.\n\
             - If they ask whether you are an AI, say yes.\n\
             {recording}\n\
             - Keep the call under {} minutes. If it runs long, move to the recap.",
            self.max_minutes
        )
    }
}

const ENDING: &str = "# Ending the call\n\
    Use the hangup tool right after your goodbye. Also hang up if they ask to end the call, if it is the wrong person, or if the line stays silent after you have checked in twice.";

fn hello(name: Option<&str>) -> String {
    let name = name.map(clean).unwrap_or_default();
    match name.split_whitespace().next() {
        Some(first) => format!("Hi {first}"),
        None => "Hi".into(),
    }
}

/// Splits every brace pair, so text from the agent cannot reach Telnyx's template engine, and
/// collapses spaces.
fn clean(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        let c = if c == '\t' { ' ' } else { c };
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
        if matches!(c, '{' | '}') && chars.peek() == Some(&c) {
            out.push(' ');
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests;
