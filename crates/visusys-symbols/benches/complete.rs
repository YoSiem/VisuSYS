//! Completion benchmark on 20 000 leaf symbols.
//!
//! `cargo bench -p visusys-symbols --bench complete`

use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use visusys_symbols::{CompletionContext, Purpose, TypeFilter};

mod synthetic;

fn bench(c: &mut Criterion) {
    let idx = synthetic::index(20_000);
    eprintln!("index: {} entries, {} leaves", idx.len(), idx.leaf_count());
    let ctx = CompletionContext::default();
    for q in synthetic::QUERIES {
        c.bench_function(&format!("complete {q:?}"), |b| {
            b.iter(|| black_box(idx.complete(&ctx, black_box(q), 50)))
        });
    }
    let write = CompletionContext {
        purpose: Purpose::Write,
        expected: TypeFilter::Real,
        ..Default::default()
    };
    c.bench_function("complete write REAL \"soll\"", |b| {
        b.iter(|| black_box(idx.complete(&write, black_box("soll"), 50)))
    });
    c.bench_function("build index 20k", |b| {
        b.iter(|| black_box(synthetic::index(20_000)))
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
