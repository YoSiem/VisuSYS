//! Embeds the template store: every `*.bin` below `data/templates/` plus
//! `data/templates/index.json` and `data/page_template.xml` are included as
//! byte slices through a generated `templates_embedded.rs`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|e| e == "bin") {
            out.push(p);
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let data = root.join("data");
    let tdir = data.join("templates");
    println!("cargo:rerun-if-changed={}", data.display());
    println!("cargo:rerun-if-changed={}", tdir.display());
    let mut files = Vec::new();
    walk(&tdir, &mut files);
    let mut src = String::from(
        "/// Embedded template payloads (path relative to `data/templates`, bytes).\n",
    );
    src.push_str("pub(crate) static TEMPLATE_FILES: &[(&str, &[u8])] = &[\n");
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
        let rel = f
            .strip_prefix(&tdir)
            .expect("below template dir")
            .to_string_lossy()
            .replace('\\', "/");
        let abs = f.to_string_lossy().replace('\\', "/");
        let _ = writeln!(src, "    ({rel:?}, include_bytes!({abs:?})),");
    }
    src.push_str("];\n");
    let index = tdir.join("index.json");
    if index.is_file() {
        let abs = index.to_string_lossy().replace('\\', "/");
        println!("cargo:rerun-if-changed={}", index.display());
        let _ = writeln!(
            src,
            "/// `data/templates/index.json`.\npub(crate) static TEMPLATE_INDEX: Option<&str> = Some(include_str!({abs:?}));"
        );
    } else {
        src.push_str("/// `data/templates/index.json` (absent).\npub(crate) static TEMPLATE_INDEX: Option<&str> = None;\n");
    }
    let page = data.join("page_template.xml");
    if page.is_file() {
        let abs = page.to_string_lossy().replace('\\', "/");
        println!("cargo:rerun-if-changed={}", page.display());
        let _ = writeln!(
            src,
            "/// `data/page_template.xml`.\npub(crate) static PAGE_TEMPLATE: Option<&[u8]> = Some(include_bytes!({abs:?}));"
        );
    } else {
        src.push_str("/// `data/page_template.xml` (absent).\npub(crate) static PAGE_TEMPLATE: Option<&[u8]> = None;\n");
    }
    let out =
        PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("templates_embedded.rs");
    std::fs::write(out, src).expect("write generated file");
}
