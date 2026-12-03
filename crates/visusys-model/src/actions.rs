//! Input configuration: the `VisualElementInputActions` hashtable (event →
//! array of actions) and the `ConfiguredComplexInputs` (Tap / Toggle).
//!
//! Known action classes decode into [`InputAction`] variants with all their
//! fields; encoding edits the original object in place (unknown fields and
//! field types survive), unknown classes stay [`InputAction::Unknown`].

use visusys_archive::{Entry, Guid, Node};

use crate::element::Element;
use crate::error::{ModelError, Result};
use crate::ids::{self, class};
use crate::tree::{self, Form};

/// Class id of `InputCloseDialogAction`.
pub const CLOSE_DIALOG: &str = "{5d84b30d-2b79-4065-9de4-596597fc09b4}";
/// Class id of `InputOpenDialogAction`.
pub const OPEN_DIALOG: &str = "{c01cd804-0a56-4714-ba1b-1040cfc48b6b}";
/// Class id of `ChangeLanguageInputAction`.
pub const CHANGE_LANGUAGE: &str = "{0b465b1a-56f7-4156-af53-ee076758cd13}";
/// Class id of `ChangeVisuInputAction`.
pub const CHANGE_VISU: &str = "{b4c3a27b-74e5-4a67-bfa9-12f8c8cda31f}";
/// Class id of the execute-command action.
pub const EXECUTE_COMMAND: &str = "{ebdd563b-12ac-4fdd-bb3f-2346a2c4b5f8}";
/// Class id of the frame-selection action.
pub const FRAME_SELECTION: &str = "{4df7df60-c933-4318-97d1-72bcd264f510}";
/// Class id of `InputBoxInputAction` (write variable).
pub const WRITE_VARIABLE: &str = "{e8e7e747-f76f-4dee-ab1c-b9637e41ac26}";
/// Class id of `STSnippetInputAction`.
pub const EXECUTE_ST: &str = "{6302d3fe-6ea5-4c42-819a-a9734a133b3d}";
/// Class id of `ToggleVarInputAction`.
pub const TOGGLE_VARIABLE: &str = "{9dcc475d-e53e-4dd3-abd9-995bf52d466f}";
/// Class id of `FileTransferInputAction`.
pub const FILE_TRANSFER: &str = "{31d6d51f-18ca-4c58-bc0d-28ffd7335811}";

const ENUM_CHANGE_VISU_TYPE: &str = "{a418300c-fdec-47d4-86a4-53b5a5f941fa}";
const ENUM_DIALOG_POSITION: &str = "{16f3f59a-37ad-4991-a1af-cc2926974e08}";
const ENUM_ASSIGN_TYPE: &str = "{36313871-641b-466f-a38c-d0f629c5ffdd}";
const ENUM_SEL_TYPE: &str = "{db81f68b-f091-4287-9583-0d25d85b481a}";
const ENUM_SELECTED_ACTION: &str = "{d504dc6a-266b-4e7b-8ec4-2ebdbdcb0a12}";
const CLS_EXECUTE_COMMAND_LIST: &str = "{2ab60f36-5582-42df-87c2-0a7e9c9bd0cd}";
const CLS_SELECTION: &str = "{5aaff85c-800d-4b11-a6ba-9c95533622a4}";
const CLS_GLOB_SEL: &str = "{f8c6f6c5-051b-44d6-ba67-8d147ee35427}";
const CLS_SELECTION_STEP: &str = "{836b77d9-11b4-4920-b77b-33a71b2b2f4e}";

