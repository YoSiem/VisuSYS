//! `visusys-cli` — the headless face of VisuSYS.
//!
//! See `docs/cli.md` for the command reference, worked examples and the
//! live verification checklist.

#![deny(unsafe_code)]

mod cli;
mod cmd;
mod console;
mod ctx;
mod errors;
mod input;
mod logging;
mod output;
mod values;
mod view;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let code = run();
    ExitCode::from(code)
}

fn run() -> u8 {
    let _console = console::Utf8Console::enable();
    let cli = match cli::Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return if e.use_stderr() { 2 } else { 0 };
        }
    };
    output::init_color(cli.global.color);
    if let Err(e) = logging::init(&cli.global) {
        anstream::eprintln!("warning: logging not available: {e:#}");
    }
    let ctx = ctx::Ctx::new(&cli.global);
    if std::env::args().any(|a| a == "--seed" || a.starts_with("--seed=")) {
        ctx.out.warn(
            "--seed: deterministic identities: for tests only, do not import into a real project \
             (files made with the same seed share GUIDs and break the CODESYS build)",
        );
    }
    tracing::debug!(args = ?std::env::args().collect::<Vec<_>>(), "start");
    match cmd::run(&ctx, cli.command) {
        Ok(()) => 0,
        Err(e) => {
            tracing::debug!(error = %format!("{e:#}"), "failed");
            errors::report(&ctx.out, &e);
            errors::exit_code(&e)
        }
    }
}
