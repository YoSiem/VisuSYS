//! Symbol index and completion.

mod common;
use common::*;
use visusys_symbols::*;

fn labels(v: &[Completion]) -> Vec<String> {
    v.iter().map(|c| c.insert_text.clone()).collect()
}

#[test]
fn fuzzy_global_search() {
    let (_, idx) = build(&plant());
    let hits = idx.complete(&CompletionContext::default(), "pumpsoll", 10);
    assert_eq!(
        hits[0].insert_text,
        "GVL_Visu.visu_rPumpeSoll",
        "{:?}",
        labels(&hits)
    );
    assert_eq!(hits[0].detail, "REAL");
    assert_eq!(hits[0].doc.as_deref(), Some("Sollwert Pumpe"));
    assert!(!hits[0].highlight.is_empty());
}

#[test]
fn ranking_tiers() {
    let (_, idx) = build(&plant());
    let hits = idx.complete(&CompletionContext::default(), "rtemp", 20);
    let l = labels(&hits);
    // exact last segment first, then deeper exact matches; fuzzy ones later
    assert_eq!(l[0], "PLC_PRG.rTemp", "{l:?}");
    let first_fuzzy = hits
        .iter()
        .position(|c| c.tier == MatchTier::Fuzzy)
        .unwrap_or(hits.len());
    assert!(
        hits[..first_fuzzy]
            .iter()
            .all(|c| c.tier >= MatchTier::WordBoundary)
    );
    // prefix beats word boundary
    let hits = idx.complete(&CompletionContext::default(), "GVL_V", 5);
    assert_eq!(hits[0].tier, MatchTier::Prefix);
}

#[test]
fn member_completion_after_dot() {
    let (_, idx) = build(&plant_with_owners());
    let hits = idx.complete(&CompletionContext::default(), "PLC_PRG.fbPump1.", 50);
    let names: Vec<&str> = hits.iter().map(|c| c.label.as_str()).collect();
    for n in [
        "xEnable",
        "rSetpoint",
        "xRunning",
        "tonDelay",
        "stData",
        "uiErrors",
        "rFlow",
    ] {
        assert!(names.contains(&n), "{n} missing in {names:?}");
    }
    assert!(!names.contains(&"tmp"), "VAR_TEMP offered");
    assert!(!names.contains(&"_iInternal"), "hidden offered");
    assert!(!names.contains(&"Reset"), "method offered");
    let ton = hits.iter().find(|c| c.label == "tonDelay").unwrap();
    assert!(ton.has_children);
    assert_eq!(ton.insert_text, "PLC_PRG.fbPump1.tonDelay");
    assert_eq!(ton.replace, 0.."PLC_PRG.fbPump1.".len());
    // partial member name
    let hits = idx.complete(&CompletionContext::default(), "NOT PLC_PRG.fbPump1.xr", 5);
    assert_eq!(hits[0].label, "xRunning");
    assert_eq!(hits[0].replace, 4.."NOT PLC_PRG.fbPump1.xr".len());
    // through arrays and library FBs
    let hits = idx.complete(&CompletionContext::default(), "PLC_PRG.aPumps[3].", 10);
    assert!(
        hits.iter().any(|c| c.label == "xRun"),
        "{:?}",
        labels(&hits)
    );
    let hits = idx.complete(
        &CompletionContext::default(),
        "PLC_PRG.fbPump1.tonDelay.",
        10,
    );
    let n: Vec<&str> = hits.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(n.len(), 4, "{n:?}");
}

#[test]
fn enum_gvl_and_case_insensitive_prefix() {
    let (_, idx) = build(&plant());
    let hits = idx.complete(&CompletionContext::default(), "e_mode.", 10);
    let n: Vec<&str> = hits.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(n.len(), 3);
    assert!(hits.iter().all(|c| c.kind == CompletionKind::EnumValue));
    let hits = idx.complete(&CompletionContext::default(), "gvl_visu.", 10);
    assert!(hits.iter().any(|c| c.insert_text == "GVL_Visu.visu_xStart"));
}

