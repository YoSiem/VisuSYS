//! Bindings: every IEC expression an element carries — expression members,
//! frame parameters, input-action fields and Tap/Toggle variables — with a
//! stable site address, the type the property expects and whether it is a
//! write target. Used by duplication, find & replace and the lint engine.

use std::cell::RefCell;
use std::collections::HashMap;

use visusys_model::actions::{self, InputAction};
use visusys_model::props::{self, PropKind};
use visusys_model::visusys_schema::Repository;
use visusys_model::{Element, PropValue, access, ids};
use visusys_symbols::TypeFilter;

use crate::error::{EditError, EditResult};

/// A field of an input action that holds an expression (or ST code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ActionField {
    /// Write/toggle variable.
    Variable,
    /// Input minimum.
    Min,
    /// Input maximum.
    Max,
    /// Dialog X position.
    PositionX,
    /// Dialog Y position.
    PositionY,
    /// Change-visu target expression.
    Expression,
    /// Frame-selection index expression.
    IndexExpression,
    /// Frame-selection assignment expression.
    AssignExpression,
    /// ST code of an *Execute ST code* action.
    Code,
    /// File transfer: "transfer active" variable.
    ActiveVariable,
    /// File transfer: "transfer successful" variable.
    SuccessVariable,
    /// File transfer: error-code variable.
    ErrorVariable,
}

impl ActionField {
    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            ActionField::Variable => "variable",
            ActionField::Min => "minimum",
            ActionField::Max => "maximum",
            ActionField::PositionX => "X position",
            ActionField::PositionY => "Y position",
            ActionField::Expression => "expression",
            ActionField::IndexExpression => "index expression",
            ActionField::AssignExpression => "assignment expression",
            ActionField::Code => "ST code",
            ActionField::ActiveVariable => "active variable",
            ActionField::SuccessVariable => "success variable",
            ActionField::ErrorVariable => "error variable",
        }
    }
}

/// Where an expression lives inside an element.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BindingSite {
    /// An expression-typed member (property id).
    Member(u32),
    /// A parameter of a frame/tab reference.
    FrameParameter {
        /// Index of the reference.
        reference: usize,
        /// Interface variable name.
        name: String,
        /// Member id holding the assignment.
        id: u32,
    },
    /// A field of an input action.
    Action {
        /// Event name (`OnMouseClick` …).
        event: String,
        /// Index of the action within the event.
        index: usize,
        /// The field.
        field: ActionField,
    },
    /// The variable of a Tap/Toggle complex input.
    ComplexInput(String),
}

/// One non-empty expression of an element.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// Address.
    pub site: BindingSite,
    /// Human-readable location (`m_pTextChanges..pVarText`,
    /// `OnMouseClick › Write variable › variable`, `Toggle variable`).
    pub label: String,
    /// The expression text.
    pub text: String,
    /// The type the property expects.
    pub expected: TypeFilter,
    /// The expression must be a writable variable.
    pub write: bool,
    /// The text is ST code (not a single expression).
    pub is_code: bool,
}

/// Element types whose `m_pVariable..pVariable` is written by the element
/// (switches, check boxes …); for lamps it is only read.
const WRITING_TYPES: &[&str] = &[
    "VisuFbElemDipSwitch",
    "VisuFbElemPowerSwitch",
    "VisuFbElemPushSwitch",
    "VisuFbElemPushSwitchLed",
    "VisuFbElemRockerSwitch",
    "VisuFbElemRotarySwitch",
    "VisuFbCheckbox",
    "VisuFbRadioButton",
    "VisuFbElemSlider",
    "VisuFbElemScrollbar",
    "VisuFbElemSpinControl",
    "VisuFbElemPotentiometer360",
    "VisuFbRoundSlider",
    "VisuFbComboBoxInteger",
    "VisuFbComboBoxArray",
];

/// Maps a descriptor type class / IEC type to what a binding must deliver.
pub fn filter_for(type_class: &str, iec_type: &str) -> TypeFilter {
    match type_class.to_ascii_lowercase().as_str() {
        "bool" | "bit" => TypeFilter::Bool,
        "sint" | "usint" | "int" | "uint" | "dint" | "udint" | "lint" | "ulint" | "byte"
        | "word" | "dword" | "lword" | "real" | "lreal" => TypeFilter::Numeric,
        "string" | "wstring" => TypeFilter::String,
        "time" | "ltime" | "date" | "dt" | "tod" | "date_and_time" | "time_of_day" => {
            TypeFilter::TimeOrDate
        }
        _ => match iec_type.to_ascii_uppercase().as_str() {
            "BOOL" => TypeFilter::Bool,
            "STRING" | "WSTRING" => TypeFilter::String,
            "REAL" | "LREAL" | "INT" | "DINT" | "UINT" | "UDINT" | "SINT" | "USINT" | "LINT"
            | "ULINT" | "BYTE" | "WORD" | "DWORD" | "LWORD" => TypeFilter::Numeric,
            _ => TypeFilter::Any,
        },
    }
}