/// A typed input action. String fields hold expressions or names exactly as
/// stored; `…33` fields of CODESYS (names of referenced objects) are mapped
/// to the plain field names here.
#[derive(Clone, Debug, PartialEq)]
pub enum InputAction {
    /// Close dialog.
    CloseDialog {
        /// Dialog name (`Dialog33`, `Current Dialog`).
        dialog: String,
        /// `OK` / `Cancel` / …
        result: String,
        /// `NumpadKeypad`.
        numpad_keypad: bool,
        /// `NumpadKeypadSet`.
        numpad_keypad_set: bool,
    },
    /// Open dialog.
    OpenDialog {
        /// Dialog name (`Dialog33`).
        dialog: String,
        /// `Parameters` hashtable (raw).
        parameters: Node,
        /// `Selected` hashtable (raw).
        selected: Node,
        /// `OpenModal`.
        modal: bool,
        /// `OpenCentered`.
        centered: bool,
        /// `PositionX` expression.
        x: String,
        /// `PositionY` expression.
        y: String,
    },
    /// Change language.
    ChangeLanguage {
        /// ISO 639 code or expression.
        language: String,
    },
    /// Change the shown visualization.
    ChangeVisu {
        /// `Assignment`, `Previous`, `AssignExpression`.
        kind: String,
        /// Target visualization name (`Assign33`).
        target: String,
        /// Target expression (`AssignExpr`).
        expr: String,
    },
    /// Execute command(s) (raw command list).
    ExecuteCommand {
        /// The `ExecuteCommand` object.
        commands: Node,
    },
    /// Switch frame visualization.
    FrameSelection {
        /// `SelType` (`Globally`, …).
        selection_type: String,
        /// `Selection.SelectedFrame`.
        frame: Guid,
        /// `Selection.Selection` index.
        selection: i64,
        /// `GlobSel.IndExpr`.
        index_expr: String,
        /// `GlobSel.AssignDir33`.
        assign_dir: String,
        /// `GlobSel.AssignExpr`.
        assign_expr: String,
        /// `GlobSel.AssignType` (`Directly`, …).
        assign_type: String,
        /// `SelectionStep.SelectedFrame`.
        step_frame: Guid,
        /// `SelectionStep.SelectedAction` (`SwitchNext`, …).
        step_action: String,
    },
    /// Write a variable (input box / numpad / keypad).
    WriteVariable {
        /// `InputBoxVariable` (empty = the element's text variable).
        variable: String,
        /// `InputType` (`Default`, `VisuDialogs.Numpad`, …).
        input_type: String,
        /// `InputBoxMin`.
        min: String,
        /// `InputBoxMax`.
        max: String,
        /// `InputBoxDialogTitle`.
        title: String,
        /// `Password`.
        password: bool,
        /// `UseTextOutputVariable`.
        use_text_output_variable: bool,
        /// `TextOutputVariableInitialized`.
        text_output_variable_initialized: bool,
        /// `OtherVarConversion`.
        conversion: String,
        /// `Format`.
        format: String,
        /// `DialogPosition` (`UseGlobalSetting`, `Centered`).
        dialog_position: String,
        /// `DialogXPos`.
        dialog_x: String,
        /// `DialogYPos`.
        dialog_y: String,
        /// `InputType_4_9_0_0`.
        input_type_4_9: String,
    },
    /// Execute ST code.
    ExecuteSt {
        /// The code.
        code: String,
    },
    /// Toggle a boolean variable.
    ToggleVariable {
        /// The variable.
        variable: String,
    },
    /// File transfer.
    FileTransfer {
        /// `TransferDirection`.
        direction: i64,
        /// `TransferType`.
        transfer_type: i64,
        /// `PlcObjectName`.
        plc_object: String,
        /// `ControlFlags`.
        control_flags: String,
        /// `TransferActiveVar`.
        active_var: String,
        /// `TransferSuccessfulVar`.
        success_var: String,
        /// `ErrorCodeVar`.
        error_var: String,
        /// `Dialog`.
        dialog: bool,
    },
    /// Any other class (user management, hotkey actions, newer classes …),
    /// kept verbatim.
    Unknown(Node),
}

fn s(n: &Node, f: &str) -> String {
    tree::field_str(n, f).unwrap_or("").to_string()
}
fn b(n: &Node, f: &str) -> bool {
    n.field(f).and_then(Node::as_bool).unwrap_or(false)
}
fn i(n: &Node, f: &str) -> i64 {
    n.field(f).and_then(Node::as_i64).unwrap_or(0)
}
fn g(n: &Node, f: &str) -> Guid {
    n.field(f).and_then(Node::as_guid).unwrap_or(Guid::NIL)
}

