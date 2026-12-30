//! Placing a call and following it until it ends.

mod ask;
mod brief;
mod conversations;
mod details;
mod dial;
mod event;
mod line;
mod lines;
mod live;
mod record;
mod report;
mod stop;
mod watch;

pub use ask::Ask;
pub use brief::{CallBrief, GreetingNotices, recording_notice};
pub use conversations::Claims;
pub use details::CallDetails;
pub use dial::{Placed, Ready, dial, explain_failure, missing_setup};
pub use event::LineEvent;
pub use line::Line;
pub use lines::{Audience, Lines, NewLine};
pub use live::{LiveCall, LiveCalls};
pub use record::{CallRecord, Outcome, Phase, Progress, Speaker, TranscriptLine};
pub use report::{clock, progress_line, summary_line};
pub use stop::{Stop, StopSignal};
pub use watch::{Followed, Timings, Watch};

/// The stored assistant's instructions and greeting are exactly these two variables.
pub const INSTRUCTIONS_VARIABLE: &str = "call_instructions";
pub const GREETING_VARIABLE: &str = "call_greeting";
