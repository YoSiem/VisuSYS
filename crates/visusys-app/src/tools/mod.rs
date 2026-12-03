//! Tool windows (modeless dialogs) built on `visusys-edit` and the
//! platform layer. Each module owns its window state and exposes
//! `open(state, kind)` / `show(state, ctx)`.

pub mod arrange;
pub mod find;
pub mod frames;
pub mod generators;
pub mod settings_ui;

use crate::app::AppState;

/// All tool-window state.
#[derive(Default)]
pub struct Tools {
    /// Generators and Multiply (array duplicate).
    pub generators: generators::GenWindows,
    /// Options, CODESYS integration, cheat sheet, image pool, texts, style tools.
    pub settings: settings_ui::CfgWindows,
    /// Find and Replace.
    pub find: find::FindState,
    /// Frame / Tabs reference editor.
    pub frames: Option<frames::FrameDialog>,
    /// Pack grid / tidy dialogs.
    pub arrange: arrange::ArrangeWindows,
}

/// Shows every open tool window.
pub fn show(state: &mut AppState, ctx: &egui::Context) {
    generators::show(state, ctx);
    settings_ui::show(state, ctx);
    find::show(state, ctx);
    frames::show(state, ctx);
    arrange::show(state, ctx);
}
