//! The demo project (`--demo`, File > Open Demo Project): an air-handling
//! unit with the page shown in the approved mock, built from the toolbox
//! templates through the model API.

use std::sync::Arc;

use visusys_model::geometry::{self, Rect};
use visusys_model::{
    Background, ColorValue, Document, ElemId, FontValue, PageId, PropValue, TemplateStore,
    UsageType, ids, props,
};
use visusys_schema::Schema;

use crate::project::Project;

/// One element to create.
struct Spec<'a> {
    key: &'a str,
    name: &'a str,
    rect: (i32, i32, i32, i32),
    fill: Option<u32>,
    frame: Option<u32>,
    text: Option<&'a str>,
    font: Option<(i32, bool, u32)>,
    halign: Option<&'a str>,
}

fn spec<'a>(key: &'a str, name: &'a str, rect: (i32, i32, i32, i32)) -> Spec<'a> {
    Spec {
        key,
        name,
        rect,
        fill: None,
        frame: None,
        text: None,
        font: None,
        halign: None,
    }
}

fn font(size: i32, bold: bool, color: u32) -> FontValue {
    FontValue {
        style_name: None,
        family: "Segoe UI".into(),
        size,
        style: u32::from(bold),
        additional_style: 0,
        color: ColorValue::Argb(color),
        display_name: String::new(),
        script: 0,
        double_size: 0.0,
        legacy: false,
    }
}

fn build(doc: &mut Document, page: PageId, specs: Vec<Spec<'_>>) -> Vec<ElemId> {
    let repo = doc.schema_arc();
    let store = TemplateStore::builtin();
    let mut out = Vec::new();
    for s in &specs {
        let Some(t) = store.get(s.key) else { continue };
        let Ok(mut e) = t.element() else { continue };
        geometry::set_frame(&mut e, Rect::new(s.rect.0, s.rect.1, s.rect.2, s.rect.3));
        let r = &repo.repository;
        if let Some(c) = s.fill {
            // rectangles use the fill colour, controls (buttons) the control colour
            for id in [ids::FILL_COLOR, ids::COLOR] {
                if visusys_model::ops::element_has_property(r, &e, id) {
                    let _ = props::set(r, &mut e, id, PropValue::Color(ColorValue::Argb(c)));
                }
            }
        }
        if let Some(c) = s.frame {
            let _ = props::set(
                r,
                &mut e,
                ids::FRAME_COLOR,
                PropValue::Color(ColorValue::Argb(c)),
            );
        }
        if let Some(t) = s.text {
            let _ = props::set(r, &mut e, ids::TEXT, PropValue::Text(t.into()));
        }
        if let Some((size, bold, color)) = s.font {
            let _ = props::set(
                r,
                &mut e,
                ids::FONT,
                PropValue::Font(font(size, bold, color)),
            );
        }
        if let Some(h) = s.halign {
            let _ = props::set(r, &mut e, ids::H_ALIGN, PropValue::Enum(h.into()));
        }
        if let Ok((new, _)) = doc.insert_elements(page, vec![e], None, None)
            && let Some(&id) = new.first()
        {
            let _ = doc.rename_element(page, id, s.name);
            out.push(id);
        }
    }
    out
}

const NAVY: u32 = 0xFF1E_3A5F;
const WHITE: u32 = 0xFFFF_FFFF;
const INK: u32 = 0xFF33_3333;

fn header<'a>(title: &'a str) -> Vec<Spec<'a>> {
    vec![
        Spec {
            fill: Some(NAVY),
            frame: Some(NAVY),
            ..spec("Basis/Rechteck", "rectHeader", (0, 0, 800, 56))
        },
        Spec {
            text: Some(title),
            font: Some((22, true, WHITE)),
            halign: Some("LEFT"),
            ..spec(
                "Allgemeine_Steuerelemente/Beschriftung",
                "lblTitle",
                (20, 8, 600, 40),
            )
        },
    ]
}

