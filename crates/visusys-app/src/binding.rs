//! Binding a PLC variable to an element: what a dropped variable binds to
//! (text variable with a default format for text elements, toggle variable
//! for buttons, the element variable for lamps/switches/bars) and the
//! one-step edit that writes it. Used by the canvas drop, the Variables
//! panel and the chooser popup shown when a drop is ambiguous.

use visusys_model::PropValue;
use visusys_model::props;
use visusys_model::visusys_schema::Repository;
use visusys_model::{ElemId, Element, PageId, ids, ops::element_has_property};
use visusys_symbols::types::Elementary;
use visusys_symbols::{SymbolEntry, Ty, TypeClass, TypeFilter};

use crate::app::AppState;
use crate::messages::{Message, Severity, Source};

/// Drag payload of a variable (Variables panel → canvas / property row).
#[derive(Clone, Debug, PartialEq)]
pub struct VarDrag {
    /// Full insertable path.
    pub path: String,
    /// Type class.
    pub class: TypeClass,
    /// Elementary type (formats).
    pub elementary: Option<Elementary>,
    /// Type display name.
    pub type_name: String,
}

impl VarDrag {
    /// From an index entry.
    pub fn of(e: &SymbolEntry) -> VarDrag {
        VarDrag {
            path: e.path.clone(),
            class: e.class,
            elementary: match &e.ty {
                Ty::Elem(x) => Some(*x),
                _ => None,
            },
            type_name: e.type_name.clone(),
        }
    }

    /// Default `%` format for a text element.
    pub fn format(&self) -> String {
        visusys_symbols::format::default_format(
            visusys_symbols::format::VarTypeInfo {
                class: self.class,
                elementary: self.elementary,
            },
            false,
        )
    }

    /// Last path segment (label suggestion).
    pub fn name(&self) -> &str {
        self.path
            .rsplit(['.', ']'])
            .find(|s| !s.is_empty())
            .unwrap_or(&self.path)
    }
}

/// Where a dropped variable can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindTarget {
    /// `Text variable` + a `%` format in `Text` when the text has none.
    TextVariable(String),
    /// The element's `Variable` (lamps, switches, bars, meters …).
    Variable,
    /// Input configuration › Toggle.
    Toggle,
    /// Input configuration › Tap.
    Tap,
}

impl BindTarget {
    /// Menu label.
    pub fn label(&self) -> String {
        match self {
            BindTarget::TextVariable(f) => format!("Text variable (display {f})"),
            BindTarget::Variable => "Variable".into(),
            BindTarget::Toggle => "Toggle variable".into(),
            BindTarget::Tap => "Tap variable".into(),
        }
    }
}

/// Possible targets of `var` on `e` and the index of the primary one
/// (`None` = ambiguous: ask the user).
pub fn targets(repo: &Repository, e: &Element, var: &VarDrag) -> (Vec<BindTarget>, Option<usize>) {
    let is_bool = var.class == TypeClass::Bool;
    let mut out = Vec::new();
    let has_var = element_has_property(repo, e, ids::VARIABLE);
    let has_text = element_has_property(repo, e, ids::TEXT_VARIABLE);
    let (tap, toggle) = repo
        .element(e.type_name())
        .map_or((false, false), |t| (t.supports_tap(), t.supports_toggle()));
    let scalar = var.class.is_scalar() || var.class == TypeClass::Unknown;
    if !scalar {
        return (out, None);
    }
    if has_var {
        out.push(BindTarget::Variable);
    }
    if is_bool && toggle {
        out.push(BindTarget::Toggle);
    }
    if is_bool && tap {
        out.push(BindTarget::Tap);
    }
    if has_text {
        out.push(BindTarget::TextVariable(var.format()));
    }
    let primary = if out.len() <= 1 {
        (!out.is_empty()).then_some(0)
    } else if is_bool {
        // lamps/switches: their variable; buttons: toggle — both present is ambiguous
        match (has_var, toggle) {
            (true, false) => Some(0),
            (false, true) => out.iter().position(|t| *t == BindTarget::Toggle),
            _ => None,
        }
    } else if has_var {
        // bars/meters with a text: ambiguous
        None
    } else {
        out.iter()
            .position(|t| matches!(t, BindTarget::TextVariable(_)))
    };
    (out, primary)
}

