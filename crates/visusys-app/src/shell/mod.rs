//! The window shell: menu bar, the two toolbar rows, status bar, auto-hide
//! strips and the dock area.

pub mod dock;
pub mod toasts;
pub mod widgets;

use egui::{Align2, Color32, Frame, Margin, Panel, Rect, Sense, Stroke, Ui, pos2, vec2};
use visusys_assets::Icon;

use crate::app::AppState;
use crate::canvas::Tool;
use crate::commands::Cmd;
use crate::icons;
use crate::shell::dock::{Side, Tab};
use crate::shell::widgets::{hero_button, menu_item, menu_separator, separator, tool_button};
use crate::theme::ui_font;

/// The whole window.
pub fn shell_ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    state.canvas.preview = None;
    let chrome = Frame::NONE.fill(pal.chrome);
    Panel::top("menubar")
        .exact_size(24.0)
        .frame(chrome)
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| menu_bar(state, ui));
    Panel::top("toolbar1")
        .exact_size(30.0)
        .frame(chrome.inner_margin(Margin::symmetric(6, 3)))
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| toolbar_standard(state, ui));
    Panel::top("toolbar2")
        .exact_size(30.0)
        .frame(chrome.inner_margin(Margin::symmetric(6, 3)))
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| toolbar_visu(state, ui));
    Panel::bottom("statusbar")
        .exact_size(24.0)
        .frame(chrome)
        .show_separator_line(false)
        .resizable(false)
        .show(ui, |ui| status_bar(state, ui));
    // auto-hide strips (unpinned panels)
    for side in [Side::Left, Side::Right] {
        let tabs: Vec<Tab> = state
            .auto_hidden
            .iter()
            .copied()
            .filter(|t| t.side() == side)
            .collect();
        if tabs.is_empty() {
            continue;
        }
        let panel = if side == Side::Left {
            Panel::left(("strip", 0))
        } else {
            Panel::right(("strip", 1))
        };
        panel
            .exact_size(24.0)
            .frame(chrome)
            .resizable(false)
            .show(ui, |ui| strip(state, ui, &tabs, true));
    }
    let bottom: Vec<Tab> = state
        .auto_hidden
        .iter()
        .copied()
        .filter(|t| t.side() == Side::Bottom)
        .collect();
    if !bottom.is_empty() {
        Panel::bottom("strip-bottom")
            .exact_size(24.0)
            .frame(chrome)
            .resizable(false)
            .show(ui, |ui| strip(state, ui, &bottom, false));
    }
    let area = ui.available_rect_before_wrap();
    // separator line under the toolbars
    ui.painter().hline(
        area.x_range(),
        area.top() - 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    egui::CentralPanel::no_frame().show(ui, |ui| {
        dock::show(state, ui);
    });
    let ctx = ui.ctx().clone();
    dock::auto_hide_overlay(state, &ctx, area);
    panel_menu(state, &ctx);
}

fn strip(state: &mut AppState, ui: &mut Ui, tabs: &[Tab], vertical: bool) {
    let pal = state.pal.clone();
    let r = ui.max_rect();
    state.canvas.strip_rects.clear();
    let mut pos = if vertical {
        r.top() + 4.0
    } else {
        r.left() + 4.0
    };
    for &t in tabs {
        let name = t.name();
        let w = widgets::text_width(ui, name, 12.0, false) + 26.0;
        let br = if vertical {
            Rect::from_min_size(pos2(r.left() + 1.0, pos), vec2(22.0, w))
        } else {
            Rect::from_min_size(pos2(pos, r.top() + 1.0), vec2(w, 22.0))
        };
        let resp = ui.interact(br, ui.scope_id().with(("strip", t)), Sense::click());
        widgets::label_widget(&resp, egui::Role::Button, true, name);
        let on = state.auto_shown == Some(t);
        if on || resp.hovered() {
            ui.painter().rect_filled(
                br,
                2.0,
                if on {
                    pal.accent_subtle
                } else {
                    pal.raised_hover
                },
            );
        }
        if vertical {
            icons::paint(
                ui.painter(),
                t.icon(),
                pos2(br.center().x, br.top() + 11.0),
                14.0,
                pal.text2,
            );
            let galley = ui
                .painter()
                .layout_no_wrap(name.to_string(), ui_font(12.0), pal.text);
            let tp = pos2(br.center().x + galley.size().y / 2.0, br.top() + 22.0);
            ui.painter().add(
                egui::epaint::TextShape::new(tp, galley, pal.text)
                    .with_angle(std::f32::consts::FRAC_PI_2),
            );
        } else {
            icons::paint(
                ui.painter(),
                t.icon(),
                pos2(br.left() + 11.0, br.center().y),
                14.0,
                pal.text2,
            );
            ui.painter().text(
                pos2(br.left() + 22.0, br.center().y),
                Align2::LEFT_CENTER,
                name,
                ui_font(12.0),
                pal.text,
            );
        }
        if resp.clicked()
            || resp.hovered() && state.auto_shown.is_none() && ui.input(|i| i.pointer.is_still())
        {
            state.auto_shown = if on && resp.clicked() { None } else { Some(t) };
        }
        state.canvas.strip_rects.push(br);
        pos += w + 4.0;
    }
}