fn status_bar() -> Vec<Spec<'static>> {
    vec![
        Spec {
            fill: Some(0xFFD5_DADF),
            frame: Some(0xFFD5_DADF),
            ..spec("Basis/Rechteck", "rectStatus", (0, 440, 800, 40))
        },
        Spec {
            text: Some("Ready"),
            font: Some((14, false, INK)),
            halign: Some("LEFT"),
            ..spec(
                "Allgemeine_Steuerelemente/Beschriftung",
                "lblStatus",
                (12, 445, 300, 30),
            )
        },
    ]
}

fn set_bg(doc: &mut Document, page: PageId, argb: u32) {
    let bg = Background {
        use_color: true,
        color: ColorValue::Argb(argb),
        use_image: false,
        image: String::new(),
        use_gradient: false,
    };
    let _ = doc.set_page_background(page, &bg);
}

/// Builds the demo project; the *AHU1_Supply* page is active with the three
/// buttons selected (Start pump = primary), as in the approved mock.
#[allow(clippy::too_many_lines)]
pub fn demo_project(schema: Arc<Schema>) -> Project {
    let mut doc = Document::new(schema);
    let add = |doc: &mut Document, name: &str| doc.add_page(name, (800, 480)).map(|x| x.0).ok();
    let overview = add(&mut doc, "Overview");
    let supply = add(&mut doc, "AHU1_Supply");
    let exhaust = add(&mut doc, "AHU1_Exhaust");
    let alarms = add(&mut doc, "Alarms");
    let trend = add(&mut doc, "Trend");
    let settings = add(&mut doc, "Settings");
    let numpad = doc.add_page("dlgNumpad", (240, 320)).map(|x| x.0).ok();
    let login = doc.add_page("dlgLogin", (360, 220)).map(|x| x.0).ok();
    let mut buttons = Vec::new();
    if let Some(p) = supply {
        set_bg(&mut doc, p, 0xFFF0_F0F0);
        let card = |name: &'static str, x: i32| Spec {
            fill: Some(WHITE),
            frame: Some(0xFFE1_E4E8),
            ..spec("Basis/Abgerundetes_Rechteck", name, (x, 80, 360, 200))
        };
        let label = |name: &'static str, rect, text: &'static str, size: i32, color: u32| Spec {
            text: Some(text),
            font: Some((size, true, color)),
            halign: Some("LEFT"),
            ..spec("Allgemeine_Steuerelemente/Beschriftung", name, rect)
        };
        let button = |name: &'static str, x: i32, fill: u32, text: &'static str| Spec {
            fill: Some(fill),
            frame: Some(fill),
            text: Some(text),
            font: Some((15, true, WHITE)),
            ..spec(
                "Allgemeine_Steuerelemente/Schaltflaeche",
                name,
                (x, 300, 160, 48),
            )
        };
        build(
            &mut doc,
            p,
            vec![
                header("AHU 1 - Supply air"),
                vec![
                    card("cardSupply", 20),
                    card("cardFan", 420),
                    label(
                        "lblSupplyTitle",
                        (36, 96, 320, 24),
                        "Supply temperature",
                        15,
                        INK,
                    ),
                    // a text field: value displays bind its Text variable
                    Spec {
                        key: "Allgemeine_Steuerelemente/Textfeld",
                        fill: Some(WHITE),
                        frame: Some(WHITE),
                        ..label("lblSupplyTemp", (36, 136, 320, 56), "21.4 °C", 40, NAVY)
                    },
                    label("lblFanTitle", (436, 96, 320, 24), "Fan speed", 15, INK),
                    Spec {
                        ..spec(
                            "Messgeraete/Zeigerinstrument_180",
                            "meterFan",
                            (500, 140, 200, 130),
                        )
                    },
                ],
                status_bar(),
            ]
            .into_iter()
            .flatten()
            .collect(),
        );
        buttons = build(
            &mut doc,
            p,
            vec![
                button("btnStartPump", 20, 0xFF2E_7D32, "Start pump"),
                button("btnStopPump", 200, 0xFFB7_1C1C, "Stop pump"),
                button("btnReset", 380, 0xFF60_7D8B, "Reset"),
            ],
        );
        for (id, var) in
            buttons
                .iter()
                .zip(["PLC_PRG.xStartPump", "PLC_PRG.xStopPump", "PLC_PRG.xReset"])
        {
            let _ = doc.set_complex_input(p, *id, "Tap", var);
        }
    }
    if let Some(p) = overview {
        set_bg(&mut doc, p, 0xFFF0_F0F0);
        build(
            &mut doc,
            p,
            vec![
                header("Plant overview"),
                vec![
                    Spec {
                        fill: Some(WHITE),
                        frame: Some(0xFFE1_E4E8),
                        text: Some("AHU 1"),
                        font: Some((15, true, INK)),
                        ..spec(
                            "Allgemeine_Steuerelemente/Schaltflaeche",
                            "btnAhu1",
                            (20, 80, 240, 120),
                        )
                    },
                    Spec {
                        fill: Some(WHITE),
                        frame: Some(0xFFE1_E4E8),
                        text: Some("Alarms"),
                        font: Some((15, true, INK)),
                        ..spec(
                            "Allgemeine_Steuerelemente/Schaltflaeche",
                            "btnAlarms",
                            (280, 80, 240, 120),
                        )
                    },
                    Spec {
                        fill: Some(0xFF2E_7D32),
                        frame: Some(0xFF2E_7D32),
                        ..spec(
                            "Lampen_Schalter_Bilder/Lampe",
                            "lmpAhu1Run",
                            (200, 90, 40, 40),
                        )
                    },
                ],
                status_bar(),
            ]
            .into_iter()
            .flatten()
            .collect(),
        );
    }
    if let Some(p) = exhaust {
        set_bg(&mut doc, p, 0xFFF0_F0F0);
        build(
            &mut doc,
            p,
            [header("AHU 1 - Exhaust air"), status_bar()]
                .into_iter()
                .flatten()
                .collect(),
        );
    }
    if let Some(p) = alarms {
        build(
            &mut doc,
            p,
            [
                header("Alarms"),
                vec![spec(
                    "Alarmmanager/Alarmtabelle",
                    "tblAlarms",
                    (20, 72, 760, 350),
                )],
            ]
            .into_iter()
            .flatten()
            .collect(),
        );
    }
    if let Some(p) = trend {
        build(
            &mut doc,
            p,
            [
                header("Trend"),
                vec![spec(
                    "Spezielle_Steuerelemente/Trend",
                    "trdSupply",
                    (20, 72, 760, 350),
                )],
            ]
            .into_iter()
            .flatten()
            .collect(),
        );
    }
    if let Some(p) = settings {
        build(
            &mut doc,
            p,
            vec![
                header("Settings"),
                vec![
                    Spec {
                        text: Some("Supply setpoint"),
                        font: Some((14, false, INK)),
                        halign: Some("LEFT"),
                        ..spec(
                            "Allgemeine_Steuerelemente/Beschriftung",
                            "lblSetpoint",
                            (20, 80, 200, 30),
                        )
                    },
                    spec(
                        "Allgemeine_Steuerelemente/Textfeld",
                        "txtSetpoint",
                        (230, 80, 120, 30),
                    ),
                ],
            ]
            .into_iter()
            .flatten()
            .collect(),
        );
    }
    for (p, usage) in [
        (numpad, UsageType::NumpadKeypad),
        (login, UsageType::Dialog),
    ] {
        if let Some(p) = p {
            let _ = doc.set_page_usage(p, usage);
            build(
                &mut doc,
                p,
                vec![spec("Basis/Rechteck", "rectFrame", (0, 0, 240, 32))],
            );
        }
    }
    doc.clear_history();
    let mut proj = Project::new(doc, "AHU_Plant");
    proj.mark_saved();
    if let Some(p) = supply {
        proj.active = Some(p);
        proj.view(p).selection = buttons;
    }
    proj
}

/// Variables of the demo plant (AHU_Plant), embedded so `--demo` and the
/// screenshots show imported variables without CODESYS. Written to the temp
/// directory once (the watcher sees an unchanged file afterwards).
pub fn demo_symbols_file() -> Option<std::path::PathBuf> {
    const JSON: &str = include_str!("../data/demo_symbols.json");
    let dir = std::env::temp_dir().join("visusys-demo");
    let path = dir.join("AHU_Plant.symbols.json");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(JSON) {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, JSON).ok()?;
    }
    Some(path)
}
