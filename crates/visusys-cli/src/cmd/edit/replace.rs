//! `replace`: find & replace with the before/after hit list.

use serde_json::json;
use visusys_edit::Scope;
use visusys_edit::find::{self, MatchMode, Query, Targets};

use super::{edit_err, load_work, page_of, paths, write_result};
use crate::cli::{ReplaceArgs, ReplaceMode, ReplaceTarget};
use crate::ctx::Ctx;
use crate::output::{style, table};

fn targets(t: &[ReplaceTarget]) -> Targets {
    if t.contains(&ReplaceTarget::All) {
        return Targets::all();
    }
    Targets {
        expressions: t.contains(&ReplaceTarget::Expressions),
        texts: t.contains(&ReplaceTarget::Texts),
        names: t.contains(&ReplaceTarget::Names),
        image_ids: t.contains(&ReplaceTarget::Images),
        style_names: t.contains(&ReplaceTarget::Styles),
    }
}

pub fn run(ctx: &Ctx, a: ReplaceArgs) -> anyhow::Result<()> {
    let mut w = load_work(ctx, &a.file)?;
    let scope = match &a.page {
        Some(p) => Scope::Page(page_of(&w.doc, Some(p))?),
        None => Scope::Document,
    };
    let q = Query {
        find: a.find.clone(),
        replace: a.with.clone(),
        mode: match a.mode {
            ReplaceMode::Symbol => MatchMode::InstancePath,
            ReplaceMode::Text => MatchMode::Plain {
                case_sensitive: a.case_sensitive,
                whole_word: a.whole_word,
            },
            ReplaceMode::Regex => MatchMode::Regex {
                case_sensitive: a.case_sensitive,
            },
        },
        targets: targets(&a.targets),
        scope,
    };
    let hits = find::find(&w.doc, &q).map_err(edit_err)?;
    let pmap = paths(&w.doc);
    let replaceable = hits.iter().filter(|h| h.problem.is_none()).count();
    let mut summary = String::new();
    if !a.out.dry_run && replaceable > 0 {
        let plan = find::replace(&w.doc, &q, None).map_err(edit_err)?;
        summary = plan.summary().describe();
        plan.apply(&mut w.doc).map_err(edit_err)?;
    }
    let written = if a.out.dry_run {
        None
    } else {
        write_result(&w, &a.out, None)?
    };
    let v = json!({
        "file": a.file,
        "find": a.find,
        "with": a.with,
        "mode": format!("{:?}", a.mode).to_lowercase(),
        "dry_run": a.out.dry_run,
        "hits": hits.iter().map(|h| json!({
            "page": h.page_name,
            "element": h.element_name,
            "path": pmap.get(&h.element),
            "location": h.label,
            "before": h.before,
            "after": h.after,
            "count": h.count,
            "problem": h.problem,
        })).collect::<Vec<_>>(),
        "replaceable": replaceable,
        "summary": summary,
        "written": written,
    });
    ctx.out.emit(&v, || {
        if hits.is_empty() {
            return format!("no hits for {:?}\n", a.find);
        }
        let rows: Vec<Vec<String>> = hits
            .iter()
            .map(|h| {
                vec![
                    h.page_name.clone(),
                    h.element_name.clone(),
                    h.label.clone(),
                    h.before.clone(),
                    h.after.clone(),
                    h.problem.clone().unwrap_or_default(),
                ]
            })
            .collect();
        let mut s = table(
            &["page", "element", "location", "before", "after", "problem"],
            &rows,
        );
        s.push_str(&format!(
            "{} hit(s), {} replaceable{}\n",
            hits.len(),
            replaceable,
            if a.out.dry_run {
                style::dim(" (dry run: nothing written)")
            } else {
                String::new()
            }
        ));
        if !summary.is_empty() {
            s.push_str(&format!("{summary}\n"));
        }
        if let Some(p) = &written {
            s.push_str(&format!("wrote {}\n", p.display()));
        }
        s
    });
    Ok(())
}
