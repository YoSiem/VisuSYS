//! Error categories, exit codes and the error printer.

use std::fmt;

use serde_json::json;

use crate::output::{Out, style};

/// Exit code of an unexpected failure.
pub const EXIT_FAILURE: u8 = 1;
/// Exit code of bad input.
pub const EXIT_INPUT: u8 = 3;
/// Exit code of a check that found problems.
pub const EXIT_CHECK: u8 = 4;
/// Exit code of "not available right now".
pub const EXIT_UNAVAILABLE: u8 = 5;

/// A categorised error with an optional hint ("what to try").
#[derive(Debug)]
pub struct CliError {
    pub code: u8,
    pub message: String,
    pub hint: Option<String>,
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliError {}

fn make(code: u8, message: impl Into<String>, hint: Option<String>) -> anyhow::Error {
    anyhow::Error::new(CliError {
        code,
        message: message.into(),
        hint,
    })
}

/// Bad input (exit 3).
pub fn input(message: impl Into<String>) -> anyhow::Error {
    make(EXIT_INPUT, message, None)
}

/// Bad input with a hint (exit 3).
pub fn input_hint(message: impl Into<String>, hint: impl Into<String>) -> anyhow::Error {
    make(EXIT_INPUT, message, Some(hint.into()))
}

/// A check found problems (exit 4).
pub fn check(message: impl Into<String>) -> anyhow::Error {
    make(EXIT_CHECK, message, None)
}

/// Not available right now (exit 5).
pub fn unavailable(message: impl Into<String>, hint: impl Into<String>) -> anyhow::Error {
    make(EXIT_UNAVAILABLE, message, Some(hint.into()))
}

fn find(e: &anyhow::Error) -> Option<&CliError> {
    e.chain().find_map(|c| c.downcast_ref::<CliError>())
}

/// The exit code for an error.
pub fn exit_code(e: &anyhow::Error) -> u8 {
    find(e).map_or(EXIT_FAILURE, |c| c.code)
}

/// Prints an error: always as text on stderr, additionally as a JSON object
/// on stdout in `--json` mode unless the command already printed its JSON
/// result (checks that found problems print the report, then exit 4).
pub fn report(out: &Out, e: &anyhow::Error) {
    let causes: Vec<String> = e.chain().skip(1).map(|c| c.to_string()).collect();
    let hint = find(e).and_then(|c| c.hint.clone());
    let code = exit_code(e);
    if out.json && !crate::output::json_emitted() {
        out.json(&json!({
            "error": {
                "exit_code": code,
                "message": e.to_string(),
                "causes": causes,
                "hint": hint,
            }
        }));
    }
    anstream::eprintln!("{} {e}", style::err("error:"));
    for c in &causes {
        anstream::eprintln!("  {} {c}", style::dim("caused by:"));
    }
    if let Some(h) = hint {
        anstream::eprintln!("  {} {h}", style::warn("hint:"));
    }
}
