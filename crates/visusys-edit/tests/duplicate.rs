mod common;

use common::*;
use visusys_edit::arrange::FillOrder;
use visusys_edit::duplicate::{self, ArraySpec, Rewrite, TextRewrite};
use visusys_model::{Document, ElemId, PageId, PropValue, ids};
use visusys_symbols::rewrite::Occurrence;

fn bound_rect(d: &mut Document, p: PageId, x: i32, y: i32, var: &str, text: &str) -> ElemId {
    let id = rect(d, p, x, y, 100, 30);
    d.set_property(
        p,
        &[id],
        ids::TEXT_VARIABLE,
        PropValue::Expression(var.into()),
    )
    .unwrap();
    d.set_property(p, &[id], ids::TEXT, PropValue::Text(text.into()))
        .unwrap();
    d.clear_history();
    id
}

fn texts_and_vars(d: &Document, p: PageId) -> Vec<(i32, i32, String, String)> {
    let page = d.page(p).unwrap();
    let mut v: Vec<_> = page
        .all_ids()
        .into_iter()
        .filter_map(|id| {
            let e = page.element(id)?;
            let f = page.absolute_frame(id)?;
            Some((
                f.x,
                f.y,
                e.member_str(ids::TEXT).unwrap_or("").to_string(),
                e.member_str(ids::TEXT_VARIABLE).unwrap_or("").to_string(),
            ))
        })
        .filter(|t| !t.3.is_empty())
        .collect();
    v.sort();
    v
}

#[test]
fn duplicate_with_offset_is_one_undo_step() {
    let (mut d, p) = doc();
    let a = bound_rect(&mut d, p, 10, 10, "GVL.rTemp", "%.1f");
    let b = rect(&mut d, p, 200, 10, 50, 50);
    let original = d.clone();
    let plan = duplicate::duplicate_offset(&d, p, &[a, b], 10, 20).unwrap();
    assert_eq!(plan.summary().inserted, 2);
    let applied = plan.apply(&mut d).unwrap();
    assert_eq!(applied.inserted.len(), 2);
    let page = d.page(p).unwrap();
    assert_eq!(page.roots().len(), 4);
    // each copy directly above its original
    assert_eq!(page.roots()[1], applied.inserted[1]);
    assert_eq!(frame(&d, p, applied.inserted[1]).x, 20);
    d.undo().unwrap();
    assert!(d == original);
}

#[test]
fn array_duplicate_increments_indices_and_validates() {
    let (mut d, p) = doc();
    let a = bound_rect(&mut d, p, 10, 10, "GVL.aPumps[1].rTemp", "Pump {n}: %.1f");
    let sym = symbols();
    let spec = ArraySpec {
        rows: 1,
        cols: 5,
        gap_x: 10,
        gap_y: 0,
        order: FillOrder::RowMajor,
        rewrite: Rewrite::IncrementIndices {
            under: Some("GVL.aPumps".into()),
            occurrence: Occurrence::First,
            dim: None,
            step: 1,
        },
        text: TextRewrite::Counter {
            token: "{n}".into(),
            start: 1,
            step: 1,
            width: 0,
        },
    };
    let (plan, preview) = duplicate::array_duplicate(&d, p, &[a], &spec, Some(&sym)).unwrap();
    assert!(preview.validated);
    // aPumps is ARRAY[1..4]: the fifth copy is out of bounds
    assert_eq!(preview.problems, 1);
    let last = preview.copies.last().unwrap();
    assert_eq!(last.bindings[0].after, "GVL.aPumps[5].rTemp");
    assert!(!last.bindings[0].problems.is_empty());
    let s = plan.summary();
    assert_eq!(s.inserted, 4);
    assert_eq!(s.problems, 1);
    assert_eq!(
        s.describe(),
        "1 element, 4 bindings, 5 texts will change; 4 new elements, 1 problem"
    );
    plan.apply(&mut d).unwrap();
    let got = texts_and_vars(&d, p);
    assert_eq!(
        got,
        vec![
            (10, 10, "Pump 1: %.1f".into(), "GVL.aPumps[1].rTemp".into()),
            (120, 10, "Pump 2: %.1f".into(), "GVL.aPumps[2].rTemp".into()),
            (230, 10, "Pump 3: %.1f".into(), "GVL.aPumps[3].rTemp".into()),
            (340, 10, "Pump 4: %.1f".into(), "GVL.aPumps[4].rTemp".into()),
            (450, 10, "Pump 5: %.1f".into(), "GVL.aPumps[5].rTemp".into()),
        ]
    );
}

