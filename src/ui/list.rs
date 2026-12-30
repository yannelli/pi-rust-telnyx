use pi_ext_sdk::KeyInput;
use pi_ext_sdk::style::{truncate, visible_width};

use super::keys::SelectKeys;
use super::paint::{Paint, Tone};
use super::text::{pad, single_line};

const MAX_LABEL_WIDTH: usize = 30;

/// One row of a list. `K` is what the row stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct Row<K> {
    pub key: K,
    pub label: String,
    /// Muted text after the label.
    pub detail: Option<String>,
    /// Printed above the row, where a group starts.
    pub heading: Option<String>,
    pub tag: Option<(String, Tone)>,
}

impl<K> Row<K> {
    pub fn new(key: K, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            detail: None,
            heading: None,
            tag: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn heading(mut self, heading: Option<&str>) -> Self {
        self.heading = heading.map(str::to_owned);
        self
    }

    pub fn tag(mut self, text: impl Into<String>, tone: Tone) -> Self {
        self.tag = Some((text.into(), tone));
        self
    }

    /// The dot of a row with a change that is not saved.
    pub fn changed(self, changed: bool) -> Self {
        if changed {
            self.tag("●", Tone::Warning)
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListEvent {
    Selected,
    Moved,
}

/// A keyboard list with a cursor, a label column, and scroll markers.
#[derive(Debug, Clone)]
pub struct ListView<K> {
    rows: Vec<Row<K>>,
    index: usize,
    max_visible: usize,
}

impl<K: PartialEq> ListView<K> {
    pub fn new(max_visible: usize) -> Self {
        Self {
            rows: Vec::new(),
            index: 0,
            max_visible,
        }
    }

    pub fn rows(&self) -> &[Row<K>] {
        &self.rows
    }

    pub fn selected(&self) -> Option<&K> {
        self.rows.get(self.index).map(|row| &row.key)
    }

    /// Moves the cursor to a row, when there is such a row.
    pub fn select(&mut self, key: &K) -> bool {
        let found = self.rows.iter().position(|row| row.key == *key);
        self.index = found.unwrap_or(self.index);
        found.is_some()
    }

    pub fn select_first(&mut self) {
        self.index = 0;
    }

    /// Replaces the rows. The cursor stays on its row, and goes to `fallback` when that row is gone,
    /// so it never ends up on another action.
    pub fn set_rows(&mut self, rows: Vec<Row<K>>, fallback: Option<&K>) {
        let before = std::mem::replace(&mut self.rows, rows);
        let kept = before
            .get(self.index)
            .is_some_and(|row| self.select(&row.key));
        if !kept && !fallback.is_some_and(|key| self.select(key)) {
            self.index = self.index.min(self.rows.len().saturating_sub(1));
        }
    }

    pub fn key(&mut self, input: &KeyInput, keys: &SelectKeys) -> Option<ListEvent> {
        let count = self.rows.len();
        if count == 0 {
            return None;
        }
        if keys.is_up(input) {
            self.index = (self.index + count - 1) % count;
            Some(ListEvent::Moved)
        } else if keys.is_down(input) {
            self.index = (self.index + 1) % count;
            Some(ListEvent::Moved)
        } else {
            keys.is_confirm(input).then_some(ListEvent::Selected)
        }
    }

    pub fn draw(&self, paint: &Paint, width: usize) -> Vec<String> {
        let count = self.rows.len();
        let start = self
            .index
            .saturating_sub(self.max_visible / 2)
            .min(count.saturating_sub(self.max_visible));
        let end = count.min(start + self.max_visible);
        let labels = self
            .rows
            .iter()
            .map(|row| visible_width(&single_line(&row.label)));
        let label_width = labels.max().unwrap_or(0).min(MAX_LABEL_WIDTH);
        let mut lines = Vec::new();
        if start > 0 {
            lines.push(paint.dim(&format!("  ↑ {start} more")));
        }
        for (position, row) in self.rows.iter().enumerate().take(end).skip(start) {
            if let Some(heading) = &row.heading {
                if position > start {
                    lines.push(String::new());
                }
                lines.push(paint.accent(heading));
            }
            let line = row.draw(paint, position == self.index, label_width);
            lines.push(truncate(&line, width));
        }
        if end < count {
            lines.push(paint.dim(&format!("  ↓ {} more", count - end)));
        }
        lines
    }
}

impl<K> Row<K> {
    fn draw(&self, paint: &Paint, chosen: bool, label_width: usize) -> String {
        let label = single_line(&self.label);
        let mut line = if chosen {
            let label = paint.bold(&paint.tone(Tone::Text, &label));
            format!("{}{}", paint.accent("▸ "), pad(&label, label_width))
        } else {
            format!("  {}", pad(&label, label_width))
        };
        if let Some(detail) = self.detail.as_ref().filter(|detail| !detail.is_empty()) {
            line.push_str(&format!("  {}", paint.muted(&single_line(detail))));
        }
        if let Some((text, tone)) = &self.tag {
            line.push_str(&format!("  {}", paint.tone(*tone, text)));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::key;
    use pi_ext_sdk::style::strip;

    fn list(max_visible: usize) -> ListView<usize> {
        let mut list = ListView::new(max_visible);
        list.set_rows(rows(), None);
        list
    }

    fn rows() -> Vec<Row<usize>> {
        (0..12)
            .map(|index| Row::new(index, format!("Row {index}")))
            .collect()
    }

    fn text(list: &ListView<usize>, width: usize) -> String {
        let lines = list.draw(&Paint::default(), width);
        lines.iter().map(|line| strip(line) + "\n").collect()
    }

    #[test]
    fn moves_with_wrap_around_and_selects_with_enter() {
        let keys = SelectKeys::default();
        let mut list = list(5);
        assert_eq!(list.key(&key("up"), &keys), Some(ListEvent::Moved));
        assert_eq!(list.selected(), Some(&11));
        list.key(&key("down"), &keys);
        assert_eq!(list.selected(), Some(&0));
        assert_eq!(list.key(&key("enter"), &keys), Some(ListEvent::Selected));
    }

    #[test]
    fn keeps_the_selection_when_rows_change_and_scrolls_with_markers() {
        let mut list = list(5);
        list.select(&6);
        list.set_rows(rows().into_iter().rev().collect(), None);
        assert_eq!(list.selected(), Some(&6));
        let output = text(&list, 40);
        assert!(output.contains("↑ 3 more"), "{output}");
        assert!(output.contains("↓ 4 more"), "{output}");
        assert!(output.contains("▸ Row 6"), "{output}");
    }

    #[test]
    fn a_vanished_row_moves_the_cursor_to_the_fallback() {
        let mut list = ListView::new(8);
        let rows = |keys: &[&'static str]| keys.iter().map(|k| Row::new(*k, *k)).collect();
        list.set_rows(rows(&["hang up", "test", "contacts"]), None);
        list.set_rows(rows(&["test", "contacts"]), Some(&"contacts"));
        assert_eq!(list.selected(), Some(&"contacts"));
    }

    #[test]
    fn a_label_with_a_newline_stays_on_one_row() {
        let mut list = ListView::new(8);
        list.set_rows(vec![Row::new(0, "Line one\nline two").detail("x\ty")], None);
        assert_eq!(text(&list, 60).lines().count(), 1);
    }
}
