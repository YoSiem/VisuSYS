//! Command availability (with the reason shown as the tooltip of a disabled
//! command) and execution.

use egui::Context;
use visusys_model::ElemId;

use crate::app::AppState;
use crate::commands::Cmd;
use crate::dialogs::{Modal, PaletteMode, PaletteState, Then};
use crate::edit;
use visusys_edit::{EditError, EditResult, Plan};

/// Human-readable text of an edit error (disabled tooltips, status).
pub fn edit_reason(e: &EditError) -> String {
    let s = match e {
        EditError::NoOp(r) => format!("Nothing to do: {r}."),
        EditError::Invalid(r) => format!("{r}."),
        EditError::Model(r) => format!("Not possible: {r}."),
    };
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}
use crate::messages::{Message, Severity, Source};
use crate::project::Strip;
use crate::shell::dock::{self, Tab};
use crate::theme::ThemePref;

/// Repository URL (Help links).
pub const REPO: &str = "https://github.com/YoSiem/VisuSYS";

fn stage2(what: &str) -> String {
    format!("{what} arrives with the next VisuSYS stage.")
}

impl AppState {
    /// `Ok` if the command can run now, else the reason (tooltip).
    #[allow(clippy::too_many_lines)]
    pub fn availability(&self, cmd: Cmd) -> Result<(), String> {
        use Cmd as X;
        let proj = self.project.as_ref();
        let need_project = || {
            proj.map(|_| ())
                .ok_or_else(|| "Open or create a project first.".to_string())
        };
        let page = self.active_page();
        let need_page = || {
            page.map(|_| ())
                .ok_or_else(|| "Open a visualization first.".to_string())
        };
        let sel = self.selection();
        let need_sel = |n: usize| {
            need_page()?;
            if sel.len() >= n {
                Ok(())
            } else if n == 1 {
                Err("Select one or more elements first.".to_string())
            } else {
                Err(format!("Select at least {n} elements."))
            }
        };
        let primary_group = || {
            let p = proj.and_then(|p| p.doc.page(page?))?;
            p.element(*sel.first()?)
                .map(visusys_model::Element::is_group)
        };
        match cmd {
            X::NewProject | X::OpenProject | X::OpenDemo | X::ImportExport | X::Exit => Ok(()),
            X::CloseProject | X::SaveProject | X::SaveProjectAs => need_project(),
            X::ExportForCodesys => need_page(),
            X::PageSetup | X::Print => {
                Err("Printing is not part of VisuSYS; print the page from CODESYS.".into())
            }
            X::Undo => {
                need_project()?;
                if proj.is_some_and(|p| p.doc.can_undo()) {
                    Ok(())
                } else {
                    Err("Nothing to undo.".into())
                }
            }
            X::Redo => {
                need_project()?;
                if proj.is_some_and(|p| p.doc.can_redo()) {
                    Ok(())
                } else {
                    Err("Nothing to redo.".into())
                }
            }
            X::Cut | X::Copy | X::CopyForCodesys | X::Delete | X::Duplicate => need_sel(1),
            X::Paste | X::PasteFromCodesys | X::PasteInPlace => {
                need_page()?;
                if self.clip_has_codesys {
                    Ok(())
                } else {
                    Err("The clipboard holds no visualization elements. Copy elements in CODESYS or VisuSYS first.".into())
                }
            }
            X::SelectAll => need_page(),
            X::Find | X::Replace => need_project(),
            X::FindNext | X::FindPrevious => {
                need_project()?;
                if self.tools.find.has_hits() {
                    Ok(())
                } else {
                    Err("Run Find first (Ctrl+F).".into())
                }
            }
            X::InputAssistant | X::BindVariable => {
                need_page()?;
                if self.symbols.index.is_none() {
                    return Err(
                        "Import the project variables first (Tools > Import Variables).".into(),
                    );
                }
                if self.focused_expression().is_some() {
                    Ok(())
                } else {
                    Err("Click an expression property (a binding row) first.".into())
                }
            }
            X::GoToDefinition => {
                if self.symbols.index.is_none() {
                    return Err(
                        "Import the project variables first (Tools > Import Variables).".into(),
                    );
                }
                match self.focused_expression() {
                    Some((_, _, text)) if !text.trim().is_empty() => Ok(()),
                    _ => Err("Click a bound expression property first.".into()),
                }
            }
            X::RemoveBinding => match self.focused_expression() {
                Some((_, _, text)) if !text.trim().is_empty() => Ok(()),
                _ => Err("Click a bound expression property first.".into()),
            },
            X::ViewProject
            | X::ViewVariables
            | X::ViewToolbox
            | X::ViewProperties
            | X::ViewMessages
            | X::ViewFindResults
            | X::FullScreen
            | X::ThemeLight
            | X::ThemeDark
            | X::ThemeSystem
            | X::ResetLayout
            | X::HelpContents
            | X::KeyboardShortcuts
            | X::ReleaseNotes
            | X::ReportIssue
            | X::ThirdPartyNotices
            | X::About
            | X::CommandPalette => Ok(()),
            X::ViewElementList | X::InterfaceEditor | X::HotkeysConfiguration | X::ElementList => {
                need_page()
            }
            X::ZoomIn | X::ZoomOut | X::ZoomFit | X::Zoom100 => need_page(),
            X::ZoomSelection => need_sel(1),
            X::ToggleGrid | X::ToggleSnap | X::ToggleRulers => Ok(()),
            X::ToggleGuides => Err(stage2("Ruler guides")),
            X::ToggleOutline => Err(stage2("Outline mode")),
            X::AlignLeft
            | X::AlignTop
            | X::AlignRight
            | X::AlignBottom
            | X::AlignMiddleV
            | X::AlignCenterH
            | X::SameWidth
            | X::SameHeight
            | X::SameSize
            | X::RemoveSpacingH
            | X::RemoveSpacingV => {
                need_sel(2)?;
                self.plan_available(cmd)
            }
            X::SpaceH | X::SpaceV | X::DistributeH | X::DistributeV => {
                need_sel(3)?;
                self.plan_available(cmd)
            }
            X::CenterOnPage
            | X::BringToFront
            | X::BringForward
            | X::SendBackward
            | X::SendToBack => {
                need_sel(1)?;
                self.plan_available(cmd)
            }
            X::Group => {
                need_sel(2)?;
                let p = proj.and_then(|p| p.doc.page(page?));
                let ok = p.is_some_and(|p| {
                    let top = p.top_level_of(&sel);
                    let parent = top.first().and_then(|&i| p.parent(i));
                    top.len() >= 2 && top.iter().all(|&i| p.parent(i) == parent)
                });
                if ok {
                    Ok(())
                } else {
                    Err("The elements to group must be on the same level.".into())
                }
            }
            X::Ungroup => {
                need_sel(1)?;
                if primary_group() == Some(true) {
                    Ok(())
                } else {
                    Err("Select a group.".into())
                }
            }
            X::EnterGroup => {
                need_sel(1)?;
                if primary_group() == Some(true) {
                    Ok(())
                } else {
                    Err("Select a group to enter it.".into())
                }
            }
            X::SelectParent => {
                need_page()?;
                let entered = proj
                    .and_then(|p| p.views.get(&page?))
                    .and_then(|v| v.entered);
                if entered.is_some() {
                    Ok(())
                } else {
                    Err("Not inside a group.".into())
                }
            }
            X::Background
            | X::PageProperties
            | X::RenamePage
            | X::DuplicatePage
            | X::DeletePage => need_page(),
            X::AddPage => need_project(),
            X::MovePageUp | X::MovePageDown => {
                need_page()?;
                let pages = proj.map(|p| p.doc.pages().len()).unwrap_or(0);
                let idx = proj
                    .and_then(|p| p.doc.pages().iter().position(|pg| Some(pg.id()) == page))
                    .unwrap_or(0);
                if cmd == X::MovePageUp && idx == 0 {
                    Err("Already the first visualization.".into())
                } else if cmd == X::MovePageDown && idx + 1 >= pages {
                    Err("Already the last visualization.".into())
                } else {
                    Ok(())
                }
            }
            X::MultiplyElement => need_sel(1),
            X::FrameSelection | X::EditFrameReferences => {
                need_sel(1)?;
                let ok = proj
                    .and_then(|p| p.doc.page(page?)?.element(*sel.first()?))
                    .is_some_and(visusys_model::frames::has_references);
                if ok && sel.len() == 1 {
                    Ok(())
                } else {
                    Err("Select one Frame or Tabs element.".into())
                }
            }
            X::UpdateFrameParameters => need_project(),
            X::GenFaceplate | X::GenFramesForInstances => {
                need_page()?;
                if self.symbols.index.is_some() {
                    Ok(())
                } else {
                    Err("Import the project variables first (Tools > Import Variables).".into())
                }
            }
            X::GenCompositeButton | X::GenButtonBar | X::GenNavigationBar | X::GenArrayGrid => {
                need_page()
            }
            X::FormatPainter => {
                need_sel(1)?;
                if sel.len() == 1 {
                    Ok(())
                } else {
                    Err("Select the one element whose look should be copied.".into())
                }
            }
            X::StyleConvert | X::StyleDetach => need_page(),
            X::AnchorRight
            | X::AnchorBottom
            | X::AnchorStretchH
            | X::AnchorStretchV
            | X::AnchorCenter => need_sel(1),
            X::ClearAnchors => {
                need_sel(1)?;
                let any = proj.and_then(|p| p.doc.page(page?)).is_some_and(|pg| {
                    sel.iter().any(|&i| {
                        pg.element(i)
                            .and_then(visusys_edit::responsive::detect)
                            .is_some()
                    })
                });
                if any {
                    Ok(())
                } else {
                    Err("The selection has no anchors.".into())
                }
            }
            X::TextsTable | X::ImagePoolMap => need_project(),
            X::PackGrid => need_sel(2),
            X::Tidy => need_sel(1),
            X::Swap => {
                need_sel(2)?;
                if sel.len() == 2 {
                    Ok(())
                } else {
                    Err("Select exactly two elements.".into())
                }
            }
            X::SendPageToCodesys => need_page(),
            X::OpenCodesysPages => match &self.ide_handover {
                Some((_, Some(_))) if self.project.is_some() => Ok(()),
                Some(_) => Err("CODESYS did not write a visualization export for this project; use the VisuSYS button in CODESYS again.".into()),
                None => Err("Available when VisuSYS was started from the CODESYS toolbar button.".into()),
            },
            X::CheatSheet => Ok(()),
            X::ActivateKeyboardUsage => Err(stage2("Keyboard usage configuration")),
            X::ToggleLock | X::ToggleHide | X::RotateCw | X::RotateCcw => need_sel(1),
            X::FlipH | X::FlipV => {
                need_sel(2)?;
                self.plan_available(cmd)
            }
            X::CheckVisualization => need_project(),
            X::Preview => {
                Err("Preview with simulated values is planned for a later VisuSYS version.".into())
            }
            X::InputConfiguration => {
                need_sel(1)?;
                if sel.len() == 1 {
                    Ok(())
                } else {
                    Err("Select exactly one element.".into())
                }
            }
            X::EditText => {
                need_sel(1)?;
                if self.canvas.can_edit_text(self) {
                    Ok(())
                } else {
                    Err("The selected element has no static text.".into())
                }
            }
            X::ToolSelect | X::ToolPan | X::ToolText | X::ToolPen => need_page(),
            X::ImportVariables | X::ImportVariablesFolder => Ok(()),
            X::RefreshVariables => {
                if self.symbols.loading() {
                    Err("Variables are being imported.".into())
                } else if self.symbols.source.is_some() {
                    Ok(())
                } else {
                    Err("No variables imported yet (Tools > Import Variables).".into())
                }
            }
            X::CodesysIntegration | X::Customize | X::Options => Ok(()),
            X::CloseEditor
            | X::CloseAllEditors
            | X::CloseAllButThis
            | X::NextEditor
            | X::PreviousEditor => need_page(),
            X::GoTo => need_project(),
            X::ResetProperty => {
                if self.props.focused.is_some() {
                    Ok(())
                } else {
                    Err("Click a property row first.".into())
                }
            }
        }
    }

