//! The command registry: one table (id, label, menu path, icon, shortcut,
//! scope) feeding menus, toolbars, context menus, keyboard shortcuts and the
//! command palette. Availability (enabled + the reason when disabled) is
//! [`crate::app::AppState::availability`], execution
//! [`crate::app::AppState::execute`].

use egui::{Key, KeyboardShortcut, Modifiers};
use visusys_assets::Icon;

/// Every command of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Cmd {
    // File
    NewProject,
    OpenProject,
    OpenDemo,
    CloseProject,
    SaveProject,
    SaveProjectAs,
    ImportExport,
    ExportForCodesys,
    PageSetup,
    Print,
    Exit,
    // Edit
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    CopyForCodesys,
    PasteFromCodesys,
    PasteInPlace,
    Duplicate,
    SelectAll,
    Find,
    Replace,
    FindNext,
    FindPrevious,
    InputAssistant,
    GoToDefinition,
    // View
    ViewProject,
    ViewVariables,
    ViewToolbox,
    ViewProperties,
    ViewMessages,
    ViewElementList,
    ViewFindResults,
    FullScreen,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Zoom100,
    ZoomSelection,
    ToggleGrid,
    ToggleSnap,
    ToggleRulers,
    ToggleGuides,
    ToggleOutline,
    ThemeLight,
    ThemeDark,
    ThemeSystem,
    // Visualization
    AlignLeft,
    AlignTop,
    AlignRight,
    AlignBottom,
    AlignMiddleV,
    AlignCenterH,
    SameWidth,
    SameHeight,
    SameSize,
    SpaceH,
    SpaceV,
    DistributeH,
    DistributeV,
    RemoveSpacingH,
    RemoveSpacingV,
    CenterOnPage,
    BringToFront,
    BringForward,
    SendBackward,
    SendToBack,
    Group,
    Ungroup,
    Background,
    MultiplyElement,
    FrameSelection,
    EditFrameReferences,
    InterfaceEditor,
    HotkeysConfiguration,
    ElementList,
    ActivateKeyboardUsage,
    ToggleLock,
    ToggleHide,
    RotateCw,
    RotateCcw,
    FlipH,
    FlipV,
    BindVariable,
    RemoveBinding,
    CheckVisualization,
    Preview,
    InputConfiguration,
    EditText,
    EnterGroup,
    SelectParent,
    ToolSelect,
    ToolPan,
    ToolText,
    ToolPen,
    // Pages (project tree)
    AddPage,
    RenamePage,
    DuplicatePage,
    DeletePage,
    PageProperties,
    MovePageUp,
    MovePageDown,
    // Tools
    ImportVariables,
    RefreshVariables,
    CodesysIntegration,
    Customize,
    Options,
    // Window
    CloseEditor,
    CloseAllEditors,
    CloseAllButThis,
    ResetLayout,
    NextEditor,
    PreviousEditor,
    // Help
    HelpContents,
    KeyboardShortcuts,
    ReleaseNotes,
    ReportIssue,
    ThirdPartyNotices,
    About,
    // misc
    CommandPalette,
    GoTo,
    ResetProperty,
    ImportVariablesFolder,
    GenFaceplate,
    GenCompositeButton,
    GenButtonBar,
    GenNavigationBar,
    GenArrayGrid,
    GenFramesForInstances,
    FormatPainter,
    StyleConvert,
    StyleDetach,
    AnchorRight,
    AnchorBottom,
    AnchorStretchH,
    AnchorStretchV,
    AnchorCenter,
    ClearAnchors,
    TextsTable,
    PackGrid,
    Tidy,
    Swap,
    UpdateFrameParameters,
    SendPageToCodesys,
    CheatSheet,
    ImagePoolMap,
    OpenCodesysPages,
}

/// Where a shortcut is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everywhere (also while a text field has focus, for Ctrl chords).
    Global,
    /// The visualization editor (no text field focused).
    Editor,
    /// The property grid / text fields (handled by the widgets).
    Grid,
}

/// Static description of a command.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Menu label.
    pub label: &'static str,
    /// Menu path for the palette (`Edit`, `Visualization > Alignment`).
    pub menu: &'static str,
    /// Icon.
    pub icon: Option<Icon>,
    /// Keyboard shortcut.
    pub key: Option<KeyboardShortcut>,
    /// Second shortcut (shown only in the shortcut list).
    pub key2: Option<KeyboardShortcut>,
    /// Scope of the shortcut.
    pub scope: Scope,
}

