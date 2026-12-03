#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use visusys_archive::Node;
use visusys_model::{Document, Element, GuidGen};
use visusys_schema::Schema;

pub fn schema() -> Arc<Schema> {
    static S: OnceLock<Arc<Schema>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Schema::load_installed_or_builtin()))
        .clone()
}

pub fn archive_fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../visusys-archive/tests/fixtures")
}

pub fn own_fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The 15 clipboard payloads (name, bytes), sorted.
pub fn payloads() -> Vec<(String, Vec<u8>)> {
    let dir = archive_fixtures().join("clipboard");
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "bin"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

pub fn native_page_xml() -> Vec<u8> {
    std::fs::read(archive_fixtures().join("clipboard/VisuMain_v2_with_group.xml")).unwrap()
}

pub fn native_export() -> Vec<u8> {
    std::fs::read(archive_fixtures().join("xml/visu_page.export")).unwrap()
}

/// A new document with one empty page and a seeded GUID generator.
pub fn doc_with_page() -> (Document, visusys_model::PageId) {
    let mut d = Document::new(schema());
    d.set_guid_generator(GuidGen::seeded(42));
    let (p, _) = d.add_page("Test", (1024, 768)).unwrap();
    d.clear_history();
    (d, p)
}

/// Member id → value node.
pub fn members(e: &Element) -> BTreeMap<u32, Node> {
    e.members()
        .iter()
        .filter_map(|m| {
            let id = m.field("Id")?.as_i64()? as u32;
            Some((id, m.field("Value")?.clone()))
        })
        .collect()
}

/// Ids whose member was added, removed or changed between two elements;
/// plus the names of changed trailer fields.
pub fn diff(a: &Element, b: &Element) -> (Vec<u32>, Vec<String>) {
    let ma = members(a);
    let mb = members(b);
    let mut ids: Vec<u32> = ma
        .keys()
        .chain(mb.keys())
        .copied()
        .filter(|k| ma.get(k) != mb.get(k))
        .collect();
    ids.sort();
    ids.dedup();
    let mut fields = Vec::new();
    for f in a.node().children() {
        let name = f.name().unwrap_or("");
        if name == "VisualElemMemberList" {
            continue;
        }
        if b.node().field(name) != Some(f) {
            fields.push(name.to_string());
        }
    }
    (ids, fields)
}
