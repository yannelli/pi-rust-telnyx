use std::sync::Arc;

use pi_ext_sdk::KeyInput;

use super::pick::Pick;
use super::settings::Direction;
use crate::telnyx::Voice;
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};
use crate::voice::{Facet, VoiceFilter};

const ANY: &str = "any";

/// Narrows the voice list by what Telnyx says about each voice.
pub struct VoiceFilterScreen {
    voices: Arc<Vec<Voice>>,
    filter: VoiceFilter,
    done: Box<dyn Fn(VoiceFilter) -> Step + Send>,
    list: ListView<Facet>,
}

impl VoiceFilterScreen {
    pub fn new(
        voices: Arc<Vec<Voice>>,
        filter: VoiceFilter,
        done: impl Fn(VoiceFilter) -> Step + Send + 'static,
    ) -> Self {
        let mut screen = Self {
            voices,
            filter,
            done: Box::new(done),
            list: ListView::new(6),
        };
        screen.refresh();
        screen
    }

    fn refresh(&mut self) {
        let rows = Facet::ALL.map(|facet| {
            Row::new(facet, facet.label()).detail(self.filter.get(facet).unwrap_or(ANY))
        });
        self.list.set_rows(rows.into(), None);
    }

    fn set(&mut self, facet: Facet, value: Option<String>) {
        self.filter.set(facet, value);
        self.refresh();
    }

    /// Every value of the facet that the other filters leave, after "any".
    fn step(&mut self, facet: Facet, direction: Direction) {
        let mut values = vec![None];
        let choices = self.filter.choices(&self.voices, facet);
        values.extend(choices.into_iter().map(|choice| Some(choice.value)));
        let current = self.filter.get(facet);
        let at = values.iter().position(|value| value.as_deref() == current);
        let next = direction.index_after(at.unwrap_or_default(), values.len());
        self.set(facet, values.swap_remove(next));
    }

    fn picker(&self, cx: &Cx, facet: Facet) -> Pick<Option<String>> {
        let screen = cx.current();
        let current = self.filter.get(facet).map(str::to_owned);
        let mut rows = vec![Row::new(None, ANY)];
        let choices = self.filter.choices(&self.voices, facet).into_iter();
        rows.extend(choices.map(|choice| {
            Row::new(Some(choice.value.clone()), choice.value).detail(choice.count.to_string())
        }));
        let placeholder = format!("a {}", facet.label().to_lowercase());
        Pick::new(facet.label(), placeholder, move |value, _| {
            Step::answer(screen, move |screen: &mut Self, _| screen.set(facet, value))
        })
        .rows(rows)
        .current(move |value| *value == current)
    }
}

impl Screen for VoiceFilterScreen {
    fn title(&self) -> String {
        "Filter voices".into()
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        let matches = self
            .voices
            .iter()
            .filter(|voice| self.filter.matches(voice));
        let count = match matches.count() {
            1 => "1 voice".to_owned(),
            count => format!("{count} voices"),
        };
        Some(cx.paint.accent(&count))
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let mut lines = self.list.draw(&cx.paint, width);
        if self.list.selected() == Some(&Facet::Age) {
            let note = "Telnyx does not list ages. pi reads them from voice names that say one, such as Young or Elderly.";
            lines.push(String::new());
            lines.extend(cx.paint.paragraph(Tone::Muted, note, width));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        let mut hints = vec![("↑↓", "move"), ("←→", "change"), ("enter", "choose")];
        if !self.filter.is_empty() {
            hints.push(("c", "clear"));
        }
        hints.push(("esc", "show voices"));
        hints
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return (self.done)(self.filter.clone());
        }
        if pressed(input, "c") {
            self.filter.clear();
            self.refresh();
            return Step::Stay;
        }
        let Some(facet) = self.list.selected().copied() else {
            return Step::Stay;
        };
        if let Some(direction) = Direction::of(input) {
            self.step(facet, direction);
        } else if self.list.key(input, &cx.keys) == Some(ListEvent::Selected) {
            return Step::push(self.picker(cx, facet));
        }
        Step::Stay
    }
}
