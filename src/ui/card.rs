//! The rounded card around every screen, and the small marks inside it.

use pi_ext_sdk::style::{fit, truncate, visible_width};

use super::paint::{Paint, Tone};
use super::text::pad;

pub const MAX_CARD_WIDTH: usize = 92;
const MIN_CARD_WIDTH: usize = 12;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// A key and what it does.
pub type Hint = (&'static str, &'static str);

#[derive(Default)]
pub struct Card {
    pub title: String,
    /// Right side of the top border, such as a status.
    pub right: Option<String>,
    pub body: Vec<String>,
    pub hints: Vec<Hint>,
}

/// The columns inside a card on a terminal of `width` columns.
pub fn inner_width(width: usize) -> usize {
    width.min(MAX_CARD_WIDTH).saturating_sub(4).max(8)
}

impl Card {
    /// Never wider than `width` columns.
    pub fn draw(&self, paint: &Paint, width: usize) -> Vec<String> {
        let total = width.min(MAX_CARD_WIDTH);
        if total < MIN_CARD_WIDTH {
            let width = width.max(1);
            return self.body.iter().map(|line| truncate(line, width)).collect();
        }
        let inner = total - 4;
        let edge = |text: &str| paint.tone(Tone::BorderAccent, text);
        let mut lines = vec![self.top(paint, total)];
        for line in &self.body {
            lines.push(format!("{} {} {}", edge("│"), fit(line, inner), edge("│")));
        }
        let hints = truncate(&self.hint_bar(paint, inner - 2), inner - 2);
        lines.push(if hints.is_empty() {
            edge(&format!("╰{}╯", "─".repeat(total - 2)))
        } else {
            let fill = "─".repeat((total - 5).saturating_sub(visible_width(&hints)));
            format!("{}{hints}{}", edge("╰─ "), edge(&format!(" {fill}╯")))
        });
        lines
    }

    /// The hints that fit. The last one is the way out, so the ones before it go first.
    fn hint_bar(&self, paint: &Paint, width: usize) -> String {
        let mut hints: Vec<String> = self
            .hints
            .iter()
            .map(|(key, label)| format!("{} {}", paint.accent(key), paint.dim(label)))
            .collect();
        let mut bar = hints.join(&paint.dim(" · "));
        while hints.len() > 1 && visible_width(&bar) > width {
            hints.remove(hints.len() - 2);
            bar = hints.join(&paint.dim(" · "));
        }
        bar
    }

    fn top(&self, paint: &Paint, total: usize) -> String {
        let edge = |text: &str| paint.tone(Tone::BorderAccent, text);
        let inner = total - 4;
        let title = truncate(&paint.bold(&paint.accent(&self.title)), inner - 2);
        let room = inner.saturating_sub(visible_width(&title) + 4);
        let right = match &self.right {
            Some(right) if room >= 3 => format!(" {} ", truncate(right, room)),
            _ => String::new(),
        };
        let taken = visible_width(&title) + visible_width(&right);
        let fill = "─".repeat((total - 6).saturating_sub(taken));
        format!(
            "{}{title}{}{right}{}",
            edge("╭─ "),
            edge(&format!(" {fill}")),
            edge("─╮")
        )
    }
}

pub fn ok(paint: &Paint) -> String {
    paint.success("✓")
}

pub fn bad(paint: &Paint) -> String {
    paint.error("✕")
}

pub fn spinner(paint: &Paint, tick: usize) -> String {
    paint.accent(SPINNER[tick % SPINNER.len()])
}

/// A moving bar graph that reads as a live voice line.
pub fn waveform(paint: &Paint, tick: usize, bars: usize) -> String {
    let tick = tick as f64;
    let text: String = (0..bars)
        .map(|bar| {
            let bar = bar as f64;
            let wave = (tick * 0.6 + bar * 0.9).sin() + (tick * 0.37 + bar * 1.7).sin();
            let level = (wave / 2.0 + 1.0) / 2.0 * (BARS.len() - 1) as f64;
            BARS[(level.round() as usize).min(BARS.len() - 1)]
        })
        .collect();
    paint.success(&text)
}

/// Filled and empty dots, such as ●●●○○.
pub fn steps(paint: &Paint, current: usize, total: usize) -> String {
    let left = "○".repeat(total.saturating_sub(current));
    format!("{}{}", paint.accent(&"●".repeat(current)), paint.dim(&left))
}

/// A mark, a label column, then the value.
pub fn labelled(paint: &Paint, mark: &str, label: &str, value: &str) -> String {
    format!("{mark} {} {value}", pad(&paint.muted(label), 14))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pi_ext_sdk::style::strip;

    fn text(lines: &[String]) -> String {
        let lines: Vec<String> = lines.iter().map(|line| strip(line)).collect();
        lines.join("\n")
    }

    #[test]
    fn draws_every_line_at_exactly_the_card_width() {
        let card = Card {
            title: "pi-telnyx · Connect Telnyx".into(),
            right: Some("●●○○○ 2/5".into()),
            body: vec![
                "short".into(),
                "a line that is much longer than the narrow cards can show in one row".into(),
            ],
            hints: vec![("enter", "check key"), ("esc", "back")],
        };
        for width in [24, 40, 80, 92, 140] {
            for line in card.draw(&Paint::default(), width) {
                assert_eq!(
                    visible_width(&line),
                    width.min(92),
                    "width {width}: {line:?}"
                );
            }
        }
    }

    #[test]
    fn frames_the_title_body_and_hints() {
        let card = Card {
            title: "Setup".into(),
            right: Some("1/5".into()),
            body: vec!["Hello".into()],
            hints: vec![("enter", "go"), ("esc", "back")],
        };
        let output = text(&card.draw(&Paint::default(), 40));
        let lines: Vec<&str> = output.lines().collect();
        assert!(lines[0].starts_with("╭─ Setup ─") && lines[0].ends_with("─ 1/5 ─╮"));
        assert!(lines[1].starts_with("│ Hello ") && lines[1].ends_with(" │"));
        assert!(lines[2].starts_with("╰─ enter go · esc back ─") && lines[2].ends_with("─╯"));
    }

    #[test]
    fn a_narrow_card_keeps_the_way_out() {
        let card = Card {
            hints: vec![("↑↓", "move"), ("←→", "change"), ("esc", "back")],
            ..Card::default()
        };
        let output = text(&card.draw(&Paint::default(), 32));
        assert!(output.contains("╰─ ↑↓ move · esc back ─"), "{output}");
    }

    #[test]
    fn falls_back_to_plain_lines_without_room_for_a_frame() {
        let card = Card {
            body: vec!["abcdefghij".into()],
            ..Card::default()
        };
        assert_eq!(card.draw(&Paint::default(), 8), ["abcdefg…"]);
    }

    #[test]
    fn draws_steps_and_a_moving_waveform() {
        let paint = Paint::default();
        assert_eq!(steps(&paint, 2, 5), "●●○○○");
        assert_eq!(visible_width(&waveform(&paint, 7, 10)), 10);
        assert_ne!(waveform(&paint, 1, 8), waveform(&paint, 2, 8));
    }
}
