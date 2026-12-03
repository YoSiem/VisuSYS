//! Lossless round trips on the real fixtures.

mod common;

use common::*;
use visusys_archive::clipboard;
use visusys_model::clipboard::{
    PayloadOptions, elements_to_payload, payload_to_elements, selection_to_payload,
};
use visusys_model::jsontree::{node_from_json, node_to_json};
use visusys_model::{Document, Form, geometry};

#[test]
fn payload_elements_payload_is_byte_identical() {
    let all = payloads();
    assert_eq!(all.len(), 15);
    for (name, blob) in &all {
        let elems = payload_to_elements(blob).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(elems.iter().all(|e| e.form() == Form::Binary));
        // EditorGuid of the fixtures: CODESYS writes the owning object
        let editors = visusys_model::clipboard::payload_editor_guids(blob).unwrap();
        let out = if editors
            .iter()
            .zip(&elems)
            .all(|(g, e)| e.owner_guid() == Some(*g))
        {
            elements_to_payload(&elems, None, &PayloadOptions::keep_identity()).unwrap()
        } else {
            elements_to_payload(&elems, Some(editors[0]), &PayloadOptions::keep_identity()).unwrap()
        };
        assert_eq!(&out, blob, "{name}");
    }
}

#[test]
fn payload_json_payload_is_byte_identical() {
    for (name, blob) in payloads() {
        let elems = payload_to_elements(&blob).unwrap();
        let back: Vec<_> = elems
            .iter()
            .map(|e| {
                let j = node_to_json(e.node());
                let text = serde_json::to_string_pretty(&j).unwrap();
                let n = node_from_json(&serde_json::from_str(&text).unwrap()).unwrap();
                visusys_model::Element::from_node(n).unwrap()
            })
            .collect();
        assert_eq!(back, elems, "{name}");
        let a = elements_to_payload(&elems, None, &PayloadOptions::keep_identity()).unwrap();
        let b = elements_to_payload(&back, None, &PayloadOptions::keep_identity()).unwrap();
        assert_eq!(a, b, "{name}");
    }
}

#[test]
fn native_xml_roundtrip_is_byte_identical() {
    // a CODESYS project-view file: byte-identical
    let bytes = native_page_xml();
    let doc = Document::from_native(&bytes, schema()).unwrap();
    assert_eq!(doc.pages().len(), 1);
    assert_eq!(doc.to_native().unwrap(), bytes);
    // the hand-written `.export` fixture has a text without `_pstTextId`
    // (CODESYS never writes that and drops such an element on paste): the
    // writer heals exactly that member, then round-trips byte-identically
    let bytes = native_export();
    let doc = Document::from_native(&bytes, schema()).unwrap();
    let healed = doc.to_native().unwrap();
    let after = Document::from_native(&healed, schema()).unwrap();
    let (e0, e1) = (
        doc.pages()[0].element(doc.pages()[0].roots()[0]).unwrap(),
        after.pages()[0]
            .element(after.pages()[0].roots()[0])
            .unwrap(),
    );
    let (m, fields) = diff(e0, e1);
    assert!(fields.is_empty());
    assert_eq!(m, vec![visusys_model::ids::TEXT_ID]);
    assert_eq!(e1.member_str(visusys_model::ids::TEXT_ID), Some(""));
    let again = Document::from_native(&healed, schema()).unwrap();
    assert_eq!(again.to_native().unwrap(), healed);
    let doc = Document::from_native(&native_page_xml(), schema()).unwrap();
    let p = &doc.pages()[0];
    assert_eq!(p.name(), "VisuMain");
    assert_eq!(p.size(), Some((800, 480)));
    assert!(p.len() >= 10);
}

#[test]
fn native_json_native_is_byte_identical() {
    let bytes = native_page_xml();
    let doc = Document::from_native(&bytes, schema()).unwrap();
    let json = doc.to_project_json().unwrap();
    let back = Document::from_project_json(&json, schema()).unwrap();
    assert_eq!(back.to_project_json().unwrap(), json);
    assert_eq!(back.to_native().unwrap(), bytes);
}

