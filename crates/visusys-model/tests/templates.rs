//! Template store, factory, panel model, native export of new pages.

mod common;

use common::*;
use visusys_archive::Node;
use visusys_archive::xml::XmlDocument;
use visusys_model::clipboard::{PayloadOptions, payload_to_elements, selection_to_payload};
use visusys_model::native::{ExportOptions, find_visu_entries};
use visusys_model::panel::{EditorKind, PanelModel, RowValue};
use visusys_model::{
    ColorValue, Document, Gradient, Point, PropValue, TemplateStore, access, geometry,
};

#[test]
fn store_has_all_standard_toolbox_entries() {
    let s = TemplateStore::builtin();
    let toolbox: usize = s.toolbox().iter().map(|(_, v)| v.len()).sum();
    assert_eq!(toolbox, 59);
    assert_eq!(s.toolbox().len(), 7);
    assert!(s.find("VisuFbGroup", None).is_some());
    let simple: Vec<_> = s
        .entries()
        .iter()
        .filter(|e| e.record.type_name == "VisuFbElemSimple")
        .map(|e| e.icon_key())
        .collect();
    assert_eq!(simple.len(), 3);
    assert!(simple.contains(&"VisuFbElemSimple/VISU_ST_CIRCLE".to_string()));
    let repo = &schema().repository;
    let e = s.get("Basis/Abgerundetes_Rechteck").unwrap();
    assert_eq!(e.display_name(repo, "en"), "Rounded rectangle");
    assert_eq!(e.display_name(repo, "de"), "Abgerundetes Rechteck");
    assert_eq!((e.record.width, e.record.height), (150, 30));
    assert_eq!(s.observed_type(visusys_model::ids::X), Some("int"));
}

fn legal_value(kind: &EditorKind, cur: &RowValue) -> Option<PropValue> {
    let cur = match cur {
        RowValue::Value(v) => v.clone(),
        _ => PropValue::Unset,
    };
    Some(match kind {
        EditorKind::Number(w) => {
            let (lo, hi) = w.range();
            let v = cur.as_i64().unwrap_or(0);
            let n = if v < hi { v + 1 } else { lo.max(v - 1) };
            PropValue::Int {
                value: n,
                width: *w,
            }
        }
        EditorKind::Bool => PropValue::Bool(!matches!(cur, PropValue::Bool(true))),
        EditorKind::Enum { values, .. } => {
            let c = cur.as_str().unwrap_or("");
            PropValue::Enum(
                values
                    .iter()
                    .find(|v| *v != c)
                    .unwrap_or(&values[0])
                    .clone(),
            )
        }
        EditorKind::Color => PropValue::Color(ColorValue::Argb(0xFF11_2233)),
        EditorKind::Text => PropValue::Text("VisuSYS".into()),
        EditorKind::Expression { .. } => PropValue::Expression("GVL.x".into()),
        EditorKind::ImageId => PropValue::Text("Pool.Image".into()),
        EditorKind::Font => match cur {
            PropValue::Font(mut f) => {
                f.size += 2;
                PropValue::Font(f)
            }
            _ => return None,
        },
        EditorKind::Gradient => PropValue::Gradient(Gradient {
            kind: 1,
            ..Gradient::default()
        }),
        EditorKind::Points => match cur {
            PropValue::Points(p) => {
                PropValue::Points(p.iter().map(|q| Point::new(q.x + 1, q.y)).collect())
            }
            _ => return None,
        },
        EditorKind::Float => PropValue::Float(1.5),
        EditorKind::Group | EditorKind::Raw => return None,
    })
}

fn same(a: &PropValue, b: &PropValue) -> bool {
    match (a, b) {
        (PropValue::Int { value: x, .. }, PropValue::Int { value: y, .. }) => x == y,
        (
            PropValue::Text(x) | PropValue::Expression(x) | PropValue::Enum(x),
            PropValue::Text(y) | PropValue::Expression(y) | PropValue::Enum(y),
        ) => x == y,
        (PropValue::Float(x), PropValue::Float(y)) => (x - y).abs() < 1e-6,
        _ => a == b,
    }
}

