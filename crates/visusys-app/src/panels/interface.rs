//! Interface Editor strip (the page's interface declaration, written
//! through `Document::set_page_interface`) and the Hotkeys strip.

use egui::{Id, Ui};
use visusys_assets::Icon;
use visusys_model::PageId;

use crate::app::AppState;
use crate::shell::widgets::{self, label_widget};
use crate::theme::mono_font;

/// Interface Editor buffer (committed on focus loss).
#[derive(Clone, Debug, Default)]
pub struct InterfaceState {
    /// Page and edited text.
    pub buffer: Option<(PageId, String)>,
}

/// The Interface Editor strip.
pub fn ui(state: &mut AppState, ui: &mut Ui, page: PageId) {
    let pal = state.pal.clone();
    let current = state
        .project
        .as_ref()
        .and_then(|p| p.doc.page(page))
        .map(|p| p.interface().to_string())
        .unwrap_or_default();
    let mut text = match &state.interface.buffer {
        Some((p, t)) if *p == page => t.clone(),
        _ => current.clone(),
    };
    let rect = ui.max_rect().shrink(4.0);
    let resp = ui.put(
        rect,
        egui::TextEdit::multiline(&mut text)
            .id(Id::unique(("interface", page.0)))
            .font(mono_font(12.0))
            .code_editor()
            .desired_width(rect.width())
            .frame(egui::Frame::NONE)
            .hint_text("VAR_INPUT\n    (* parameters of this visualization *)\nEND_VAR"),
    );
    label_widget(&resp, egui::Role::TextInput, true, "Interface declaration");
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            2.0,
            egui::Stroke::new(1.0, pal.border_focus),
            egui::StrokeKind::Outside,
        );
    }
    if resp.changed() {
        state.interface.buffer = Some((page, text.clone()));
    }
    if resp.lost_focus() {
        state.interface.buffer = None;
        if text != current
            && let Some(p) = state.project.as_mut()
        {
            let r = p.doc.set_page_interface(page, &text).map(|r| ((), r));
            state.apply_result(r, "Interface");
        }
    }
}

/// The Hotkeys Configuration strip (designed empty state).
pub fn hotkeys_ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    widgets::empty_state(
        ui,
        &pal,
        rect,
        Icon::Keyboard,
        "Hotkeys configuration is not yet available in VisuSYS. Configure hotkeys in CODESYS after pasting; VisuSYS keeps existing hotkeys unchanged.",
        None,
    );
}