fn frame_filter(type_class: &str, iec: &str) -> TypeFilter {
    let f = filter_for(type_class, iec);
    if f != TypeFilter::Any {
        return f;
    }
    let t = iec.trim();
    if t.is_empty() || t.contains(' ') || t.contains('(') || t.contains('[') {
        TypeFilter::Any
    } else {
        match filter_for(t, t) {
            TypeFilter::Any => TypeFilter::Named(t.to_string()),
            other => other,
        }
    }
}

/// The member path label of a property id.
pub fn member_label(repo: &Repository, type_name: &str, id: u32) -> String {
    repo.resolve(type_name, id)
        .map(|r| r.path.to_string())
        .unwrap_or_else(|| format!("member {id}"))
}

fn action_name(a: &InputAction) -> &'static str {
    match a {
        InputAction::CloseDialog { .. } => "Close dialog",
        InputAction::OpenDialog { .. } => "Open dialog",
        InputAction::ChangeLanguage { .. } => "Change language",
        InputAction::ChangeVisu { .. } => "Change shown visualization",
        InputAction::ExecuteCommand { .. } => "Execute command",
        InputAction::FrameSelection { .. } => "Switch frame visualization",
        InputAction::WriteVariable { .. } => "Write variable",
        InputAction::ExecuteSt { .. } => "Execute ST code",
        InputAction::ToggleVariable { .. } => "Toggle variable",
        InputAction::FileTransfer { .. } => "File transfer",
        InputAction::Unknown(_) => "Unknown action",
    }
}

/// The expression fields of an action with their expected type and write
/// flag.
pub fn action_fields(a: &InputAction) -> Vec<(ActionField, &str, TypeFilter, bool)> {
    use ActionField as F;
    match a {
        InputAction::OpenDialog { x, y, .. } => vec![
            (F::PositionX, x.as_str(), TypeFilter::Numeric, false),
            (F::PositionY, y.as_str(), TypeFilter::Numeric, false),
        ],
        InputAction::ChangeVisu { expr, .. } => {
            vec![(F::Expression, expr.as_str(), TypeFilter::String, false)]
        }
        InputAction::FrameSelection {
            index_expr,
            assign_expr,
            ..
        } => vec![
            (
                F::IndexExpression,
                index_expr.as_str(),
                TypeFilter::Numeric,
                false,
            ),
            (
                F::AssignExpression,
                assign_expr.as_str(),
                TypeFilter::String,
                false,
            ),
        ],
        InputAction::WriteVariable {
            variable,
            min,
            max,
            dialog_x,
            dialog_y,
            ..
        } => vec![
            (F::Variable, variable.as_str(), TypeFilter::Any, true),
            (F::Min, min.as_str(), TypeFilter::Numeric, false),
            (F::Max, max.as_str(), TypeFilter::Numeric, false),
            (F::PositionX, dialog_x.as_str(), TypeFilter::Numeric, false),
            (F::PositionY, dialog_y.as_str(), TypeFilter::Numeric, false),
        ],
        InputAction::ExecuteSt { code } => vec![(F::Code, code.as_str(), TypeFilter::Any, false)],
        InputAction::ToggleVariable { variable } => {
            vec![(F::Variable, variable.as_str(), TypeFilter::Bool, true)]
        }
        InputAction::FileTransfer {
            active_var,
            success_var,
            error_var,
            ..
        } => vec![
            (
                F::ActiveVariable,
                active_var.as_str(),
                TypeFilter::Bool,
                true,
            ),
            (
                F::SuccessVariable,
                success_var.as_str(),
                TypeFilter::Bool,
                true,
            ),
            (F::ErrorVariable, error_var.as_str(), TypeFilter::Any, true),
        ],
        _ => Vec::new(),
    }
}