#[test]
fn name_suffix_substitute_and_placeholders() {
    let (mut d, p) = doc();
    let a = bound_rect(&mut d, p, 0, 0, "PLC_PRG.fbPump1.rActual", "%.1f");
    let sym = symbols();
    let spec = ArraySpec {
        rows: 3,
        cols: 1,
        gap_x: 0,
        gap_y: 5,
        rewrite: Rewrite::IncrementNameSuffix {
            path: "PLC_PRG.fbPump1".into(),
            step: 1,
        },
        ..Default::default()
    };
    let (plan, preview) = duplicate::array_duplicate(&d, p, &[a], &spec, Some(&sym)).unwrap();
    assert_eq!(preview.problems, 0);
    let afters: Vec<_> = preview
        .copies
        .iter()
        .map(|c| c.bindings[0].after.clone())
        .collect();
    assert_eq!(
        afters,
        ["PLC_PRG.fbPump2.rActual", "PLC_PRG.fbPump3.rActual"]
    );
    assert_eq!(preview.copies[0].offset, (0, 35));
    let _ = plan;

    let spec = ArraySpec {
        rows: 1,
        cols: 3,
        rewrite: Rewrite::Substitute {
            from: "PLC_PRG.fbPump1".into(),
            to: vec!["PLC_PRG.fbPump3".into(), "PLC_PRG.fbPumpX".into()],
        },
        ..Default::default()
    };
    let (_, preview) = duplicate::array_duplicate(&d, p, &[a], &spec, Some(&sym)).unwrap();
    assert_eq!(preview.problems, 1, "fbPumpX does not exist");
    let short = ArraySpec {
        cols: 4,
        ..spec.clone()
    };
    assert!(duplicate::array_duplicate(&d, p, &[a], &short, None).is_err());

    // $FIRSTDIM$/$SECONDDIM$ in a 2×2 grid; the original is rewritten too
    let (mut d, p) = doc();
    let a = bound_rect(&mut d, p, 0, 0, "GVL.aGrid[$FIRSTDIM$, $SECONDDIM$]", "%d");
    let spec = ArraySpec {
        rows: 2,
        cols: 2,
        rewrite: Rewrite::Placeholders { start: 1 },
        ..Default::default()
    };
    let (plan, _) = duplicate::array_duplicate(&d, p, &[a], &spec, None).unwrap();
    plan.apply(&mut d).unwrap();
    let vars: Vec<String> = texts_and_vars(&d, p).into_iter().map(|t| t.3).collect();
    assert_eq!(
        vars,
        [
            "GVL.aGrid[1, 1]",
            "GVL.aGrid[2, 1]",
            "GVL.aGrid[1, 2]",
            "GVL.aGrid[2, 2]"
        ]
    );
}

#[test]
fn groups_are_rewritten_recursively_with_preview_snapshot() {
    let (mut d, p) = doc();
    let a = bound_rect(&mut d, p, 10, 10, "PLC_PRG.fbPump1.rActual", "Pump 1 %.1f");
    let b = rect(&mut d, p, 10, 50, 100, 20);
    d.set_complex_input(p, b, "Toggle", "PLC_PRG.fbPump1.xEnable")
        .unwrap();
    let (g, _) = d.group(p, &[a, b]).unwrap();
    let spec = ArraySpec {
        rows: 1,
        cols: 3,
        gap_x: 20,
        gap_y: 0,
        rewrite: Rewrite::IncrementNameSuffix {
            path: "PLC_PRG.fbPump1".into(),
            step: 1,
        },
        text: TextRewrite::IncrementLastNumber { step: 1 },
        ..Default::default()
    };
    let sym = symbols();
    let (plan, preview) = duplicate::array_duplicate(&d, p, &[g], &spec, Some(&sym)).unwrap();
    let mut table = String::new();
    for c in &preview.copies {
        table.push_str(&format!("copy {} at {:?}\n", c.n, c.offset));
        for b in &c.bindings {
            table.push_str(&format!(
                "  {} [{}] {} -> {}{}\n",
                b.element,
                b.label,
                b.before,
                b.after,
                if b.problems.is_empty() {
                    String::new()
                } else {
                    format!("  !! {}", b.problems.join("; "))
                }
            ));
        }
        for (x, y) in &c.texts {
            table.push_str(&format!("  text {x:?} -> {y:?}\n"));
        }
    }
    insta::assert_snapshot!("group_array_preview", table);
    let original = d.clone();
    let applied = plan.apply(&mut d).unwrap();
    assert_eq!(applied.inserted.len(), 2);
    let page = d.page(p).unwrap();
    let copy = page.children(applied.inserted[1]).to_vec();
    assert_eq!(copy.len(), 2);
    assert_eq!(
        page.element(copy[0])
            .unwrap()
            .member_str(ids::TEXT_VARIABLE),
        Some("PLC_PRG.fbPump3.rActual")
    );
    // copies do not share the original's GlobalTextList id: a non-empty
    // text gets the unregistered id '' (CODESYS drops a pasted text element
    // without any id member and registers a real one on paste/import)
    let c0 = page.element(copy[0]).unwrap();
    if c0.member_str(ids::TEXT).is_some_and(|t| !t.is_empty()) {
        assert_eq!(c0.member_str(ids::TEXT_ID), Some(""));
    } else {
        assert!(!c0.has_member(ids::TEXT_ID));
    }
    d.undo().unwrap();
    assert!(d == original);
}

#[test]
fn degenerate_arrays() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 0, 0, 10, 10);
    let one = ArraySpec {
        rows: 1,
        cols: 1,
        ..Default::default()
    };
    assert!(
        duplicate::array_duplicate(&d, p, &[a], &one, None)
            .unwrap_err()
            .is_noop()
    );
    let zero = ArraySpec {
        rows: 0,
        ..Default::default()
    };
    assert!(duplicate::array_duplicate(&d, p, &[a], &zero, None).is_err());
    assert!(
        duplicate::array_duplicate(&d, p, &[], &ArraySpec::default(), None)
            .unwrap_err()
            .is_noop()
    );
    assert_eq!(
        duplicate::increment_last_number("Pump 09 A", 3).as_deref(),
        Some("Pump 12 A")
    );
    assert_eq!(duplicate::increment_last_number("Pump", 3), None);
    assert_eq!(
        duplicate::increment_last_number("Pump 1 %.1f", 1).as_deref(),
        Some("Pump 2 %.1f")
    );
}
