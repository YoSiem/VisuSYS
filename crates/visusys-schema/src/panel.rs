//! The Properties-panel view of an element type.
//!
//! CODESYS shows the members of an element as a tree of labelled rows. The
//! rules implemented here (inferred from descriptor data and the label paths
//! known from the IDE):
//!
//! * a member gets a row if it has a label (`DisplayTextId` resolving in the
//!   text catalog) and is not hidden (`Visible` attribute `False`);
//! * a member without label, a hidden member, and a member whose label
//!   repeats its parent row's label (pointer → dereference node) gets no
//!   row of its own — its children are attached to the nearest row above;
//! * a hidden member that has a label and wraps exactly one row without
//!   children (a `POINTER TO VisuFbAnalyze…Var` around its generic
//!   `Variable` / `Integral value` leaf) lends that row its label, as the IDE
//!   shows it: Scrollbar *Minimum value*, *Page size*, Lamp *Blink interval*
//!   — not four rows all called *Variable*;
//! * members of dynamic-array element templates are not shown;
//! * order is descriptor order.

use serde::{Deserialize, Serialize};

use crate::model::{ElementType, MemberRole};
use crate::texts::TextCatalog;

/// One row of the Properties panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelNode {
    /// Localized label.
    pub label: String,
    /// Index of the member in [`ElementType::members`].
    pub member: usize,
    /// The member's property id.
    pub id: u32,
    /// Child rows.
    pub children: Vec<PanelNode>,
}

impl PanelNode {
    /// Depth-first search for the row of a property id.
    pub fn find(&self, id: u32) -> Option<&PanelNode> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }
}

fn row_label<'a>(
    e: &ElementType,
    texts: &'a TextCatalog,
    idx: usize,
    parent_label: Option<&str>,
    lang: &str,
) -> Option<&'a str> {
    let m = &e.members[idx];
    if !m.visible || m.in_template || m.role == MemberRole::ArrayTemplate {
        return None;
    }
    let label = texts.get(m.label_id.as_deref()?, lang)?;
    if Some(label) == parent_label {
        return None;
    }
    Some(label)
}

/// The label a hidden member lends to its single row (see the module docs).
fn hidden_label<'a>(
    e: &ElementType,
    texts: &'a TextCatalog,
    idx: usize,
    lang: &str,
) -> Option<&'a str> {
    let m = &e.members[idx];
    if m.visible || m.in_template || m.role == MemberRole::ArrayTemplate {
        return None;
    }
    texts.get(m.label_id.as_deref()?, lang)
}

fn visit(
    e: &ElementType,
    texts: &TextCatalog,
    idx: usize,
    parent_label: Option<&str>,
    lang: &str,
    out: &mut Vec<PanelNode>,
) {
    let m = &e.members[idx];
    if m.in_template || m.role == MemberRole::ArrayTemplate {
        return;
    }
    match row_label(e, texts, idx, parent_label, lang) {
        Some(label) => {
            let mut node = PanelNode {
                label: label.to_string(),
                member: idx,
                id: m.id,
                children: Vec::new(),
            };
            for &c in &m.children {
                visit(e, texts, c, Some(label), lang, &mut node.children);
            }
            out.push(node);
        }
        None => {
            let lend = hidden_label(e, texts, idx, lang).filter(|l| Some(*l) != parent_label);
            let start = out.len();
            for &c in &m.children {
                visit(e, texts, c, parent_label, lang, out);
            }
            if let Some(l) = lend
                && out.len() == start + 1
                && out[start].children.is_empty()
            {
                out[start].label = l.to_string();
            }
        }
    }
}

/// Builds the panel tree.
pub(crate) fn build(e: &ElementType, texts: &TextCatalog, lang: &str) -> Vec<PanelNode> {
    let mut out = Vec::new();
    for &r in &e.roots {
        visit(e, texts, r, None, lang, &mut out);
    }
    out
}

/// Label path of member `idx` with the same rules as [`build`].
pub(crate) fn label_path(
    e: &ElementType,
    texts: &TextCatalog,
    idx: usize,
    lang: &str,
) -> Vec<String> {
    let mut chain = e.ancestors(idx);
    chain.push(idx);
    let mut labels: Vec<String> = Vec::new();
    // a hidden labelled member whose single row is the next one in the chain
    let mut lend: Option<String> = None;
    for i in chain {
        let parent = labels.last().map(String::as_str);
        if lend.is_none()
            && !e.members[i].in_template
            && let Some(l) = hidden_label(e, texts, i, lang).filter(|l| Some(*l) != parent)
        {
            let mut rows = Vec::new();
            for &c in &e.members[i].children {
                visit(e, texts, c, parent, lang, &mut rows);
            }
            if rows.len() == 1 && rows[0].children.is_empty() {
                lend = Some(l.to_string());
            }
            continue;
        }
        let m = &e.members[i];
        // template members are labelled for the path even though the panel
        // does not list them
        let label = if m.in_template {
            m.label_id
                .as_deref()
                .and_then(|id| texts.get(id, lang))
                .filter(|l| Some(*l) != parent)
        } else {
            row_label(e, texts, i, parent, lang)
        };
        if let Some(l) = label {
            labels.push(lend.take().unwrap_or_else(|| l.to_string()));
        }
    }
    // the hidden member itself (it often shares its id with its leaf): its
    // path is the row it lends its label to
    if let Some(l) = lend {
        labels.push(l);
    }
    labels
}