fn panel_menu(state: &mut AppState, ctx: &egui::Context) {
    let Some((tab, pos)) = state.canvas.panel_menu else {
        return;
    };
    let pal = state.pal.clone();
    let mut close = false;
    let resp = egui::Area::new(egui::Id::unique("panel-menu"))
        .fixed_pos(pos2(pos.x - 200.0, pos.y))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).fill(pal.overlay).show(ui, |ui| {
                ui.set_width(200.0);
                if ui.button(format!("Hide {}", tab.name())).clicked() {
                    state.toggle_panel(tab);
                    close = true;
                }
                if ui.button("Auto Hide").clicked() {
                    dock::hide_panel(&mut state.dock, tab);
                    state.auto_hidden.push(tab);
                    dock::save_layout(&state.paths, &state.dock, &state.auto_hidden);
                    close = true;
                }
                if ui.button("Reset Window Layout").clicked() {
                    state.pending.push(Cmd::ResetLayout);
                    close = true;
                }
            });
        });
    let outside = ctx.input(|i| i.pointer.any_click())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !resp.response.rect.contains(p));
    if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.canvas.panel_menu = None;
    }
}

// ------------------------------------------------------------------ menus

fn menu_bar(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let r = ui.max_rect();
    icons::paint_logo(ui.painter(), pos2(r.left() + 14.0, r.center().y), 16.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(r.left() + 26.0, r.top()), r.max))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().button_padding = vec2(6.0, 3.0);
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    child.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    child.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
    child.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
    egui::MenuBar::new().ui(&mut child, |ui| {
        ui.spacing_mut().button_padding = vec2(7.0, 3.0);
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        ui.menu_button("File", |ui| file_menu(state, ui));
        ui.menu_button("Edit", |ui| edit_menu(state, ui));
        ui.menu_button("View", |ui| view_menu(state, ui));
        ui.menu_button("Visualization", |ui| visu_menu(state, ui));
        ui.menu_button("Tools", |ui| {
            for c in [
                Cmd::ImportVariables,
                Cmd::ImportVariablesFolder,
                Cmd::RefreshVariables,
            ] {
                menu_item(ui, state, c, None);
            }
            menu_separator(ui, &pal);
            menu_item(ui, state, Cmd::CodesysIntegration, None);
            menu_item(ui, state, Cmd::ImagePoolMap, None);
            menu_separator(ui, &pal);
            menu_item(ui, state, Cmd::Customize, None);
            menu_item(ui, state, Cmd::Options, None);
        });
        ui.menu_button("Window", |ui| window_menu(state, ui));
        ui.menu_button("Help", |ui| {
            for c in [
                Cmd::HelpContents,
                Cmd::CheatSheet,
                Cmd::KeyboardShortcuts,
                Cmd::CommandPalette,
            ] {
                menu_item(ui, state, c, None);
            }
            menu_separator(ui, &pal);
            for c in [Cmd::ReleaseNotes, Cmd::ReportIssue, Cmd::ThirdPartyNotices] {
                menu_item(ui, state, c, None);
            }
            menu_separator(ui, &pal);
            menu_item(ui, state, Cmd::About, None);
        });
    });
}

