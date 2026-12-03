//! Command implementations.

mod clipboard;
mod codesys;
mod convert;
#[cfg(feature = "edit")]
mod edit;
mod helpmd;
mod info;
mod inspect;
mod ipc;
mod new;
mod props;
mod render;
mod schema;
mod selftest;
mod symbols;

use crate::cli::Command;
use crate::ctx::Ctx;

pub fn run(ctx: &Ctx, cmd: Command) -> anyhow::Result<()> {
    match cmd {
        Command::Info => info::run(ctx),
        Command::Inspect(a) => inspect::run(ctx, a),
        Command::Convert(a) => convert::run(ctx, a),
        Command::Clipboard(c) => clipboard::run(ctx, c),
        Command::New(a) => new::run(ctx, a),
        Command::Templates(c) => new::templates(ctx, c),
        Command::Props(c) => props::run(ctx, c),
        Command::Schema(c) => schema::run(ctx, c),
        Command::Symbols(c) => symbols::run(ctx, c),
        Command::Render(a) => render::run(ctx, a),
        Command::Codesys(c) => codesys::run(ctx, c),
        Command::Ipc(c) => ipc::run(ctx, c),
        Command::Selftest(a) => selftest::run(ctx, a),
        Command::HelpMarkdown => helpmd::run(),
        #[cfg(feature = "edit")]
        Command::Lint(a) => edit::lint::run(ctx, a),
        #[cfg(feature = "edit")]
        Command::Generate(c) => edit::generate::run(ctx, c),
        #[cfg(feature = "edit")]
        Command::Replace(a) => edit::replace::run(ctx, a),
        #[cfg(feature = "edit")]
        Command::Arrange(a) => edit::arrange::run(ctx, a),
        #[cfg(not(feature = "edit"))]
        Command::Lint(_) | Command::Generate(_) | Command::Replace(_) | Command::Arrange(_) => {
            Err(no_edit())
        }
    }
}

#[cfg(not(feature = "edit"))]
fn no_edit() -> anyhow::Error {
    crate::errors::unavailable(
        "this build has no editing tools (cargo feature `edit`, crate visusys-edit)",
        "build visusys-cli with its default features",
    )
}

/// The binding check of `symbols check` (lint binding rules).
#[cfg(feature = "edit")]
pub fn binding_check(
    ctx: &Ctx,
    file: &std::path::Path,
    symbols: &std::path::Path,
    page: Option<&str>,
    all: bool,
) -> anyhow::Result<()> {
    edit::lint::binding_check(ctx, file, symbols, page, all)
}
