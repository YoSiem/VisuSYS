//! Corpus smoke test: runs the lint engine (without symbols) over every
//! visualization below `VISUSYS_CORPUS` (directories separated by `;`).
//! Skipped when the variable is not set. Fails on any panic; prints the
//! hit count of every rule (a sanity check that the defaults are not
//! absurdly noisy on real projects).

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use visusys_edit::lint::{self, LintContext, LintOptions};
use visusys_model::Document;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("xml") || x.eq_ignore_ascii_case("export"))
        {
            out.push(p);
        }
    }
}

#[derive(Default)]
struct Stats {
    files: usize,
    pages: usize,
    elements: usize,
    by_rule: BTreeMap<String, (usize, BTreeMap<String, usize>)>,
    samples: BTreeMap<String, Vec<String>>,
    panics: Vec<String>,
    load_errors: usize,
    elapsed_lint: std::time::Duration,
}

#[test]
fn lint_corpus_without_symbols() {
    let Ok(var) = std::env::var("VISUSYS_CORPUS") else {
        eprintln!("VISUSYS_CORPUS not set: corpus test skipped");
        return;
    };
    let mut files = Vec::new();
    for d in var.split(';').filter(|s| !s.is_empty()) {
        walk(Path::new(d), &mut files);
    }
    if files.is_empty() {
        eprintln!("no XML files below VISUSYS_CORPUS: corpus test skipped");
        return;
    }
    files.sort();
    let schema = common::schema();
    let stats = Mutex::new(Stats::default());
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let chunk = files.len().div_ceil(threads);
    std::thread::scope(|s| {
        for part in files.chunks(chunk) {
            let schema = schema.clone();
            let stats = &stats;
            s.spawn(move || {
                for f in part {
                    let Ok(bytes) = std::fs::read(f) else {
                        continue;
                    };
                    if !bytes
                        .windows(36)
                        .any(|w| w == b"f18bec89-9fef-401d-9953-2f11739a6808")
                    {
                        continue;
                    }
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let doc = Document::from_native(&bytes, schema.clone()).ok()?;
                        let t = std::time::Instant::now();
                        let r = lint::run(&LintContext::new(&doc), &LintOptions::default());
                        Some((doc, r, t.elapsed()))
                    }));
                    let mut st = stats.lock().unwrap();
                    match res {
                        Err(_) => st.panics.push(f.display().to_string()),
                        Ok(None) => st.load_errors += 1,
                        Ok(Some((doc, r, dt))) => {
                            st.files += 1;
                            st.elapsed_lint += dt;
                            st.pages += doc.pages().len();
                            st.elements += doc.pages().iter().map(|p| p.len()).sum::<usize>();
                            for fnd in &r.findings {
                                let e = st.by_rule.entry(fnd.rule.to_string()).or_default();
                                e.0 += 1;
                                *e.1.entry(fnd.level.name().to_string()).or_default() += 1;
                                let sm = st.samples.entry(fnd.rule.to_string()).or_default();
                                if sm.len() < 4 {
                                    sm.push(format!(
                                        "{} [{}] {}",
                                        f.file_name()
                                            .map(|x| x.to_string_lossy().into_owned())
                                            .unwrap_or_default(),
                                        fnd.location,
                                        fnd.message
                                    ));
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    let st = stats.into_inner().unwrap();
    println!(
        "corpus: {} files with visualizations, {} pages, {} elements, {} load errors, lint time {:?}",
        st.files, st.pages, st.elements, st.load_errors, st.elapsed_lint
    );
    for (rule, (n, levels)) in &st.by_rule {
        let per_k = *n as f64 * 1000.0 / st.elements.max(1) as f64;
        println!("  {rule:38} {n:6}  ({per_k:6.2} per 1000 elements) {levels:?}");
        if std::env::var("VISUSYS_CORPUS_SAMPLES").is_ok() {
            for s in st.samples.get(rule).into_iter().flatten() {
                println!("      e.g. {s}");
            }
        }
    }
    assert!(st.panics.is_empty(), "panics in: {:#?}", st.panics);
}