/// Sets one expression field of an action; `false` if the action has no
/// such field.
pub fn set_action_field(a: &mut InputAction, field: ActionField, v: &str) -> bool {
    use ActionField as F;
    let slot: &mut String = match (a, field) {
        (InputAction::OpenDialog { x, .. }, F::PositionX) => x,
        (InputAction::OpenDialog { y, .. }, F::PositionY) => y,
        (InputAction::ChangeVisu { expr, .. }, F::Expression) => expr,
        (InputAction::FrameSelection { index_expr, .. }, F::IndexExpression) => index_expr,
        (InputAction::FrameSelection { assign_expr, .. }, F::AssignExpression) => assign_expr,
        (InputAction::WriteVariable { variable, .. }, F::Variable) => variable,
        (InputAction::WriteVariable { min, .. }, F::Min) => min,
        (InputAction::WriteVariable { max, .. }, F::Max) => max,
        (InputAction::WriteVariable { dialog_x, .. }, F::PositionX) => dialog_x,
        (InputAction::WriteVariable { dialog_y, .. }, F::PositionY) => dialog_y,
        (InputAction::ExecuteSt { code }, F::Code) => code,
        (InputAction::ToggleVariable { variable }, F::Variable) => variable,
        (InputAction::FileTransfer { active_var, .. }, F::ActiveVariable) => active_var,
        (InputAction::FileTransfer { success_var, .. }, F::SuccessVariable) => success_var,
        (InputAction::FileTransfer { error_var, .. }, F::ErrorVariable) => error_var,
        _ => return false,
    };
    *slot = v.to_string();
    true
}

type KindsOfType = HashMap<u32, (PropKind, Option<String>)>;

/// A memo of [`props::describe`] results per (element type, member id)
/// for loops over many elements (lint, find): describing a member resolves
/// its path in the schema, which dominates otherwise.
#[derive(Debug, Default)]
pub struct KindCache {
    map: RefCell<HashMap<String, KindsOfType>>,
}

impl KindCache {
    /// An empty cache.
    pub fn new() -> Self {
        KindCache::default()
    }

    /// The kind and member path of member `id` of `type_name`.
    pub fn describe(
        &self,
        repo: &Repository,
        type_name: &str,
        id: u32,
    ) -> (PropKind, Option<String>) {
        if let Some(v) = self.map.borrow().get(type_name).and_then(|m| m.get(&id)) {
            return v.clone();
        }
        let info = props::describe(repo, type_name, id);
        let v = (info.kind, info.path);
        self.map
            .borrow_mut()
            .entry(type_name.to_string())
            .or_default()
            .insert(id, v.clone());
        v
    }

    /// `true` if member `id` of `type_name` is a colour.
    pub fn is_color(&self, repo: &Repository, type_name: &str, id: u32) -> bool {
        if let Some(v) = self.map.borrow().get(type_name).and_then(|m| m.get(&id)) {
            return v.0 == PropKind::Color;
        }
        self.describe(repo, type_name, id).0 == PropKind::Color
    }
}

/// Every non-empty binding of one element (its own members only; group
/// children are separate elements). Order: members in stored order, frame
/// parameters, input actions (event order), complex inputs.
pub fn bindings(repo: &Repository, e: &Element) -> Vec<Binding> {
    bindings_cached(repo, e, &KindCache::new())
}

/// [`bindings`] with a shared [`KindCache`].
pub fn bindings_cached(repo: &Repository, e: &Element, cache: &KindCache) -> Vec<Binding> {
    let mut out = Vec::new();
    let ty = e.type_name().to_string();
    let writes_variable = WRITING_TYPES.iter().any(|t| t.eq_ignore_ascii_case(&ty));
    for id in e.member_ids() {
        let (kind, path) = cache.describe(repo, &ty, id);
        let PropKind::Expression {
            type_class,
            iec_type,
        } = &kind
        else {
            continue;
        };
        let Some(text) = e.member_str(id) else {
            continue;
        };
        if props::expression_is_empty(text) {
            continue;
        }
        let expected = if id == ids::TEXT_VARIABLE || id == ids::TOOLTIP_VARIABLE {
            TypeFilter::Any
        } else {
            filter_for(type_class, iec_type)
        };
        out.push(Binding {
            site: BindingSite::Member(id),
            label: path.clone().unwrap_or_else(|| format!("member {id}")),
            text: text.to_string(),
            expected,
            write: id == ids::VARIABLE && writes_variable,
            is_code: false,
        });
    }
    for r in access::frame_references(e) {
        for p in r.parameters {
            let Some(v) = p.value.as_deref() else {
                continue;
            };
            if props::expression_is_empty(v) {
                continue;
            }
            out.push(Binding {
                site: BindingSite::FrameParameter {
                    reference: r.index,
                    name: p.name.clone(),
                    id: p.id,
                },
                label: format!("{} › {}", r.visualization, p.name),
                text: v.to_string(),
                expected: frame_filter(&p.type_class, &p.iec_type),
                write: p.type_class.eq_ignore_ascii_case("Reference"),
                is_code: false,
            });
        }
    }
    for ev in access::input_actions(e) {
        for (k, a) in ev.actions.iter().enumerate() {
            for (field, text, expected, write) in action_fields(a) {
                if props::expression_is_empty(text) {
                    continue;
                }
                out.push(Binding {
                    site: BindingSite::Action {
                        event: ev.event.clone(),
                        index: k,
                        field,
                    },
                    label: format!("{} › {} › {}", ev.event, action_name(a), field.name()),
                    text: text.to_string(),
                    expected,
                    write,
                    is_code: field == ActionField::Code,
                });
            }
        }
    }
    for ci in access::complex_inputs(e) {
        if props::expression_is_empty(&ci.variable) {
            continue;
        }
        out.push(Binding {
            site: BindingSite::ComplexInput(ci.name.clone()),
            label: format!("{} variable", ci.name),
            text: ci.variable.clone(),
            expected: TypeFilter::Bool,
            write: true,
            is_code: false,
        });
    }
    out
}

