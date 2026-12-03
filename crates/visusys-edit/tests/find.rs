mod common;

use common::*;
use visusys_edit::Scope;
use visusys_edit::find::{self, HitSite, MatchMode, Query, Targets};
use visusys_model::actions::{EventActions, InputAction};
use visusys_model::{ColorValue, Document, PageId, PropValue, ids};

fn setup() -> (Document, PageId, Vec<visusys_model::ElemId>) {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 0, 0, 100, 30);
    d.set_property(
        p,
        &[a],
        ids::TEXT_VARIABLE,
        PropValue::Expression("PLC_PRG.fbPump1.rActual + PLC_PRG.fbPump10.rActual".into()),
    )
    .unwrap();
    d.set_property(p, &[a], ids::TEXT, PropValue::Text("Pump %.1f".into()))
        .unwrap();
    d.set_property(
        p,
        &[a],
        ids::INVISIBLE,
        PropValue::Expression("PLC_PRG.fbPump1.sTag = 'PLC_PRG.fbPump1'".into()),
    )
    .unwrap();
    let b = rect(&mut d, p, 0, 50, 100, 30);
    d.set_input_actions(
        p,
        b,
        &[EventActions {
            event: "OnMouseClick".into(),
            actions: vec![InputAction::ToggleVariable {
                variable: "PLC_PRG.fbPump1.xEnable".into(),
            }],
        }],
    )
    .unwrap();
    d.set_property(p, &[b], ids::TEXT, PropValue::Text("PUMP start".into()))
        .unwrap();
    d.clear_history();
    (d, p, vec![a, b])
}

fn q(find: &str, replace: &str, mode: MatchMode, targets: Targets, scope: Scope) -> Query {
    Query {
        find: find.into(),
        replace: replace.into(),
        mode,
        targets,
        scope,
    }
}

#[test]
fn instance_path_replace_is_symbol_aware() {
    let (mut d, p, ids_) = setup();
    let query = q(
        "PLC_PRG.fbPump1",
        "PLC_PRG.fbPump2",
        MatchMode::InstancePath,
        Targets::default(),
        Scope::Page(p),
    );
    let hits = find::find(&d, &query).unwrap();
    let rows: Vec<_> = hits
        .iter()
        .map(|h| {
            format!(
                "{} [{}] {} -> {}",
                h.element_name, h.label, h.before, h.after
            )
        })
        .collect();
    insta::assert_snapshot!("instance_path_hits", rows.join("\n"));
    assert_eq!(hits.len(), 3);
    let original = d.clone();
    let plan = find::replace(&d, &query, None).unwrap();
    assert_eq!(plan.summary().bindings, 3);
    plan.apply(&mut d).unwrap();
    let page = d.page(p).unwrap();
    let a = page.element(ids_[0]).unwrap();
    assert_eq!(
        a.member_str(ids::TEXT_VARIABLE),
        Some("PLC_PRG.fbPump2.rActual + PLC_PRG.fbPump10.rActual")
    );
    assert_eq!(
        a.member_str(ids::INVISIBLE),
        Some("PLC_PRG.fbPump2.sTag = 'PLC_PRG.fbPump1'")
    );
    d.undo().unwrap();
    assert!(d == original);
}

#[test]
fn plain_regex_selected_hits_and_scope() {
    let (d, p, ids_) = setup();
    let texts = Targets {
        expressions: false,
        texts: true,
        ..Default::default()
    };
    let query = q(
        "pump",
        "Fan",
        MatchMode::Plain {
            case_sensitive: false,
            whole_word: true,
        },
        texts,
        Scope::Page(p),
    );
    let hits = find::find(&d, &query).unwrap();
    assert_eq!(
        hits.iter().map(|h| h.after.as_str()).collect::<Vec<_>>(),
        ["Fan %.1f", "Fan start"]
    );
    // only the second hit
    let plan = find::replace(&d, &query, Some(&[1])).unwrap();
    assert_eq!(plan.summary().texts, 1);
    assert_eq!(plan.summary().elements, 1);
    // selection scope
    let sel = Query {
        scope: Scope::Selection {
            page: p,
            ids: vec![ids_[0]],
        },
        ..query.clone()
    };
    assert_eq!(find::find(&d, &sel).unwrap().len(), 1);
    // regex with a group, expressions only
    let query = q(
        r"fbPump(\d+)\.(\w+)",
        "fbMotor$1.$2",
        MatchMode::Regex {
            case_sensitive: true,
        },
        Targets::default(),
        Scope::Document,
    );
    let hits = find::find(&d, &query).unwrap();
    assert_eq!(
        hits[0].after,
        "PLC_PRG.fbMotor1.rActual + PLC_PRG.fbMotor10.rActual"
    );
    assert_eq!(hits[0].count, 2);
    let bad = Query {
        find: "(".into(),
        ..query
    };
    assert!(find::find(&d, &bad).is_err());
    let nothing = Query {
        find: "zzz".into(),
        ..bad
    };
    assert!(find::replace(&d, &nothing, None).unwrap_err().is_noop());
}

#[test]
fn names_are_validated_and_style_names_replaced() {
    let (mut d, p, ids_) = setup();
    let names = Targets {
        expressions: false,
        names: true,
        ..Default::default()
    };
    // GenElemInst_1 / GenElemInst_2 -> both "Pump" would collide
    let query = q(
        r"GenElemInst_\d+",
        "Pump",
        MatchMode::Regex {
            case_sensitive: true,
        },
        names,
        Scope::Page(p),
    );
    let hits = find::find(&d, &query).unwrap();
    assert!(hits.iter().all(|h| h.problem.is_some()), "{hits:?}");
    assert!(find::replace(&d, &query, None).unwrap_err().is_noop());
    let query = q(
        "GenElemInst_",
        "Pump_",
        MatchMode::Plain {
            case_sensitive: true,
            whole_word: false,
        },
        names,
        Scope::Page(p),
    );
    let plan = find::replace(&d, &query, None).unwrap();
    plan.apply(&mut d).unwrap();
    assert!(
        d.page(p)
            .unwrap()
            .element(ids_[0])
            .unwrap()
            .identifier()
            .starts_with("Pump_")
    );
    let bad = q(
        "Pump_",
        "1st",
        MatchMode::Plain {
            case_sensitive: true,
            whole_word: false,
        },
        names,
        Scope::Page(p),
    );
    assert!(find::find(&d, &bad).unwrap()[0].problem.is_some());

    let style = Targets {
        expressions: false,
        style_names: true,
        ..Default::default()
    };
    let query = q(
        "BasicElement-Fill-Color",
        "Element-Fill-Color",
        MatchMode::Plain {
            case_sensitive: true,
            whole_word: false,
        },
        style,
        Scope::Page(p),
    );
    let hits = find::find(&d, &query).unwrap();
    assert!(
        hits.iter()
            .all(|h| h.site == HitSite::StyleColor(ids::FILL_COLOR))
    );
    let plan = find::replace(&d, &query, None).unwrap();
    plan.apply(&mut d).unwrap();
    let e = d.page(p).unwrap().element(ids_[0]).unwrap();
    match visusys_model::props::get(d.repo(), e, ids::FILL_COLOR) {
        PropValue::Color(ColorValue::Named { name, .. }) => assert_eq!(name, "Element-Fill-Color"),
        other => panic!("{other:?}"),
    }
}
