//! Unique element identities on every insert path and at every export
//! boundary; the `.export` shape `import_native` accepts (CODESYS
//! 3.5.22.30, research 07 Run 4).

mod common;

use std::collections::HashSet;

use common::*;
use visusys_archive::xml::XmlDocument;
use visusys_archive::{Guid, Node};
use visusys_model::clipboard::{PayloadOptions, payload_to_elements, selection_to_payload};
use visusys_model::ids::class;
use visusys_model::native::{EXPORT_CONTAINER, ExportOptions};
use visusys_model::{Document, Element, Point, TemplateStore};

/// Every element object below `root`: (GUID, id, identifier).
fn identities(root: &Node) -> Vec<(Option<Guid>, Option<i64>, String)> {
    let mut v = Vec::new();
    root.walk(&mut |n| {
        if n.type_name() == Some(class::ELEMENT) {
            v.push((
                n.field("VisualElementIdentification")
                    .and_then(Node::as_guid),
                n.field("VisualElementId").and_then(Node::as_i64),
                n.field("VisualElementIdentifier")
                    .and_then(Node::as_str)
                    .unwrap_or("")
                    .to_string(),
            ));
        }
    });
    v
}

/// No two elements of a page share a GUID, an id or a name; no element
/// has the page's GUID or the nil GUID.
fn assert_unique_entry(entry: &Node, what: &str) {
    let page = entry.at("MetaObject/Guid").and_then(Node::as_guid);
    let ids = identities(entry);
    let mut g = HashSet::new();
    let mut i = HashSet::new();
    let mut n = HashSet::new();
    for (guid, id, name) in &ids {
        let guid = guid.unwrap();
        assert!(!guid.is_nil() && Some(guid) != page, "{what}: bad guid");
        assert!(g.insert(guid), "{what}: shared guid {guid}");
        assert!(i.insert(id.unwrap()), "{what}: shared id {id:?}");
        assert!(n.insert(name.clone()), "{what}: shared name {name}");
    }
}

fn assert_unique_doc(doc: &Document, what: &str) {
    for p in doc.pages() {
        assert_unique_entry(&p.to_entry(), &format!("{what} / {}", p.name()));
    }
    let mut all = HashSet::new();
    for p in doc.pages() {
        for id in p.all_ids() {
            assert!(
                all.insert(p.element(id).unwrap().guid().unwrap()),
                "{what}: guid shared across pages"
            );
        }
    }
}

/// Five copies of one template element and a group whose children share
/// one GUID — what generators produce before insertion.
fn stamped() -> Vec<Element> {
    let t = TemplateStore::builtin()
        .get("Basis/Rechteck")
        .unwrap()
        .element()
        .unwrap();
    let mut v: Vec<Element> = (0..5).map(|_| t.clone()).collect();
    let mut g = TemplateStore::builtin()
        .find("VisuFbGroup", None)
        .unwrap()
        .element()
        .unwrap();
    g.set_children(vec![t.clone(), t.clone(), t]).unwrap();
    v.push(g);
    v
}

#[test]
fn every_insert_path_gives_unique_identities() {
    let (mut doc, page) = doc_with_page();
    let (ins, _) = doc.insert_elements(page, stamped(), None, None).unwrap();
    assert_unique_doc(&doc, "insert");
    doc.transaction("batch", None, |tx| {
        tx.insert_elements(page, stamped(), None, None)
    })
    .unwrap();
    assert_unique_doc(&doc, "batch insert");
    doc.paste(page, stamped(), None, None).unwrap();
    doc.create_element(page, "Basis/Rechteck", Point::new(0, 0), None)
        .unwrap();
    doc.duplicate(page, &ins, 10, 10).unwrap();
    doc.group(page, &ins[..2]).unwrap();
    assert_unique_doc(&doc, "paste / create / duplicate / group");
    // the same payload pasted twice
    let blob =
        selection_to_payload(doc.page(page).unwrap(), &ins, &PayloadOptions::default()).unwrap();
    for _ in 0..2 {
        doc.paste(page, payload_to_elements(&blob).unwrap(), None, None)
            .unwrap();
    }
    doc.duplicate_page(page).unwrap();
    assert_unique_doc(&doc, "paste twice / duplicate page");
    // payload of a selection with shared GUIDs (fresh identity) is unique
    let blob = selection_to_payload(
        doc.page(page).unwrap(),
        doc.page(page).unwrap().roots(),
        &PayloadOptions::default(),
    )
    .unwrap();
    let mut seen = HashSet::new();
    for e in payload_to_elements(&blob).unwrap() {
        for (g, _, _) in identities(e.node()) {
            assert!(seen.insert(g.unwrap()), "payload: shared guid");
        }
    }
}

