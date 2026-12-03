//! Every generator and duplicate operation yields elements with unique
//! identities (GUID, id, name) in the document, in `.export` output and in
//! clipboard payloads. CODESYS 3.5.22.30 rejects pages with shared element
//! GUIDs (C0000 "nicht eindeutige IDs", C0087 GETSTATICSIZE; research 07
//! Run 4).

mod common;

use std::collections::HashSet;

use common::*;
use visusys_edit::duplicate::{self, ArraySpec};
use visusys_edit::generate::faceplate::Look;
use visusys_edit::generate::{self, *};
use visusys_model::clipboard::{PayloadOptions, payload_to_elements, selection_to_payload};
use visusys_model::geometry::Rect;
use visusys_model::ids::class;
use visusys_model::native::ExportOptions;
use visusys_model::visusys_archive::{Guid, Node};
use visusys_model::{Document, Point};

fn check_entry(entry: &Node, what: &str) {
    let page = entry.at("MetaObject/Guid").and_then(Node::as_guid);
    let (mut g, mut i, mut n) = (HashSet::new(), HashSet::new(), HashSet::new());
    entry.walk(&mut |x| {
        if x.type_name() == Some(class::ELEMENT) {
            let guid = x
                .field("VisualElementIdentification")
                .and_then(Node::as_guid)
                .unwrap();
            assert!(!guid.is_nil() && Some(guid) != page, "{what}: bad guid");
            assert!(g.insert(guid), "{what}: shared guid {guid}");
            assert!(
                i.insert(x.field("VisualElementId").and_then(Node::as_i64).unwrap()),
                "{what}: shared id"
            );
            assert!(
                n.insert(
                    x.field("VisualElementIdentifier")
                        .and_then(Node::as_str)
                        .unwrap()
                        .to_string()
                ),
                "{what}: shared name"
            );
        }
    });
}

/// Document, `.export` and payload are all free of shared identities.
fn check(doc: &Document, what: &str) {
    for p in doc.pages() {
        check_entry(&p.to_entry(), &format!("{what} doc {}", p.name()));
    }
    let ids: Vec<_> = doc.pages().iter().map(|p| p.id()).collect();
    let ex = doc
        .export_pages_as_new(&ids, &ExportOptions::default())
        .unwrap();
    let back = Document::from_native(&ex, schema()).unwrap();
    for p in back.pages() {
        check_entry(&p.to_entry(), &format!("{what} export {}", p.name()));
    }
    for p in doc.pages() {
        if p.roots().is_empty() {
            continue;
        }
        let blob = selection_to_payload(p, p.roots(), &PayloadOptions::default()).unwrap();
        let mut seen: HashSet<Guid> = HashSet::new();
        for e in payload_to_elements(&blob).unwrap() {
            e.node().walk(&mut |x| {
                if x.type_name() == Some(class::ELEMENT) {
                    let g = x
                        .field("VisualElementIdentification")
                        .and_then(Node::as_guid)
                        .unwrap();
                    assert!(seen.insert(g), "{what} payload: shared guid");
                }
            });
        }
    }
}

#[test]
fn generators_produce_unique_identities() {
    let sym = symbols();
    // value row + array grid
    let (mut d, p) = doc();
    let row = ValueRow {
        label: "Temperature".into(),
        expression: "GVL.rTemp".into(),
        unit: "°C".into(),
        input: ValueInput::Numpad {
            min: "0".into(),
            max: "100".into(),
        },
        origin: Point::new(20, 20),
        ..Default::default()
    };
    value_row(&d, p, &row).unwrap().apply(&mut d).unwrap();
    value_row(
        &d,
        p,
        &ValueRow {
            origin: Point::new(20, 60),
            ..row
        },
    )
    .unwrap()
    .apply(&mut d)
    .unwrap();
    let grid = ArrayGrid {
        array: "GVL.aPumps".into(),
        first: 1,
        last: 3,
        columns: vec![GridColumn {
            header: "Speed".into(),
            member: "rSpeed".into(),
            format: "%.0f".into(),
            width: 80,
            input: ValueInput::None,
        }],
        origin: Point::new(0, 200),
        row_height: 24,
        gap: 2,
        header: true,
        index_width: 30,
    };
    array_grid(&d, p, &grid).unwrap().apply(&mut d).unwrap();
    check(&d, "rows+grid");

    // composite button, button bar, navigation bar
    let (mut d, p) = doc();
    d.add_page("Settings", (800, 600)).unwrap();
    let b = CompositeButton::preset(
        ButtonPreset::Primary,
        "Start",
        Rect::new(100, 100, 140, 44),
        ButtonAction::Tap("GVL.xRun".into()),
    );
    composite_button(&d, p, &b).unwrap().apply(&mut d).unwrap();
    let items = vec![
        ("Auto".to_string(), ButtonAction::Toggle("GVL.xRun".into())),
        (
            "Settings".to_string(),
            ButtonAction::OpenDialog("Settings".into()),
        ),
    ];
    button_bar(
        &d,
        p,
        &items,
        &BarLayout::default(),
        ButtonPreset::Secondary,
    )
    .unwrap()
    .apply(&mut d)
    .unwrap();
    navigation_bar(
        &d,
        p,
        &BarLayout {
            origin: Point::new(0, 400),
            ..Default::default()
        },
    )
    .unwrap()
    .apply(&mut d)
    .unwrap();
    check(&d, "buttons/bars");

    // faceplate on a page, faceplate as frame visu + host frames
    let (mut d, p) = doc();
    let fp = generate::faceplate(
        &d,
        Some(p),
        &sym,
        &FaceplateSpec {
            instance: "PLC_PRG.fbPump1".into(),
            title: Some("Pump 1".into()),
            columns: 2,
            look: Look::Clean,
            ..Default::default()
        },
    )
    .unwrap();
    fp.plan.apply(&mut d).unwrap();
    let fpf = generate::faceplate(
        &d,
        None,
        &sym,
        &FaceplateSpec {
            type_name: Some("ST_Pump".into()),
            frame: Some(FrameOptions {
                visu_name: "Pump_Faceplate".into(),
                parameter: "stPump".into(),
            }),
            origin: Point::new(8, 8),
            ..Default::default()
        },
    )
    .unwrap();
    fpf.plan.apply(&mut d).unwrap();
    let instances: Vec<String> = (1..=3).map(|k| format!("GVL.aPumps[{k}]")).collect();
    frames_for_instances(&d, p, "Pump_Faceplate", &instances, &FrameLayout::default())
        .unwrap()
        .apply(&mut d)
        .unwrap();
    check(&d, "faceplates/frames");

    // duplicate and array duplicate
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 10, 10, 50, 20);
    duplicate::duplicate_offset(&d, p, &[a], 10, 10)
        .unwrap()
        .apply(&mut d)
        .unwrap();
    let spec = ArraySpec {
        rows: 3,
        cols: 4,
        ..Default::default()
    };
    let (plan, _) = duplicate::array_duplicate(&d, p, &[a], &spec, None).unwrap();
    plan.apply(&mut d).unwrap();
    check(&d, "duplicates");
}