const C: Modifiers = Modifiers::COMMAND;
const CS: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: true,
    mac_cmd: false,
    command: true,
};
const CA: Modifiers = Modifiers {
    alt: true,
    ctrl: false,
    shift: false,
    mac_cmd: false,
    command: true,
};
const CAS: Modifiers = Modifiers {
    alt: true,
    ctrl: false,
    shift: true,
    mac_cmd: false,
    command: true,
};
const S: Modifiers = Modifiers::SHIFT;
const N: Modifiers = Modifiers::NONE;

const fn k(m: Modifiers, key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(m, key))
}

fn sp(
    label: &'static str,
    menu: &'static str,
    icon: Option<Icon>,
    key: Option<KeyboardShortcut>,
    scope: Scope,
) -> Spec {
    Spec {
        label,
        menu,
        icon,
        key,
        key2: None,
        scope,
    }
}

impl Cmd {
    /// All commands (menu order).
    pub const ALL: &'static [Cmd] = &[
        Cmd::NewProject,
        Cmd::OpenProject,
        Cmd::OpenDemo,
        Cmd::CloseProject,
        Cmd::SaveProject,
        Cmd::SaveProjectAs,
        Cmd::ImportExport,
        Cmd::ExportForCodesys,
        Cmd::PageSetup,
        Cmd::Print,
        Cmd::Exit,
        Cmd::Undo,
        Cmd::Redo,
        Cmd::Cut,
        Cmd::Copy,
        Cmd::Paste,
        Cmd::Delete,
        Cmd::CopyForCodesys,
        Cmd::PasteFromCodesys,
        Cmd::PasteInPlace,
        Cmd::Duplicate,
        Cmd::SelectAll,
        Cmd::Find,
        Cmd::Replace,
        Cmd::FindNext,
        Cmd::FindPrevious,
        Cmd::InputAssistant,
        Cmd::GoToDefinition,
        Cmd::ViewProject,
        Cmd::ViewVariables,
        Cmd::ViewToolbox,
        Cmd::ViewProperties,
        Cmd::ViewMessages,
        Cmd::ViewElementList,
        Cmd::ViewFindResults,
        Cmd::FullScreen,
        Cmd::ZoomIn,
        Cmd::ZoomOut,
        Cmd::ZoomFit,
        Cmd::Zoom100,
        Cmd::ZoomSelection,
        Cmd::ToggleGrid,
        Cmd::ToggleSnap,
        Cmd::ToggleRulers,
        Cmd::ToggleGuides,
        Cmd::ToggleOutline,
        Cmd::ThemeLight,
        Cmd::ThemeDark,
        Cmd::ThemeSystem,
        Cmd::AlignLeft,
        Cmd::AlignTop,
        Cmd::AlignRight,
        Cmd::AlignBottom,
        Cmd::AlignMiddleV,
        Cmd::AlignCenterH,
        Cmd::SameWidth,
        Cmd::SameHeight,
        Cmd::SameSize,
        Cmd::SpaceH,
        Cmd::SpaceV,
        Cmd::DistributeH,
        Cmd::DistributeV,
        Cmd::RemoveSpacingH,
        Cmd::RemoveSpacingV,
        Cmd::CenterOnPage,
        Cmd::BringToFront,
        Cmd::BringForward,
        Cmd::SendBackward,
        Cmd::SendToBack,
        Cmd::Group,
        Cmd::Ungroup,
        Cmd::Background,
        Cmd::MultiplyElement,
        Cmd::FrameSelection,
        Cmd::EditFrameReferences,
        Cmd::InterfaceEditor,
        Cmd::HotkeysConfiguration,
        Cmd::ElementList,
        Cmd::ActivateKeyboardUsage,
        Cmd::ToggleLock,
        Cmd::ToggleHide,
        Cmd::RotateCw,
        Cmd::RotateCcw,
        Cmd::FlipH,
        Cmd::FlipV,
        Cmd::BindVariable,
        Cmd::RemoveBinding,
        Cmd::CheckVisualization,
        Cmd::Preview,
        Cmd::InputConfiguration,
        Cmd::EditText,
        Cmd::EnterGroup,
        Cmd::SelectParent,
        Cmd::ToolSelect,
        Cmd::ToolPan,
        Cmd::ToolText,
        Cmd::ToolPen,
        Cmd::AddPage,
        Cmd::RenamePage,
        Cmd::DuplicatePage,
        Cmd::DeletePage,
        Cmd::PageProperties,
        Cmd::MovePageUp,
        Cmd::MovePageDown,
        Cmd::ImportVariables,
        Cmd::RefreshVariables,
        Cmd::CodesysIntegration,
        Cmd::Customize,
        Cmd::Options,
        Cmd::CloseEditor,
        Cmd::CloseAllEditors,
        Cmd::CloseAllButThis,
        Cmd::ResetLayout,
        Cmd::NextEditor,
        Cmd::PreviousEditor,
        Cmd::HelpContents,
        Cmd::KeyboardShortcuts,
        Cmd::ReleaseNotes,
        Cmd::ReportIssue,
        Cmd::ThirdPartyNotices,
        Cmd::About,
        Cmd::CommandPalette,
        Cmd::GoTo,
        Cmd::ResetProperty,
        Cmd::ImportVariablesFolder,
        Cmd::GenFaceplate,
        Cmd::GenCompositeButton,
        Cmd::GenButtonBar,
        Cmd::GenNavigationBar,
        Cmd::GenArrayGrid,
        Cmd::GenFramesForInstances,
        Cmd::FormatPainter,
        Cmd::StyleConvert,
        Cmd::StyleDetach,
        Cmd::AnchorRight,
        Cmd::AnchorBottom,
        Cmd::AnchorStretchH,
        Cmd::AnchorStretchV,
        Cmd::AnchorCenter,
        Cmd::ClearAnchors,
        Cmd::TextsTable,
        Cmd::PackGrid,
        Cmd::Tidy,
        Cmd::Swap,
        Cmd::UpdateFrameParameters,
        Cmd::SendPageToCodesys,
        Cmd::CheatSheet,
        Cmd::ImagePoolMap,
        Cmd::OpenCodesysPages,
    ];

    /// The static description.
    #[allow(clippy::too_many_lines)]
    pub fn spec(self) -> Spec {
        use Cmd as X;
        use Scope::{Editor as E, Global as G, Grid};
        let f = "File";
        let e = "Edit";
        let v = "View";
        let z = "View > Zoom";
        let th = "View > Theme";
        let vi = "Visualization";
        let al = "Visualization > Alignment";
        let or = "Visualization > Order";
        let pg = "Project";
        let t = "Tools";
        let w = "Window";
        let h = "Help";
        let gn = "Visualization > Generate";
        let st = "Visualization > Style";
        let an = "Visualization > Anchors";
        let i = Some;
        match self {
            X::NewProject => sp("New Project…", f, i(Icon::FileNew), k(C, Key::N), G),
            X::OpenProject => sp("Open Project…", f, i(Icon::FileOpen), k(C, Key::O), G),
            X::OpenDemo => sp("Open Demo Project", f, None, None, G),
            X::CloseProject => sp("Close Project", f, None, None, G),
            X::SaveProject => sp("Save Project", f, i(Icon::Save), k(C, Key::S), G),
            X::SaveProjectAs => sp("Save Project As…", f, i(Icon::SaveAs), None, G),
            X::ImportExport => sp(
                "Import CODESYS Export (*.export / PLCopenXML)…",
                f,
                i(Icon::Import),
                None,
                G,
            ),
            X::ExportForCodesys => sp("Export for CODESYS…", f, i(Icon::Export), None, G),
            X::PageSetup => sp("Page Setup…", f, None, None, G),
            X::Print => sp("Print…", f, None, k(C, Key::P), G),
            X::Exit => sp("Exit", f, None, None, G),
            X::Undo => sp("Undo", e, i(Icon::Undo), k(C, Key::Z), G),
            X::Redo => sp("Redo", e, i(Icon::Redo), k(C, Key::Y), G),
            X::Cut => sp("Cut", e, i(Icon::Cut), k(C, Key::X), E),
            X::Copy => sp("Copy", e, i(Icon::Copy), k(C, Key::C), E),
            X::Paste => sp("Paste", e, i(Icon::Paste), k(C, Key::V), E),
            X::Delete => sp("Delete", e, i(Icon::Delete), k(N, Key::Delete), E),
            X::CopyForCodesys => sp(
                "Copy for CODESYS",
                e,
                i(Icon::CodesysCopy),
                k(CS, Key::C),
                E,
            ),
            X::PasteFromCodesys => sp(
                "Paste from CODESYS",
                e,
                i(Icon::CodesysPaste),
                k(CS, Key::V),
                E,
            ),
            X::PasteInPlace => sp("Paste in Place", e, None, None, E),
            X::Duplicate => sp("Duplicate", e, i(Icon::Duplicate), k(C, Key::D), E),
            X::SelectAll => sp("Select All", e, None, k(C, Key::A), E),
            X::Find => sp("Find…", e, i(Icon::Search), k(C, Key::F), G),
            X::Replace => sp("Replace…", e, i(Icon::Replace), k(C, Key::H), G),
            X::FindNext => sp("Find Next", e, None, k(N, Key::F3), G),
            X::FindPrevious => sp("Find Previous", e, None, k(S, Key::F3), G),
            X::InputAssistant => sp("Input Assistant…", e, None, k(N, Key::F2), Grid),
            X::GoToDefinition => sp("Go to Definition", e, None, k(N, Key::F12), Grid),
            X::ViewProject => sp("Project", v, i(Icon::Pages), None, G),
            X::ViewVariables => sp("Variables", v, i(Icon::Variables), None, G),
            X::ViewToolbox => sp("Visualization Toolbox", v, i(Icon::Toolbox), None, G),
            X::ViewProperties => sp("Properties", v, i(Icon::Properties), None, G),
            X::ViewMessages => sp("Messages", v, i(Icon::Problems), None, G),
            X::ViewElementList => sp("Element List", v, i(Icon::Layers), None, G),
            X::ViewFindResults => sp("Find Results", v, i(Icon::Search), None, G),
            X::FullScreen => sp("Full Screen", v, None, None, G),
            X::ZoomIn => Spec {
                key2: k(C, Key::Equals),
                ..sp("Zoom In", z, i(Icon::ZoomIn), k(C, Key::Plus), E)
            },
            X::ZoomOut => sp("Zoom Out", z, i(Icon::ZoomOut), k(C, Key::Minus), E),
            X::ZoomFit => sp("Zoom to Fit", z, i(Icon::ZoomFit), k(S, Key::Num1), E),
            X::Zoom100 => sp("100 %", z, i(Icon::Zoom100), k(C, Key::Num0), E),
            X::ZoomSelection => sp(
                "Zoom to Selection",
                z,
                i(Icon::ZoomSelection),
                k(S, Key::Num2),
                E,
            ),
            X::ToggleGrid => sp("Grid", v, i(Icon::Grid), k(C, Key::Quote), E),
            X::ToggleSnap => sp("Snap to Grid", v, i(Icon::Snap), k(CS, Key::Quote), E),
            X::ToggleRulers => sp("Rulers", v, i(Icon::Rulers), k(C, Key::R), E),
            X::ToggleGuides => sp("Guides", v, i(Icon::Guides), None, E),
            X::ToggleOutline => sp("Outline Mode", v, i(Icon::OutlineMode), k(CS, Key::Y), E),
            X::ThemeLight => sp("Light", th, None, None, G),
            X::ThemeDark => sp("Dark", th, None, None, G),
            X::ThemeSystem => sp("Follow Windows", th, None, None, G),
            X::AlignLeft => sp(
                "Align Left",
                al,
                i(Icon::AlignLeft),
                k(CA, Key::ArrowLeft),
                E,
            ),
            X::AlignTop => sp("Align Top", al, i(Icon::AlignTop), k(CA, Key::ArrowUp), E),
            X::AlignRight => sp(
                "Align Right",
                al,
                i(Icon::AlignRight),
                k(CA, Key::ArrowRight),
                E,
            ),
            X::AlignBottom => sp(
                "Align Bottom",
                al,
                i(Icon::AlignBottom),
                k(CA, Key::ArrowDown),
                E,
            ),
            X::AlignMiddleV => sp(
                "Align Vertical Center",
                al,
                i(Icon::AlignMiddleV),
                k(CA, Key::V),
                E,
            ),
            X::AlignCenterH => sp(
                "Align Horizontal Center",
                al,
                i(Icon::AlignCenterH),
                k(CA, Key::H),
                E,
            ),
            X::SameWidth => sp("Make Same Width", al, i(Icon::SameWidth), None, E),
            X::SameHeight => sp("Make Same Height", al, i(Icon::SameHeight), None, E),
            X::SameSize => sp("Make Same Size", al, i(Icon::SameSize), None, E),
            X::SpaceH => sp(
                "Make Horizontal Spacing Equal",
                al,
                i(Icon::SpaceH),
                k(CAS, Key::H),
                E,
            ),
            X::SpaceV => sp(
                "Make Vertical Spacing Equal",
                al,
                i(Icon::SpaceV),
                k(CAS, Key::V),
                E,
            ),
            X::DistributeH => sp(
                "Distribute Horizontally (centres)",
                al,
                i(Icon::DistributeH),
                None,
                E,
            ),
            X::DistributeV => sp(
                "Distribute Vertically (centres)",
                al,
                i(Icon::DistributeV),
                None,
                E,
            ),
            X::RemoveSpacingH => sp("Remove Horizontal Spacing", al, None, None, E),
            X::RemoveSpacingV => sp("Remove Vertical Spacing", al, None, None, E),
            X::CenterOnPage => sp("Center on Page", al, None, None, E),
            X::BringToFront => sp(
                "Bring to Front",
                or,
                i(Icon::BringToFront),
                k(CS, Key::CloseBracket),
                E,
            ),
            X::BringForward => sp(
                "Bring One to Front",
                or,
                i(Icon::BringForward),
                k(C, Key::CloseBracket),
                E,
            ),
            X::SendBackward => sp(
                "Send One to Back",
                or,
                i(Icon::SendBackward),
                k(C, Key::OpenBracket),
                E,
            ),
            X::SendToBack => sp(
                "Send to Back",
                or,
                i(Icon::SendToBack),
                k(CS, Key::OpenBracket),
                E,
            ),
            X::Group => sp("Group", vi, i(Icon::Group), k(C, Key::G), E),
            X::Ungroup => sp("Ungroup", vi, i(Icon::Ungroup), k(CS, Key::G), E),
            X::Background => sp("Background…", vi, None, None, E),
            X::MultiplyElement => sp("Multiply Visu Element…", vi, None, None, E),
            X::FrameSelection => sp("Frame Selection…", vi, None, None, E),
            X::EditFrameReferences => sp("Edit Frame References…", vi, None, None, E),
            X::InterfaceEditor => sp("Interface Editor", vi, None, None, E),
            X::HotkeysConfiguration => sp("Hotkeys Configuration", vi, i(Icon::Keyboard), None, E),
            X::ElementList => sp("Element List", vi, i(Icon::Layers), None, E),
            X::ActivateKeyboardUsage => sp("Activate Keyboard Usage", vi, None, None, E),
            X::ToggleLock => sp("Lock / Unlock Element", vi, i(Icon::Lock), None, E),
            X::ToggleHide => sp("Show / Hide Element", vi, i(Icon::Hide), None, E),
            X::RotateCw => sp("Rotate 90° Clockwise", vi, i(Icon::RotateCw), None, E),
            X::RotateCcw => sp(
                "Rotate 90° Counterclockwise",
                vi,
                i(Icon::RotateCcw),
                None,
                E,
            ),
            X::FlipH => sp("Flip Horizontal", vi, i(Icon::FlipH), None, E),
            X::FlipV => sp("Flip Vertical", vi, i(Icon::FlipV), None, E),
            X::BindVariable => sp("Bind to Variable…", vi, i(Icon::Link), k(C, Key::K), Grid),
            X::RemoveBinding => sp("Remove Binding", vi, i(Icon::Unlink), k(CS, Key::K), Grid),
            X::CheckVisualization => sp("Check Visualization", vi, i(Icon::Lint), k(CS, Key::B), G),
            X::Preview => sp(
                "Preview (simulate values)",
                vi,
                i(Icon::Preview),
                k(C, Key::F5),
                G,
            ),
            X::InputConfiguration => sp("Input Configuration…", vi, None, None, E),
            X::EditText => sp("Edit Text", vi, i(Icon::ToolText), k(N, Key::F2), E),
            X::EnterGroup => sp("Enter Group", vi, None, k(N, Key::Enter), E),
            X::SelectParent => sp("Select Parent", vi, None, k(S, Key::Enter), E),
            X::ToolSelect => sp("Select Tool", vi, i(Icon::ToolSelect), k(N, Key::V), E),
            X::ToolPan => sp("Pan Tool", vi, i(Icon::ToolPan), k(N, Key::H), E),
            X::ToolText => sp("Text Tool", vi, i(Icon::ToolText), k(N, Key::T), E),
            X::ToolPen => sp("Pen Tool (Polyline)", vi, i(Icon::ToolPen), k(N, Key::P), E),
            X::AddPage => sp("Add Visualization…", pg, i(Icon::Plus), None, G),
            X::RenamePage => sp("Rename", pg, None, None, G),
            X::DuplicatePage => sp("Duplicate Visualization", pg, i(Icon::Duplicate), None, G),
            X::DeletePage => sp("Delete Visualization", pg, i(Icon::Delete), None, G),
            X::PageProperties => sp("Properties…", pg, i(Icon::Settings), None, G),
            X::MovePageUp => sp("Move Up", pg, i(Icon::ChevronUp), None, G),
            X::MovePageDown => sp("Move Down", pg, i(Icon::ChevronDown), None, G),
            X::ImportVariables => sp(
                "Import Variables (Symbol Configuration)…",
                t,
                i(Icon::ImportVariables),
                None,
                G,
            ),
            X::RefreshVariables => sp("Refresh Variables", t, i(Icon::Refresh), None, G),
            X::CodesysIntegration => sp("CODESYS Integration…", t, i(Icon::Codesys), None, G),
            X::Customize => sp("Customize…", t, i(Icon::Keyboard), None, G),
            X::Options => sp("Options…", t, i(Icon::Settings), None, G),
            X::CloseEditor => sp("Close Editor", w, i(Icon::Close), k(C, Key::F4), G),
            X::CloseAllEditors => sp("Close All Editors", w, None, None, G),
            X::CloseAllButThis => sp("Close All But This", w, None, None, G),
            X::ResetLayout => sp("Reset Window Layout", w, None, None, G),
            X::NextEditor => sp("Next Editor", w, None, k(C, Key::Tab), G),
            X::PreviousEditor => sp("Previous Editor", w, None, k(CS, Key::Tab), G),
            X::HelpContents => sp("Contents", h, i(Icon::Help), k(N, Key::F1), G),
            X::KeyboardShortcuts => sp("Keyboard Shortcuts", h, i(Icon::Keyboard), None, G),
            X::ReleaseNotes => sp("Release Notes", h, i(Icon::ExternalLink), None, G),
            X::ReportIssue => sp("Report an Issue", h, i(Icon::ExternalLink), None, G),
            X::ThirdPartyNotices => sp("Third-Party Notices", h, None, None, G),
            X::About => sp("About VisuSYS", h, i(Icon::About), None, G),
            X::CommandPalette => sp(
                "Command Palette…",
                v,
                i(Icon::CommandPalette),
                k(CS, Key::P),
                G,
            ),
            X::GoTo => sp("Go to Page or Element…", e, None, k(CS, Key::O), G),
            X::ImportVariablesFolder => sp(
                "Import Variables from cds-text-sync Folder…",
                t,
                i(Icon::Folder),
                None,
                G,
            ),
            X::GenFaceplate => sp("Faceplate from Type…", gn, i(Icon::Toolbox), None, E),
            X::GenCompositeButton => sp("Composite Button…", gn, None, None, E),
            X::GenButtonBar => sp("Button Bar…", gn, None, None, E),
            X::GenNavigationBar => sp("Navigation Bar…", gn, None, None, E),
            X::GenArrayGrid => sp("Array Grid…", gn, i(Icon::Grid), None, E),
            X::GenFramesForInstances => sp("Frames for Instances…", gn, None, None, E),
            X::FormatPainter => sp("Format Painter", st, i(Icon::Eyedropper), None, E),
            X::StyleConvert => sp(
                "Convert to Style Colours and Fonts…",
                st,
                i(Icon::StyleToken),
                None,
                E,
            ),
            X::StyleDetach => sp("Detach from Style…", st, None, None, E),
            X::AnchorRight => sp("Anchor Right", an, None, None, E),
            X::AnchorBottom => sp("Anchor Bottom", an, None, None, E),
            X::AnchorStretchH => sp("Stretch Horizontally", an, None, None, E),
            X::AnchorStretchV => sp("Stretch Vertically", an, None, None, E),
            X::AnchorCenter => sp("Keep Centred", an, None, None, E),
            X::ClearAnchors => sp("Remove Anchors", an, None, None, E),
            X::TextsTable => sp("Texts…", vi, i(Icon::TextAlignLeft), None, E),
            X::PackGrid => sp("Pack into Grid…", al, i(Icon::Grid), None, E),
            X::Tidy => sp("Tidy Up (Snap to Grid)…", al, i(Icon::Snap), None, E),
            X::Swap => sp("Swap Positions", al, None, None, E),
            X::UpdateFrameParameters => {
                sp("Update Frame Parameters", vi, i(Icon::Refresh), None, E)
            }
            X::SendPageToCodesys => sp("Send Page to CODESYS…", f, i(Icon::Codesys), None, G),
            X::CheatSheet => sp("Editing Tools Cheat Sheet", h, i(Icon::Help), None, G),
            X::ImagePoolMap => sp("Image Pool Preview Mapping…", pg, i(Icon::Folder), None, G),
            X::OpenCodesysPages => sp(
                "Open Pages from CODESYS Project",
                f,
                i(Icon::Import),
                None,
                G,
            ),
            X::ResetProperty => sp(
                "Reset Property to Default",
                e,
                i(Icon::Reset),
                k(C, Key::Backspace),
                Grid,
            ),
        }
    }

    /// Label shown in menus (Undo/Redo get their step label elsewhere).
    pub fn label(self) -> &'static str {
        self.spec().label
    }
}

