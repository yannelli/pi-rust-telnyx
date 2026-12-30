use std::future::Future;
use std::pin::Pin;

use pi_ext_sdk::KeyInput;

use crate::error::{Error, Result};
use crate::ui::card::Hint;
use crate::ui::field::TextField;
use crate::ui::list::{ListEvent, ListView, Row};
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};

type Rows<T> = Vec<Row<T>>;
type Loading<T> = Pin<Box<dyn Future<Output = Result<Rows<T>>> + Send>>;

/// A searchable list: type to filter, Enter to pick.
pub struct Pick<T> {
    title: String,
    search: TextField,
    list: ListView<T>,
    /// `None` while the rows load.
    rows: Option<Rows<T>>,
    error: Option<Error>,
    loading: String,
    help: Option<&'static str>,
    load: Option<Box<dyn Fn() -> Loading<T> + Send>>,
    is_current: Box<dyn Fn(&T) -> bool + Send>,
    typed: Option<Typed<T>>,
    pick: OnPick<T>,
}

type OnPick<T> = Box<dyn FnMut(T, &mut Cx) -> Step + Send>;
type TypedRow<T> = Box<dyn Fn(&str) -> Row<T> + Send>;

/// Lets the user take text that is not in the list, such as a model id that Telnyx does not list.
struct Typed<T> {
    row: TypedRow<T>,
    /// Shown in place of the rows when loading fails.
    without_rows: Box<dyn Fn(&Error) -> String + Send>,
}

impl<T: Clone + PartialEq + Send + 'static> Pick<T> {
    pub fn new(
        title: impl Into<String>,
        placeholder: impl Into<String>,
        pick: impl FnMut(T, &mut Cx) -> Step + Send + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            search: TextField::new("Search").placeholder(placeholder),
            list: ListView::new(9),
            rows: None,
            error: None,
            loading: "Loading…".into(),
            help: None,
            load: None,
            is_current: Box::new(|_| false),
            typed: None,
            pick: Box::new(pick),
        }
    }

    /// Reads the rows when the screen opens, and again after a failure.
    pub fn load<F>(
        mut self,
        notice: impl Into<String>,
        load: impl Fn() -> F + Send + 'static,
    ) -> Self
    where
        F: Future<Output = Result<Rows<T>>> + Send + 'static,
    {
        self.loading = notice.into();
        self.load = Some(Box::new(move || Box::pin(load())));
        self
    }

    pub fn rows(mut self, rows: Rows<T>) -> Self {
        self.rows = Some(rows);
        self
    }

    /// Where the cursor starts.
    pub fn current(mut self, is_current: impl Fn(&T) -> bool + Send + 'static) -> Self {
        self.is_current = Box::new(is_current);
        self
    }

    pub fn help(mut self, help: &'static str) -> Self {
        self.help = Some(help);
        self
    }

    pub fn typed(
        mut self,
        row: impl Fn(&str) -> Row<T> + Send + 'static,
        without_rows: impl Fn(&Error) -> String + Send + 'static,
    ) -> Self {
        self.typed = Some(Typed {
            row: Box::new(row),
            without_rows: Box::new(without_rows),
        });
        self
    }

    fn read(&mut self, cx: &Cx) {
        self.error = None;
        let Some(load) = &self.load else {
            return self.show();
        };
        cx.run(load(), |screen: &mut Self, _, rows| {
            match rows {
                Ok(rows) => screen.rows = Some(rows),
                Err(error) => screen.error = Some(error),
            }
            screen.show();
            Step::Stay
        });
    }

    /// Fills the list and puts the cursor on the current row.
    fn show(&mut self) {
        self.filter();
        let rows = self.list.rows().iter();
        let current = rows
            .map(|row| &row.key)
            .find(|key| (self.is_current)(key))
            .cloned();
        if let Some(current) = current {
            self.list.select(&current);
        }
    }

    fn filter(&mut self) {
        let text = self.search.text().to_owned();
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        let is_match = |row: &&Row<T>| {
            let about = format!(
                "{} {}",
                row.label,
                row.detail.as_deref().unwrap_or_default()
            );
            let about = about.to_lowercase();
            words.iter().all(|word| about.contains(word))
        };
        let rows = self.rows.iter().flatten().filter(is_match).cloned();
        let mut shown: Rows<T> = if words.is_empty() {
            rows.collect()
        } else {
            // Headings mark where a group starts in the full list.
            rows.map(|row| row.heading(None)).collect()
        };
        if let Some(typed) = &self.typed
            && !text.is_empty()
            && !shown.iter().any(|row| row.label == text)
        {
            shown.push((typed.row)(&text));
        }
        self.list.set_rows(shown, None);
        self.list.select_first();
    }

    fn is_stuck(&self) -> bool {
        self.error.is_some() && self.typed.is_none()
    }
}

impl<T: Clone + PartialEq + Send + 'static> Screen for Pick<T> {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.read(cx);
    }

    fn right(&self, cx: &Cx) -> Option<String> {
        let count = self.rows.as_ref()?.len();
        let shown = format!("{} of {count}", self.list.rows().len());
        Some(cx.paint.dim(&shown))
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let paint = &cx.paint;
        let muted = |text: &str| paint.paragraph(Tone::Muted, text, width);
        match &self.error {
            Some(error) if self.typed.is_none() => {
                return paint.paragraph(Tone::Error, &error.to_string(), width);
            }
            None if self.rows.is_none() => return muted(&self.loading),
            _ => {}
        }
        let mut lines = self.search.draw(paint, true, width);
        lines.push(String::new());
        match (&self.error, &self.typed) {
            _ if !self.list.rows().is_empty() => lines.extend(self.list.draw(paint, width)),
            (Some(error), Some(typed)) => lines.extend(muted(&(typed.without_rows)(error))),
            _ => lines.push(paint.muted("No matches.")),
        }
        if let Some(help) = self.help {
            lines.push(String::new());
            lines.extend(muted(help));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        if self.is_stuck() {
            return vec![("enter", "try again"), ("esc", "back")];
        }
        vec![("↑↓", "move"), ("enter", "use it"), ("esc", "back")]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if self.is_stuck() {
            if cx.keys.is_confirm(input) {
                self.read(cx);
            }
            return Step::Stay;
        }
        match self.list.key(input, &cx.keys) {
            Some(ListEvent::Moved) => {}
            Some(ListEvent::Selected) => {
                if let Some(picked) = self.list.selected().cloned() {
                    return (self.pick)(picked, cx);
                }
            }
            None => {
                if self.search.key(input) {
                    self.filter();
                }
            }
        }
        Step::Stay
    }
}
