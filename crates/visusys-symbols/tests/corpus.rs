//! Corpus test over real CTS sync folders.
//!
//! Runs when `VISUSYS_CORPUS` points to a folder of CTS projects (there is no default
//! location); otherwise it is skipped with a note. Run with `--nocapture` to see the report:
//!
//! ```text
//! cargo test -p visusys-symbols --release --test corpus -- --nocapture
//! ```
//!
//! Set `VISUSYS_CORPUS_SAMPLES=<code>` to print sample diagnostics of one category.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use visusys_symbols::*;

fn corpus_root() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var("VISUSYS_CORPUS").ok()?);
    p.is_dir().then_some(p)
}

fn projects(root: &Path) -> Vec<PathBuf> {
    if root.join("project-view").is_dir() {
        return vec![root.to_path_buf()];
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.join("project-view").is_dir())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn corpus_parse_and_load() {
    let Some(root) = corpus_root() else {
        eprintln!("corpus test skipped: set VISUSYS_CORPUS to a folder of CTS projects");
        return;
    };
    let samples_for = std::env::var("VISUSYS_CORPUS_SAMPLES").ok();
    let sample_limit: usize = std::env::var("VISUSYS_CORPUS_SAMPLE_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    let projs = projects(&root);
    assert!(
        !projs.is_empty(),
        "no CTS projects under {}",
        root.display()
    );
    let t0 = Instant::now();
    let catalog = Catalog::builtin();
    let mut n_objects = 0usize;
    let mut n_decls = 0usize;
    let mut n_visus_with_itf = 0usize;
    let mut by_code: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut objects_with_errors = 0usize;
    let mut leaves = 0usize;
    let mut entries = 0usize;
    let mut resolved = 0usize;
    let mut lib_opaque = 0usize;
    let mut unresolved = 0usize;
    let mut loader_diags = 0usize;
    let mut io_vars = 0usize;
    let mut libs = 0usize;
    let mut samples = 0usize;
    let mut per_project = Vec::new();
    for p in &projs {
        let src = load_cts_folder(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        loader_diags += src.diagnostics.len();
        for a in &src.applications {
            n_visus_with_itf += a
                .visus
                .iter()
                .filter(|v| v.interface.as_deref().is_some_and(|i| !i.trim().is_empty()))
                .count();
            io_vars += a.io.iter().filter(|i| i.creates_variable).count();
            libs += a.libraries.len();
        }
        let model = Arc::new(SymbolModel::build(&src, &catalog));
        n_objects += model.stats.objects;
        n_decls += model.stats.declarations;
        resolved += model.stats.types_resolved;
        lib_opaque += model.stats.types_library_opaque;
        unresolved += model.stats.types_unresolved;
        let mut err_objs = std::collections::HashSet::new();
        for d in &model.diagnostics {
            *by_code
                .entry((
                    format!("{:?}", d.diagnostic.severity),
                    d.diagnostic.code.as_str().to_string(),
                ))
                .or_default() += 1;
            if d.diagnostic.severity == Severity::Error {
                err_objs.insert(d.guid.clone());
            }
            if samples_for.as_deref() == Some(d.diagnostic.code.as_str()) && samples < sample_limit
            {
                samples += 1;
                eprintln!(
                    "SAMPLE {} / {}: {}",
                    p.file_name().unwrap().to_string_lossy(),
                    d.object,
                    d.diagnostic.message
                );
            }
        }
        objects_with_errors += err_objs.len();
        let mut proj_leaves = 0;
        let dump = std::env::var("VISUSYS_CORPUS_DUMP")
            .ok()
            .is_some_and(|d| p.file_name().is_some_and(|n| n.to_string_lossy() == d));
        for ai in 0..model.apps.len() {
            let idx = SymbolIndex::build(model.clone(), ai, &IndexOptions::default());
            if dump {
                for e in idx.entries() {
                    eprintln!(
                        "DUMP {:<70} {:<40} {:?} {}",
                        e.path,
                        e.type_name,
                        e.access,
                        if e.verified { "" } else { "unverified" }
                    );
                }
                for l in &model.apps[ai].libraries {
                    eprintln!(
                        "LIB {} ns={} qualified_only={} catalog={:?}",
                        l.title, l.namespace, l.qualified_only, l.catalog
                    );
                }
            }
            proj_leaves += idx.leaf_count();
            entries += idx.len();
        }
        leaves += proj_leaves;
        per_project.push((
            p.file_name().unwrap().to_string_lossy().into_owned(),
            model.stats.objects,
            proj_leaves,
        ));
    }
    let elapsed = t0.elapsed();
    let type_refs = resolved + lib_opaque + unresolved;
    eprintln!("==== corpus report: {} ====", root.display());
    eprintln!("projects            : {}", projs.len());
    eprintln!("declaration texts   : {n_objects} (visus with interface: {n_visus_with_itf})");
    eprintln!("declarations        : {n_decls}");
    eprintln!(
        "objects with errors : {objects_with_errors} ({:.2}%)",
        100.0 * objects_with_errors as f64 / n_objects.max(1) as f64
    );
    eprintln!("loader diagnostics  : {loader_diags}");
    eprintln!("library references  : {libs}, IO-created variables: {io_vars}");
    eprintln!("index entries       : {entries}, leaf symbols: {leaves}");
    eprintln!(
        "type references     : {type_refs}: resolved {resolved}, library-opaque {lib_opaque} ({:.1}%), unresolved {unresolved} ({:.2}%)",
        100.0 * lib_opaque as f64 / type_refs.max(1) as f64,
        100.0 * unresolved as f64 / type_refs.max(1) as f64
    );
    eprintln!("diagnostics by category:");
    for ((sev, code), n) in &by_code {
        eprintln!("  {sev:8} {code:28} {n}");
    }
    per_project.sort_by_key(|p| std::cmp::Reverse(p.2));
    eprintln!("largest projects (objects, leaf symbols):");
    for (n, o, l) in per_project.iter().take(5) {
        eprintln!("  {n}: {o}, {l}");
    }
    eprintln!("time: {:.1} s", elapsed.as_secs_f64());
    // regression guards
    assert!(
        n_objects > 1000,
        "suspiciously few declarations: {n_objects}"
    );
    let err_rate = objects_with_errors as f64 / n_objects as f64;
    assert!(
        err_rate < 0.01,
        "too many declarations with errors: {:.2}%",
        err_rate * 100.0
    );
}
