//! Static texts carry their GlobalTextList id member. CODESYS 3.5.22.30
//! silently drops a pasted element whose text is non-empty but lacks
//! `_pstTextId` (823443203) — verified live (research 07, Run 2).

mod common;

use common::*;
use visusys_model::clipboard::{
    PayloadOptions, elements_to_payload, payload_to_elements, selection_to_payload,
};
use visusys_model::ids;
use visusys_model::{Document, Element, PageId, Point, PropValue, TemplateStore, props};

fn payload_element(doc: &Document, page: PageId, id: visusys_model::ElemId) -> Element {
    let blob =
        selection_to_payload(doc.page(page).unwrap(), &[id], &PayloadOptions::default()).unwrap();
    payload_to_elements(&blob).unwrap().remove(0)
}

/// The text-id member exactly as the IDE writes it for a freshly inserted
/// element with a text (the `Beschriftung` capture: string `''`).
fn captured_text_id() -> visusys_archive::Node {
    let t = TemplateStore::builtin()
        .get("Allgemeine_Steuerelemente/Beschriftung")
        .unwrap()
        .element()
        .unwrap();
    assert_eq!(t.member_str(ids::TEXT), Some("Beschriftung"));
    t.member(ids::TEXT_ID).unwrap().clone()
}

#[test]
fn rectangle_button_label_with_text_carry_the_text_id() {
    let want = captured_text_id();
    let (mut doc, page) = doc_with_page();
    for key in [
        "Basis/Rechteck",
        "Allgemeine_Steuerelemente/Schaltflaeche",
        "Allgemeine_Steuerelemente/Beschriftung",
    ] {
        let (id, _) = doc
            .create_element(page, key, Point::new(100, 40), None)
            .unwrap();
        doc.set_property(page, &[id], ids::TEXT, PropValue::Text("VisuSYS".into()))
            .unwrap();
        let e = payload_element(&doc, page, id);
        assert_eq!(e.member_str(ids::TEXT), Some("VisuSYS"), "{key}");
        assert_eq!(e.member(ids::TEXT_ID), Some(&want), "{key}");
        // cleared text: no id, as in every CODESYS file
        doc.set_property(page, &[id], ids::TEXT, PropValue::Text(String::new()))
            .unwrap();
        let e = payload_element(&doc, page, id);
        assert!(!e.has_member(ids::TEXT_ID), "{key}");
    }
}

#[test]
fn every_template_with_a_text_gets_text_and_tooltip_ids() {
    let repo = &schema().repository;
    let (mut doc, page) = doc_with_page();
    let mut n_text = 0;
    let mut n_tip = 0;
    for t in TemplateStore::builtin()
        .entries()
        .iter()
        .filter(|e| e.record.toolbox)
    {
        let ty = repo.element(&t.record.type_name).unwrap();
        let (id, _) = doc
            .create_element(page, &t.record.key, Point::new(0, 0), None)
            .unwrap();
        for (text, tid, counter) in [
            (ids::TEXT, ids::TEXT_ID, &mut n_text),
            (ids::TOOLTIP, ids::TOOLTIP_ID, &mut n_tip),
        ] {
            if ty.member_by_id(text).is_none() {
                continue;
            }
            doc.set_property(page, &[id], text, PropValue::Text("abc".into()))
                .unwrap_or_else(|e| panic!("{}: {e}", t.record.key));
            let e = payload_element(&doc, page, id);
            assert_eq!(e.member_str(tid), Some(""), "{} {text}", t.record.key);
            doc.set_property(page, &[id], text, PropValue::Text(String::new()))
                .unwrap();
            let e = payload_element(&doc, page, id);
            assert!(!e.has_member(tid), "{} {text}", t.record.key);
            *counter += 1;
        }
    }
    assert!(n_text >= 20 && n_tip >= 20, "{n_text} {n_tip}");
}

#[test]
fn payloads_and_exports_heal_old_elements() {
    // an element with a text but no id (as VisuSYS wrote before the fix)
    let blob = payloads()
        .into_iter()
        .find(|(n, _)| n == "a_rect")
        .unwrap()
        .1;
    let mut e = payload_to_elements(&blob).unwrap().remove(0);
    let form = e.form();
    let mut v = e.member(ids::TEXT).unwrap().clone();
    v.set_str("VisuSYS").unwrap();
    e.set_member(ids::TEXT, v);
    e.remove_member(ids::TEXT_ID);
    assert_eq!(e.form(), form);
    let out = elements_to_payload(&[e.clone()], None, &PayloadOptions::keep_identity()).unwrap();
    let back = payload_to_elements(&out).unwrap().remove(0);
    assert_eq!(back.member_str(ids::TEXT_ID), Some(""));
    // existing ids are never rewritten: CODESYS payloads stay byte-identical
    let b = payloads()
        .into_iter()
        .find(|(n, _)| n == "b_rect_text_vars")
        .unwrap()
        .1;
    let elems = payload_to_elements(&b).unwrap();
    assert_eq!(elems[0].member_str(ids::TEXT_ID), Some("2"));
    assert_eq!(
        elements_to_payload(&elems, None, &PayloadOptions::keep_identity()).unwrap(),
        b
    );
    // in a document: a group child with text but no id is healed on export
    let (mut doc, page) = doc_with_page();
    let (ids_, _) = doc.paste(page, vec![e], None, None).unwrap();
    doc.edit_element(page, ids_[0], "raw", |x| {
        x.remove_member(ids::TEXT_ID);
        Ok(())
    })
    .unwrap();
    let (g, _) = doc.group(page, &ids_).unwrap();
    let ex = doc
        .export_pages_as_new(&[page], &Default::default())
        .unwrap();
    let back = Document::from_native(&ex, schema()).unwrap();
    let p = &back.pages()[0];
    let child = p.children(p.roots()[0])[0];
    assert_eq!(p.element(child).unwrap().member_str(ids::TEXT_ID), Some(""));
    let gp =
        selection_to_payload(doc.page(page).unwrap(), &[g], &PayloadOptions::default()).unwrap();
    let ge = payload_to_elements(&gp).unwrap().remove(0);
    assert_eq!(ge.children()[0].member_str(ids::TEXT_ID), Some(""));
}

#[test]
fn structure_texts_have_their_sibling_ids() {
    let repo = &schema().repository;
    // tab titles: Tabs.Tabs.[k].pstTabTitle ↔ Tabs.Tabs.[k].sTextId
    let title = visusys_schema::property_id("Tabs.Tabs.[0].pstTabTitle");
    assert_eq!(
        props::text_id_sibling(repo, "VisuFbTabControl", title),
        Some(visusys_schema::property_id("Tabs.Tabs.[0].sTextId"))
    );
    assert_eq!(
        props::text_id_sibling(repo, "VisuFbElemSimple", ids::TEXT),
        None
    );
    let (mut doc, page) = doc_with_page();
    let (t, _) = doc
        .create_element(
            page,
            "Allgemeine_Steuerelemente/Registerkarten",
            Point::new(0, 0),
            None,
        )
        .unwrap();
    doc.set_property(page, &[t], title, PropValue::Text("Start".into()))
        .unwrap();
    let e = doc.page(page).unwrap().element(t).unwrap();
    assert_eq!(
        e.member_str(visusys_schema::property_id("Tabs.Tabs.[0].sTextId")),
        Some("")
    );
}
