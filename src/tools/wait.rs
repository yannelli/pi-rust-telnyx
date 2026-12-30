use std::sync::Arc;

use pi_ext_sdk::{Result, ToolCtx, ToolResult};
use tokio::sync::watch;

use crate::app::App;
use crate::call::{CallDetails, Line, LineEvent, Progress, progress_line};
use crate::error::Error;

/// Waits for the call's next question or its end, and shows its progress. Cancelling the tool hangs
/// up, and then reports how the call ended.
pub async fn wait_on_line(app: &App, line: &Arc<Line>, ctx: &ToolCtx) -> Result<ToolResult> {
    let mut progress = line.progress();
    progress.mark_changed();
    let next = line.next();
    tokio::pin!(next);
    let mut hanging_up = false;
    let event = loop {
        tokio::select! {
            biased;
            event = &mut next => break event,
            () = ctx.cancelled(), if !hanging_up => {
                hanging_up = true;
                line.hang_up();
            }
            Ok(()) = progress.changed() => show(line, &mut progress, ctx),
        }
    };
    if !matches!(event, LineEvent::Question(_)) {
        app.lines.close(line);
    }
    let text = line.describe(&event);
    if matches!(event, LineEvent::Failed(_)) {
        return Err(Error::new(text).into());
    }
    Ok(ToolResult::text(text).details(line.details(&event)))
}

fn show(line: &Line, progress: &mut watch::Receiver<Progress>, ctx: &ToolCtx) {
    let progress = progress.borrow_and_update().clone();
    let text = progress_line(&progress);
    let details = CallDetails {
        phase: Some(progress.phase),
        elapsed_secs: Some(progress.elapsed_secs),
        record: Some(progress.record),
        ..line.info.clone()
    };
    let _ = ctx.update(ToolResult::text(text).details(details));
}
