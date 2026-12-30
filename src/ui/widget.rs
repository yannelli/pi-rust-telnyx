//! The calls in progress, above the editor in the TUI and in the status line of RPC clients.

use std::sync::Arc;
use std::time::Duration;

use pi_ext_sdk::style::{truncate, visible_width};
use pi_ext_sdk::{Host, Placement, SurfaceEvent};
use serde_json::json;
use tokio::time::{Instant, sleep_until};

use super::card::{spinner, waveform};
use super::paint::Paint;
use super::text::single_line;
use super::{Look, is_tui};
use crate::call::{LiveCall, LiveCalls, Phase, Speaker, clock};

const KEY: &str = "telnyx-live";
const SURFACE: &str = "widget:telnyx-live";
const FRAME: Duration = Duration::from_millis(160);
const SECOND: Duration = Duration::from_secs(1);
/// How often the clock in the status line of an RPC client moves.
const STATUS_EVERY: Duration = Duration::from_millis(2_500);
const MIN_QUOTE_WIDTH: usize = 12;
const WAVE_BARS: usize = 10;

/// Shows the live calls for as long as the session runs. It sleeps while there are none.
pub async fn show_live_calls(host: Host, look: Arc<Look>, calls: LiveCalls, still: bool) {
    if !host.has_ui() {
        return;
    }
    let mut waiting = calls.subscribe();
    while waiting.wait_for(|calls| !calls.is_empty()).await.is_ok() {
        if is_tui(&host) {
            draw_widget(&host, &look, &calls, still).await;
        } else {
            show_status(&host, &calls).await;
        }
    }
}

/// Draws until the last call ends, then removes the widget.
async fn draw_widget(host: &Host, look: &Look, calls: &LiveCalls, still: bool) {
    let mut changes = calls.subscribe();
    let mut paints = look.paints(host).await;
    let mut resizes = host.surface_events();
    let started = Instant::now();
    let mut shown: Option<Vec<String>> = None;
    loop {
        let live = changes.borrow_and_update().clone();
        if live.is_empty() {
            let _ = host.clear_widget(KEY).await;
            return;
        }
        let animated = !still && live.iter().any(|call| call.phase != Phase::Ended);
        let tick = if animated {
            (started.elapsed().as_millis() / FRAME.as_millis()) as usize
        } else {
            0
        };
        let lines = live_lines(&paints.borrow_and_update(), &live, tick, width(host));
        match &shown {
            None => {
                let _ = host.set_widget(KEY, &lines, Placement::AboveEditor).await;
            }
            Some(before) if *before != lines => {
                let _ = host.notify("ui.update", json!({ "surface": SURFACE, "lines": lines }));
            }
            Some(_) => {}
        }
        shown = Some(lines);

        let pause = if animated { FRAME } else { SECOND };
        let next_frame = Instant::now() + pause;
        loop {
            tokio::select! {
                _ = changes.changed() => break,
                Ok(()) = paints.changed() => break,
                Some(event) = resizes.recv() => {
                    if matches!(&event, SurfaceEvent::Resize { surface, .. } if surface == SURFACE) {
                        break;
                    }
                }
                () = sleep_until(next_frame) => break,
            }
        }
    }
}

fn width(host: &Host) -> usize {
    let terminal = || host.snapshot().and_then(|s| s.terminal_width);
    host.surface_width(SURFACE)
        .filter(|width| *width > 0)
        .or_else(|| terminal().map(|width| width as usize))
        .unwrap_or(80)
}

async fn show_status(host: &Host, calls: &LiveCalls) {
    let mut changes = calls.subscribe();
    let mut shown = String::new();
    loop {
        let live = changes.borrow_and_update().clone();
        if live.is_empty() {
            let _ = host.set_status(KEY, None).await;
            return;
        }
        let status = live_status(&live);
        if status != shown {
            let _ = host.set_status(KEY, Some(&status)).await;
            shown = status;
        }
        tokio::select! {
            _ = changes.changed() => {}
            () = tokio::time::sleep(STATUS_EVERY) => {}
        }
    }
}

fn live_status(calls: &[LiveCall]) -> String {
    let calls: Vec<String> = calls
        .iter()
        .map(|call| {
            let state = match call.phase {
                Phase::Dialing => "Calling",
                Phase::Connected => "● Live",
                Phase::Ended => "Wrapping up",
            };
            format!("{state} {} {}", elapsed(call), call.who)
        })
        .collect();
    calls.join(" · ")
}

pub fn elapsed(call: &LiveCall) -> String {
    clock(call.started.elapsed().as_secs())
}