#[test]
fn page_to_payload_keeps_elements_and_coordinates() {
    let doc = Document::from_native(&native_page_xml(), schema()).unwrap();
    let page = &doc.pages()[0];
    let ids = page.roots().to_vec();
    let blob = selection_to_payload(page, &ids, &PayloadOptions::keep_identity()).unwrap();
    let back = payload_to_elements(&blob).unwrap();
    assert_eq!(back.len(), ids.len());
    for (e, &id) in back.iter().zip(&ids) {
        let orig = page.extract(id).unwrap().to_form(Form::Binary).unwrap();
        assert_eq!(e.node(), orig.node());
    }
    // fresh identity: GUIDs change, geometry does not
    let blob2 = selection_to_payload(page, &ids, &PayloadOptions::default()).unwrap();
    let fresh = payload_to_elements(&blob2).unwrap();
    for (a, b) in fresh.iter().zip(&back) {
        assert_ne!(a.guid(), b.guid());
        assert_eq!(geometry::frame(a), geometry::frame(b));
    }
    // CODESYS clipboard structure
    let roots = clipboard::decode_clipboard(&blob2).unwrap();
    assert!(
        roots
            .iter()
            .all(|r| r.type_name() == Some(clipboard::ROOT_TYPE))
    );
}

#[test]
fn paste_then_copy_preserves_geometry_and_payload_shape() {
    let (mut doc, page) = doc_with_page();
    for (name, blob) in payloads() {
        if name.starts_with("f_") {
            continue;
        }
        let elems = payload_to_elements(&blob).unwrap();
        let frames: Vec<_> = elems.iter().map(geometry::frame).collect();
        let (ids, rep) = doc.paste(page, elems.clone(), None, None).unwrap();
        assert!(!rep.dirty.is_empty());
        let p = doc.page(page).unwrap();
        for (&id, f) in ids.iter().zip(&frames) {
            assert_eq!(geometry::frame(p.element(id).unwrap()), *f, "{name}");
        }
        let out = selection_to_payload(p, &ids, &PayloadOptions::default()).unwrap();
        let back = payload_to_elements(&out).unwrap();
        assert_eq!(back.len(), elems.len());
        for (a, b) in back.iter().zip(&elems) {
            // only identity fields differ
            let (m, fields) = diff(a, b);
            assert!(m.is_empty(), "{name}: members {m:?}");
            for f in &fields {
                assert!(
                    [
                        "VisualElementIdentifier",
                        "VisualElementIdentification",
                        "VisualElementOwningObjectGuid",
                        "VisualElementId",
                        "Elements",
                    ]
                    .contains(&f.as_str()),
                    "{name}: field {f}"
                );
            }
        }
    }
    // identities unique on the page
    let p = doc.page(page).unwrap();
    let mut idents = p.identifiers();
    let n = idents.len();
    idents.sort();
    idents.dedup();
    assert_eq!(idents.len(), n);
}

#[test]
fn nested_group_payload_and_absolute_geometry() {
    let blob = std::fs::read(own_fixtures().join("nested_group.bin")).unwrap();
    let elems = payload_to_elements(&blob).unwrap();
    let (mut doc, page) = doc_with_page();
    let (ids, _) = doc.paste(page, elems, None, None).unwrap();
    let p = doc.page(page).unwrap();
    let outer = ids[0];
    assert_eq!(p.absolute_frame(outer).unwrap().x, 20);
    // inner group (220,0) with children (0,0)/(0,80): absolute (240,20)/(240,100)
    let inner = *p
        .children(outer)
        .iter()
        .find(|&&c| p.element(c).unwrap().is_group())
        .unwrap();
    let kids = p.children(inner);
    assert_eq!(p.absolute_frame(kids[0]).unwrap().x, 240);
    assert_eq!(p.absolute_frame(kids[0]).unwrap().y, 20);
    assert_eq!(p.absolute_frame(kids[1]).unwrap().y, 100);
    let out = selection_to_payload(p, &[outer], &PayloadOptions::keep_identity()).unwrap();
    let back = payload_to_elements(&out).unwrap();
    assert_eq!(back[0].children().len(), 2);
}