fn file_menu(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    menu_item(ui, state, Cmd::NewProject, None);
    menu_item(ui, state, Cmd::OpenProject, None);
    submenu(ui, "Recent Projects", |ui| {
        if state.settings.recent.is_empty() {
            ui.add_enabled(false, egui::Button::new("No recent projects"));
        }
        for r in state.settings.recent.clone() {
            if ui.button(&r).clicked() {
                state.open_queue.push(r.into());
                ui.close();
            }
        }
    });
    menu_item(ui, state, Cmd::OpenDemo, None);
    menu_item(ui, state, Cmd::CloseProject, None);
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::SaveProject, None);
    menu_item(ui, state, Cmd::SaveProjectAs, None);
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::ImportExport, None);
    menu_item(ui, state, Cmd::ExportForCodesys, None);
    menu_item(ui, state, Cmd::SendPageToCodesys, None);
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::ImportVariables, None);
    menu_item(ui, state, Cmd::ImportVariablesFolder, None);
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::PageSetup, None);
    menu_item(ui, state, Cmd::Print, None);
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::Exit, None);
}

fn edit_menu(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    menu_item(ui, state, Cmd::Undo, None);
    menu_item(ui, state, Cmd::Redo, None);
    menu_separator(ui, &pal);
    for c in [Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::Delete] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    for c in [
        Cmd::CopyForCodesys,
        Cmd::PasteFromCodesys,
        Cmd::PasteInPlace,
        Cmd::Duplicate,
        Cmd::SelectAll,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    for c in [Cmd::Find, Cmd::Replace, Cmd::FindNext, Cmd::FindPrevious] {
        menu_item(ui, state, c, None);
    }
    ui.add_enabled_ui(false, |ui| {
        submenu(ui, "Bookmarks", |_| {});
    })
    .response
    .on_disabled_hover_text("Bookmarks arrive with the next VisuSYS stage.");
    menu_separator(ui, &pal);
    for c in [Cmd::InputAssistant, Cmd::GoToDefinition, Cmd::GoTo] {
        menu_item(ui, state, c, None);
    }
}

fn view_menu(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    for (c, t) in [
        (Cmd::ViewProject, Tab::Project),
        (Cmd::ViewVariables, Tab::Variables),
        (Cmd::ViewToolbox, Tab::Toolbox),
        (Cmd::ViewProperties, Tab::Properties),
        (Cmd::ViewMessages, Tab::Messages),
    ] {
        let on = state.panel_visible(t);
        menu_item(ui, state, c, Some(on));
    }
    let el = state
        .project
        .as_ref()
        .and_then(|p| p.views.get(&p.active?))
        .is_some_and(|v| v.strip == Some(crate::project::Strip::ElementList));
    menu_item(ui, state, Cmd::ViewElementList, Some(el));
    let fr = state.panel_visible(Tab::FindResults);
    menu_item(ui, state, Cmd::ViewFindResults, Some(fr));
    menu_item(ui, state, Cmd::FullScreen, Some(state.fullscreen));
    menu_separator(ui, &pal);
    submenu(ui, "Zoom", |ui| {
        for c in [
            Cmd::ZoomIn,
            Cmd::ZoomOut,
            Cmd::ZoomFit,
            Cmd::Zoom100,
            Cmd::ZoomSelection,
        ] {
            menu_item(ui, state, c, None);
        }
    });
    menu_item(ui, state, Cmd::ToggleGrid, Some(state.settings.grid));
    menu_item(ui, state, Cmd::ToggleSnap, Some(state.settings.snap));
    menu_item(ui, state, Cmd::ToggleRulers, Some(state.settings.rulers));
    menu_item(ui, state, Cmd::ToggleGuides, Some(false));
    menu_item(ui, state, Cmd::ToggleOutline, Some(false));
    menu_separator(ui, &pal);
    submenu(ui, "Theme", |ui| {
        let t = state.settings.theme;
        menu_item(
            ui,
            state,
            Cmd::ThemeLight,
            Some(t == crate::theme::ThemePref::Light),
        );
        menu_item(
            ui,
            state,
            Cmd::ThemeDark,
            Some(t == crate::theme::ThemePref::Dark),
        );
        menu_item(
            ui,
            state,
            Cmd::ThemeSystem,
            Some(t == crate::theme::ThemePref::System),
        );
    });
    submenu(ui, "Property Labels", |ui| {
        let langs = state.schema.repository.texts.languages();
        for (code, name) in [("en", "English"), ("de", "Deutsch")] {
            let available = code == "en" || langs.iter().any(|l| l.starts_with(code));
            let on = state.settings.property_language.starts_with(code);
            let r = ui.add_enabled(available, egui::Button::selectable(on, name));
            let r = r.on_disabled_hover_text(
                "German labels need an installed CODESYS (the built-in profile has English labels only).",
            );
            if r.clicked() {
                state.settings.property_language = code.into();
                state.paths.save_settings(&state.settings);
                ui.close();
            }
        }
    });
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::CommandPalette, None);
}