impl InputAction {
    /// Decodes an action object.
    pub fn decode(n: &Node) -> InputAction {
        match n.type_name().unwrap_or("") {
            CLOSE_DIALOG => InputAction::CloseDialog {
                dialog: s(n, "Dialog33"),
                result: s(n, "Result"),
                numpad_keypad: b(n, "NumpadKeypad"),
                numpad_keypad_set: b(n, "NumpadKeypadSet"),
            },
            OPEN_DIALOG => InputAction::OpenDialog {
                dialog: s(n, "Dialog33"),
                parameters: n
                    .field("Parameters")
                    .cloned()
                    .unwrap_or_else(|| Node::null(Some("Parameters"))),
                selected: n
                    .field("Selected")
                    .cloned()
                    .unwrap_or_else(|| Node::null(Some("Selected"))),
                modal: b(n, "OpenModal"),
                centered: b(n, "OpenCentered"),
                x: s(n, "PositionX"),
                y: s(n, "PositionY"),
            },
            CHANGE_LANGUAGE => InputAction::ChangeLanguage {
                language: s(n, "ChangeLanguage"),
            },
            CHANGE_VISU => InputAction::ChangeVisu {
                kind: s(n, "Type"),
                target: s(n, "Assign33"),
                expr: s(n, "AssignExpr"),
            },
            EXECUTE_COMMAND => InputAction::ExecuteCommand {
                commands: n
                    .field("ExecuteCommand")
                    .cloned()
                    .unwrap_or_else(|| Node::null(Some("ExecuteCommand"))),
            },
            FRAME_SELECTION => {
                let sel = n.field("Selection");
                let glob = n.field("GlobSel");
                let step = n.field("SelectionStep");
                let ss = |x: Option<&Node>, f: &str| x.map(|x| s(x, f)).unwrap_or_default();
                InputAction::FrameSelection {
                    selection_type: s(n, "SelType"),
                    frame: sel.map(|x| g(x, "SelectedFrame")).unwrap_or(Guid::NIL),
                    selection: sel.map(|x| i(x, "Selection")).unwrap_or(-1),
                    index_expr: ss(glob, "IndExpr"),
                    assign_dir: ss(glob, "AssignDir33"),
                    assign_expr: ss(glob, "AssignExpr"),
                    assign_type: ss(glob, "AssignType"),
                    step_frame: step.map(|x| g(x, "SelectedFrame")).unwrap_or(Guid::NIL),
                    step_action: ss(step, "SelectedAction"),
                }
            }
            WRITE_VARIABLE => InputAction::WriteVariable {
                variable: s(n, "InputBoxVariable"),
                input_type: s(n, "InputType"),
                min: s(n, "InputBoxMin"),
                max: s(n, "InputBoxMax"),
                title: s(n, "InputBoxDialogTitle"),
                password: b(n, "Password"),
                use_text_output_variable: b(n, "UseTextOutputVariable"),
                text_output_variable_initialized: b(n, "TextOutputVariableInitialized"),
                conversion: s(n, "OtherVarConversion"),
                format: s(n, "Format"),
                dialog_position: s(n, "DialogPosition"),
                dialog_x: s(n, "DialogXPos"),
                dialog_y: s(n, "DialogYPos"),
                input_type_4_9: s(n, "InputType_4_9_0_0"),
            },
            EXECUTE_ST => InputAction::ExecuteSt {
                code: s(n, "STSnippet"),
            },
            TOGGLE_VARIABLE => InputAction::ToggleVariable {
                variable: s(n, "ToggleVariable"),
            },
            FILE_TRANSFER => InputAction::FileTransfer {
                direction: i(n, "TransferDirection"),
                transfer_type: i(n, "TransferType"),
                plc_object: s(n, "PlcObjectName"),
                control_flags: s(n, "ControlFlags"),
                active_var: s(n, "TransferActiveVar"),
                success_var: s(n, "TransferSuccessfulVar"),
                error_var: s(n, "ErrorCodeVar"),
                dialog: b(n, "Dialog"),
            },
            _ => InputAction::Unknown(n.clone()),
        }
    }

