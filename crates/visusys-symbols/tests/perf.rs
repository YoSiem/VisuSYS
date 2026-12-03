//! Timing test: completion on 20 000 leaf symbols.
//!
//! Target: < 5 ms per query in release builds. Debug builds only get a loose bound;
//! run `cargo test -p visusys-symbols --release --test perf -- --nocapture` for numbers.

use std::time::Instant;
use visusys_symbols::CompletionContext;

#[path = "../benches/synthetic.rs"]
mod synthetic;

#[test]
fn completion_under_budget_on_20k_leaves() {
    let t = Instant::now();
    let idx = synthetic::index(20_000);
    let build = t.elapsed();
    assert!(idx.leaf_count() >= 20_000, "{}", idx.leaf_count());
    let ctx = CompletionContext::default();
    let budget_ms = if cfg!(debug_assertions) { 100.0 } else { 5.0 };
    eprintln!(
        "index: {} entries, {} leaves, built in {:.1} ms",
        idx.len(),
        idx.leaf_count(),
        build.as_secs_f64() * 1e3
    );
    let rounds = if cfg!(debug_assertions) { 3 } else { 50 };
    let mut worst: f64 = 0.0;
    for q in synthetic::QUERIES {
        // warm-up
        let hits = idx.complete(&ctx, q, 50);
        let t = Instant::now();
        for _ in 0..rounds {
            std::hint::black_box(idx.complete(&ctx, q, 50));
        }
        let ms = t.elapsed().as_secs_f64() * 1e3 / rounds as f64;
        worst = worst.max(ms);
        eprintln!(
            "  {q:<14} {ms:>7.3} ms  ({} hits, first: {})",
            hits.len(),
            hits.first().map_or("-", |h| h.insert_text.as_str())
        );
    }
    assert!(
        worst < budget_ms,
        "slowest query {worst:.2} ms exceeds {budget_ms} ms"
    );
    let hits = idx.complete(&ctx, "pumpsoll", 5);
    assert_eq!(hits[0].insert_text, "GVL_Visu.visu_rPumpeSoll");
}
