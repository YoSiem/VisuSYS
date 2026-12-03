//! Corpus smoke test over real CODESYS projects on the local machine.
//!
//! Set `VISUSYS_CORPUS` to one or more directories (separated by `;`) that
//! contain native XML (cts project-view files, `.export`). Without the
//! variable the test is skipped. Every visualization is loaded into the
//! model and written back; the output must be byte-identical. The test
//! prints counts and the share of member occurrences the typed property
//! layer decodes into a non-raw value.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use visusys_model::{Document, props};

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

#[test]
fn corpus_roundtrip_and_typed_coverage() {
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
    let schema = common::schema();
    let pages = AtomicUsize::new(0);
    let elements = AtomicUsize::new(0);
    let members = AtomicUsize::new(0);
    let typed = AtomicUsize::new(0);
    let files_with_visu = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let chunk = files.len().div_ceil(threads);
    std::thread::scope(|s| {
        for part in files.chunks(chunk) {
            let schema = schema.clone();
            let (pages, elements, members, typed, fwv, failures) = (
                &pages,
                &elements,
                &members,
                &typed,
                &files_with_visu,
                &failures,
            );
            s.spawn(move || {
                for f in part {
                    let Ok(bytes) = std::fs::read(f) else {
                        continue;
                    };
                    // cheap pre-filter: the visualization type GUID
                    if !bytes
                        .windows(36)
                        .any(|w| w == b"f18bec89-9fef-401d-9953-2f11739a6808")
                    {
                        continue;
                    }
                    let doc = match Document::from_native(&bytes, schema.clone()) {
                        Ok(d) => d,
                        Err(e) => {
                            failures
                                .lock()
                                .unwrap()
                                .push(format!("{}: load {e}", f.display()));
                            continue;
                        }
                    };
                    if doc.pages().is_empty() {
                        continue;
                    }
                    fwv.fetch_add(1, Ordering::Relaxed);
                    match doc.to_native() {
                        Ok(out) if out == bytes => {}
                        Ok(_) => failures
                            .lock()
                            .unwrap()
                            .push(format!("{}: not byte-identical", f.display())),
                        Err(e) => failures
                            .lock()
                            .unwrap()
                            .push(format!("{}: write {e}", f.display())),
                    }
                    for p in doc.pages() {
                        pages.fetch_add(1, Ordering::Relaxed);
                        for id in p.all_ids() {
                            let e = p.element(id).unwrap();
                            elements.fetch_add(1, Ordering::Relaxed);
                            let (t, ty) = props::decode_coverage(doc.repo(), e);
                            members.fetch_add(t, Ordering::Relaxed);
                            typed.fetch_add(ty, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });
    let m = members.load(Ordering::Relaxed);
    let t = typed.load(Ordering::Relaxed);
    eprintln!(
        "corpus: {} files scanned, {} with visualizations, {} pages, {} elements, {} member occurrences, {:.2} % typed (non-raw)",
        files.len(),
        files_with_visu.load(Ordering::Relaxed),
        pages.load(Ordering::Relaxed),
        elements.load(Ordering::Relaxed),
        m,
        if m == 0 {
            0.0
        } else {
            100.0 * t as f64 / m as f64
        }
    );
    let f = failures.into_inner().unwrap();
    for x in f.iter().take(20) {
        eprintln!("  {x}");
    }
    assert!(f.is_empty(), "{} corpus failures", f.len());
}