    /// The class id of this action.
    pub fn class_id(&self) -> Option<&str> {
        Some(match self {
            InputAction::CloseDialog { .. } => CLOSE_DIALOG,
            InputAction::OpenDialog { .. } => OPEN_DIALOG,
            InputAction::ChangeLanguage { .. } => CHANGE_LANGUAGE,
            InputAction::ChangeVisu { .. } => CHANGE_VISU,
            InputAction::ExecuteCommand { .. } => EXECUTE_COMMAND,
            InputAction::FrameSelection { .. } => FRAME_SELECTION,
            InputAction::WriteVariable { .. } => WRITE_VARIABLE,
            InputAction::ExecuteSt { .. } => EXECUTE_ST,
            InputAction::ToggleVariable { .. } => TOGGLE_VARIABLE,
            InputAction::FileTransfer { .. } => FILE_TRANSFER,
            InputAction::Unknown(n) => return n.type_name(),
        })
    }

    /// The default object of a known class as the IDE creates it (fields
    /// and defaults verified in CODESYS 3.5.22.30), in XML form.
    pub fn default_node(class_id: &str) -> Option<Node> {
        let st = |n: &str, v: &str| Node::string(Some(n), v);
        let bo = |n: &str, v: bool| Node::bool(Some(n), v);
        let nu = |n: &str| Node::null(Some(n));
        let en = |n: &str, ty: &str, v: &str| Node::scalar(Some(n), ty, v);
        let ht = |n: &str| Node::dictionary(Some(n), "System.Collections.Hashtable", Vec::new());
        let fields = match class_id {
            CLOSE_DIALOG => vec![
                nu("Dialog"),
                st("Dialog33", "Current Dialog"),
                st("Result", "OK"),
                bo("NumpadKeypad", false),
                bo("NumpadKeypadSet", true),
            ],
            OPEN_DIALOG => vec![
                nu("Dialog"),
                st("Dialog33", ""),
                ht("Parameters"),
                ht("Selected"),
                bo("OpenModal", true),
                bo("OpenCentered", true),
                st("PositionX", ""),
                st("PositionY", ""),
            ],
            CHANGE_LANGUAGE => vec![st("ChangeLanguage", "")],
            CHANGE_VISU => vec![
                st("AssignExpr", ""),
                nu("Assign"),
                st("Assign33", ""),
                en("Type", ENUM_CHANGE_VISU_TYPE, "Assignment"),
            ],
            EXECUTE_COMMAND => vec![Node::object(
                Some("ExecuteCommand"),
                CLS_EXECUTE_COMMAND_LIST,
                vec![Node::list(
                    Some("ExecuteCommand"),
                    "System.Collections.ArrayList",
                    Vec::new(),
                )],
            )],
            FRAME_SELECTION => vec![
                Node::object(
                    Some("Selection"),
                    CLS_SELECTION,
                    vec![
                        Node::guid(Some("SelectedFrame"), Guid::NIL),
                        Node::int(Some("Selection"), -1),
                    ],
                ),
                Node::object(
                    Some("GlobSel"),
                    CLS_GLOB_SEL,
                    vec![
                        st("IndExpr", ""),
                        nu("AssignDir"),
                        st("AssignDir33", ""),
                        st("AssignExpr", ""),
                        en("AssignType", ENUM_ASSIGN_TYPE, "Directly"),
                    ],
                ),
                en("SelType", ENUM_SEL_TYPE, "Globally"),
                Node::object(
                    Some("SelectionStep"),
                    CLS_SELECTION_STEP,
                    vec![
                        Node::guid(Some("SelectedFrame"), Guid::NIL),
                        en("SelectedAction", ENUM_SELECTED_ACTION, "SwitchNext"),
                    ],
                ),
            ],
            WRITE_VARIABLE => vec![
                st("InputBoxVariable", ""),
                st("InputType", "Default"),
                st("InputBoxMin", ""),
                st("InputBoxMax", ""),
                st("InputBoxDialogTitle", ""),
                bo("Password", false),
                bo("UseTextOutputVariable", true),
                bo("TextOutputVariableInitialized", false),
                st("OtherVarConversion", ""),
                st("Format", ""),
                en("DialogPosition", ENUM_DIALOG_POSITION, "UseGlobalSetting"),
                st("DialogXPos", ""),
                st("DialogYPos", ""),
                st("InputType_4_9_0_0", ""),
            ],
            EXECUTE_ST => vec![st("STSnippet", "")],
            TOGGLE_VARIABLE => vec![st("ToggleVariable", ""), nu("Error")],
            FILE_TRANSFER => vec![
                Node::int(Some("TransferDirection"), 0),
                Node::int(Some("TransferType"), 0),
                st("PlcObjectName", ""),
                st("ControlFlags", ""),
                st("TransferActiveVar", ""),
                st("TransferSuccessfulVar", ""),
                st("ErrorCodeVar", ""),
                bo("Dialog", false),
            ],
            _ => return None,
        };
        Some(Node::object(None, class_id, fields))
    }

