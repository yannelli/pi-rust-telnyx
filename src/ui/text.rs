//! Fitting text into terminal rows.

use pi_ext_sdk::style::{char_width, visible_width};

/// Text for one row: runs of newlines, tabs, and escape characters become a space.
pub fn single_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars() {
        if c.is_control() {
            if !in_run {
                out.push(' ');
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// Wraps plain text at words, without its control characters. Style the lines after wrapping.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let words = paragraph.split(|c: char| c.is_whitespace() || c.is_control());
        for word in words.filter(|word| !word.is_empty()) {
            if !line.is_empty() && visible_width(&line) + 1 + visible_width(word) > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines
}

/// Wraps plain text after a mark such as `1. `, and styles each line. Later lines start under the
/// text.
pub fn wrap_after(
    mark: &str,
    text: &str,
    width: usize,
    style: impl Fn(&str) -> String,
) -> Vec<String> {
    let indent = visible_width(mark);
    let blank = " ".repeat(indent);
    wrap(text, width.saturating_sub(indent).max(1))
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let start = if index == 0 { mark } else { &blank };
            format!("{start}{}", style(line))
        })
        .collect()
}

pub fn pad(text: &str, width: usize) -> String {
    let gap = width.saturating_sub(visible_width(text));
    format!("{text}{}", " ".repeat(gap))
}

/// An OSC 8 link. Terminals without it show the text alone.
pub fn link(text: &str, url: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\")
}

/// Wraps styled text at words, and long words at the edge. Styles go on in the next line.
pub fn wrap_styled(text: &str, width: usize) -> Vec<String> {
    text.split('\n')
        .flat_map(|line| wrap_styled_line(line, width.max(1)))
        .collect()
}

fn wrap_styled_line(text: &str, width: usize) -> Vec<String> {
    let mut wrapped = Wrapped {
        width,
        ..Wrapped::default()
    };
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if first == '\x1b' {
            let end = rest.find('m').map_or(rest.len(), |at| at + 1);
            wrapped.style(&rest[..end]);
            rest = &rest[end..];
        } else {
            wrapped.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    wrapped.finish()
}

#[derive(Default)]
struct Wrapped {
    width: usize,
    lines: Vec<String>,
    line: String,
    used: usize,
    /// The text after the last space of the line, which moves on when it does not fit.
    word_start: Option<(usize, usize)>,
    /// The sequences in force where the current word starts, and now.
    word_styles: String,
    styles: String,
}

impl Wrapped {
    fn style(&mut self, sequence: &str) {
        self.line.push_str(sequence);
        self.styles.push_str(sequence);
    }

    fn push(&mut self, c: char) {
        let columns = char_width(c);
        if self.used + columns > self.width {
            if c == ' ' {
                self.break_line();
                return;
            }
            self.carry_word();
        }
        if c == ' ' && self.used == 0 && !self.lines.is_empty() {
            return;
        }
        self.line.push(c);
        self.used += columns;
        if c == ' ' {
            self.word_start = Some((self.line.len(), self.used));
            self.word_styles = self.styles.clone();
        }
    }

    /// Moves the unfinished word to the next line, or splits it when it fills the line.
    fn carry_word(&mut self) {
        let Some((start, columns)) = self.word_start.take() else {
            self.break_line();
            return;
        };
        let word = self.line.split_off(start);
        let used = self.used - columns;
        let after = std::mem::replace(&mut self.styles, self.word_styles.clone());
        self.break_line();
        self.line.push_str(&word);
        self.used = used;
        self.styles = after;
    }

    fn break_line(&mut self) {
        let styled = !self.styles.is_empty();
        let mut line = std::mem::take(&mut self.line);
        line.truncate(line.trim_end_matches(' ').len());
        if styled {
            line.push_str("\x1b[0m");
        }
        self.lines.push(line);
        self.line.push_str(&self.styles);
        self.used = 0;
        self.word_start = None;
    }

    fn finish(mut self) -> Vec<String> {
        self.lines.push(self.line);
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pi_ext_sdk::style::{bold, strip};

    #[test]
    fn wraps_words_to_the_width() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("a\n\nb", 10), ["a", "", "b"]);
        assert_eq!(wrap("a\x1b[2Kb\tc", 10), ["a [2Kb c"]);
    }

    #[test]
    fn wraps_under_the_text_after_a_mark() {
        assert_eq!(
            wrap_after("1. ", "one two three", 10, bold),
            [
                format!("1. {}", bold("one two")),
                format!("   {}", bold("three"))
            ]
        );
    }

    #[test]
    fn control_characters_become_one_space() {
        assert_eq!(
            single_line("Line one\r\nline\ttwo\x1b"),
            "Line one line two "
        );
    }

    #[test]
    fn styled_text_wraps_at_words_and_keeps_its_style() {
        let lines = wrap_styled(&format!("{} plain words", bold("bold text here")), 9);
        let plain: Vec<String> = lines.iter().map(|line| strip(line)).collect();
        assert_eq!(plain, ["bold text", "here", "plain", "words"]);
        assert!(lines[1].starts_with("\x1b[1m"), "{lines:?}");
        assert!(lines.iter().all(|line| visible_width(line) <= 9));
    }

    #[test]
    fn long_words_split_at_the_edge() {
        assert_eq!(wrap_styled("abcdefgh ij", 3), ["abc", "def", "gh", "ij"]);
        assert_eq!(wrap_styled("", 3), [""]);
        assert_eq!(wrap_styled("ab cd", 2), ["ab", "cd"]);
    }
}