fn visu_menu(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    submenu(ui, "Alignment", |ui| {
        for c in [
            Cmd::AlignLeft,
            Cmd::AlignTop,
            Cmd::AlignRight,
            Cmd::AlignBottom,
            Cmd::AlignMiddleV,
            Cmd::AlignCenterH,
        ] {
            menu_item(ui, state, c, None);
        }
        menu_separator(ui, &pal);
        for c in [Cmd::SameWidth, Cmd::SameHeight, Cmd::SameSize] {
            menu_item(ui, state, c, None);
        }
        menu_separator(ui, &pal);
        for c in [
            Cmd::SpaceH,
            Cmd::SpaceV,
            Cmd::DistributeH,
            Cmd::DistributeV,
            Cmd::RemoveSpacingH,
            Cmd::RemoveSpacingV,
        ] {
            menu_item(ui, state, c, None);
        }
        menu_separator(ui, &pal);
        menu_item(ui, state, Cmd::CenterOnPage, None);
        menu_separator(ui, &pal);
        for c in [Cmd::PackGrid, Cmd::Tidy, Cmd::Swap] {
            menu_item(ui, state, c, None);
        }
    });
    submenu(ui, "Order", |ui| {
        for c in [
            Cmd::BringToFront,
            Cmd::BringForward,
            Cmd::SendBackward,
            Cmd::SendToBack,
        ] {
            menu_item(ui, state, c, None);
        }
    });
    submenu(ui, "Anchors", |ui| {
        for c in [
            Cmd::AnchorRight,
            Cmd::AnchorBottom,
            Cmd::AnchorStretchH,
            Cmd::AnchorStretchV,
            Cmd::AnchorCenter,
        ] {
            menu_item(ui, state, c, None);
        }
        menu_separator(ui, &pal);
        menu_item(ui, state, Cmd::ClearAnchors, None);
    });
    menu_item(ui, state, Cmd::Group, None);
    menu_item(ui, state, Cmd::Ungroup, None);
    menu_separator(ui, &pal);
    submenu(ui, "Generate", |ui| {
        for c in [
            Cmd::GenFaceplate,
            Cmd::GenCompositeButton,
            Cmd::GenButtonBar,
            Cmd::GenNavigationBar,
            Cmd::GenArrayGrid,
            Cmd::GenFramesForInstances,
        ] {
            menu_item(ui, state, c, None);
        }
    });
    submenu(ui, "Style", |ui| {
        for c in [Cmd::FormatPainter, Cmd::StyleConvert, Cmd::StyleDetach] {
            menu_item(ui, state, c, None);
        }
    });
    for c in [
        Cmd::Background,
        Cmd::MultiplyElement,
        Cmd::TextsTable,
        Cmd::FrameSelection,
        Cmd::EditFrameReferences,
        Cmd::UpdateFrameParameters,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    let strip = state
        .project
        .as_ref()
        .and_then(|p| p.views.get(&p.active?))
        .and_then(|v| v.strip);
    use crate::project::Strip;
    menu_item(
        ui,
        state,
        Cmd::InterfaceEditor,
        Some(strip == Some(Strip::Interface)),
    );
    menu_item(
        ui,
        state,
        Cmd::HotkeysConfiguration,
        Some(strip == Some(Strip::Hotkeys)),
    );
    menu_item(
        ui,
        state,
        Cmd::ElementList,
        Some(strip == Some(Strip::ElementList)),
    );
    menu_separator(ui, &pal);
    for c in [
        Cmd::InputConfiguration,
        Cmd::EditText,
        Cmd::ActivateKeyboardUsage,
        Cmd::ToggleLock,
        Cmd::ToggleHide,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    for c in [Cmd::RotateCw, Cmd::RotateCcw, Cmd::FlipH, Cmd::FlipV] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    for c in [
        Cmd::BindVariable,
        Cmd::RemoveBinding,
        Cmd::CheckVisualization,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::Preview, None);
}

fn window_menu(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    for c in [
        Cmd::CloseEditor,
        Cmd::CloseAllEditors,
        Cmd::CloseAllButThis,
        Cmd::ResetLayout,
        Cmd::NextEditor,
        Cmd::PreviousEditor,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    let open = dock::open_pages(&state.dock);
    if open.is_empty() {
        ui.add_enabled(false, egui::Button::new("No open editors"));
    }
    let active = state.active_page();
    for id in open {
        let pid = visusys_model::PageId(id);
        let name = state
            .project
            .as_ref()
            .and_then(|p| p.doc.page(pid))
            .map(|p| p.name().to_string())
            .unwrap_or_default();
        if ui
            .add(egui::Button::selectable(active == Some(pid), name))
            .clicked()
        {
            state.open_page(pid);
            ui.close();
        }
    }
}

// ------------------------------------------------------------------ toolbars

fn toolbar_standard(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 0.0);
        for c in [Cmd::NewProject, Cmd::OpenProject, Cmd::SaveProject] {
            tool_button(ui, state, c, false);
        }
        separator(ui, &pal);
        for c in [Cmd::Undo, Cmd::Redo] {
            tool_button(ui, state, c, false);
        }
        separator(ui, &pal);
        for c in [Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::Delete] {
            tool_button(ui, state, c, false);
        }
        separator(ui, &pal);
        for c in [Cmd::Find, Cmd::Replace] {
            tool_button(ui, state, c, false);
        }
        separator(ui, &pal);
        hero_button(ui, state, Cmd::CopyForCodesys, true, false);
        ui.add_space(3.0);
        let lit = state.clip_has_codesys;
        hero_button(ui, state, Cmd::PasteFromCodesys, false, lit);
        separator(ui, &pal);
        for c in [Cmd::CheckVisualization, Cmd::Preview] {
            tool_button(ui, state, c, false);
        }
    });
}

