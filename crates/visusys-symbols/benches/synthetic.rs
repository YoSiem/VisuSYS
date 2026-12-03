//! Synthetic project generator shared by the completion benchmark and the timing test.
#![allow(dead_code)]

use std::sync::Arc;
use visusys_symbols::source::*;
use visusys_symbols::*;

const WORDS: &[&str] = &[
    "Pumpe", "Ventil", "Temp", "Druck", "Soll", "Ist", "Fan", "Heater", "Boiler", "Damper", "Flow",
    "Level", "Valve", "Motor", "Speed", "Alarm", "Mode", "Setpoint", "Limit", "Counter", "Delay",
    "Supply", "Return", "Outdoor", "Room", "Zone", "Floor", "Mixer", "Burner", "Filter",
];
const PREFIX: &[&str] = &["x", "r", "i", "w", "s", "t", "e", "b", "di", "ui"];
const TYPES: &[&str] = &[
    "BOOL", "REAL", "INT", "WORD", "STRING", "TIME", "BOOL", "DINT", "BYTE", "UINT",
];

fn name(i: usize) -> (String, &'static str) {
    let p = i % PREFIX.len();
    let a = WORDS[(i / PREFIX.len()) % WORDS.len()];
    let b = WORDS[(i * 7 + 3) % WORDS.len()];
    (format!("{}{a}{b}{}", PREFIX[p], i / 300), TYPES[p])
}

/// A project with roughly `leaves` scalar symbols: `programs` programs, each holding
/// FB instances of a 20-member function block plus a visu GVL.
pub fn project(leaves: usize) -> ProjectSource {
    let members = 20;
    let fb_count = (leaves / members).max(1);
    let programs = (fb_count / 20).max(1);
    let mut fb = String::from("FUNCTION_BLOCK FB_Unit\nVAR_INPUT\n");
    for i in 0..members {
        let (n, t) = name(i * 13 + 1);
        fb.push_str(&format!("  {n} : {t}; // member {i}\n"));
    }
    fb.push_str("END_VAR\n");
    let mut objects = vec![ObjectSource {
        guid: "fb".into(),
        kind: ObjectKind::PouFb,
        name: "FB_Unit".into(),
        declaration: Some(fb),
        ..Default::default()
    }];
    let mut k = 0;
    for p in 0..programs {
        let mut d = format!("PROGRAM PRG_{p:03}\nVAR\n");
        for j in 0..20 {
            if k >= fb_count {
                break;
            }
            let (n, _) = name(k + 5000);
            d.push_str(&format!("  fb{n}_{j} : FB_Unit;\n"));
            k += 1;
        }
        d.push_str("END_VAR\n");
        objects.push(ObjectSource {
            guid: format!("p{p}"),
            kind: ObjectKind::PouProgram,
            name: format!("PRG_{p:03}"),
            declaration: Some(d),
            ..Default::default()
        });
    }
    let mut gvl =
        String::from("{attribute 'qualified_only'}\nVAR_GLOBAL\n  visu_rPumpeSoll : REAL;\n");
    for i in 0..200 {
        let (n, t) = name(i + 9000);
        gvl.push_str(&format!("  visu_{n} : {t};\n"));
    }
    gvl.push_str("END_VAR\n");
    objects.push(ObjectSource {
        guid: "gvl".into(),
        kind: ObjectKind::Gvl,
        name: "GVL_Visu".into(),
        declaration: Some(gvl),
        ..Default::default()
    });
    ProjectSource {
        schema: SCHEMA_ID.into(),
        applications: vec![ApplicationSource {
            name: "Application".into(),
            active: true,
            objects,
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// Builds the index for [`project`].
pub fn index(leaves: usize) -> SymbolIndex {
    let model = Arc::new(SymbolModel::build(&project(leaves), &Catalog::builtin()));
    SymbolIndex::build(model, 0, &IndexOptions::default())
}

/// Representative queries: fuzzy, prefix, one letter (worst case), member, no match.
pub const QUERIES: &[&str] = &[
    "pumpsoll",
    "xpumpe",
    "tempsoll",
    "r",
    "PRG_007.",
    "PRG_007.fbx",
    "visu_",
    "zzzzqq",
];
