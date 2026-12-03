//! The Properties-panel model for a selection of 1..n elements.
//!
//! Rows come from the schema's panel tree of each element type (labels in
//! the UI language, descriptor order). For a multi-selection the **union**
//! of all rows is shown (CODESYS shows only the intersection); every row
//! says which elements have it ([`PanelRow::present_in`]) and whether all
//! do ([`PanelRow::common`]); [`PanelModel::common_only`] gives the CODESYS
//! view. Elements of types the schema does not know contribute one raw row
//! per stored member.

use visusys_schema::{PanelNode, Repository};

use crate::document::{ChangeReport, Document};
use crate::error::{ModelError, Result};
use crate::page::{ElemId, PageId};
use crate::props::{self, PropKind};
use crate::value::{IntWidth, PropValue};

/// The editor a row needs.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorKind {
    /// Integer spin box.
    Number(IntWidth),
    /// Floating point box.
    Float,
    /// Check box.
    Bool,
    /// Drop-down of enum members (`values`) with localized `labels`.
    Enum {
        /// Member names (stored values).
        values: Vec<String>,
        /// Localized labels (parallel).
        labels: Vec<String>,
    },
    /// Colour picker (literal / style colour).
    Color,
    /// Font dialog.
    Font,
    /// Gradient editor.
    Gradient,
    /// Literal text.
    Text,
    /// Expression with the expected type class.
    Expression {
        /// Type class (`Bool`, `Int`, `String`, …).
        type_class: String,
    },
    /// Point list editor.
    Points,
    /// Image id picker.
    ImageId,
    /// Group row without own value.
    Group,
    /// Raw tree (read-only / advanced).
    Raw,
}

/// The value shown in a row.
#[derive(Clone, Debug, PartialEq)]
pub enum RowValue {
    /// All elements having the row agree.
    Value(PropValue),
    /// The elements disagree.
    Mixed,
    /// Group row.
    None,
}

/// One row.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelRow {
    /// Property id.
    pub id: u32,
    /// Label in the UI language.
    pub label: String,
    /// Editor kind.
    pub editor: EditorKind,
    /// Current value or mixed state.
    pub value: RowValue,
    /// `true` if every element having the row holds the default value.
    pub is_default: bool,
    /// Selected elements whose type has this row.
    pub present_in: Vec<ElemId>,
    /// `true` if all selected elements have the row.
    pub common: bool,
    /// Child rows.
    pub children: Vec<PanelRow>,
}

impl PanelRow {
    /// Depth-first search.
    pub fn find(&self, id: u32) -> Option<&PanelRow> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    fn visit<'a>(&'a self, f: &mut dyn FnMut(&'a PanelRow)) {
        f(self);
        for c in &self.children {
            c.visit(f);
        }
    }
}

/// The panel for a selection.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelModel {
    /// Page.
    pub page: PageId,
    /// Selected elements.
    pub selection: Vec<ElemId>,
    /// Language of the labels.
    pub lang: String,
    /// Top-level rows (union of all element types).
    pub rows: Vec<PanelRow>,
}

fn editor_kind(repo: &Repository, kind: &PropKind, iec_type: &str, lang: &str) -> EditorKind {
    match kind {
        PropKind::Int(w) => EditorKind::Number(*w),
        PropKind::Float => EditorKind::Float,
        PropKind::Bool => EditorKind::Bool,
        PropKind::Text => EditorKind::Text,
        PropKind::Expression { type_class, .. } => EditorKind::Expression {
            type_class: type_class.clone(),
        },
        PropKind::Enum(values) => EditorKind::Enum {
            labels: values
                .iter()
                .map(|v| {
                    repo.enum_value_label(iec_type, v, lang)
                        .unwrap_or(v)
                        .to_string()
                })
                .collect(),
            values: values.clone(),
        },
        PropKind::Color => EditorKind::Color,
        PropKind::Font => EditorKind::Font,
        PropKind::Gradient => EditorKind::Gradient,
        PropKind::Points => EditorKind::Points,
        PropKind::ImageId => EditorKind::ImageId,
        PropKind::Struct => EditorKind::Group,
        PropKind::Raw => EditorKind::Raw,
    }
}

struct Skeleton {
    id: u32,
    label: String,
    type_name: String,
    children: Vec<Skeleton>,
}

fn merge(into: &mut Vec<Skeleton>, nodes: &[PanelNode], type_name: &str) {
    for n in nodes {
        let pos = into.iter().position(|s| s.id == n.id);
        let idx = match pos {
            Some(i) => i,
            None => {
                into.push(Skeleton {
                    id: n.id,
                    label: n.label.clone(),
                    type_name: type_name.to_string(),
                    children: Vec::new(),
                });
                into.len() - 1
            }
        };
        merge(&mut into[idx].children, &n.children, type_name);
    }
}

impl PanelModel {
    /// Builds the panel for `ids` on `page` in language `lang`.
    pub fn build(doc: &Document, page: PageId, ids: &[ElemId], lang: &str) -> Result<PanelModel> {
        let repo = doc.repo();
        let p = doc
            .page(page)
            .ok_or_else(|| ModelError::not_found(format!("page {page:?}")))?;
        let mut skel: Vec<Skeleton> = Vec::new();
        let mut per_elem: Vec<(ElemId, Vec<u32>)> = Vec::new();
        for &id in ids {
            let e = p
                .element(id)
                .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
            let mut have = Vec::new();
            match repo
                .panel(e.type_name(), lang)
                .map(|n| with_angle_row(repo, e.type_name(), n, lang))
            {
                Some(nodes) => {
                    fn ids_of(n: &[PanelNode], out: &mut Vec<u32>) {
                        for x in n {
                            out.push(x.id);
                            ids_of(&x.children, out);
                        }
                    }
                    ids_of(&nodes, &mut have);
                    merge(&mut skel, &nodes, e.type_name());
                }
                None => {
                    let nodes: Vec<PanelNode> = e
                        .member_ids()
                        .into_iter()
                        .map(|m| PanelNode {
                            label: m.to_string(),
                            member: 0,
                            id: m,
                            children: Vec::new(),
                        })
                        .collect();
                    ids_of_flat(&nodes, &mut have);
                    merge(&mut skel, &nodes, e.type_name());
                }
            }
            per_elem.push((id, have));
        }
        let ctx = RowCtx {
            repo,
            page: p,
            per_elem: &per_elem,
            n: ids.len(),
            lang,
        };
        let rows = skel.iter().map(|s| ctx.row(s)).collect();
        Ok(PanelModel {
            page,
            selection: ids.to_vec(),
            lang: lang.to_string(),
            rows,
        })
    }