#[test]
fn type_filter() {
    let (_, idx) = build(&plant());
    let ctx = CompletionContext {
        expected: TypeFilter::Bool,
        ..Default::default()
    };
    let hits = idx.complete(&ctx, "run", 50);
    assert!(!hits.is_empty());
    assert!(
        hits.iter().all(|c| c.detail == "BOOL"),
        "{:?}",
        labels(&hits)
    );
    let ctx = CompletionContext {
        expected: TypeFilter::String,
        ..Default::default()
    };
    let hits = idx.complete(&ctx, "", 50);
    assert!(hits.iter().all(|c| c.detail.starts_with("STRING")));
    let ctx = CompletionContext {
        expected: TypeFilter::Named("E_Mode".into()),
        ..Default::default()
    };
    let hits = idx.complete(&ctx, "mode", 10);
    assert_eq!(labels(&hits), vec!["GVL.eMode"]);
    // index position expects integers
    let hits = idx.complete(&CompletionContext::default(), "PLC_PRG.aPumps[GVL.", 20);
    assert!(
        hits.iter()
            .all(|c| ["INT", "WORD", "E_Mode"].contains(&c.detail.as_str())),
        "{:?}",
        labels(&hits)
    );
}

#[test]
fn write_targets_boost_visu_variables() {
    let (_, idx) = build(&plant());
    let ctx = CompletionContext {
        purpose: Purpose::Write,
        expected: TypeFilter::Real,
        ..Default::default()
    };
    let hits = idx.complete(&ctx, "r", 30);
    assert_eq!(
        hits[0].insert_text,
        "GVL_Visu.visu_rPumpeSoll",
        "{:?}",
        labels(&hits)
    );
    // constants sink to the end
    let ctx = CompletionContext {
        purpose: Purpose::Write,
        ..Default::default()
    };
    let hits = idx.complete(&ctx, "climit", 30);
    let pos_const = hits.iter().position(|c| c.insert_text == "PLC_PRG.cLimit");
    if let Some(p) = pos_const {
        assert!(!hits[p].writable);
        assert!(hits[..p].iter().all(|c| c.writable));
    }
}

#[test]
fn visu_interface_entries_only_in_their_visu() {
    let (_, idx) = build(&plant());
    let hits = idx.complete(&CompletionContext::default(), "sTitle", 10);
    assert!(hits.iter().all(|c| c.insert_text != "sTitle"));
    let ctx = CompletionContext {
        visu: Some("vPump".into()),
        ..Default::default()
    };
    let hits = idx.complete(&ctx, "sTitle", 10);
    assert_eq!(hits[0].insert_text, "sTitle");
    let hits = idx.complete(&ctx, "fbPump.", 20);
    assert!(hits.iter().any(|c| c.label == "xEnable"));
}

#[test]
fn hierarchy_access() {
    let (_, idx) = build(&plant());
    let prg = idx.find("PLC_PRG").unwrap();
    assert!(idx.roots().contains(&prg));
    let kids: Vec<&str> = idx
        .children(prg)
        .iter()
        .map(|c| idx.entry(*c).name())
        .collect();
    assert!(kids.contains(&"fbPump1"));
    let arr = idx.find("PLC_PRG.aPumps").unwrap();
    let el = idx.children(arr)[0];
    assert_eq!(idx.entry(el).path, "PLC_PRG.aPumps[1]");
    assert!(idx.find("PLC_PRG.aPumps[1].xRun").is_some());
    assert!(idx.find("xEmergencyStop").is_some());
    assert!(idx.leaf_count() > 20);
}

#[test]
fn empty_and_garbage_queries_do_not_panic() {
    let (_, idx) = build(&plant());
    for q in [
        "",
        " ",
        ".",
        "..",
        "[",
        "]",
        "a[",
        "PLC_PRG..",
        "PLC_PRG.fbPump1.[",
        "ü",
        "§$%&",
        "x.y.z.",
        "E_Mode.Off.",
    ] {
        let _ = idx.complete(&CompletionContext::default(), q, 10);
    }
    assert!(
        idx.complete(&CompletionContext::default(), "x", 0)
            .is_empty()
    );
}
