//! Round-trip tests over real CODESYS data on the local machine.
//!
//! * XML: every `*.xml` file below the directories in `VISUSYS_CORPUS`
//!   (semicolon-separated). There is no default location: without the
//!   variable the test is skipped.
//! * Binary: every `description`, `inputs`, `translatedtexts`,
//!   `repositoryinfo` and `profileinfo` file below
//!   `%ProgramData%\CODESYS\Visual Elements` (or `VISUSYS_VISUAL_ELEMENTS`).
//!
//! Missing directories skip the test with a printed note.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use visusys_archive::binary::{self, BinaryArchive};
use visusys_archive::xml::XmlDocument;

fn corpus_dirs() -> Vec<PathBuf> {
    let Ok(v) = std::env::var("VISUSYS_CORPUS") else {
        return Vec::new();
    };
    v.split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .collect()
}

fn visual_elements_dir() -> Option<PathBuf> {
    let d = match std::env::var("VISUSYS_VISUAL_ELEMENTS") {
        Ok(v) => PathBuf::from(v),
        Err(_) => Path::new(&std::env::var("ProgramData").ok()?)
            .join("CODESYS")
            .join("Visual Elements"),
    };
    d.is_dir().then_some(d)
}

fn walk(dir: &Path, pred: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, pred, out);
        } else if pred(&p) {
            out.push(p);
        }
    }
}

fn first_diff(a: &[u8], b: &[u8]) -> String {
    let i = a
        .iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let ctx = |s: &[u8]| {
        String::from_utf8_lossy(&s[i.saturating_sub(40)..(i + 40).min(s.len())]).into_owned()
    };
    format!(
        "first difference at byte {i} (len {} vs {}):\n  in : {:?}\n  out: {:?}",
        a.len(),
        b.len(),
        ctx(a),
        ctx(b)
    )
}

fn par_check(
    files: &[PathBuf],
    check: &(dyn Fn(&Path) -> Result<(), String> + Sync),
) -> Vec<(PathBuf, String)> {
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(16);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(f) = files.get(i) else { break };
                    if let Err(e) = check(f) {
                        failures.lock().unwrap().push((f.clone(), e));
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}

#[test]
fn xml_corpus_roundtrip_is_byte_identical() {
    let dirs = corpus_dirs();
    if dirs.is_empty() {
        eprintln!("NOTE: no XML corpus found (set VISUSYS_CORPUS); skipping");
        return;
    }
    let mut files = Vec::new();
    for d in &dirs {
        walk(
            d,
            &|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")),
            &mut files,
        );
    }
    let t = Instant::now();
    let stats = Mutex::new((0usize, 0usize, 0usize)); // nodes, hinted nodes, files without hints below root
    let failures = par_check(&files, &|p| {
        let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        let doc = XmlDocument::parse(&bytes).map_err(|e| format!("parse: {e}"))?;
        let out = doc.to_bytes();
        if out != bytes {
            return Err(first_diff(&bytes, &out));
        }
        let nodes = doc.root.count_nodes();
        let hints = doc.root.count_layout_hints();
        let below_root: usize = doc
            .root
            .children()
            .iter()
            .map(|c| c.count_layout_hints())
            .sum();
        let mut s = stats.lock().unwrap();
        s.0 += nodes;
        s.1 += hints;
        s.2 += usize::from(below_root == 0);
        Ok(())
    });
    let ok = files.len() - failures.len();
    let (nodes, hints, clean) = stats.into_inner().unwrap();
    eprintln!(
        "XML corpus: {ok}/{} files byte-identical ({:.1}s); {hints} of {nodes} nodes carry layout hints; {clean} files canonical below the root element",
        files.len(),
        t.elapsed().as_secs_f64()
    );
    for (p, e) in failures.iter().take(20) {
        eprintln!("FAIL {}: {e}", p.display());
    }
    assert!(failures.is_empty(), "{} XML files failed", failures.len());
}

#[test]
fn binary_repository_roundtrip_is_byte_identical() {
    let Some(dir) = visual_elements_dir() else {
        eprintln!("NOTE: no CODESYS Visual Elements directory found; skipping");
        return;
    };
    let names = [
        "description",
        "inputs",
        "translatedtexts",
        "repositoryinfo",
        "profileinfo",
    ];
    let mut files = Vec::new();
    walk(
        &dir,
        &|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| names.contains(&n))
        },
        &mut files,
    );
    let empty = files
        .iter()
        .filter(|p| std::fs::metadata(p).map(|m| m.len() == 0).unwrap_or(false))
        .count();
    let canonical_ok = std::sync::atomic::AtomicUsize::new(0);
    let failures = par_check(&files, &|p| {
        let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        if bytes.is_empty() {
            return Ok(()); // an empty placeholder file exists in some installations
        }
        let a = BinaryArchive::parse(&bytes).map_err(|e| format!("parse: {e}"))?;
        let out = a.to_bytes().map_err(|e| format!("encode: {e}"))?;
        if out != bytes {
            return Err(first_diff(&bytes, &out));
        }
        // the canonical writer (fresh string table) must reproduce the file too
        let canon = binary::encode_archive(&a.root).map_err(|e| format!("encode: {e}"))?;
        if canon == bytes {
            canonical_ok.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(())
    });
    let n = files.len() - empty;
    eprintln!(
        "binary repository: {}/{n} archives byte-identical, {}/{n} identical with a fresh canonical string table ({empty} empty files skipped)",
        n - failures.len(),
        canonical_ok.load(std::sync::atomic::Ordering::Relaxed)
    );
    for (p, e) in failures.iter().take(20) {
        eprintln!("FAIL {}: {e}", p.display());
    }
    assert!(failures.is_empty());
    assert_eq!(canonical_ok.into_inner(), n);
}
