mod common;

use common::*;
use visusys_edit::Scope;
use visusys_edit::responsive::{self, Anchor, HAnchor, VAnchor};
use visusys_edit::style::{self, LookParts, ToStyleOptions};
use visusys_edit::text::{self, TextMember, TextRow};
use visusys_model::geometry::Rect;
use visusys_model::{ColorValue, PropValue, ids, props};
use visusys_schema::property_id;

#[test]
fn anchors_are_written_detected_reported_and_removed() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 900, 10, 100, 30);
    let b = rect(&mut d, p, 10, 700, 1000, 50);
    let plan = responsive::set_anchor(
        &d,
        p,
        &[a],
        Anchor {
            h: HAnchor::Right,
            v: VAnchor::Top,
        },
    )
    .unwrap();
    plan.apply(&mut d).unwrap();
    let e = d.page(p).unwrap().element(a).unwrap();
    assert_eq!(
        e.member_str(property_id(responsive::MOVE_X)),
        Some("Container.Width - Visu.Width")
    );
    let plan = responsive::set_anchor(
        &d,
        p,
        &[b],
        Anchor {
            h: HAnchor::Stretch,
            v: VAnchor::Bottom,
        },
    )
    .unwrap();
    plan.apply(&mut d).unwrap();
    let rep = responsive::report(&d, &Scope::Page(p));
    let got: Vec<_> = rep.iter().map(|r| (r.element, r.anchor)).collect();
    assert_eq!(
        got,
        vec![
            (
                a,
                Some(Anchor {
                    h: HAnchor::Right,
                    v: VAnchor::Top
                })
            ),
            (
                b,
                Some(Anchor {
                    h: HAnchor::Stretch,
                    v: VAnchor::Bottom
                })
            ),
        ]
    );
    assert_eq!(rep[1].expressions.len(), 2);
    // setting the same anchor again changes nothing
    assert!(
        responsive::set_anchor(
            &d,
            p,
            &[b],
            Anchor {
                h: HAnchor::Stretch,
                v: VAnchor::Bottom
            }
        )
        .unwrap_err()
        .is_noop()
    );
    let plan = responsive::clear_anchors(&d, p, &[a, b]).unwrap();
    plan.apply(&mut d).unwrap();
    assert!(responsive::report(&d, &Scope::Page(p)).is_empty());
}