/// Writes one binding. Returns `true` if the element changed.
pub fn set_binding(
    repo: &Repository,
    e: &mut Element,
    site: &BindingSite,
    text: &str,
) -> EditResult<bool> {
    let changed = match site {
        BindingSite::Member(id) => {
            props::set(repo, e, *id, PropValue::Expression(text.to_string()))?
        }
        BindingSite::FrameParameter {
            reference, name, ..
        } => {
            let mut refs = visusys_model::frames::frame_references(e);
            let p = refs
                .get_mut(*reference)
                .and_then(|r| r.parameters.iter_mut().find(|p| p.name == *name))
                .ok_or_else(|| {
                    EditError::invalid(format!(
                        "no frame parameter {name} in reference {reference}"
                    ))
                })?;
            p.value_expression = Some(text.to_string()).filter(|s| !s.trim().is_empty());
            let c = visusys_model::frames::set_frame_references(e, &refs)?;
            if c {
                props::apply_invariants(repo, e, &[]);
            }
            c
        }
        BindingSite::Action {
            event,
            index,
            field,
        } => {
            let mut events = actions::input_actions(e);
            let a = events
                .iter_mut()
                .find(|x| x.event == *event)
                .and_then(|x| x.actions.get_mut(*index))
                .ok_or_else(|| EditError::invalid(format!("no action {event}[{index}]")))?;
            if !set_action_field(a, *field, text) {
                return Err(EditError::invalid(format!(
                    "action {event}[{index}] has no {}",
                    field.name()
                )));
            }
            let c = actions::set_input_actions(e, &events)?;
            if c {
                props::apply_invariants(repo, e, &[]);
            }
            c
        }
        BindingSite::ComplexInput(name) => {
            if text.trim().is_empty() {
                return Err(EditError::invalid(
                    "an empty Tap/Toggle variable would remove the input",
                ));
            }
            let c = actions::set_complex_input_variable(e, name, text, "");
            if c {
                props::apply_invariants(repo, e, &[]);
            }
            c
        }
    };
    Ok(changed)
}

/// Applies `f` to every binding of `e`; `f` returns the new text or `None`
/// to keep it. Returns the number of changed bindings.
pub fn rewrite(
    repo: &Repository,
    e: &mut Element,
    f: &mut dyn FnMut(&Binding) -> Option<String>,
) -> EditResult<usize> {
    let mut n = 0;
    for b in bindings(repo, e) {
        if let Some(new) = f(&b)
            && new != b.text
            && set_binding(repo, e, &b.site, &new)?
        {
            n += 1;
        }
    }
    Ok(n)
}

/// Calls `f` on every detached child (recursively, depth first) of a
/// detached element and writes the children back.
pub fn for_each_detached_child(
    e: &mut Element,
    f: &mut dyn FnMut(&mut Element) -> EditResult<()>,
) -> EditResult<()> {
    let kids = e.children();
    if kids.is_empty() {
        return Ok(());
    }
    let mut out = Vec::with_capacity(kids.len());
    for mut k in kids {
        f(&mut k)?;
        for_each_detached_child(&mut k, f)?;
        out.push(k);
    }
    e.set_children(out)?;
    Ok(())
}