/// Writes `var` into `target` of one element as one undo step.
pub fn apply(state: &mut AppState, page: PageId, id: ElemId, var: &VarDrag, target: &BindTarget) {
    let Some(p) = state.project.as_mut() else {
        return;
    };
    let schema = p.doc.schema_arc();
    let path = var.path.clone();
    let what = format!("Bind {path}");
    let r = match target {
        BindTarget::Toggle | BindTarget::Tap => {
            let name = if *target == BindTarget::Toggle {
                "Toggle"
            } else {
                "Tap"
            };
            p.doc
                .set_complex_input(page, id, name, &path)
                .map(|r| ((), r))
        }
        BindTarget::Variable => p.doc.transaction(&what, None, |tx| {
            tx.edit_element(page, id, |e| {
                props::set(
                    &schema.repository,
                    e,
                    ids::VARIABLE,
                    PropValue::Expression(path.clone()),
                )
                .map(|_| ())
            })
        }),
        BindTarget::TextVariable(fmt) => p.doc.transaction(&what, None, |tx| {
            tx.edit_element(page, id, |e| {
                props::set(
                    &schema.repository,
                    e,
                    ids::TEXT_VARIABLE,
                    PropValue::Expression(path.clone()),
                )?;
                let cur = visusys_model::access::text(e).unwrap_or("").to_string();
                if !cur.contains('%') {
                    let t = with_format(&cur, fmt);
                    props::set(&schema.repository, e, ids::TEXT, PropValue::Text(t))?;
                }
                Ok(())
            })
        }),
    };
    if state.apply_result(r, "Bind variable").is_some() {
        state.status = format!("{} → {}", var.path, target.label());
        state.set_selection(vec![id]);
    }
}

/// Inserts a value row (label + value) bound to `var` at `at`.
pub fn insert_value_row(state: &mut AppState, page: PageId, var: &VarDrag, at: (i32, i32)) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    if !(var.class.is_scalar() || var.class == TypeClass::Unknown) {
        state.messages.push(Message::new(
            Severity::Info,
            Source::Checks,
            format!(
                "{} is a {}; drop a single value, or use Generate > Faceplate.",
                var.path, var.type_name
            ),
        ));
        state.status = format!("{} has members: use Generate > Faceplate", var.path);
        return;
    }
    let row = visusys_edit::generate::ValueRow {
        label: var.name().to_string(),
        expression: var.path.clone(),
        format: var.format(),
        origin: visusys_model::Point { x: at.0, y: at.1 },
        ..Default::default()
    };
    let plan = visusys_edit::generate::value_row(&p.doc, page, &row);
    if let Some(a) = state.apply_plan(plan, false) {
        state.set_selection(a.inserted.clone());
    }
}

/// Type filter for a property-row drop.
pub fn accepts(filter: &TypeFilter, var: &VarDrag) -> bool {
    !matches!(
        filter.check(var.class, &[var.type_name.as_str()]),
        visusys_symbols::types::Compat::No
    )
}

/// Puts `fmt` into a static text: a leading sample number (`21.4 °C`) is
/// replaced (`%.1f °C`), an empty text becomes `fmt`, otherwise `fmt` is
/// appended (`Speed` → `Speed %d`).
pub fn with_format(text: &str, fmt: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return fmt.to_string();
    }
    let num_end = t
        .char_indices()
        .take_while(|(i, c)| c.is_ascii_digit() || matches!(c, '.' | ',') || (*i == 0 && *c == '-'))
        .last()
        .map(|(i, c)| i + c.len_utf8());
    match num_end {
        Some(n) if t[..n].chars().any(|c| c.is_ascii_digit()) => format!("{fmt}{}", &t[n..]),
        _ => format!("{t} {fmt}"),
    }
}