/// "Ctrl+Shift+C" for a shortcut (Windows names).
pub fn format_shortcut(s: &KeyboardShortcut) -> String {
    let mut out = String::new();
    if s.modifiers.ctrl || s.modifiers.command {
        out.push_str("Ctrl+");
    }
    if s.modifiers.alt {
        out.push_str("Alt+");
    }
    if s.modifiers.shift {
        out.push_str("Shift+");
    }
    let name = match s.logical_key {
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Delete => "Del",
        Key::Plus => "Plus",
        Key::Minus => "Minus",
        Key::Equals => "=",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Quote => "'",
        Key::Backspace => "Backspace",
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        other => other.name(),
    };
    out.push_str(name);
    out
}

/// Shortcut text of a command (empty if none).
pub fn shortcut_text(cmd: Cmd) -> String {
    cmd.spec()
        .key
        .as_ref()
        .map(format_shortcut)
        .unwrap_or_default()
}

/// Tooltip: "Align Left (Ctrl+Alt+Left)".
pub fn tooltip(cmd: Cmd) -> String {
    let s = cmd.spec();
    match s.key {
        Some(k) => format!(
            "{} ({})",
            s.label.trim_end_matches('…'),
            format_shortcut(&k)
        ),
        None => s.label.trim_end_matches('…').to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_chord_twice_in_one_scope() {
        let mut seen: Vec<(String, &str, Cmd)> = Vec::new();
        for &c in Cmd::ALL {
            let s = c.spec();
            for key in [s.key, s.key2].into_iter().flatten() {
                let scope = match s.scope {
                    // grid shortcuts never fire on the canvas, editor ones never in the grid;
                    // global ones conflict with both
                    Scope::Global => "global",
                    Scope::Editor => "editor",
                    Scope::Grid => "grid",
                };
                let chord = format_shortcut(&key);
                for (other, osc, oc) in &seen {
                    let clash =
                        *other == chord && (*osc == scope || *osc == "global" || scope == "global");
                    assert!(!clash, "{chord} used by {oc:?} and {c:?}");
                }
                seen.push((chord, scope, c));
            }
        }
    }

    #[test]
    fn every_command_has_a_label_and_menu() {
        for &c in Cmd::ALL {
            let s = c.spec();
            assert!(!s.label.is_empty() && !s.menu.is_empty(), "{c:?}");
        }
    }
}