fn toolbar_visu(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let tool = state.canvas.tool.clone();
    let groups: Vec<Vec<(Cmd, bool)>> = vec![
        vec![
            (Cmd::ToolSelect, tool == Tool::Select),
            (Cmd::ToolPan, tool == Tool::Pan),
            (Cmd::ToolText, tool == Tool::Text),
            (Cmd::ToolPen, tool == Tool::Pen),
        ],
        [
            Cmd::AlignLeft,
            Cmd::AlignCenterH,
            Cmd::AlignRight,
            Cmd::AlignTop,
            Cmd::AlignMiddleV,
            Cmd::AlignBottom,
        ]
        .map(|c| (c, false))
        .to_vec(),
        [
            Cmd::SameWidth,
            Cmd::SameHeight,
            Cmd::SameSize,
            Cmd::SpaceH,
            Cmd::SpaceV,
        ]
        .map(|c| (c, false))
        .to_vec(),
        [
            Cmd::BringToFront,
            Cmd::BringForward,
            Cmd::SendBackward,
            Cmd::SendToBack,
        ]
        .map(|c| (c, false))
        .to_vec(),
        [Cmd::Group, Cmd::Ungroup].map(|c| (c, false)).to_vec(),
        vec![
            (Cmd::ToggleGrid, state.settings.grid),
            (Cmd::ToggleSnap, state.settings.snap),
            (Cmd::ToggleRulers, state.settings.rulers),
        ],
        [Cmd::ZoomIn, Cmd::ZoomOut, Cmd::ZoomFit, Cmd::Zoom100]
            .map(|c| (c, false))
            .to_vec(),
    ];
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 0.0);
        let right = ui.max_rect().right();
        let mut overflow: Vec<Cmd> = Vec::new();
        for (gi, g) in groups.iter().enumerate() {
            let need = g.len() as f32 * 25.0 + 9.0;
            if !overflow.is_empty() || ui.cursor().left() + need > right - 30.0 {
                overflow.extend(g.iter().map(|x| x.0));
                continue;
            }
            if gi > 0 {
                separator(ui, &pal);
            }
            for &(c, on) in g {
                tool_button(ui, state, c, on);
            }
        }
        if !overflow.is_empty() {
            let resp = ui.add(
                egui::Button::new("»")
                    .frame(false)
                    .min_size(vec2(24.0, 24.0)),
            );
            widgets::label_widget(&resp, egui::Role::Button, true, "More tools");
            egui::Popup::menu(&resp).show(|ui| {
                for c in overflow {
                    menu_item(ui, state, c, None);
                }
            });
        }
    });
}

