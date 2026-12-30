//! Phone calls for pi-rust through Telnyx: the `phone_call` and `phone_reply` tools and `/telnyx`.

mod account;
mod app;
mod assistant;
mod call;
mod command;
mod config;
mod cost;
#[cfg(test)]
mod describe;
mod error;
mod history;
mod incoming;
mod json;
mod models;
mod phone;
mod setup;
mod telnyx;
#[cfg(test)]
mod tests;
mod time;
mod tools;
mod ui;
mod voice;

use std::sync::Arc;

use pi_ext_sdk::{EventCtx, Extension};
use serde_json::Value;

use app::App;
pub use app::Environment;
use tools::{CALL_TOOL, REPLY_TOOL, phone_call};

/// The type of the messages about calls that no tool waits for.
const MESSAGE_TYPE: &str = "telnyx-call";

pub fn extension(environment: Environment) -> Extension {
    let app = Arc::new(App::new(environment));
    let extension = register_tools(Extension::new("telnyx"), &app);
    let extension = register_command(extension, &app);
    register_events(extension, &app).description(include_str!("../describe.json"))
}

fn register_tools(extension: Extension, app: &Arc<App>) -> Extension {
    let call = app.clone();
    let mut extension = extension.tool(phone_call::spec(), move |args: Value, ctx| {
        phone_call::run(call.clone(), args, ctx)
    });
    for tool in [CALL_TOOL, REPLY_TOOL] {
        let app = app.clone();
        extension = extension.render_tool_result(tool, move |request, host| {
            let app = app.clone();
            async move { Ok(Some(ui::draw_result(&app.look, &host, request).await)) }
        });
    }
    let (call, reply, message) = (app.clone(), app.clone(), app.clone());
    extension
        .render_tool_call(CALL_TOOL, move |request, host| {
            let app = call.clone();
            async move { Ok(Some(ui::draw_call(&app.look, &host, request).await)) }
        })
        .render_tool_call(REPLY_TOOL, move |request, host| {
            let app = reply.clone();
            async move { Ok(Some(ui::draw_reply(&app.look, &host, request).await)) }
        })
        .message_renderer(MESSAGE_TYPE, move |request, host| {
            let app = message.clone();
            async move { Ok(Some(ui::draw_message(&app.look, &host, request).await)) }
        })
}

fn register_command(extension: Extension, app: &Arc<App>) -> Extension {
    let app = app.clone();
    extension
        .command(command::NAME, command::DESCRIPTION, move |args, ctx| {
            command::run(app.clone(), args, ctx)
        })
        .completions(command::NAME, |prefix, _host| async move {
            Ok(command::complete(&prefix))
        })
}

fn register_events(extension: Extension, app: &Arc<App>) -> Extension {
    let (start, end, turn, stop, theme) = (
        app.clone(),
        app.clone(),
        app.clone(),
        app.clone(),
        app.clone(),
    );
    extension
        .on("session_start", move |event: EventCtx| {
            let app = start.clone();
            async move {
                app.start_session(event.host()).await;
                Ok(())
            }
        })
        .on("session_shutdown", move |event: EventCtx| {
            let app = end.clone();
            async move {
                app.end_session(event.host());
                Ok(())
            }
        })
        // pi sends this one only once there was a call.
        .on_later("agent_end", move |event: EventCtx| {
            let app = turn.clone();
            async move {
                app.lines.release(was_aborted(event.event()));
                Ok(())
            }
        })
        .on_shutdown(move |_host| {
            let app = stop.clone();
            async move {
                app.lines.finish_hangups().await;
                Ok(())
            }
        })
        .on_theme_change(move |new, _host| {
            let app = theme.clone();
            async move {
                app.look.set_theme(new);
                Ok(())
            }
        })
}

/// Whether the user stopped the run that ended.
fn was_aborted(event: &Value) -> bool {
    if let Some(aborted) = event.get("aborted").and_then(Value::as_bool) {
        return aborted;
    }
    let messages = event.get("messages").and_then(Value::as_array);
    messages
        .and_then(|messages| messages.last())
        .is_some_and(|last| {
            last.get("role").is_some_and(|role| role == "assistant")
                && last
                    .get("stopReason")
                    .is_some_and(|reason| reason == "aborted")
        })
}