#[test]
fn every_template_instantiates_encodes_and_has_a_working_panel() {
    let (mut doc, page) = doc_with_page();
    doc.set_history_limit(1_000_000);
    let s = TemplateStore::builtin();
    let mut rows_checked = 0;
    for t in s.entries().iter().filter(|e| e.record.toolbox) {
        let key = &t.record.key;
        let (id, _) = doc
            .create_element(page, key, Point::new(40, 50), None)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
        let p = doc.page(page).unwrap();
        let e = p.element(id).unwrap();
        assert_eq!(geometry::frame(e).x, 40, "{key}");
        assert_eq!(geometry::frame(e).y, 50, "{key}");
        assert_eq!(
            access::toolbox_identity(e).template_key.as_deref(),
            Some(key.as_str()),
            "{key}"
        );
        let blob = selection_to_payload(p, &[id], &PayloadOptions::default()).unwrap();
        let back = payload_to_elements(&blob).unwrap();
        assert_eq!(back[0].type_name(), t.record.type_name, "{key}");
        let panel = PanelModel::build(&doc, page, &[id], "en").unwrap();
        assert!(!panel.rows.is_empty(), "{key}: empty panel");
        let rows: Vec<_> = panel
            .all_rows()
            .into_iter()
            .map(|r| (r.id, r.editor.clone(), r.value.clone()))
            .collect();
        for (rid, editor, value) in rows {
            let Some(v) = legal_value(&editor, &value) else {
                continue;
            };
            let panel = PanelModel::build(&doc, page, &[id], "en").unwrap();
            panel
                .set(&mut doc, rid, v.clone())
                .unwrap_or_else(|e| panic!("{key} row {rid} {editor:?}: {e}"));
            let got = doc.property(page, id, rid).unwrap();
            assert!(same(&got, &v), "{key} row {rid}: set {v:?} got {got:?}");
            rows_checked += 1;
        }
    }
    assert!(rows_checked > 1000, "{rows_checked}");
    // everything is undoable
    while doc.can_undo() {
        doc.undo().unwrap();
    }
    assert!(doc.page(page).unwrap().is_empty());
}

#[test]
fn multi_selection_panel_is_union_with_presence() {
    let (mut doc, page) = doc_with_page();
    let (a, _) = doc
        .create_element(page, "Basis/Rechteck", Point::new(0, 0), None)
        .unwrap();
    let (b, _) = doc
        .create_element(page, "Basis/Linie", Point::new(0, 50), None)
        .unwrap();
    let panel = PanelModel::build(&doc, page, &[a, b], "en").unwrap();
    let fill = panel.find(visusys_model::ids::FILL_COLOR).unwrap();
    assert_eq!(fill.present_in, vec![a]);
    assert!(!fill.common);
    let line_w = panel.find(visusys_model::ids::LINE_ELEMENT_WIDTH).unwrap();
    assert_eq!(line_w.present_in, vec![b]);
    let common = panel.common_only();
    assert!(common.iter().all(|r| r.common));
    assert!(panel.rows.len() > common.len());
    // the setter only touches elements having the member
    panel
        .set(
            &mut doc,
            visusys_model::ids::FILL_COLOR,
            PropValue::Color(ColorValue::Argb(1)),
        )
        .unwrap();
    let p = doc.page(page).unwrap();
    assert!(
        !p.element(b)
            .unwrap()
            .has_member(visusys_model::ids::FILL_COLOR)
            || p.element(b).unwrap().member(visusys_model::ids::FILL_COLOR)
                != p.element(a).unwrap().member(visusys_model::ids::FILL_COLOR)
    );
    // mixed values
    doc.set_property(
        page,
        &[a],
        visusys_model::ids::TEXT,
        PropValue::Text("A".into()),
    )
    .unwrap();
    doc.set_property(
        page,
        &[b],
        visusys_model::ids::TEXT,
        PropValue::Text("B".into()),
    )
    .unwrap();
    let panel = PanelModel::build(&doc, page, &[a, b], "en").unwrap();
    assert_eq!(
        panel.find(visusys_model::ids::TEXT).unwrap().value,
        RowValue::Mixed
    );
}

