//! Benchmarks: snapping on a 2,000-element page (per mouse move) and the
//! lint engine on a 2,000-element page.
//!
//! `cargo bench -p visusys-edit`

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use visusys_edit::lint::{self, LintContext, LintOptions};
use visusys_edit::snap::{Handle, SnapIndex, SnapSettings};
use visusys_model::geometry::{self, Rect};
use visusys_model::{Document, GuidGen, PageId, PropValue, TemplateStore, ids, props};
use visusys_schema::Schema;

/// A page with `n` elements: rectangles with bindings, labels and text
/// fields on a jittered grid.
fn big_page(n: usize) -> (Document, PageId) {
    let mut d = Document::new(Arc::new(Schema::builtin().expect("schema")));
    d.set_guid_generator(GuidGen::seeded(1));
    let (p, _) = d.add_page("Big", (1920, 1080)).expect("page");
    let store = TemplateStore::builtin();
    let keys = [
        "Basis/Rechteck",
        "Allgemeine_Steuerelemente/Beschriftung",
        "Allgemeine_Steuerelemente/Textfeld",
    ];
    let protos: Vec<_> = keys
        .iter()
        .map(|k| store.get(k).expect("template").element().expect("element"))
        .collect();
    let schema = d.schema_arc();
    let repo = &schema.repository;
    let mut els = Vec::with_capacity(n);
    for i in 0..n {
        let mut e = protos[i % 3].clone();
        let (x, y) = ((i % 50) as i32 * 38, (i / 50) as i32 * 27);
        geometry::set_frame(
            &mut e,
            Rect::new(x + (i % 7) as i32, y, 30 + (i % 5) as i32, 20),
        );
        let _ = props::set(
            repo,
            &mut e,
            ids::TEXT_VARIABLE,
            PropValue::Expression(format!("GVL.aValues[{}]", i % 100)),
        );
        let _ = props::set(repo, &mut e, ids::TEXT, PropValue::Text("%.1f".into()));
        els.push(e);
    }
    d.insert_elements(p, els, None, None).expect("insert");
    (d, p)
}

fn bench(c: &mut Criterion) {
    let (d, p) = big_page(2000);
    let page = d.page(p).expect("page");
    c.bench_function("snap/build index (2000 elements)", |b| {
        b.iter(|| SnapIndex::build(black_box(page), &[], None))
    });
    let ix = SnapIndex::build(page, &[], None);
    let s = SnapSettings::default();
    let mut k = 0i32;
    c.bench_function("snap/move (2000 elements)", |b| {
        b.iter(|| {
            k = (k + 37) % 1800;
            black_box(ix.snap_move(Rect::new(k, (k * 3) % 1000, 64, 22), &s))
        })
    });
    c.bench_function("snap/resize (2000 elements)", |b| {
        b.iter(|| {
            k = (k + 37) % 1800;
            black_box(ix.snap_resize(Rect::new(k, (k * 3) % 1000, 64 + k % 9, 22), Handle::SE, &s))
        })
    });
    let cx = LintContext::new(&d);
    let opts = LintOptions::default();
    let mut g = c.benchmark_group("lint");
    g.sample_size(20);
    g.bench_function("run without symbols (2000 elements)", |b| {
        b.iter(|| black_box(lint::run(&cx, &opts)))
    });
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