#[test]
fn style_tokens_both_ways_and_format_painter() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 10, 10, 100, 30);
    // make the fill literal (white) and the frame almost black
    d.set_property(
        p,
        &[a],
        ids::FILL_COLOR,
        PropValue::Color(ColorValue::Argb(0xFFFF_FFFF)),
    )
    .unwrap();
    d.set_property(
        p,
        &[a],
        ids::FRAME_COLOR,
        PropValue::Color(ColorValue::Argb(0xFF01_0101)),
    )
    .unwrap();
    let exact =
        style::literals_to_style(&d, &Scope::Page(p), None, ToStyleOptions::default()).unwrap();
    exact.apply(&mut d).unwrap();
    let e = d.page(p).unwrap().element(a).unwrap();
    // the template's own token is preferred for the fill
    assert_eq!(
        props::get(d.repo(), e, ids::FILL_COLOR),
        PropValue::Color(ColorValue::Named {
            name: "BasicElement-Fill-Color".into(),
            cached: 0xFFFF_FFFF
        })
    );
    assert!(matches!(
        props::get(d.repo(), e, ids::FRAME_COLOR),
        PropValue::Color(ColorValue::Argb(0xFF01_0101))
    ));
    let near = style::literals_to_style(
        &d,
        &Scope::Page(p),
        None,
        ToStyleOptions {
            tolerance: 2,
            fonts: false,
        },
    )
    .unwrap();
    near.apply(&mut d).unwrap();
    let e = d.page(p).unwrap().element(a).unwrap();
    assert!(matches!(
        props::get(d.repo(), e, ids::FRAME_COLOR),
        PropValue::Color(ColorValue::Named { name, cached: 0xFF00_0000 }) if name == "BasicElement-Frame-Color"
    ));
    // detach: no named colours left on the element
    let plan = style::detach_from_style(&d, &Scope::Page(p), None).unwrap();
    plan.apply(&mut d).unwrap();
    let e = d.page(p).unwrap().element(a).unwrap();
    for id in [ids::FILL_COLOR, ids::FRAME_COLOR] {
        assert!(matches!(
            props::get(d.repo(), e, id),
            PropValue::Color(ColorValue::Argb(_))
        ));
    }
    assert!(matches!(
        props::get(d.repo(), e, ids::FONT),
        PropValue::Font(f) if f.style_name.is_none()
    ));

    // format painter: rect look onto a label (only the members it has)
    let src = rect(&mut d, p, 300, 10, 100, 30);
    d.set_property(
        p,
        &[src],
        ids::FILL_COLOR,
        PropValue::Color(ColorValue::Argb(0xFF12_3456)),
    )
    .unwrap();
    d.set_property(p, &[src], ids::H_ALIGN, PropValue::Enum("LEFT".into()))
        .unwrap();
    let lbl = add(
        &mut d,
        p,
        "Allgemeine_Steuerelemente/Beschriftung",
        Rect::new(300, 100, 100, 30),
    );
    let plan = style::copy_look(&d, p, src, &[a, lbl], LookParts::default()).unwrap();
    assert_eq!(plan.summary().elements, 2);
    plan.apply(&mut d).unwrap();
    let e = d.page(p).unwrap().element(a).unwrap();
    assert_eq!(
        props::get(d.repo(), e, ids::FILL_COLOR),
        PropValue::Color(ColorValue::Argb(0xFF12_3456))
    );
    let l = d.page(p).unwrap().element(lbl).unwrap();
    assert_eq!(e.member_str(ids::H_ALIGN), Some("LEFT"));
    assert_eq!(l.member_str(ids::H_ALIGN), Some("LEFT"));
}

#[test]
fn texts_extract_csv_and_apply() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 10, 10, 100, 30);
    d.set_property(p, &[a], ids::TEXT, PropValue::Text("Pump; \"A\"".into()))
        .unwrap();
    d.set_property(
        p,
        &[a],
        ids::TOOLTIP,
        PropValue::Text("first line\nsecond".into()),
    )
    .unwrap();
    let b = rect(&mut d, p, 10, 60, 100, 30);
    d.set_property(p, &[b], ids::TEXT, PropValue::Text("Fan".into()))
        .unwrap();
    let rows = text::extract_texts(&d, &Scope::Document);
    assert_eq!(rows.len(), 3);
    let csv = text::to_csv(&rows);
    insta::assert_snapshot!("texts_csv", csv.replace("\r\n", "⏎\n"));
    let mut back = text::from_csv(&csv).unwrap();
    assert_eq!(back, rows);
    back[2].text = "Fan 2".into();
    back.push(TextRow {
        page: "Main".into(),
        element: "Nope".into(),
        member: TextMember::Text,
        text: "x".into(),
    });
    let r = text::apply_texts(&d, &back).unwrap();
    assert_eq!(r.problems.len(), 1);
    let plan = r.plan.unwrap();
    assert_eq!(plan.summary().texts, 1);
    plan.apply(&mut d).unwrap();
    assert_eq!(
        d.page(p).unwrap().element(b).unwrap().member_str(ids::TEXT),
        Some("Fan 2")
    );
    assert!(text::from_csv("page;element;member;text\r\nMain;X;colour;y\r\n").is_err());
    assert!(text::from_csv("\"open").is_err());
    let none = text::apply_texts(&d, &text::extract_texts(&d, &Scope::Document)).unwrap();
    assert!(none.plan.is_none());
}