/// Two lines per call: the state, the clock, who and why; then the last thing said and how to stop
/// it.
fn live_lines(paint: &Paint, calls: &[LiveCall], tick: usize, width: usize) -> Vec<String> {
    calls
        .iter()
        .flat_map(|call| {
            [
                state_line(paint, call, tick, width),
                said_line(paint, call, width),
            ]
        })
        .collect()
}

fn state_line(paint: &Paint, call: &LiveCall, tick: usize, width: usize) -> String {
    let state = match call.phase {
        Phase::Connected => {
            format!(
                "{} {}",
                paint.success("●"),
                paint.bold(&paint.success("LIVE"))
            )
        }
        Phase::Dialing => {
            let calling = paint.bold(&paint.accent("CALLING"));
            format!("{} {calling}", spinner(paint, tick))
        }
        Phase::Ended => paint.muted("■ WRAPPING UP"),
    };
    let left = format!(
        "{state} {}  {} {}",
        paint.dim(&elapsed(call)),
        paint.bold(&single_line(&call.who)),
        paint.muted(&format!("· {}", single_line(&call.purpose)))
    );
    let wave = if call.phase == Phase::Connected {
        waveform(paint, tick, WAVE_BARS)
    } else {
        paint.dim(&"·".repeat(WAVE_BARS))
    };
    spread(&left, &wave, width)
}

fn said_line(paint: &Paint, call: &LiveCall, width: usize) -> String {
    let said = match (&call.last_line, call.phase) {
        (Some(line), _) => {
            let speaker = match line.speaker {
                Speaker::Callee => "they said",
                Speaker::Agent => "agent said",
            };
            let quote = format!("\"{}\"", single_line(&line.text));
            format!("  {} {}", paint.muted(speaker), paint.italic(&quote))
        }
        (None, Phase::Dialing) => paint.dim("  ringing…"),
        (None, _) => paint.dim("  listening…"),
    };
    let stop = paint.dim(if call.background {
        "/telnyx hangup"
    } else {
        "esc hangs up"
    });
    // A long quote is cut before the stop hint is, so the way to hang up always shows.
    let room = width.saturating_sub(visible_width(&stop) + 2);
    if room >= MIN_QUOTE_WIDTH {
        spread(&truncate(&said, room), &stop, width)
    } else {
        spread(&said, &stop, width)
    }
}

/// `right` flush with the right edge when both fit, else `left` alone.
fn spread(left: &str, right: &str, width: usize) -> String {
    let taken = visible_width(left) + visible_width(right);
    match width.checked_sub(taken) {
        Some(gap) if gap >= 2 => format!("{left}{}{right}", " ".repeat(gap)),
        _ => truncate(left, width),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::TranscriptLine;
    use pi_ext_sdk::style::strip;

    fn call(speaker: Speaker, text: &str) -> LiveCall {
        LiveCall {
            call_id: "c1".into(),
            who: "Ada".into(),
            purpose: "the Friday release".into(),
            started: Instant::now() - Duration::from_secs(72),
            phase: Phase::Connected,
            last_line: Some(TranscriptLine {
                speaker,
                text: text.into(),
                at: None,
            }),
            background: false,
        }
    }

    fn draw(call: &LiveCall, width: usize) -> Vec<String> {
        let lines = live_lines(&Paint::default(), std::slice::from_ref(call), 3, width);
        assert!(lines.iter().all(|line| visible_width(line) <= width));
        lines.iter().map(|line| strip(line)).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn draws_a_live_line_and_a_stop_hint_that_fit_the_width() {
        tokio::time::advance(Duration::from_secs(100)).await;
        let mut live = call(Speaker::Callee, "Yes, ship it.");
        for width in [30, 60] {
            draw(&live, width);
        }
        let lines = draw(&live, 100);
        assert!(lines[0].starts_with("● LIVE 1:12  Ada · the Friday release "));
        assert!(lines[1].starts_with("  they said \"Yes, ship it.\" "));
        assert!(lines[1].ends_with(" esc hangs up"));
        let status = |call: &LiveCall| live_status(std::slice::from_ref(call));
        assert_eq!(status(&live), "● Live 1:12 Ada");
        let ended = LiveCall {
            phase: Phase::Ended,
            ..live.clone()
        };
        assert_eq!(status(&ended), "Wrapping up 1:12 Ada");
        live.background = true;
        assert!(draw(&live, 100)[1].ends_with(" /telnyx hangup"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_quote_keeps_the_stop_hint() {
        tokio::time::advance(Duration::from_secs(100)).await;
        let mut live = call(Speaker::Agent, &"word ".repeat(60));
        live.background = true;
        for width in [40, 100] {
            let quote = &draw(&live, width)[1];
            assert!(quote.ends_with("…  /telnyx hangup"), "{quote}");
        }
    }
}
