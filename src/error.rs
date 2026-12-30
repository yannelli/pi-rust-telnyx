//! One error type: a sentence for the user or the agent, and what caused it.

use std::fmt;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// The network failed or the request timed out.
    Unreachable,
    /// The server answered with this HTTP status.
    Status(u16),
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    message: String,
    cause: Cause,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self::with_cause(message, Cause::Other)
    }

    pub fn unreachable(message: impl Into<String>) -> Self {
        Self::with_cause(message, Cause::Unreachable)
    }

    pub fn status(message: impl Into<String>, status: u16) -> Self {
        Self::with_cause(message, Cause::Status(status))
    }

    fn with_cause(message: impl Into<String>, cause: Cause) -> Self {
        Self {
            message: message.into(),
            cause,
        }
    }

    /// Without `secret`, in case the server repeated it.
    pub fn hiding(mut self, secret: &str) -> Self {
        if !secret.is_empty() {
            self.message = self.message.replace(secret, "[hidden]");
        }
        self
    }

    /// The message with a period, for text that goes on after it.
    pub fn sentence(&self) -> String {
        let end = if self.message.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        format!("{}{end}", self.message)
    }

    /// Telnyx refused the request itself. The key and the network are fine.
    pub fn is_refusal(&self) -> bool {
        matches!(self.cause, Cause::Status(400..=499)) && self.cause != Cause::Status(401)
    }

    /// Telnyx found a value it does not take.
    pub fn is_invalid_value(&self) -> bool {
        matches!(self.cause, Cause::Status(400 | 422))
    }

    pub fn is_rejected_key(&self) -> bool {
        matches!(self.cause, Cause::Status(401 | 403))
    }

    pub fn is_not_found(&self) -> bool {
        self.cause == Cause::Status(404)
    }

    /// Telnyx answers 404 or 422 for a call it does not know, yet or any more.
    pub fn is_unknown_call(&self) -> bool {
        matches!(self.cause, Cause::Status(404 | 422))
    }

    /// Worth another try: no answer, a rate limit, or a server failure.
    pub fn is_transient(&self) -> bool {
        match self.cause {
            Cause::Unreachable => true,
            Cause::Status(status) => status == 408 || status == 429 || status >= 500,
            Cause::Other => false,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<pi_ext_sdk::Error> for Error {
    fn from(error: pi_ext_sdk::Error) -> Self {
        Self::new(error.message())
    }
}
