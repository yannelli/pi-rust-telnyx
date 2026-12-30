use std::sync::Arc;

use pi_ext_sdk::KeyInput;

use super::voice_filter::VoiceFilterScreen;
use crate::account::Account;
use crate::error::Result;
use crate::setup::voice_rank;
use crate::telnyx::Voice;
use crate::ui::card::Hint;
use crate::ui::field::TextField;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Load, Screen, Step, Task};
use crate::voice::{Facet, VoiceFilter, play_sample};

/// Pick a voice: type to search, Ctrl+F to filter, Tab to hear it, Enter to use it.
pub struct VoicePicker {
    account: Account,
    /// The voice in use, by id.
    current: String,
    choose: Box<dyn Fn(String) -> Step + Send>,
    voices: Load<Arc<Vec<Voice>>>,
    search: TextField,
    filter: VoiceFilter,
    /// By voice id.
    list: ListView<String>,
    /// The voice that plays now.
    sample: Option<(String, Task)>,
}

impl VoicePicker {
    pub fn new(
        account: Account,
        current: String,
        choose: impl Fn(String) -> Step + Send + 'static,
    ) -> Self {
        Self {
            account,
            current,
            choose: Box::new(choose),
            voices: Load::Loading,
            search: TextField::new("Search").placeholder("a name, language, or provider"),
            filter: VoiceFilter::default(),
            list: ListView::new(8),
            sample: None,
        }
    }

    fn load(&self, cx: &Cx) {
        let account = self.account.clone();
        let work = async move { account.voices().await };
        cx.run(
            work,
            |screen: &mut Self, _, voices: Result<Arc<Vec<Voice>>>| {
                let sorted = voices.map(|voices| {
                    let mut voices = voices.to_vec();
                    voices
                        .sort_by_cached_key(|voice| (voice_rank(voice), voice.name.to_lowercase()));
                    Arc::new(voices)
                });
                screen.voices = sorted.into();
                screen.refresh();
                let current = screen.current.clone();
                screen.list.select(&current);
                Step::Stay
            },
        );
    }

    fn refresh(&mut self) {
        let words: Vec<String> = self
            .search
            .text()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let found: Vec<Row<String>> = self
            .voices
            .ready()
            .iter()
            .flat_map(|voices| voices.iter())
            .filter(|voice| self.filter.matches(voice) && has_words(voice, &words))
            .map(|voice| self.row(voice))
            .collect();
        self.list.set_rows(found, None);
    }

    fn row(&self, voice: &Voice) -> Row<String> {
        let gender = voice.gender.as_ref().map(|gender| gender.to_lowercase());
        let about: Vec<String> = [
            Some(Facet::Provider.of(voice)),
            voice.accent.clone(),
            voice.language.clone(),
            gender,
        ]
        .into_iter()
        .flatten()
        .collect();
        let row = Row::new(voice.id.clone(), voice.name.clone()).detail(about.join(" · "));
        if voice.id == self.current {
            row.tag("in use", Tone::Success)
        } else {
            row
        }
    }

    fn set_filter(&mut self, filter: VoiceFilter) {
        self.filter = filter;
        self.refresh();
    }

    /// Plays the selected voice, or stops it when it plays already.
    fn hear(&mut self, cx: &Cx) {
        let Some(voice) = self.list.selected().cloned() else {
            return;
        };
        let was_playing = self
            .sample
            .take()
            .is_some_and(|(playing, _)| playing == voice);
        if was_playing {
            return;
        }
        let (host, telnyx) = (cx.host.clone(), self.account.telnyx.clone());
        let (agent, id) = (cx.config.agent_name.clone(), voice.clone());
        let work = async move { play_sample(&host, &telnyx, &id, &agent).await };
        let done = |screen: &mut Self, cx: &mut Cx, played: Result<()>| {
            screen.sample = None;
            if let Err(error) = played {
                cx.show_notice(error.to_string(), Tone::Error);
            }
            Step::Stay
        };
        self.sample = Some((voice, cx.start(work, done)));
    }
}

/// Whether each word starts one of the words about the voice.
fn has_words(voice: &Voice, words: &[String]) -> bool {
    let field = |field: &Option<String>| field.clone().unwrap_or_default();
    let about = [
        voice.name.clone(),
        voice.id.clone(),
        field(&voice.language),
        field(&voice.accent),
        field(&voice.gender),
    ]
    .join(" ")
    .to_lowercase();
    let parts: Vec<&str> = about
        .split(|c: char| c.is_whitespace() || matches!(c, '.' | '·' | '-'))
        .collect();
    words
        .iter()
        .all(|word| parts.iter().any(|part| part.starts_with(word)))
}

impl Screen for VoicePicker {
    fn title(&self) -> String {
        "Voice".into()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.load(cx);
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        let count = self.voices.ready()?.len();
        let shown = format!("{} of {count}", self.list.rows().len());
        Some(cx.paint.dim(&shown))
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let paint = &cx.paint;
        let loading = "Getting the voices from Telnyx…";
        if let Some(lines) = self.voices.placeholder(cx, loading, width) {
            return lines;
        }
        let mut lines = self.search.draw(paint, true, width);
        if !self.filter.is_empty() {
            lines.push(format!(
                "{}{}",
                paint.muted("Only  "),
                self.filter.describe()
            ));
        }
        lines.push(String::new());
        if self.list.rows().is_empty() {
            lines.push(paint.muted("No voices match."));
        } else {
            lines.extend(self.list.draw(paint, width));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        if let Some(hints) = self.voices.placeholder_hints() {
            return hints;
        }
        let hear = if self.sample.is_some() {
            "stop"
        } else {
            "hear it"
        };
        vec![
            ("ctrl+f", "filter"),
            ("tab", hear),
            ("enter", "use it"),
            ("esc", "back"),
        ]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if matches!(self.voices, Load::Failed(_)) {
            if cx.keys.is_confirm(input) {
                self.voices = Load::Loading;
                self.load(cx);
            }
            return Step::Stay;
        }
        let Some(voices) = self.voices.ready() else {
            return Step::Stay;
        };
        if pressed(input, "tab") {
            self.hear(cx);
            return Step::Stay;
        }
        if pressed(input, "ctrl+f") {
            let picker = cx.current();
            let done = move |filter: VoiceFilter| {
                Step::answer(picker, move |picker: &mut Self, _| {
                    picker.set_filter(filter)
                })
            };
            let filter = self.filter.clone();
            return Step::push(VoiceFilterScreen::new(voices.clone(), filter, done));
        }
        match self.list.key(input, &cx.keys) {
            Some(ListEvent::Moved) => {}
            Some(ListEvent::Selected) => {
                if let Some(voice) = self.list.selected() {
                    return (self.choose)(voice.clone());
                }
            }
            None => {
                if self.search.key(input) {
                    self.refresh();
                    self.list.select_first();
                }
            }
        }
        Step::Stay
    }
}
