//! The tools of the pi agent.

pub mod phone_call;
pub mod phone_reply;
mod wait;

use pi_ext_sdk::{Error, schema};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub const CALL_TOOL: &str = "phone_call";
pub const REPLY_TOOL: &str = "phone_reply";

/// Checks the arguments against the tool's own schema, since they can reach a real person.
fn read_args<T: DeserializeOwned>(
    tool: &str,
    schema: &Value,
    args: Value,
) -> pi_ext_sdk::Result<T> {
    let invalid = |reason: &str| Error::invalid_params(format!("Invalid {tool} request: {reason}"));
    if let Some(problem) = schema::validate(schema, &args).first() {
        return Err(invalid(problem));
    }
    serde_json::from_value(args).map_err(|error| invalid(&error.to_string()))
}