    /// Encodes the action: `base` (the original object, or `None` for a new
    /// one) is edited in place so unknown fields and stored types survive.
    pub fn encode(&self, base: Option<&Node>, form: Form) -> Result<Node> {
        if let InputAction::Unknown(n) = self {
            return form.convert(n);
        }
        let cls = self.class_id().unwrap_or("");
        if let Some(b) = base
            && b.type_name() == Some(cls)
            && InputAction::decode(b) == *self
        {
            let mut n = b.clone();
            n.set_name(None);
            return Ok(n);
        }
        let mut n = match base.filter(|b| b.type_name() == Some(cls)) {
            Some(b) => b.clone(),
            None => form.adapt(
                InputAction::default_node(cls)
                    .ok_or_else(|| ModelError::invalid(format!("no default for {cls}")))?,
            ),
        };
        // missing fields are only added when they carry a non-default value
        let ss = |n: &mut Node, f: &str, v: &str| {
            if n.field(f).is_some() || !v.is_empty() {
                tree::set_field_str(n, f, v, form);
            }
        };
        let sb = |n: &mut Node, f: &str, v: bool| {
            if n.field(f).is_some() || v {
                tree::set_field_bool(n, f, v, form);
            }
        };
        let si = |n: &mut Node, f: &str, v: i64| {
            if n.field(f).is_some() || v != 0 {
                tree::set_field_i64(n, f, v, form);
            }
        };
        match self {
            InputAction::CloseDialog {
                dialog,
                result,
                numpad_keypad,
                numpad_keypad_set,
            } => {
                ss(&mut n, "Dialog33", dialog);
                ss(&mut n, "Result", result);
                sb(&mut n, "NumpadKeypad", *numpad_keypad);
                sb(&mut n, "NumpadKeypadSet", *numpad_keypad_set);
            }
            InputAction::OpenDialog {
                dialog,
                parameters,
                selected,
                modal,
                centered,
                x,
                y,
            } => {
                ss(&mut n, "Dialog33", dialog);
                for (name, v) in [("Parameters", parameters), ("Selected", selected)] {
                    let mut v = form.convert(v)?;
                    v.set_name(Some(name));
                    if let Some(f) = n.field_mut(name)
                        && *f != v
                    {
                        *f = v;
                    }
                }
                sb(&mut n, "OpenModal", *modal);
                sb(&mut n, "OpenCentered", *centered);
                ss(&mut n, "PositionX", x);
                ss(&mut n, "PositionY", y);
            }
            InputAction::ChangeLanguage { language } => ss(&mut n, "ChangeLanguage", language),
            InputAction::ChangeVisu { kind, target, expr } => {
                ss(&mut n, "AssignExpr", expr);
                ss(&mut n, "Assign33", target);
                ss(&mut n, "Type", kind);
            }
            InputAction::ExecuteCommand { commands } => {
                let mut v = form.convert(commands)?;
                v.set_name(Some("ExecuteCommand"));
                if let Some(f) = n.field_mut("ExecuteCommand")
                    && *f != v
                {
                    *f = v;
                }
            }
            InputAction::FrameSelection {
                selection_type,
                frame,
                selection,
                index_expr,
                assign_dir,
                assign_expr,
                assign_type,
                step_frame,
                step_action,
            } => {
                ss(&mut n, "SelType", selection_type);
                if let Some(sel) = n.field_mut("Selection") {
                    tree::set_field_guid(sel, "SelectedFrame", *frame);
                    si(sel, "Selection", *selection);
                }
                if let Some(gl) = n.field_mut("GlobSel") {
                    ss(gl, "IndExpr", index_expr);
                    ss(gl, "AssignDir33", assign_dir);
                    ss(gl, "AssignExpr", assign_expr);
                    ss(gl, "AssignType", assign_type);
                }
                if let Some(st) = n.field_mut("SelectionStep") {
                    tree::set_field_guid(st, "SelectedFrame", *step_frame);
                    ss(st, "SelectedAction", step_action);
                }
            }
            InputAction::WriteVariable {
                variable,
                input_type,
                min,
                max,
                title,
                password,
                use_text_output_variable,
                text_output_variable_initialized,
                conversion,
                format,
                dialog_position,
                dialog_x,
                dialog_y,
                input_type_4_9,
            } => {
                ss(&mut n, "InputBoxVariable", variable);
                ss(&mut n, "InputType", input_type);
                ss(&mut n, "InputBoxMin", min);
                ss(&mut n, "InputBoxMax", max);
                ss(&mut n, "InputBoxDialogTitle", title);
                sb(&mut n, "Password", *password);
                sb(&mut n, "UseTextOutputVariable", *use_text_output_variable);
                sb(
                    &mut n,
                    "TextOutputVariableInitialized",
                    *text_output_variable_initialized,
                );
                ss(&mut n, "OtherVarConversion", conversion);
                ss(&mut n, "Format", format);
                ss(&mut n, "DialogPosition", dialog_position);
                ss(&mut n, "DialogXPos", dialog_x);
                ss(&mut n, "DialogYPos", dialog_y);
                ss(&mut n, "InputType_4_9_0_0", input_type_4_9);
            }
            InputAction::ExecuteSt { code } => ss(&mut n, "STSnippet", code),
            InputAction::ToggleVariable { variable } => ss(&mut n, "ToggleVariable", variable),
            InputAction::FileTransfer {
                direction,
                transfer_type,
                plc_object,
                control_flags,
                active_var,
                success_var,
                error_var,
                dialog,
            } => {
                si(&mut n, "TransferDirection", *direction);
                si(&mut n, "TransferType", *transfer_type);
                ss(&mut n, "PlcObjectName", plc_object);
                ss(&mut n, "ControlFlags", control_flags);
                ss(&mut n, "TransferActiveVar", active_var);
                ss(&mut n, "TransferSuccessfulVar", success_var);
                ss(&mut n, "ErrorCodeVar", error_var);
                sb(&mut n, "Dialog", *dialog);
            }
            InputAction::Unknown(_) => {}
        }
        n.set_name(None);
        Ok(n)
    }

