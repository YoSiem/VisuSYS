//! `arrange`: align, distribute, spacing, same size, pack grid, centre.

use serde_json::json;
use visusys_edit::EditError;
use visusys_edit::arrange::{
    self, AlignEdge, AlignTo, Axis, Dimension, FillOrder, GridPack, SizeRef,
};
use visusys_model::{Document, ElemId, PageId};

use super::{edit_err, load_work, page_of, paths, select_ids, write_result};
use crate::cli::{ArrangeArgs, ArrangeOp, AxisArg, DimArg, EdgeArg};
use crate::ctx::Ctx;
use crate::errors;
use crate::input;
use crate::output::{style, table};

fn axis(a: AxisArg) -> Axis {
    match a {
        AxisArg::Horizontal => Axis::Horizontal,
        AxisArg::Vertical => Axis::Vertical,
    }
}

fn dim(d: DimArg) -> Dimension {
    match d {
        DimArg::Width => Dimension::Width,
        DimArg::Height => Dimension::Height,
        DimArg::Both => Dimension::Both,
    }
}

fn key(doc: &Document, page: PageId, sel: &str) -> anyhow::Result<ElemId> {
    let ids = select_ids(doc, page, &[sel.to_string()])?;
    match ids.as_slice() {
        [one] => Ok(*one),
        _ => Err(errors::input(format!(
            "the key selector {sel:?} must match exactly one element ({} matched)",
            ids.len()
        ))),
    }
}

pub fn run(ctx: &Ctx, a: ArrangeArgs) -> anyhow::Result<()> {
    let mut w = load_work(ctx, &a.file)?;
    let page = page_of(&w.doc, a.page.as_deref())?;
    let ids = select_ids(&w.doc, page, &a.elements)?;
    let doc = &w.doc;
    let plan = match &a.op {
        ArrangeOp::Align { edge, to } => {
            let e = match edge {
                EdgeArg::Left => AlignEdge::Left,
                EdgeArg::Hcenter => AlignEdge::HCenter,
                EdgeArg::Right => AlignEdge::Right,
                EdgeArg::Top => AlignEdge::Top,
                EdgeArg::Vcenter => AlignEdge::VCenter,
                EdgeArg::Bottom => AlignEdge::Bottom,
            };
            let t = match to.to_ascii_lowercase().as_str() {
                "selection" => AlignTo::Selection,
                "page" => AlignTo::Page,
                _ => AlignTo::Key(key(doc, page, to)?),
            };
            arrange::align(doc, page, &ids, e, t)
        }
        ArrangeOp::Distribute { axis: ax, gaps } => {
            if *gaps {
                arrange::distribute_gaps(doc, page, &ids, axis(*ax))
            } else {
                arrange::distribute_centers(doc, page, &ids, axis(*ax))
            }
        }
        ArrangeOp::Spacing { axis: ax, gap } => {
            arrange::set_spacing(doc, page, &ids, axis(*ax), *gap)
        }
        ArrangeOp::SameSize { dim: d, reference } => {
            let r = match reference.to_ascii_lowercase().as_str() {
                "largest" => SizeRef::Largest,
                "smallest" => SizeRef::Smallest,
                _ => SizeRef::Key(key(doc, page, reference)?),
            };
            arrange::same_size(doc, page, &ids, dim(*d), r)
        }
        ArrangeOp::PackGrid {
            rows,
            cols,
            gap_x,
            gap_y,
            column_major,
            at,
        } => arrange::pack_grid(
            doc,
            page,
            &ids,
            GridPack {
                rows: *rows,
                cols: *cols,
                gap_x: *gap_x,
                gap_y: *gap_y,
                order: if *column_major {
                    FillOrder::ColumnMajor
                } else {
                    FillOrder::RowMajor
                },
                origin: at.as_deref().map(input::parse_point).transpose()?,
            },
        ),
        ArrangeOp::Center { dim: d } => arrange::center_on_page(doc, page, &ids, dim(*d)),
    };
    let (preview, summary, noop) = match plan {
        Ok(p) => {
            let pv = p.geometry_preview(&w.doc);
            let sm = p.summary().describe();
            if !a.out.dry_run {
                p.apply(&mut w.doc).map_err(edit_err)?;
            }
            (pv, sm, None)
        }
        Err(EditError::NoOp(why)) => (Vec::new(), "no changes".to_string(), Some(why)),
        Err(e) => return Err(edit_err(e)),
    };
    let written = if a.out.dry_run {
        None
    } else {
        write_result(&w, &a.out, Some(page))?
    };
    let pmap = paths(&w.doc);
    let name = |id: ElemId| -> String {
        w.doc
            .page(page)
            .and_then(|p| p.element(id))
            .map(|e| e.identifier().to_string())
            .unwrap_or_default()
    };
    let v = json!({
        "file": a.file,
        "elements": ids.len(),
        "summary": summary,
        "nothing_to_do": noop,
        "changes": preview.iter().map(|g| json!({
            "element": name(g.id),
            "path": pmap.get(&g.id),
            "before": { "x": g.before.x, "y": g.before.y, "w": g.before.w, "h": g.before.h },
            "after": { "x": g.after.x, "y": g.after.y, "w": g.after.w, "h": g.after.h },
        })).collect::<Vec<_>>(),
        "dry_run": a.out.dry_run,
        "written": written,
    });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        if let Some(why) = &noop {
            s.push_str(&format!("nothing to do: {why}\n"));
        }
        if !preview.is_empty() {
            let r = |x: &visusys_model::Rect| format!("{},{} {}x{}", x.x, x.y, x.w, x.h);
            let rows: Vec<Vec<String>> = preview
                .iter()
                .map(|g| vec![name(g.id), r(&g.before), r(&g.after)])
                .collect();
            s.push_str(&table(&["element", "before", "after"], &rows));
        }
        s.push_str(&format!(
            "{summary}{}\n",
            if a.out.dry_run {
                style::dim(" (dry run: nothing written)")
            } else {
                String::new()
            }
        ));
        if let Some(p) = &written {
            s.push_str(&format!("wrote {}\n", p.display()));
        }
        s
    });
    Ok(())
}
