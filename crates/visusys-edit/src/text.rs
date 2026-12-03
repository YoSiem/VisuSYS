//! Text helpers: extract every static text and tooltip of a scope into a
//! table (page, element, member, text) and re-apply an edited table —
//! the basis for CSV export/import, translation hand-offs and bulk
//! renaming. Rows are matched by page name + element name (unique per
//! page) + member, so the table survives reordering.

use std::collections::HashMap;

use visusys_model::{Document, ElemId, PageId, PropValue, ids, props};

use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};
use crate::scope::{self, Scope};

/// Which text of an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextMember {
    /// The static text (`Texts › Text`).
    Text,
    /// The tooltip.
    Tooltip,
}

impl TextMember {
    /// Member id.
    pub fn id(self) -> u32 {
        match self {
            TextMember::Text => ids::TEXT,
            TextMember::Tooltip => ids::TOOLTIP,
        }
    }

    /// Table name (`text` / `tooltip`).
    pub fn name(self) -> &'static str {
        match self {
            TextMember::Text => "text",
            TextMember::Tooltip => "tooltip",
        }
    }

    /// Parses a table name.
    pub fn parse(s: &str) -> Option<TextMember> {
        match s.trim().to_ascii_lowercase().as_str() {
            "text" => Some(TextMember::Text),
            "tooltip" => Some(TextMember::Tooltip),
            _ => None,
        }
    }
}

/// One row of the text table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRow {
    /// Page name.
    pub page: String,
    /// Element name (`GenElemInst_7`).
    pub element: String,
    /// Member.
    pub member: TextMember,
    /// Text.
    pub text: String,
}

/// Every non-empty static text and tooltip of a scope, in document order.
pub fn extract_texts(doc: &Document, scope: &Scope) -> Vec<TextRow> {
    let mut out = Vec::new();
    for (pid, eid) in scope::elements(doc, scope) {
        let Some(p) = doc.page(pid) else { continue };
        let Some(e) = p.element(eid) else { continue };
        for m in [TextMember::Text, TextMember::Tooltip] {
            if let Some(t) = e.member_str(m.id())
                && !t.is_empty()
            {
                out.push(TextRow {
                    page: p.name().to_string(),
                    element: e.identifier().to_string(),
                    member: m,
                    text: t.to_string(),
                });
            }
        }
    }
    out
}

/// The result of [`apply_texts`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextApply {
    /// The plan (`None` if nothing changes).
    pub plan: Option<Plan>,
    /// Rows that could not be applied, with the reason.
    pub problems: Vec<(usize, String)>,
}

/// Re-applies an edited table: rows whose text differs from the document
/// are written (the GlobalTextList id of a changed text is cleared, as the
/// model does on every text edit).
pub fn apply_texts(doc: &Document, rows: &[TextRow]) -> EditResult<TextApply> {
    // (page lower, element lower) -> ids
    let mut index: HashMap<(String, String), Vec<(PageId, ElemId)>> = HashMap::new();
    for p in doc.pages() {
        for id in p.all_ids() {
            if let Some(e) = p.element(id) {
                index
                    .entry((
                        p.name().to_ascii_lowercase(),
                        e.identifier().to_ascii_lowercase(),
                    ))
                    .or_default()
                    .push((p.id(), id));
            }
        }
    }
    let repo = doc.repo();
    let mut problems = Vec::new();
    let mut edited: Vec<((PageId, ElemId), visusys_model::Element)> = Vec::new();
    let mut n = 0;
    for (k, r) in rows.iter().enumerate() {
        let key = (r.page.to_ascii_lowercase(), r.element.to_ascii_lowercase());
        let target = match index.get(&key).map(Vec::as_slice) {
            None | Some([]) => {
                problems.push((k, format!("element {}/{} not found", r.page, r.element)));
                continue;
            }
            Some([one]) => *one,
            Some(_) => {
                problems.push((
                    k,
                    format!("element name {}/{} is not unique", r.page, r.element),
                ));
                continue;
            }
        };
        if doc
            .page(target.0)
            .is_some_and(|p| scope::is_protected(p, target.1))
        {
            problems.push((k, format!("{}/{} is locked or hidden", r.page, r.element)));
            continue;
        }
        let pos = match edited.iter().position(|(t, _)| *t == target) {
            Some(i) => i,
            None => {
                let Some(e) = doc.page(target.0).and_then(|p| p.element(target.1)) else {
                    continue;
                };
                edited.push((target, e.clone()));
                edited.len() - 1
            }
        };
        let e = &mut edited[pos].1;
        if e.member_str(r.member.id()) == Some(r.text.as_str()) {
            continue;
        }
        props::set(repo, e, r.member.id(), PropValue::Text(r.text.clone()))?;
        n += 1;
    }
    let mut plan = Plan::new("Apply texts");
    for ((pid, eid), e) in edited {
        plan.push(Op::Replace {
            page: pid,
            id: eid,
            element: Box::new(e),
        });
    }
    plan.count(0, n, problems.len());
    let plan = match plan.finish(doc, "no text changes") {
        Ok(p) => Some(p),
        Err(EditError::NoOp(_)) => None,
        Err(e) => return Err(e),
    };
    Ok(TextApply { plan, problems })
}

fn csv_field(s: &str) -> String {
    if s.contains([';', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Writes the table as CSV (`;`-separated, header
/// `page;element;member;text`, fields quoted when needed, CRLF).
pub fn to_csv(rows: &[TextRow]) -> String {
    let mut s = String::from("page;element;member;text\r\n");
    for r in rows {
        s.push_str(&format!(
            "{};{};{};{}\r\n",
            csv_field(&r.page),
            csv_field(&r.element),
            r.member.name(),
            csv_field(&r.text)
        ));
    }
    s
}

/// Splits CSV text into records (`;` or `,` separator, quoted fields with
/// `""` escapes and embedded line breaks).
fn parse_records(s: &str, sep: char) -> EditResult<Vec<Vec<String>>> {
    let mut recs = Vec::new();
    let mut rec = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = s.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => rec.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                rec.push(std::mem::take(&mut field));
                recs.push(std::mem::take(&mut rec));
                any = false;
            }
            c => field.push(c),
        }
    }
    if quoted {
        return Err(EditError::invalid("unterminated quoted field"));
    }
    if any {
        rec.push(field);
        recs.push(rec);
    }
    Ok(recs)
}

/// Reads a table written by [`to_csv`] (also accepts `,` as separator and
/// a missing header).
pub fn from_csv(s: &str) -> EditResult<Vec<TextRow>> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let first = s.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() >= first.matches(',').count() {
        ';'
    } else {
        ','
    };
    let recs = parse_records(s, sep)?;
    let mut out = Vec::new();
    for (k, r) in recs.iter().enumerate() {
        if r.iter().all(|f| f.is_empty()) {
            continue;
        }
        if k == 0
            && r.first().is_some_and(|f| f.eq_ignore_ascii_case("page"))
            && r.get(2).is_some_and(|f| f.eq_ignore_ascii_case("member"))
        {
            continue;
        }
        if r.len() < 4 {
            return Err(EditError::invalid(format!(
                "line {}: expected 4 fields, found {}",
                k + 1,
                r.len()
            )));
        }
        let member = TextMember::parse(&r[2]).ok_or_else(|| {
            EditError::invalid(format!("line {}: unknown member {:?}", k + 1, r[2]))
        })?;
        out.push(TextRow {
            page: r[0].clone(),
            element: r[1].clone(),
            member,
            text: r[3..].join(&sep.to_string()),
        });
    }
    Ok(out)
}