    /// Applies `rewrite` to every expression-valued field; returns `true` if
    /// something changed.
    pub fn rewrite_expressions(&mut self, rewrite: &dyn Fn(&str) -> Option<String>) -> bool {
        let mut changed = false;
        let mut f = |s: &mut String| {
            if !crate::props::expression_is_empty(s)
                && let Some(n) = rewrite(s)
                && n != *s
            {
                *s = n;
                changed = true;
            }
        };
        match self {
            InputAction::OpenDialog { x, y, .. } => {
                f(x);
                f(y);
            }
            InputAction::ChangeVisu { expr, .. } => f(expr),
            InputAction::FrameSelection {
                index_expr,
                assign_expr,
                ..
            } => {
                f(index_expr);
                f(assign_expr);
            }
            InputAction::WriteVariable {
                variable,
                min,
                max,
                dialog_x,
                dialog_y,
                ..
            } => {
                f(variable);
                f(min);
                f(max);
                f(dialog_x);
                f(dialog_y);
            }
            InputAction::ExecuteSt { code } => f(code),
            InputAction::ToggleVariable { variable } => f(variable),
            InputAction::FileTransfer {
                active_var,
                success_var,
                error_var,
                ..
            } => {
                f(active_var);
                f(success_var);
                f(error_var);
            }
            _ => {}
        }
        changed
    }
}