#[test]
fn export_new_page_is_importable_shape() {
    let (mut doc, page) = doc_with_page();
    for (k, key) in [
        "Basis/Rechteck",
        "Allgemeine_Steuerelemente/Schaltflaeche",
        "Basis/Polygon",
    ]
    .iter()
    .enumerate()
    {
        doc.create_element(page, key, Point::new(10, 10 + 60 * k as i32), None)
            .unwrap();
    }
    let p = doc.page(page).unwrap();
    let old_guid = p.guid();
    let bytes = doc
        .export_pages_as_new(
            &[page],
            &ExportOptions {
                seed: Some(7),
                ..ExportOptions::default()
            },
        )
        .unwrap();
    let xml = XmlDocument::parse(&bytes).unwrap();
    assert_eq!(xml.to_bytes(), bytes);
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("<ExportFile>"));
    assert!(text.contains("\r\n"));
    assert!(!text.contains(&old_guid.to_string()));
    let entries = find_visu_entries(&xml.root);
    assert_eq!(entries.len(), 1);
    // reload: one page with three elements, owner = the new GUID
    let back = Document::from_native(&bytes, schema()).unwrap();
    let bp = &back.pages()[0];
    assert_eq!(bp.len(), 3);
    assert_eq!(bp.name(), "Test");
    let g = bp.guid();
    let mut ids_seen = std::collections::HashSet::new();
    for id in bp.all_ids() {
        let e = bp.element(id).unwrap();
        assert_eq!(e.owner_guid(), Some(g));
        assert!(ids_seen.insert(e.element_id().unwrap()));
        assert!(e.element_id().unwrap() <= bp.unique_id_generator());
        assert!(e.identifier_number().unwrap() <= bp.last_used_identifier());
    }
    // IDE shape: one StructuredView with its own GUID, the export container
    // and the object as a root entry (see tests/identity_export.rs)
    let sv = match &xml.root {
        Node::Element(e) => e.child("StructuredView").unwrap().clone(),
        _ => panic!(),
    };
    assert_ne!(sv.attr("Guid").unwrap(), g.to_braced());
    assert_eq!(
        sv.children[0].type_name(),
        Some(visusys_model::native::EXPORT_CONTAINER)
    );
}

#[test]
fn edit_export_in_place_changes_only_that_page() {
    // the hand-written fixture lacks the text id CODESYS always writes; the
    // first write heals it (see roundtrip.rs) — start from the healed file
    let bytes = Document::from_native(&native_export(), schema())
        .unwrap()
        .to_native()
        .unwrap();
    let mut doc = Document::from_native(&bytes, schema()).unwrap();
    let page = doc.pages()[0].id();
    let id = doc.pages()[0].roots()[0];
    doc.move_by(page, &[id], 5, 0).unwrap();
    let out = doc.to_native().unwrap();
    assert_ne!(out, bytes);
    let a = String::from_utf8(bytes.clone()).unwrap();
    let before = Document::from_native(&bytes, schema()).unwrap();
    let after = Document::from_native(&out, schema()).unwrap();
    let e0 = before.pages()[0]
        .element(before.pages()[0].roots()[0])
        .unwrap();
    let e1 = after.pages()[0]
        .element(after.pages()[0].roots()[0])
        .unwrap();
    let (m, fields) = diff(e0, e1);
    assert!(fields.is_empty(), "{fields:?}");
    // X moved; the centre is written (the fixture element had none)
    assert!(
        m.iter().all(|i| [
            visusys_model::ids::X,
            visusys_model::ids::CENTER_X,
            visusys_model::ids::CENTER_Y
        ]
        .contains(i)),
        "{m:?}"
    );
    // the text outside the edited element is untouched
    let head = a.find("VisualElemMemberList").unwrap();
    assert_eq!(&a[..head], &String::from_utf8(out.clone()).unwrap()[..head]);
    doc.undo().unwrap();
    assert_eq!(doc.to_native().unwrap(), a.as_bytes());
    // a new page is appended as a new StructuredView
    doc.add_page("Added", (640, 480)).unwrap();
    let out = doc.to_native().unwrap();
    let back = Document::from_native(&out, schema()).unwrap();
    assert_eq!(back.pages().len(), 2);
}
