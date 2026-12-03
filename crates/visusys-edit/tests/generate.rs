mod common;

use common::*;
use visusys_edit::generate::faceplate::{Look, label_and_unit};
use visusys_edit::generate::{self, *};
use visusys_model::clipboard::{self, PayloadOptions};
use visusys_model::geometry::Rect;
use visusys_model::{Point, UsageType};

#[test]
fn label_and_unit_parsing() {
    assert_eq!(
        label_and_unit("Supply temperature [°C]"),
        ("Supply temperature".into(), Some("°C".into()))
    );
    assert_eq!(
        label_and_unit("Valve position (%)"),
        ("Valve position".into(), Some("%".into()))
    );
    assert_eq!(
        label_and_unit("Mode (see manual page 3)"),
        ("Mode (see manual page 3)".into(), None)
    );
    assert_eq!(label_and_unit("  "), (String::new(), None));
}

#[test]
fn faceplate_from_fb_instance_roundtrips_through_the_clipboard() {
    let (mut d, p) = doc();
    let sym = symbols();
    let spec = FaceplateSpec {
        instance: "PLC_PRG.fbPump1".into(),
        title: Some("Pump 1".into()),
        columns: 2,
        look: Look::Clean,
        ..Default::default()
    };
    let fp = generate::faceplate(&d, Some(p), &sym, &spec).unwrap();
    let table: Vec<String> = fp
        .fields
        .iter()
        .map(|f| {
            format!(
                "{} | {} | {:?} | {} | {:?} | writable={} | {}",
                f.member, f.label, f.unit, f.type_name, f.kind, f.writable, f.format
            )
        })
        .collect();
    insta::assert_snapshot!("faceplate_fields", table.join("\n"));
    insta::assert_snapshot!("faceplate_elements", summarize(&d, &fp.elements));
    let applied = fp.plan.apply(&mut d).unwrap();
    assert_eq!(applied.inserted.len(), fp.elements.len());
    // copy → paste payload → elements: identical summaries
    let payload = clipboard::selection_to_payload(
        d.page(p).unwrap(),
        &applied.inserted,
        &PayloadOptions::default(),
    )
    .unwrap();
    let back = clipboard::payload_to_elements(&payload).unwrap();
    assert_eq!(summarize(&d, &back), summarize(&d, &fp.elements));
    // the generated page passes the basic lint rules
    let cx = visusys_edit::lint::LintContext {
        doc: &d,
        symbols: Some(&sym),
        measurer: None,
        document_is_complete: false,
    };
    let r = visusys_edit::lint::run(&cx, &Default::default());
    let serious: Vec<_> = r
        .findings
        .iter()
        .filter(|f| f.level >= visusys_edit::lint::Level::Warning)
        .map(|f| format!("{} {}", f.rule, f.message))
        .collect();
    assert!(serious.is_empty(), "{serious:#?}");
}

#[test]
fn faceplate_as_frame_visualization() {
    let (mut d, _) = doc();
    let sym = symbols();
    let spec = FaceplateSpec {
        type_name: Some("ST_Pump".into()),
        frame: Some(FrameOptions {
            visu_name: "Pump_Faceplate".into(),
            parameter: "stPump".into(),
        }),
        origin: Point::new(8, 8),
        ..Default::default()
    };
    let fp = generate::faceplate(&d, None, &sym, &spec).unwrap();
    assert_eq!(
        fp.interface.as_deref(),
        Some("VAR_IN_OUT\n\tstPump : ST_Pump;\nEND_VAR\n")
    );
    assert!(fp.fields.iter().all(|f| f.path.starts_with("stPump.")));
    let applied = fp.plan.apply(&mut d).unwrap();
    let page = d.page(applied.pages[0]).unwrap();
    assert_eq!(page.name(), "Pump_Faceplate");
    assert_eq!(
        page.interface(),
        "VAR_IN_OUT\n\tstPump : ST_Pump;\nEND_VAR\n"
    );
    assert_eq!(page.usage_type(), UsageType::Visualization);
    assert_eq!(page.roots().len(), fp.elements.len());
    let (w, h) = page.size().unwrap();
    assert!(w >= fp.bounds.x + fp.bounds.w && h >= fp.bounds.y + fp.bounds.h);
    // one undo step removes page and elements
    d.undo().unwrap();
    assert!(d.page_by_name("Pump_Faceplate").is_none());
    // errors
    assert!(generate::faceplate(&d, None, &sym, &FaceplateSpec::default()).is_err());
    let bad = FaceplateSpec {
        instance: "GVL.rTemp".into(),
        ..Default::default()
    };
    assert!(generate::faceplate(&d, Some(d.pages()[0].id()), &sym, &bad).is_err());
}

