//! Timing of the lint engine on a 2,000-element page (unoptimised test
//! build; `cargo bench -p visusys-edit` gives the release numbers).

mod common;

use std::time::Instant;

use visusys_edit::lint::{self, LintContext, LintOptions};
use visusys_edit::snap::{SnapIndex, SnapSettings};
use visusys_model::geometry::{self, Rect};
use visusys_model::{PropValue, TemplateStore, ids, props};

#[test]
fn lint_and_snap_on_2000_elements() {
    let (mut d, p) = common::doc();
    let store = TemplateStore::builtin();
    let protos: Vec<_> = [
        "Basis/Rechteck",
        "Allgemeine_Steuerelemente/Beschriftung",
        "Allgemeine_Steuerelemente/Textfeld",
    ]
    .iter()
    .map(|k| store.get(k).unwrap().element().unwrap())
    .collect();
    let schema = d.schema_arc();
    let mut els = Vec::new();
    for i in 0..2000usize {
        let mut e = protos[i % 3].clone();
        let (x, y) = ((i % 50) as i32 * 38, (i / 50) as i32 * 27);
        geometry::set_frame(&mut e, Rect::new(x, y, 30, 20));
        props::set(
            &schema.repository,
            &mut e,
            ids::TEXT_VARIABLE,
            PropValue::Expression(format!("GVL.aValues[{}]", i % 100)),
        )
        .unwrap();
        props::set(
            &schema.repository,
            &mut e,
            ids::TEXT,
            PropValue::Text("%.1f".into()),
        )
        .unwrap();
        els.push(e);
    }
    d.insert_elements(p, els, None, None).unwrap();
    assert_eq!(d.page(p).unwrap().len(), 2000);
    let t = Instant::now();
    let r = lint::run(&LintContext::new(&d), &LintOptions::default());
    let lint_time = t.elapsed();
    let t = Instant::now();
    let ix = SnapIndex::build(d.page(p).unwrap(), &[], None);
    let build = t.elapsed();
    let t = Instant::now();
    for k in 0..1000 {
        std::hint::black_box(ix.snap_move(
            Rect::new(k % 1800, (k * 3) % 1000, 64, 22),
            &SnapSettings::default(),
        ));
    }
    let per_move = t.elapsed() / 1000;
    println!(
        "2000 elements: lint {lint_time:?} ({} findings), snap index build {build:?}, snap per move {per_move:?}",
        r.findings.len()
    );
    if std::env::var("VISUSYS_RULE_TIMES").is_ok() {
        let cx = LintContext::new(&d);
        for r in lint::all_rules() {
            let t = Instant::now();
            let one = vec![r];
            let n = lint::run_rules(&cx, &LintOptions::default(), &one)
                .findings
                .len();
            println!("  {:40} {:?} ({n})", one[0].id(), t.elapsed());
        }
    }
    assert!(lint_time.as_secs() < 30);
}