    /// The rows all selected elements share (the CODESYS view).
    pub fn common_only(&self) -> Vec<PanelRow> {
        fn filt(rows: &[PanelRow]) -> Vec<PanelRow> {
            rows.iter()
                .filter(|r| r.common)
                .map(|r| PanelRow {
                    children: filt(&r.children),
                    ..r.clone()
                })
                .collect()
        }
        filt(&self.rows)
    }

    /// Row by id.
    pub fn find(&self, id: u32) -> Option<&PanelRow> {
        self.rows.iter().find_map(|r| r.find(id))
    }

    /// All rows depth-first.
    pub fn all_rows(&self) -> Vec<&PanelRow> {
        let mut v = Vec::new();
        for r in &self.rows {
            r.visit(&mut |x| v.push(x));
        }
        v
    }

    /// Sets a row's value on every selected element that has the row.
    pub fn set(&self, doc: &mut Document, id: u32, value: PropValue) -> Result<ChangeReport> {
        let row = self
            .find(id)
            .ok_or_else(|| ModelError::not_found(format!("row {id}")))?;
        doc.set_property(self.page, &row.present_in, id, value)
    }

    /// Resets a row to its default on every selected element that has it.
    pub fn reset(&self, doc: &mut Document, id: u32) -> Result<ChangeReport> {
        let row = self
            .find(id)
            .ok_or_else(|| ModelError::not_found(format!("row {id}")))?;
        doc.reset_property(self.page, &row.present_in, id)
    }
}

struct RowCtx<'a> {
    repo: &'a Repository,
    page: &'a crate::page::Page,
    per_elem: &'a [(ElemId, Vec<u32>)],
    n: usize,
    lang: &'a str,
}

impl RowCtx<'_> {
    fn row(&self, s: &Skeleton) -> PanelRow {
        let (repo, p) = (self.repo, self.page);
        let info = props::describe(repo, &s.type_name, s.id);
        let iec = info.member.map(|m| m.iec_type.clone()).unwrap_or_default();
        let editor = editor_kind(repo, &info.kind, &iec, self.lang);
        let present_in: Vec<ElemId> = self
            .per_elem
            .iter()
            .filter(|(_, h)| h.contains(&s.id))
            .map(|(i, _)| *i)
            .collect();
        let leaf = matches!(
            editor,
            EditorKind::Font | EditorKind::Gradient | EditorKind::Points
        );
        let (value, is_default) = if editor == EditorKind::Group {
            (RowValue::None, true)
        } else {
            let mut vals = present_in
                .iter()
                .filter_map(|&i| p.element(i))
                .map(|e| props::get(repo, e, s.id));
            let first = vals.next();
            let mixed = vals.any(|v| Some(&v) != first.as_ref());
            let def = present_in
                .iter()
                .filter_map(|&i| p.element(i))
                .all(|e| props::is_default(repo, e, s.id));
            (
                if mixed {
                    RowValue::Mixed
                } else {
                    RowValue::Value(first.unwrap_or(PropValue::Unset))
                },
                def,
            )
        };
        PanelRow {
            id: s.id,
            label: s.label.clone(),
            editor,
            value,
            is_default,
            common: present_in.len() == self.n,
            present_in,
            children: if leaf {
                Vec::new()
            } else {
                s.children.iter().map(|c| self.row(c)).collect()
            },
        }
    }
}

/// The descriptor marks `m_StaticPosition.m_iAngle` as hidden, but the
/// CODESYS Properties panel shows it as *Angle* right after *Height*
/// (verified, IDE screenshot of the Rectangle panel). Insert it there.
fn with_angle_row(
    repo: &Repository,
    type_name: &str,
    mut nodes: Vec<PanelNode>,
    lang: &str,
) -> Vec<PanelNode> {
    let Some(t) = repo.element(type_name) else {
        return nodes;
    };
    let Some(m) = t.member_by_id(crate::ids::ANGLE) else {
        return nodes;
    };
    fn has(n: &[PanelNode], id: u32) -> bool {
        n.iter().any(|x| x.id == id || has(&x.children, id))
    }
    if has(&nodes, crate::ids::ANGLE) {
        return nodes;
    }
    let row = PanelNode {
        label: repo.label(m, lang).unwrap_or("Angle").to_string(),
        member: t.index_of(m).unwrap_or(0),
        id: crate::ids::ANGLE,
        children: Vec::new(),
    };
    fn insert(n: &mut Vec<PanelNode>, row: &PanelNode) -> bool {
        if let Some(i) = n.iter().position(|x| x.id == crate::ids::HEIGHT) {
            n.insert(i + 1, row.clone());
            return true;
        }
        n.iter_mut().any(|x| insert(&mut x.children, row))
    }
    insert(&mut nodes, &row);
    nodes
}

fn ids_of_flat(n: &[PanelNode], out: &mut Vec<u32>) {
    out.extend(n.iter().map(|x| x.id));
}