/// The actions of one event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventActions {
    /// Event name (`OnMouseClick`, `OnMouseDown`, …).
    pub event: String,
    /// Actions in execution order.
    pub actions: Vec<InputAction>,
}

/// Reads all input actions of an element (dictionary order).
pub fn input_actions(e: &Element) -> Vec<EventActions> {
    let Some(d) = e.input_actions_node() else {
        return Vec::new();
    };
    d.entries()
        .iter()
        .map(|en| EventActions {
            event: en
                .key
                .value()
                .map(|v| v.to_text().into_owned())
                .unwrap_or_default(),
            actions: en
                .value
                .children()
                .iter()
                .map(InputAction::decode)
                .collect(),
        })
        .collect()
}

/// Writes the input actions of an element. Existing events keep their
/// position and their action objects are edited in place (matched by
/// index and class); events not listed are removed, new ones appended.
pub fn set_input_actions(e: &mut Element, events: &[EventActions]) -> Result<bool> {
    let form = e.form();
    let Some(d) = e.input_actions_node_mut() else {
        return Err(ModelError::invalid(
            "element has no VisualElementInputActions",
        ));
    };
    let old = d.clone();
    let mut new_entries: Vec<Entry> = Vec::new();
    for ev in events {
        let old_entry = old.entries().iter().find(|en| {
            en.key
                .value()
                .is_some_and(|v| v.to_text() == ev.event.as_str())
        });
        let old_items: &[Node] = old_entry.map(|en| en.value.children()).unwrap_or(&[]);
        let mut items = Vec::with_capacity(ev.actions.len());
        for (k, a) in ev.actions.iter().enumerate() {
            items.push(a.encode(old_items.get(k), form)?);
        }
        let entry = match old_entry {
            Some(en) => {
                let mut en = en.clone();
                if let Some(c) = en.value.children_mut() {
                    *c = items;
                }
                en
            }
            None => Entry::new(
                tree::scalar(form, None, "string", ev.event.as_str()),
                Node::array(None, class::ACTION_ARRAY, items),
            ),
        };
        new_entries.push(entry);
    }
    if let Some(entries) = d.entries_mut() {
        *entries = new_entries;
    }
    Ok(*d != old)
}

/// A configured complex input (Tap or Toggle).
#[derive(Clone, Debug, PartialEq)]
pub struct ComplexInput {
    /// `Tap`, `Toggle` or another name.
    pub name: String,
    /// `SignatureName` (`Visu_TapInput`, `Visu_ToggleInput`).
    pub signature: String,
    /// The variable (`pVariable`).
    pub variable: String,
    /// `bTapFalse` (Tap: write FALSE on tap).
    pub tap_false: Option<String>,
    /// `bTapOnEnterIfCaptured`.
    pub tap_on_enter_if_captured: Option<String>,
    /// `bToggleOnCapturedUp`.
    pub toggle_on_captured_up: Option<String>,
    /// `diBitOffset`.
    pub bit_offset: Option<String>,
    /// The original object.
    pub node: Node,
}

fn ci_member(n: &Node, id: u32) -> Option<&Node> {
    n.at("VisualElemMemberList/VisualElemMemberList")?
        .children()
        .iter()
        .find(|m| crate::element::member_id(m) == Some(id))
        .and_then(|m| m.field("Value"))
}

fn ci_text(n: &Node, id: u32) -> Option<String> {
    ci_member(n, id).map(|v| {
        v.value()
            .map(|x| x.to_text().into_owned())
            .unwrap_or_default()
    })
}

