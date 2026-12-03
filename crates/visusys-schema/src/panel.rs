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
            for &c in &m.children {
                visit(e, texts, c, parent_label, lang, out);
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
    for i in chain {
        let parent = labels.last().map(String::as_str);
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
            labels.push(l.to_string());
        }
    }
    labels
}