    /// Executes a command (assumes it is available).
    #[allow(clippy::too_many_lines)]
    pub fn execute(&mut self, cmd: Cmd, ctx: &Context) {
        use Cmd as X;
        tracing::debug!(?cmd, "execute");
        let page = self.active_page();
        let sel = self.selection();
        match cmd {
            X::NewProject => self.guard_unsaved(Then::New),
            X::OpenProject => self.guard_unsaved(Then::Open),
            X::OpenDemo => self.guard_unsaved(Then::Demo),
            X::ImportExport => self.guard_unsaved(Then::Import),
            X::CloseProject => self.guard_unsaved(Then::Close),
            X::SaveProject => {
                self.save(false);
            }
            X::SaveProjectAs => {
                self.save(true);
            }
            X::ExportForCodesys => {
                if let Some(p) = &self.project {
                    self.modal = Some(Modal::export(p));
                }
            }
            X::Exit => {
                self.exit_requested = true;
            }
            X::PageSetup | X::Print => {}
            X::Undo | X::Redo => {
                let Some(p) = self.project.as_mut() else {
                    return;
                };
                let r = if cmd == X::Undo {
                    p.doc.undo()
                } else {
                    p.doc.redo()
                };
                match r {
                    Ok(Some(rep)) => {
                        let verb = if cmd == X::Undo { "Undo" } else { "Redo" };
                        self.status = format!("{verb} {}", rep.label);
                        self.changed_all();
                    }
                    Ok(None) => {}
                    Err(e) => self.error(Source::Checks, format!("Undo failed: {e}")),
                }
            }
            X::Copy | X::CopyForCodesys => {
                self.copy_for_codesys();
            }
            X::Cut => {
                if self.copy_for_codesys()
                    && let (Some(pid), Some(p)) = (page, self.project.as_mut())
                {
                    let r = p.doc.delete(pid, &sel).map(|r| ((), r));
                    self.apply_result(r, "Cut");
                    self.set_selection(Vec::new());
                }
            }
            X::Paste | X::PasteFromCodesys => {
                self.paste_from_codesys(false);
            }
            X::PasteInPlace => {
                self.paste_from_codesys(true);
            }
            X::Delete => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let r = p.doc.delete(pid, &sel).map(|r| ((), r));
                    self.apply_result(r, "Delete");
                    self.set_selection(Vec::new());
                }
            }
            X::Duplicate => {
                if let (Some(pid), Some(p)) = (page, self.project.as_ref()) {
                    let plan = visusys_edit::duplicate::duplicate_offset(&p.doc, pid, &sel, 10, 10);
                    if let Some(applied) = self.apply_plan(plan, true) {
                        // inserted in reverse plan order; keep the selection order
                        let mut ids = applied.inserted;
                        ids.reverse();
                        self.set_selection(ids);
                    }
                }
            }
            X::SelectAll => {
                if let (Some(pid), Some(p)) = (page, self.project.as_ref()) {
                    let entered = p.views.get(&pid).and_then(|v| v.entered);
                    if let Some(pg) = p.doc.page(pid) {
                        let list = match entered {
                            Some(g) => pg.children(g).to_vec(),
                            None => pg.roots().to_vec(),
                        };
                        let ids: Vec<ElemId> = list
                            .into_iter()
                            .filter(|&i| {
                                pg.element(i)
                                    .is_some_and(|e| !e.editor.locked && !e.editor.hidden)
                            })
                            .collect();
                        self.set_selection(ids);
                    }
                }
            }
            X::Find => crate::tools::find::open(self, false),
            X::Replace => crate::tools::find::open(self, true),
            X::FindNext => crate::tools::find::step(self, true),
            X::FindPrevious => crate::tools::find::step(self, false),
            X::InputAssistant | X::BindVariable => crate::panels::variables::open_picker(self),
            X::GoToDefinition => crate::panels::variables::reveal_focused(self),
            X::RemoveBinding => {
                if let Some((pid, ids, _)) = self.focused_expression()
                    && let Some((crate::panels::properties::RowKey::Prop(prop), label)) =
                        self.props.focused.clone()
                    && let Some(p) = self.project.as_mut()
                {
                    let r = edit::set_property(
                        &mut p.doc,
                        pid,
                        &ids,
                        prop,
                        &visusys_model::PropValue::Expression(String::new()),
                        &format!("Remove binding of {label}"),
                        None,
                    )
                    .map(|r| ((), r));
                    self.apply_result(r, "Remove binding");
                }
            }
            X::ViewProject => self.toggle_panel(Tab::Project),
            X::ViewVariables => self.toggle_panel(Tab::Variables),
            X::ViewToolbox => self.toggle_panel(Tab::Toolbox),
            X::ViewProperties => self.toggle_panel(Tab::Properties),
            X::ViewMessages => self.toggle_panel(Tab::Messages),
            X::ViewFindResults => self.toggle_panel(Tab::FindResults),
            X::ViewElementList | X::ElementList => self.toggle_strip(Strip::ElementList),
            X::InterfaceEditor => self.toggle_strip(Strip::Interface),
            X::HotkeysConfiguration => self.toggle_strip(Strip::Hotkeys),
            X::FullScreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            X::ZoomIn => self.canvas.zoom_step(self.project.as_mut(), 1.25),
            X::ZoomOut => self.canvas.zoom_step(self.project.as_mut(), 0.8),
            X::Zoom100 => self.canvas.zoom_to(self.project.as_mut(), 1.0),
            X::ZoomFit => self.canvas.zoom_fit(self.project.as_mut(), false),
            X::ZoomSelection => self.canvas.zoom_fit(self.project.as_mut(), true),
            X::ToggleGrid => {
                self.settings.grid = !self.settings.grid;
                self.paths.save_settings(&self.settings);
            }
            X::ToggleSnap => {
                self.settings.snap = !self.settings.snap;
                self.paths.save_settings(&self.settings);
            }
            X::ToggleRulers => {
                self.settings.rulers = !self.settings.rulers;
                self.paths.save_settings(&self.settings);
            }
            X::ToggleGuides | X::ToggleOutline => {}
            X::ThemeLight | X::ThemeDark | X::ThemeSystem => {
                self.settings.theme = match cmd {
                    X::ThemeLight => ThemePref::Light,
                    X::ThemeDark => ThemePref::Dark,
                    _ => ThemePref::System,
                };
                if self.settings.theme == ThemePref::System {
                    self.system_dark = ctx.system_theme().map(|t| t == egui::Theme::Dark);
                }
                self.paths.save_settings(&self.settings);
            }
            X::AlignLeft
            | X::AlignRight
            | X::AlignTop
            | X::AlignBottom
            | X::AlignCenterH
            | X::AlignMiddleV
            | X::SameWidth
            | X::SameHeight
            | X::SameSize
            | X::SpaceH
            | X::SpaceV
            | X::DistributeH
            | X::DistributeV
            | X::RemoveSpacingH
            | X::RemoveSpacingV
            | X::CenterOnPage
            | X::BringToFront
            | X::BringForward
            | X::SendBackward
            | X::SendToBack => {
                if let Some(plan) = self.arrange_plan(cmd) {
                    self.apply_plan(plan, false);
                }
            }
            X::Group => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let r = p.doc.group(pid, &sel);
                    if let Some(g) = self.apply_result(r, "Group") {
                        self.set_selection(vec![g]);
                    }
                }
            }
            X::Ungroup => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let r = p.doc.ungroup(pid, sel[0]);
                    if let Some(kids) = self.apply_result(r, "Ungroup") {
                        self.set_selection(kids);
                    }
                }
            }
            X::EnterGroup => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let first = p
                        .doc
                        .page(pid)
                        .and_then(|pg| pg.children(sel[0]).first().copied());
                    let v = p.view(pid);
                    v.entered = Some(sel[0]);
                    v.selection = first.into_iter().collect();
                    self.props.on_selection_changed();
                }
            }
            X::SelectParent => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let parent_of = |g| p.doc.page(pid).and_then(|pg| pg.parent(g));
                    if let Some(g) = p.views.get(&pid).and_then(|v| v.entered) {
                        let up = parent_of(g);
                        let v = p.view(pid);
                        v.entered = up;
                        v.selection = vec![g];
                        self.props.on_selection_changed();
                    }
                }
            }
            X::Background | X::PageProperties => {
                if let (Some(pid), Some(p)) = (page, self.project.as_ref())
                    && let Some(pg) = p.doc.page(pid)
                {
                    self.modal = Some(Modal::page_props(pg));
                }
            }
            X::AddPage => {
                let n = self.project.as_ref().map_or(1, |p| p.doc.pages().len() + 1);
                self.modal = Some(Modal::NewPage {
                    name: format!("Visualization{n}"),
                    width: 800,
                    height: 480,
                    dialog: false,
                    error: None,
                });
            }
            X::RenamePage => {
                if let (Some(pid), Some(p)) = (page, self.project.as_ref())
                    && let Some(pg) = p.doc.page(pid)
                {
                    self.modal = Some(Modal::RenamePage {
                        page: pid,
                        name: pg.name().to_string(),
                        error: None,
                    });
                }
            }
            X::DuplicatePage => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let r = p.doc.duplicate_page(pid);
                    if let Some(np) = self.apply_result(r, "Duplicate visualization") {
                        self.changed_all();
                        self.open_page(np);
                    }
                }
            }
            X::DeletePage => {
                if let Some(pid) = page {
                    self.modal = Some(Modal::ConfirmDeletePage { page: pid });
                }
            }
            X::MovePageUp | X::MovePageDown => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let idx = p
                        .doc
                        .pages()
                        .iter()
                        .position(|pg| pg.id() == pid)
                        .unwrap_or(0);
                    let to = if cmd == X::MovePageUp {
                        idx.saturating_sub(1)
                    } else {
                        idx + 1
                    };
                    let r = p.doc.move_page(pid, to).map(|r| ((), r));
                    self.apply_result(r, "Move page");
                    self.changed_all();
                }
            }
            X::MultiplyElement => {
                crate::tools::generators::open(self, crate::tools::generators::GenKind::Multiply)
            }
            X::FrameSelection | X::EditFrameReferences => crate::tools::frames::open(self),
            X::UpdateFrameParameters => {
                if let Some(p) = self.project.as_mut() {
                    let r = p.doc.sync_frame_references(None).map(|r| ((), r));
                    if self.apply_result(r, "Update frame parameters").is_some() {
                        self.status =
                            "Frame parameters updated from the visualization interfaces".into();
                    }
                }
            }
            X::GenFaceplate => crate::tools::generators::open(
                self,
                crate::tools::generators::GenKind::Faceplate(None),
            ),
            X::GenCompositeButton => crate::tools::generators::open(
                self,
                crate::tools::generators::GenKind::CompositeButton,
            ),
            X::GenButtonBar => {
                crate::tools::generators::open(self, crate::tools::generators::GenKind::ButtonBar)
            }
            X::GenNavigationBar => crate::tools::generators::open(
                self,
                crate::tools::generators::GenKind::NavigationBar,
            ),
            X::GenArrayGrid => crate::tools::generators::open(
                self,
                crate::tools::generators::GenKind::ArrayGrid(None),
            ),
            X::GenFramesForInstances => crate::tools::generators::open(
                self,
                crate::tools::generators::GenKind::FramesForInstances,
            ),
            X::FormatPainter => {
                let src = sel[0];
                self.canvas
                    .set_tool(crate::canvas::Tool::FormatPainter(src.0));
                self.status =
                    "Format Painter: click the elements that should get this look (Esc ends)"
                        .into();
            }
            X::StyleConvert => crate::tools::settings_ui::open(
                self,
                crate::tools::settings_ui::CfgKind::StyleConvert,
            ),
            X::StyleDetach => crate::tools::settings_ui::open(
                self,
                crate::tools::settings_ui::CfgKind::StyleDetach,
            ),
            X::TextsTable => {
                crate::tools::settings_ui::open(self, crate::tools::settings_ui::CfgKind::Texts)
            }
            X::ImagePoolMap => {
                crate::tools::settings_ui::open(self, crate::tools::settings_ui::CfgKind::ImagePool)
            }
            X::CheatSheet => crate::tools::settings_ui::open(
                self,
                crate::tools::settings_ui::CfgKind::CheatSheet,
            ),
            X::AnchorRight
            | X::AnchorBottom
            | X::AnchorStretchH
            | X::AnchorStretchV
            | X::AnchorCenter
            | X::ClearAnchors => {
                if let (Some(pid), Some(p)) = (page, self.project.as_ref()) {
                    let plan = crate::tools::arrange::anchor_plan(&p.doc, pid, &sel, cmd);
                    self.apply_plan(plan, false);
                }
            }
            X::PackGrid => {
                crate::tools::arrange::open(self, crate::tools::arrange::ArrangeKind::PackGrid)
            }
            X::Tidy => crate::tools::arrange::open(self, crate::tools::arrange::ArrangeKind::Tidy),
            X::FlipH | X::FlipV | X::Swap => {
                if let Some(plan) = self.arrange_plan(cmd) {
                    self.apply_plan(plan, false);
                }
            }
            X::SendPageToCodesys => crate::tools::arrange::send_page_to_codesys(self),
            X::OpenCodesysPages => self.open_codesys_pages(),
            X::CheckVisualization => crate::checks::request(self, true),
            X::ImportVariables => {
                if let Some(path) = self.dialogs.open_file(
                    "Import Variables",
                    &[("VisuSYS symbols (symbols.json)", &["json"])],
                ) {
                    self.import_variables(&path);
                }
            }
            X::ImportVariablesFolder => {
                if let Some(path) = self
                    .dialogs
                    .pick_folder("Import Variables from cds-text-sync Folder")
                {
                    self.import_variables(&path);
                }
            }
            X::RefreshVariables => {
                if let Some(path) = self.symbols.source.clone() {
                    self.import_variables(&path);
                }
            }
            X::Options => {
                crate::tools::settings_ui::open(self, crate::tools::settings_ui::CfgKind::Options)
            }
            X::CodesysIntegration => crate::tools::settings_ui::open(
                self,
                crate::tools::settings_ui::CfgKind::Integration,
            ),
            X::Customize => {
                self.modal = Some(Modal::Shortcuts {
                    filter: String::new(),
                })
            }
            X::ActivateKeyboardUsage => {}
            X::ToggleLock | X::ToggleHide => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let lock = cmd == X::ToggleLock;
                    let pg = p.doc.page(pid);
                    let all_on = sel.iter().all(|&i| {
                        pg.and_then(|pg| pg.element(i)).is_some_and(|e| {
                            if lock {
                                e.editor.locked
                            } else {
                                e.editor.hidden
                            }
                        })
                    });
                    let label = match (lock, all_on) {
                        (true, true) => "Unlock",
                        (true, false) => "Lock",
                        (false, true) => "Show",
                        (false, false) => "Hide",
                    };
                    let r = p.doc.transaction(label, None, |tx| {
                        for &i in &sel {
                            tx.edit_element(pid, i, |e| {
                                if lock {
                                    e.editor.locked = !all_on;
                                } else {
                                    e.editor.hidden = !all_on;
                                }
                                Ok(())
                            })?;
                        }
                        Ok(())
                    });
                    self.apply_result(r, label);
                    if !all_on {
                        // locked / hidden elements leave the selection
                        self.set_selection(Vec::new());
                    }
                }
            }
            X::RotateCw | X::RotateCcw => {
                if let (Some(pid), Some(p)) = (page, self.project.as_mut()) {
                    let d = if cmd == X::RotateCw { 90 } else { -90 };
                    let angles: Vec<(ElemId, i64)> = p
                        .doc
                        .page(pid)
                        .map(|pg| {
                            pg.top_level_of(&sel)
                                .into_iter()
                                .filter_map(|i| {
                                    pg.element(i)
                                        .map(|e| (i, visusys_model::geometry::angle(e) + d))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let r = edit::rotate_to(&mut p.doc, pid, &angles, None).map(|r| ((), r));
                    self.apply_result(r, "Rotate");
                }
            }
            X::Preview => {}
            X::InputConfiguration => {
                if let (Some(pid), Some(p)) = (page, self.project.as_ref())
                    && let Some(m) = Modal::input_config(p, pid, sel[0])
                {
                    self.modal = Some(m);
                }
            }
            X::EditText => {
                if let Some(pid) = page {
                    let id = sel[0];
                    self.canvas.begin_text_edit(self.project.as_ref(), pid, id);
                }
            }
            X::ToolSelect => self.canvas.set_tool(crate::canvas::Tool::Select),
            X::ToolPan => self.canvas.set_tool(crate::canvas::Tool::Pan),
            X::ToolText => self.canvas.set_tool(crate::canvas::Tool::Text),
            X::ToolPen => self.canvas.set_tool(crate::canvas::Tool::Pen),
            X::CloseEditor => {
                if let Some(pid) = page {
                    dock::close_document(&mut self.dock, Tab::Page(pid.0));
                    self.sync_active_from_dock();
                }
            }
            X::CloseAllEditors => {
                dock::close_documents(&mut self.dock);
                self.sync_active_from_dock();
            }
            X::CloseAllButThis => {
                if let Some(pid) = page {
                    dock::close_documents(&mut self.dock);
                    self.open_page(pid);
                }
            }
            X::NextEditor | X::PreviousEditor => {
                let tabs = dock::open_pages(&self.dock);
                if let (Some(pid), false) = (page, tabs.is_empty()) {
                    let i = tabs.iter().position(|&t| t == pid.0).unwrap_or(0);
                    let n = tabs.len();
                    let j = if cmd == X::NextEditor {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.open_page(visusys_model::PageId(tabs[j]));
                }
            }
            X::ResetLayout => {
                self.dock = dock::default_layout(self.screen.size());
                self.auto_hidden.clear();
                self.auto_shown = None;
                self.reopen_documents();
                dock::save_layout(&self.paths, &self.dock, &self.auto_hidden);
            }
            X::HelpContents => {
                ctx.open_url(egui::OpenUrl::new_tab(format!("{REPO}/tree/main/docs")))
            }
            X::ReleaseNotes => ctx.open_url(egui::OpenUrl::new_tab(format!("{REPO}/releases"))),
            X::ReportIssue => {
                ctx.open_url(egui::OpenUrl::new_tab(format!("{REPO}/issues/new/choose")))
            }
            X::KeyboardShortcuts => {
                self.modal = Some(Modal::Shortcuts {
                    filter: String::new(),
                })
            }
            X::ThirdPartyNotices => self.modal = Some(Modal::Notices),
            X::About => self.modal = Some(Modal::About),
            X::CommandPalette => {
                self.palette = Some(PaletteState::new(PaletteMode::Commands));
            }
            X::GoTo => {
                self.palette = Some(PaletteState::new(PaletteMode::GoTo));
            }
            X::ResetProperty => {
                self.props.reset_focused = true;
            }
        }
    }

    /// The `visusys-edit` plan of an arrange command for the current
    /// selection (align / size relative to the primary element = key object).
    pub fn arrange_plan(&self, cmd: Cmd) -> Option<EditResult<Plan>> {
        use visusys_edit::arrange::{
            self as ar, AlignEdge, AlignTo, Axis, Dimension, SizeRef, ZMove,
        };
        let p = self.project.as_ref()?;
        let pid = p.active?;
        let sel = p.selection(pid);
        let key = *sel.first()?;
        let doc = &p.doc;
        let align = |e| ar::align(doc, pid, sel, e, AlignTo::Key(key));
        Some(match cmd {
            Cmd::AlignLeft => align(AlignEdge::Left),
            Cmd::AlignRight => align(AlignEdge::Right),
            Cmd::AlignTop => align(AlignEdge::Top),
            Cmd::AlignBottom => align(AlignEdge::Bottom),
            Cmd::AlignCenterH => align(AlignEdge::HCenter),
            Cmd::AlignMiddleV => align(AlignEdge::VCenter),
            Cmd::SameWidth => ar::same_size(doc, pid, sel, Dimension::Width, SizeRef::Key(key)),
            Cmd::SameHeight => ar::same_size(doc, pid, sel, Dimension::Height, SizeRef::Key(key)),
            Cmd::SameSize => ar::same_size(doc, pid, sel, Dimension::Both, SizeRef::Key(key)),
            Cmd::SpaceH => ar::distribute_gaps(doc, pid, sel, Axis::Horizontal),
            Cmd::SpaceV => ar::distribute_gaps(doc, pid, sel, Axis::Vertical),
            Cmd::DistributeH => ar::distribute_centers(doc, pid, sel, Axis::Horizontal),
            Cmd::DistributeV => ar::distribute_centers(doc, pid, sel, Axis::Vertical),
            Cmd::RemoveSpacingH => ar::remove_spacing(doc, pid, sel, Axis::Horizontal),
            Cmd::RemoveSpacingV => ar::remove_spacing(doc, pid, sel, Axis::Vertical),
            Cmd::CenterOnPage => ar::center_on_page(doc, pid, sel, Dimension::Both),
            Cmd::BringToFront => ar::zorder(doc, pid, sel, ZMove::Front),
            Cmd::BringForward => ar::zorder(doc, pid, sel, ZMove::Forward),
            Cmd::SendBackward => ar::zorder(doc, pid, sel, ZMove::Backward),
            Cmd::SendToBack => ar::zorder(doc, pid, sel, ZMove::Back),
            Cmd::FlipH => ar::flip_positions(doc, pid, sel, Axis::Horizontal),
            Cmd::FlipV => ar::flip_positions(doc, pid, sel, Axis::Vertical),
            Cmd::Swap if sel.len() == 2 => ar::swap(doc, pid, sel[0], sel[1]),
            _ => return None,
        })
    }

    fn plan_available(&self, cmd: Cmd) -> Result<(), String> {
        let sel = self.selection();
        if sel.len() > 400 {
            return Ok(());
        }
        let rev = self.project.as_ref().map_or(0, |p| p.doc.revision());
        {
            let mut c = self.plan_cache.borrow_mut();
            if c.0 != rev || c.1 != sel {
                *c = (rev, sel, std::collections::HashMap::new());
            }
            if let Some(r) = c.2.get(&cmd) {
                return r.clone();
            }
        }
        let r = match self.arrange_plan(cmd) {
            Some(Err(e)) => Err(edit_reason(&e)),
            _ => Ok(()),
        };
        self.plan_cache.borrow_mut().2.insert(cmd, r.clone());
        r
    }

    /// Applies a `visusys-edit` plan as one undo step; reports the summary.
    pub fn apply_plan(
        &mut self,
        plan: EditResult<Plan>,
        quiet: bool,
    ) -> Option<visusys_edit::Applied> {
        let plan = match plan {
            Ok(p) => p,
            Err(e) => {
                let why = edit_reason(&e);
                self.status = why.clone();
                self.messages
                    .push(Message::new(Severity::Info, Source::Checks, why));
                return None;
            }
        };
        let p = self.project.as_mut()?;
        match plan.apply(&mut p.doc) {
            Ok(applied) => {
                self.changed(&applied.report);
                if !quiet {
                    self.status = format!("{}: {}", plan.label, plan.summary().describe());
                }
                Some(applied)
            }
            Err(e) => {
                self.error(
                    Source::Checks,
                    format!("{}: {}", plan.label, edit_reason(&e)),
                );
                None
            }
        }
    }

    /// The focused expression property row: (page, elements having it, current text).
    pub fn focused_expression(&self) -> Option<(visusys_model::PageId, Vec<ElemId>, String)> {
        let id = match self.props.focused.clone()? {
            (crate::panels::properties::RowKey::Prop(id), _) => id,
            (crate::panels::properties::RowKey::Complex(name), _) => {
                // Tap / Toggle variable of the single selected element
                let p = self.project.as_ref()?;
                let pid = p.active?;
                let sel = p.selection(pid);
                let e = p.doc.page(pid)?.element(*sel.first()?)?;
                let v = visusys_model::access::complex_inputs(e)
                    .into_iter()
                    .find(|c| c.name == name)
                    .map(|c| c.variable)
                    .unwrap_or_default();
                return Some((pid, sel.to_vec(), v));
            }
            _ => return None,
        };
        let p = self.project.as_ref()?;
        let pid = p.active?;
        let pg = p.doc.page(pid)?;
        let repo = p.doc.repo();
        let sel = p.selection(pid);
        let ids: Vec<ElemId> = sel
            .iter()
            .copied()
            .filter(|&i| {
                pg.element(i)
                    .is_some_and(|e| visusys_model::ops::element_has_property(repo, e, id))
            })
            .collect();
        let first = pg.element(*ids.first()?)?;
        if !matches!(
            visusys_model::props::describe(repo, first.type_name(), id).kind,
            visusys_model::PropKind::Expression { .. }
        ) {
            return None;
        }
        let text = match visusys_model::props::get(repo, first, id) {
            visusys_model::PropValue::Expression(s) => s,
            _ => String::new(),
        };
        Some((pid, ids, text))
    }

    /// Starts importing project variables from a `symbols.json` file or a
    /// cds-text-sync folder (background thread; progress in the status bar).
    pub fn import_variables(&mut self, path: &std::path::Path) {
        let ctx = self.ctx.clone();
        self.symbols.start(path, move || {
            if let Some(c) = &ctx {
                c.request_repaint();
            }
        });
        if self.sync_render {
            // tests: wait for the worker so the result is deterministic
            for _ in 0..600 {
                if !self.symbols.loading() {
                    break;
                }
                if let Some(r) = self.symbols.poll() {
                    self.symbols_loaded(r);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        self.status = format!("Importing variables from {} …", path.display());
    }

    /// Shows or hides a dock panel.
    pub fn toggle_panel(&mut self, tab: Tab) {
        if let Some(i) = self.auto_hidden.iter().position(|t| *t == tab) {
            self.auto_hidden.remove(i);
            self.auto_shown = None;
            dock::show_panel(&mut self.dock, tab);
        } else if self.dock.find_tab(&tab).is_some() {
            dock::hide_panel(&mut self.dock, tab);
        } else {
            dock::show_panel(&mut self.dock, tab);
        }
        dock::save_layout(&self.paths, &self.dock, &self.auto_hidden);
    }

    /// `true` if a panel is visible (docked or auto-hidden).
    pub fn panel_visible(&self, tab: Tab) -> bool {
        self.dock.find_tab(&tab).is_some() || self.auto_hidden.contains(&tab)
    }

    fn toggle_strip(&mut self, s: Strip) {
        if let (Some(pid), Some(p)) = (self.active_page(), self.project.as_mut()) {
            let v = p.view(pid);
            v.strip = if v.strip == Some(s) { None } else { Some(s) };
        }
    }

    /// Makes the dock's focused document the active page.
    pub fn sync_active_from_dock(&mut self) {
        let focused = dock::focused_page(&mut self.dock);
        if let Some(p) = self.project.as_mut() {
            let open = dock::open_pages(&self.dock);
            let new = focused
                .filter(|f| open.contains(f))
                .or_else(|| open.last().copied())
                .map(visusys_model::PageId);
            if p.active != new {
                p.active = new;
                self.props.on_selection_changed();
            }
        }
    }
}
