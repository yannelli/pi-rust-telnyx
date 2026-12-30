use std::process::ExitCode;

use pi_rust_telnyx::{Environment, extension};

fn main() -> ExitCode {
    extension(Environment::from_process()).run()
}