#[test]
fn composite_button_and_bars() {
    let (mut d, p) = doc();
    let mut b = CompositeButton::preset(
        ButtonPreset::Primary,
        "Start",
        Rect::new(100, 100, 140, 44),
        ButtonAction::Tap("GVL.xRun".into()),
    );
    b.icon = Some("Icons.Play".into());
    b.disabled_expr = Some("NOT GVL.xRun".into());
    let g = composite_button_element(d.repo(), &b).unwrap();
    insta::assert_snapshot!("composite_button", summarize(&d, std::slice::from_ref(&g)));
    let plan = composite_button(&d, p, &b).unwrap();
    let applied = plan.apply(&mut d).unwrap();
    let page = d.page(p).unwrap();
    assert_eq!(page.children(applied.inserted[0]).len(), 6);
    assert_eq!(
        page.absolute_frame(applied.inserted[0]).unwrap(),
        Rect::new(100, 100, 140, 44)
    );
    // moving the whole button is one translate of the group
    let plan = visusys_edit::arrange::align(
        &d,
        p,
        &applied.inserted,
        visusys_edit::arrange::AlignEdge::Left,
        visusys_edit::arrange::AlignTo::Page,
    )
    .unwrap();
    assert_eq!(plan.ops.len(), 1);

    let (d2, p2) = doc();
    let items = vec![
        ("Auto".to_string(), ButtonAction::Toggle("GVL.xRun".into())),
        (
            "Setpoint".to_string(),
            ButtonAction::Write {
                variable: "GVL.rTemp".into(),
                numpad: true,
            },
        ),
        (
            "Settings".to_string(),
            ButtonAction::OpenDialog("Settings".into()),
        ),
    ];
    let plan = button_bar(
        &d2,
        p2,
        &items,
        &BarLayout::default(),
        ButtonPreset::Secondary,
    )
    .unwrap();
    assert_eq!(plan.summary().inserted, 3);
    let (mut d3, p3) = doc();
    d3.add_page("Settings", (800, 600)).unwrap();
    let plan = navigation_bar(
        &d3,
        p3,
        &BarLayout {
            vertical: true,
            ..Default::default()
        },
    )
    .unwrap();
    let els = match &plan.ops[0] {
        visusys_edit::Op::Insert { elements, .. } => elements.clone(),
        _ => unreachable!(),
    };
    insta::assert_snapshot!("navigation_bar", summarize(&d3, &els));
    plan.apply(&mut d3).unwrap();
}

#[test]
fn value_row_and_array_grid() {
    let (d, p) = doc();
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
    let plan = value_row(&d, p, &row).unwrap();
    assert_eq!(plan.summary().inserted, 3);
    let grid = ArrayGrid {
        array: "GVL.aPumps".into(),
        first: 1,
        last: 3,
        columns: vec![
            GridColumn {
                header: "Speed".into(),
                member: "rSpeed".into(),
                format: "%.0f".into(),
                width: 80,
                input: ValueInput::None,
            },
            GridColumn {
                header: "Temp".into(),
                member: ".rTemp".into(),
                format: "%.1f".into(),
                width: 80,
                input: ValueInput::Numpad {
                    min: String::new(),
                    max: String::new(),
                },
            },
        ],
        origin: Point::new(0, 100),
        row_height: 24,
        gap: 2,
        header: true,
        index_width: 30,
    };
    let els = array_grid_elements(d.repo(), &grid).unwrap();
    insta::assert_snapshot!("array_grid", summarize(&d, &els));
    let bad = ArrayGrid { last: 0, ..grid };
    assert!(array_grid(&d, p, &bad).is_err());
}