/// Reads the configured complex inputs.
pub fn complex_inputs(e: &Element) -> Vec<ComplexInput> {
    let Some(a) = e.complex_inputs_node() else {
        return Vec::new();
    };
    a.children()
        .iter()
        .map(|n| ComplexInput {
            name: s(n, "Name"),
            signature: s(n, "SignatureName"),
            variable: ci_text(n, ids::CI_VARIABLE).unwrap_or_default(),
            tap_false: ci_text(n, ids::CI_TAP_FALSE),
            tap_on_enter_if_captured: ci_text(n, ids::CI_TAP_ON_ENTER_IF_CAPTURED),
            toggle_on_captured_up: ci_text(n, ids::CI_TOGGLE_ON_CAPTURED_UP),
            bit_offset: ci_text(n, ids::CI_BIT_OFFSET),
            node: n.clone(),
        })
        .collect()
}

fn set_ci_member(n: &mut Node, id: u32, text: &str, form: Form) -> bool {
    let Some(list) = n
        .at_mut("VisualElemMemberList/VisualElemMemberList")
        .and_then(Node::children_mut)
    else {
        return false;
    };
    if let Some(v) = list
        .iter_mut()
        .find(|m| crate::element::member_id(m) == Some(id))
        .and_then(|m| m.field_mut("Value"))
    {
        if v.value().is_some_and(|x| x.to_text() == text) {
            return false;
        }
        if v.set_str(text).is_ok() {
            return true;
        }
    }
    list.push(Node::object(
        None,
        class::MEMBER,
        vec![
            tree::scalar(form, Some("Id"), "long", id.to_string()),
            tree::scalar(form, Some("Value"), "string", text),
        ],
    ));
    true
}

/// Writes the variable of the complex input `name` (`Tap`/`Toggle`), adding
/// the input if missing (with the description in `description`). An empty
/// variable removes the input.
pub fn set_complex_input_variable(
    e: &mut Element,
    name: &str,
    variable: &str,
    description: &str,
) -> bool {
    let form = e.form();
    let Some(a) = e.complex_inputs_node_mut() else {
        return false;
    };
    let Some(items) = a.children_mut() else {
        return false;
    };
    let pos = items
        .iter()
        .position(|n| tree::field_str(n, "Name") == Some(name));
    if variable.trim().is_empty() {
        return match pos {
            Some(p) => {
                items.remove(p);
                true
            }
            None => false,
        };
    }
    match pos {
        Some(p) => set_ci_member(&mut items[p], ids::CI_VARIABLE, variable, form),
        None => {
            let sig = match name {
                "Tap" => "Visu_TapInput",
                "Toggle" => "Visu_ToggleInput",
                other => other,
            };
            let mut n = form.adapt(Node::object(
                None,
                class::COMPLEX_INPUT,
                vec![
                    Node::null(Some("DescriptionTree")),
                    Node::object(
                        Some("VisualElemMemberList"),
                        class::MEMBER_LIST_WRAPPER,
                        vec![Node::list(
                            Some("VisualElemMemberList"),
                            class::MEMBER_LIST,
                            Vec::new(),
                        )],
                    ),
                    Node::string(Some("SignatureName"), sig),
                    Node::string(Some("Name"), name),
                    Node::string(Some("Description"), description),
                ],
            ));
            set_ci_member(&mut n, ids::CI_VARIABLE, variable, form);
            items.push(n);
            true
        }
    }
}

/// Applies `rewrite` to every expression of the input configuration
/// (action fields and complex-input variables). Returns `true` if changed.
pub fn rewrite_expressions(
    e: &mut Element,
    rewrite: &dyn Fn(&str) -> Option<String>,
) -> Result<bool> {
    let mut changed = false;
    let mut events = input_actions(e);
    let mut any = false;
    for ev in &mut events {
        for a in &mut ev.actions {
            any |= a.rewrite_expressions(rewrite);
        }
    }
    if any {
        changed |= set_input_actions(e, &events)?;
    }
    let form = e.form();
    if let Some(items) = e.complex_inputs_node_mut().and_then(Node::children_mut) {
        for n in items {
            if let Some(cur) = ci_text(n, ids::CI_VARIABLE)
                && !crate::props::expression_is_empty(&cur)
                && let Some(new) = rewrite(&cur)
                && new != cur
            {
                changed |= set_ci_member(n, ids::CI_VARIABLE, &new, form);
            }
        }
    }
    Ok(changed)
}
