//! # visusys-app
//!
//! The VisuSYS desktop application (`visusys.exe`): an egui/eframe shell in
//! the approved "CODESYS, modernised" design around the `visusys-model`
//! document, the GDI+ page renderer (`visusys-render`), the editing tools
//! (`visusys-edit`) and the Windows integration (`visusys-platform`).
//!
//! The library part exists so the UI can be hosted headlessly by
//! `egui_kittest` (`AppState::ui`); `main.rs` adds the window, single
//! instance, IPC, logging and the panic hook. See `docs/app-architecture.md`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod app;
pub mod binding;
pub mod canvas;
pub mod checks;
pub mod clip;
pub mod commands;
pub mod demo;
pub mod dialogs;
pub mod docio;
pub mod edit;
mod exec;
pub mod expr_edit;
pub mod icons;
pub mod images;
pub mod messages;
pub mod panels;
pub mod project;
pub mod recovery;
pub mod settings;
pub mod shell;
pub mod startup;
pub mod symbols;
pub mod theme;
pub mod tools;

pub use app::{AppState, StartOptions};
pub use exec::REPO;