// ------------------------------------------------------------------ status bar

fn status_bar(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let r = ui.max_rect();
    let p = ui.painter().clone();
    p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, pal.border));
    let y = r.center().y + 0.5;
    let f = ui_font(11.0);
    let status = state.status.clone();
    let st_rect = p.text(
        pos2(r.left() + 8.0, y),
        Align2::LEFT_CENTER,
        &status,
        f.clone(),
        pal.text2,
    );
    // selection summary
    let summary = selection_summary(state);
    if !summary.is_empty() {
        p.text(
            pos2(st_rect.right().max(r.left() + 72.0) + 8.0, y),
            Align2::LEFT_CENTER,
            &summary,
            f.clone(),
            pal.text2,
        );
    }
    // right side (CODESYS order): last check · link · X/Y
    let mut x = r.right() - 10.0;
    let xy = match state.canvas.cursor_page {
        Some((cx, cy)) => format!("X: {}, Y: {}", cx.floor() as i64, cy.floor() as i64),
        None => "X: –, Y: –".into(),
    };
    let rr = p.text(pos2(x, y), Align2::RIGHT_CENTER, &xy, f.clone(), pal.text2);
    x = rr.left() - 9.0;
    p.vline(
        x,
        (r.top() + 5.0)..=(r.top() + 19.0),
        Stroke::new(1.0, pal.border),
    );
    x -= 10.0;
    // variables link
    let (vtext, vdot, vtip) = if let Some(pg) = state.symbols.progress() {
        (
            pg,
            pal.info,
            "Importing the variables in the background.".to_string(),
        )
    } else if let Some(sum) = state.symbols.summary() {
        let (dot, tip) = if state.symbols.stale {
            (
                pal.warning,
                "The symbols file changed since the import — click to reload.".to_string(),
            )
        } else {
            (
                pal.success,
                format!(
                    "Variables imported from {}. Click to show the Variables panel.",
                    state
                        .symbols
                        .source
                        .as_ref()
                        .map(|s| s.display().to_string())
                        .unwrap_or_default()
                ),
            )
        };
        (sum, dot, tip)
    } else if state.symbols.error.is_some() {
        (
            "Variables · import failed".to_string(),
            pal.error,
            state.symbols.error.clone().unwrap_or_default(),
        )
    } else {
        (
            "No variables".to_string(),
            pal.text3,
            "Import the variables (File > Import Variables…) for autocomplete, binding checks and faceplates.".to_string(),
        )
    };
    let vr = p.text(
        pos2(x, y),
        Align2::RIGHT_CENTER,
        &vtext,
        f.clone(),
        pal.text2,
    );
    p.circle_filled(pos2(vr.left() - 8.0, r.center().y), 4.0, vdot);
    let vrect = Rect::from_min_max(
        pos2(vr.left() - 14.0, r.top()),
        pos2(vr.right(), r.bottom()),
    );
    let vresp = ui.interact(vrect, ui.scope_id().with("vars-link"), Sense::click());
    crate::shell::widgets::label_widget(&vresp, egui::Role::Button, true, "Variables status");
    if vresp.on_hover_text(vtip).clicked() {
        if state.symbols.stale {
            state.pending.push(Cmd::RefreshVariables);
        } else if state.symbols.index().is_some() {
            crate::panels::variables::open_picker(state);
            state.vars.focus_search = false;
        } else {
            state.pending.push(Cmd::ImportVariables);
        }
    }
    x = vr.left() - 20.0;
    p.vline(
        x,
        (r.top() + 5.0)..=(r.top() + 19.0),
        Stroke::new(1.0, pal.border),
    );
    x -= 10.0;
    let (link, dot) = match &state.link {
        crate::app::LinkState::Disconnected => ("CODESYS · clipboard".to_string(), pal.text3),
        crate::app::LinkState::StartedFromIde(pid) => (
            format!("CODESYS (pid {pid}) · started from IDE"),
            pal.success,
        ),
    };
    let lr = p.text(
        pos2(x, y),
        Align2::RIGHT_CENTER,
        &link,
        f.clone(),
        pal.text2,
    );
    let link_rect = Rect::from_min_max(
        pos2(lr.left() - 14.0, r.top()),
        pos2(lr.right(), r.bottom()),
    );
    p.circle_filled(pos2(lr.left() - 8.0, r.center().y), 4.0, dot);
    let resp = ui.interact(link_rect, ui.scope_id().with("link"), Sense::click());
    crate::shell::widgets::label_widget(&resp, egui::Role::Button, true, "CODESYS link");
    if resp
        .on_hover_text("VisuSYS works with CODESYS through the clipboard, the VisuSYS toolbar button and exported pages. Click for Tools > CODESYS Integration.")
        .clicked()
    {
        state.pending.push(Cmd::CodesysIntegration);
    }
    x = lr.left() - 20.0;
    p.vline(
        x,
        (r.top() + 5.0)..=(r.top() + 19.0),
        Stroke::new(1.0, pal.border),
    );
    x -= 10.0;
    let (ctext, ccol) = match &state.checks.last {
        Some(l) if l.errors > 0 => (state.checks.summary(), pal.error),
        Some(l) if l.warnings > 0 => (state.checks.summary(), pal.warning),
        Some(_) => (state.checks.summary(), pal.success),
        None => (state.checks.summary(), pal.text3),
    };
    let lc = p.text(pos2(x, y), Align2::RIGHT_CENTER, &ctext, f.clone(), ccol);
    let lc2 = p.text(
        pos2(lc.left() - 4.0, y),
        Align2::RIGHT_CENTER,
        "Last check",
        f,
        pal.text2,
    );
    let check_rect = Rect::from_min_max(pos2(lc2.left(), r.top()), pos2(lc.right(), r.bottom()));
    let cresp = ui.interact(check_rect, ui.scope_id().with("lastcheck"), Sense::click());
    crate::shell::widgets::label_widget(&cresp, egui::Role::Button, true, "Last check");
    let ctip = match &state.checks.last {
        Some(l) => {
            let mut t = format!(
                "VisuSYS checks ran in {} ms. Click to re-run and show the findings.",
                l.millis
            );
            if !l.skipped.is_empty() {
                t.push_str(
                    "
Skipped: ",
                );
                t.push_str(&l.skipped.join("; "));
            }
            t
        }
        None => "Click to run the VisuSYS checks.".into(),
    };
    if cresp.on_hover_text(ctip).clicked() {
        if !state.panel_visible(crate::shell::dock::Tab::Messages) {
            state.toggle_panel(crate::shell::dock::Tab::Messages);
        }
        crate::checks::request(state, true);
    }
    let _ = Icon::Error;
}

fn selection_summary(state: &AppState) -> String {
    let Some(p) = &state.project else {
        return String::new();
    };
    let Some(pid) = p.active else {
        return String::new();
    };
    let sel = p.selection(pid);
    if sel.is_empty() {
        return String::new();
    }
    let Some(pg) = p.doc.page(pid) else {
        return String::new();
    };
    let b = pg.selection_bounds(sel).unwrap_or_default();
    let w = (b.x1 - b.x0).round() as i64;
    let h = (b.y1 - b.y0).round() as i64;
    let n = sel.len();
    if n == 1 {
        let name = pg
            .element(sel[0])
            .map(visusys_model::access::display_name)
            .unwrap_or_default();
        format!(
            "{name} · X {} Y {} · W {w} H {h}",
            b.x0.round() as i64,
            b.y0.round() as i64
        )
    } else {
        format!("{n} elements selected · W {w} H {h}")
    }
}

/// A submenu whose label lines up with the icon column of the menu rows.
fn submenu(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let pad = egui::Atom::custom(egui::IdSalt::new(label), vec2(18.0, 12.0));
    let r = ui.menu_button((pad, label), add);
    crate::shell::widgets::label_widget(&r.response, egui::Role::Button, true, label);
}