#[test]
fn exports_heal_documents_with_shared_identities() {
    let (mut doc, page) = doc_with_page();
    let (ins, _) = doc.insert_elements(page, stamped(), None, None).unwrap();
    // simulate a document saved before the fix: all elements share one
    // GUID, id and name
    let g0 = doc
        .page(page)
        .unwrap()
        .element(ins[0])
        .unwrap()
        .guid()
        .unwrap();
    for &id in &ins {
        doc.edit_element(page, id, "old", |e| {
            e.set_guid(g0);
            e.set_element_id(1);
            e.set_identifier("GenElemInst_1");
            Ok(())
        })
        .unwrap();
    }
    let ex = doc
        .export_pages_as_new(&[page], &ExportOptions::default())
        .unwrap();
    let back = Document::from_native(&ex, schema()).unwrap();
    assert_unique_doc(&back, "export as new");
    let p = back.pages()[0].to_entry();
    let uid = p
        .at("Object/UniqueIdGenerator")
        .and_then(Node::as_i64)
        .unwrap();
    assert!(identities(&p).iter().all(|(_, i, _)| i.unwrap() <= uid));
    // payload (fresh identity) too
    let blob =
        selection_to_payload(doc.page(page).unwrap(), &ins, &PayloadOptions::default()).unwrap();
    let mut seen = HashSet::new();
    for e in payload_to_elements(&blob).unwrap() {
        for (g, _, _) in identities(e.node()) {
            assert!(seen.insert(g.unwrap()));
        }
    }
    // in place: the first element keeps its identity, later ones are split
    let src = std::fs::read(own_fixtures().join("ide_export_ValveRows.export")).unwrap();
    let mut d = Document::from_native(&src, schema()).unwrap();
    let pg = d.pages()[0].id();
    let all = d.pages()[0].all_ids();
    let first = d.pages()[0].element(all[0]).unwrap().guid().unwrap();
    d.edit_element(pg, all[1], "collide", |e| {
        e.set_guid(first);
        Ok(())
    })
    .unwrap();
    let out = d.to_native().unwrap();
    let back = Document::from_native(&out, schema()).unwrap();
    assert_unique_doc(&back, "to_native");
    assert_eq!(
        back.pages()[0]
            .element(back.pages()[0].all_ids()[0])
            .unwrap()
            .guid(),
        Some(first)
    );
}

/// The outer structure of an export: tags, container class, field names,
/// `IsRoot`, and the entry's field names.
fn outer_shape(xml: &XmlDocument) -> Vec<String> {
    let mut v = Vec::new();
    let Node::Element(ef) = &xml.root else {
        panic!("no ExportFile")
    };
    v.push(ef.tag.clone());
    let svs: Vec<_> = ef.child_elements().collect();
    v.push(format!("views={}", svs.len()));
    let c = &svs[0].children[0];
    v.push(format!("container={:?}", c.type_name()));
    v.push(format!(
        "container attrs={:?}",
        match c {
            Node::Object(o) => o
                .extra_attrs
                .iter()
                .map(|a| a.name.clone())
                .collect::<Vec<_>>(),
            _ => vec![],
        }
    ));
    for f in c.children() {
        v.push(format!(
            "field {:?} {:?} {:?}",
            f.name(),
            f.kind(),
            f.type_name()
        ));
    }
    let e = &c.field("EntryList").unwrap().children()[0];
    v.push(format!("entry {:?}", e.type_name()));
    v.push(format!(
        "IsRoot={:?}",
        e.field("IsRoot").and_then(Node::as_bool)
    ));
    for f in e.children() {
        v.push(format!("entry field {:?} {:?}", f.name(), f.kind()));
    }
    v
}

#[test]
fn export_matches_the_ide_shape_and_updates_in_place() {
    let ide_bytes = std::fs::read(own_fixtures().join("ide_export_ValveRows.export")).unwrap();
    let ide = XmlDocument::parse(&ide_bytes).unwrap();
    let (mut doc, page) = doc_with_page();
    doc.create_element(page, "Basis/Rechteck", Point::new(10, 10), None)
        .unwrap();
    let ours_bytes = doc
        .export_pages_as_new(&[page], &ExportOptions::default())
        .unwrap();
    let ours = XmlDocument::parse(&ours_bytes).unwrap();
    assert_eq!(outer_shape(&ours), outer_shape(&ide));
    // same first lines (GUIDs masked)
    let mask = |b: &[u8]| -> Vec<String> {
        String::from_utf8_lossy(b)
            .lines()
            .take(7)
            .map(|l| {
                let mut s = l.to_string();
                if let Some(i) = s.find("Guid=\"{") {
                    s.replace_range(i + 7..i + 43, "G");
                }
                s
            })
            .collect()
    };
    assert_eq!(mask(&ours_bytes), mask(&ide_bytes));
    assert_eq!(
        ours.root.children()[0].children()[0].type_name(),
        Some(EXPORT_CONTAINER)
    );
    // a CODESYS-written export round-trips byte-identically
    let d = Document::from_native(&ide_bytes, schema()).unwrap();
    assert_eq!(d.to_native().unwrap(), ide_bytes);
    // a page added to it goes into the same EntryList as a root entry
    let mut d = d;
    d.add_page("Added", (640, 480)).unwrap();
    let out = d.to_native().unwrap();
    let x = XmlDocument::parse(&out).unwrap();
    assert_eq!(outer_shape(&x)[..6], outer_shape(&ide)[..6]);
    let list = x.root.children()[0].children()[0]
        .field("EntryList")
        .unwrap();
    assert_eq!(list.children().len(), 2);
    assert!(
        list.children()
            .iter()
            .all(|e| e.field("IsRoot").and_then(Node::as_bool) == Some(true))
    );
    let back = Document::from_native(&out, schema()).unwrap();
    assert_eq!(back.pages().len(), 2);
    // the old per-object shape is rewritten in the IDE shape
    let legacy = Document::from_native(&native_export(), schema()).unwrap();
    let healed = legacy.to_native().unwrap();
    let hx = XmlDocument::parse(&healed).unwrap();
    assert_eq!(outer_shape(&hx)[..5], outer_shape(&ide)[..5]);
    let again = Document::from_native(&healed, schema()).unwrap();
    assert_eq!(again.pages().len(), 1);
    assert_eq!(again.to_native().unwrap(), healed);
}
