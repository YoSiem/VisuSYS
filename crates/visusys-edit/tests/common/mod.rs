#![allow(dead_code)]

use std::sync::{Arc, OnceLock};

use visusys_edit::bindings;
use visusys_model::actions::InputAction;
use visusys_model::geometry::{self, Rect};
use visusys_model::{Document, ElemId, Element, GuidGen, PageId, Point, access, ids};
use visusys_schema::Schema;
use visusys_symbols::{
    BuildOptions, Catalog, IndexOptions, ParseCache, SymbolIndex, SymbolModel, parse_symbols_json,
};

pub fn schema() -> Arc<Schema> {
    static S: OnceLock<Arc<Schema>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Schema::builtin().expect("builtin schema")))
        .clone()
}

/// A document with one empty 1024×768 page "Main" and a seeded GUID
/// generator.
pub fn doc() -> (Document, PageId) {
    let mut d = Document::new(schema());
    d.set_guid_generator(GuidGen::seeded(7));
    let (p, _) = d.add_page("Main", (1024, 768)).unwrap();
    d.clear_history();
    (d, p)
}

/// Inserts a toolbox element with the given frame.
pub fn add(doc: &mut Document, page: PageId, key: &str, r: Rect) -> ElemId {
    let (id, _) = doc
        .create_element(page, key, Point::new(r.x, r.y), None)
        .unwrap();
    doc.resize(page, id, r).unwrap();
    doc.clear_history();
    id
}

pub fn rect(doc: &mut Document, page: PageId, x: i32, y: i32, w: i32, h: i32) -> ElemId {
    add(doc, page, "Basis/Rechteck", Rect::new(x, y, w, h))
}

pub fn frame(doc: &Document, page: PageId, id: ElemId) -> Rect {
    doc.page(page).unwrap().absolute_frame(id).unwrap()
}

pub fn bounds(doc: &Document, page: PageId, id: ElemId) -> Rect {
    visusys_edit::scope::snap_bounds(doc.page(page).unwrap().absolute_bounds(id).unwrap())
}

/// Symbols of a small test project.
pub fn symbols() -> SymbolIndex {
    let json = r#"{
      "schema": "visusys.symbols/1",
      "project": { "name": "Demo" },
      "applications": [{
        "name": "Application", "active": true,
        "objects": [
          { "guid": "1", "kind": "gvl", "name": "GVL",
            "declaration": "VAR_GLOBAL\n  rTemp : REAL;\n  xRun : BOOL;\n  iCount : INT;\n  sName : STRING;\n  aPumps : ARRAY[1..4] OF ST_Pump;\n  tDelay : TIME;\nEND_VAR\nVAR_GLOBAL CONSTANT\n  cMax : INT := 3;\nEND_VAR" },
          { "guid": "2", "kind": "dut", "name": "ST_Pump",
            "declaration": "TYPE ST_Pump :\nSTRUCT\n  xRun : BOOL; // Running\n  rSpeed : REAL; // Speed [rpm]\n  rTemp : REAL; // Temperature [°C]\nEND_STRUCT\nEND_TYPE" },
          { "guid": "3", "kind": "pou_fb", "name": "FB_Pump",
            "declaration": "FUNCTION_BLOCK FB_Pump\nVAR_INPUT\n  xEnable : BOOL; // Enable\n  rSetpoint : REAL; // Setpoint (%)\n  sTag : STRING; // Tag\nEND_VAR\nVAR_OUTPUT\n  xRunning : BOOL; // Running\n  rActual : REAL; // Actual speed [rpm]\n  iState : INT; // State\nEND_VAR\nVAR\n  tInternal : TON;\nEND_VAR" },
          { "guid": "4", "kind": "pou_program", "name": "PLC_PRG",
            "declaration": "PROGRAM PLC_PRG\nVAR\n  fbPump1 : FB_Pump;\n  fbPump2 : FB_Pump;\n  fbPump3 : FB_Pump;\nEND_VAR" }
        ],
        "visus": [ { "guid": "v1", "name": "Main" }, { "guid": "v2", "name": "Settings" } ]
      }]
    }"#;
    let source = parse_symbols_json(json).unwrap();
    let mut cache = ParseCache::default();
    let model = Arc::new(SymbolModel::build_with(
        &source,
        &Catalog::builtin(),
        &mut cache,
        &BuildOptions::default(),
    ));
    let app = model.active_app();
    SymbolIndex::build(model, app, &IndexOptions::default())
}

/// A stable one-line-per-element description (snapshot material).
pub fn summary(doc: &Document, e: &Element, depth: usize, out: &mut String) {
    let f = geometry::frame(e);
    out.push_str(&"  ".repeat(depth));
    out.push_str(&format!(
        "{} {},{} {}x{}",
        e.type_name(),
        f.x,
        f.y,
        f.w,
        f.h
    ));
    if let Some(t) = access::text(e).filter(|t| !t.is_empty()) {
        out.push_str(&format!(" text={t:?}"));
    }
    if let Some(s) = e.member_str(ids::SHAPE) {
        out.push_str(&format!(" shape={s}"));
    }
    for b in bindings::bindings(doc.repo(), e) {
        out.push_str(&format!(" [{} = {}]", b.label, b.text));
    }
    for ev in access::input_actions(e) {
        for a in &ev.actions {
            let what = match a {
                InputAction::ChangeVisu { target, .. } => format!("change visu {target}"),
                InputAction::OpenDialog { dialog, .. } => format!("open dialog {dialog}"),
                InputAction::WriteVariable { input_type, .. } => format!("write ({input_type})"),
                InputAction::ToggleVariable { .. } => "toggle".to_string(),
                InputAction::ExecuteSt { .. } => "ST".to_string(),
                other => format!("{:?}", other.class_id()),
            };
            out.push_str(&format!(" <{}: {what}>", ev.event));
        }
    }
    out.push('\n');
    for c in e.children() {
        summary(doc, &c, depth + 1, out);
    }
}

pub fn summarize(doc: &Document, els: &[Element]) -> String {
    let mut s = String::new();
    for e in els {
        summary(doc, e, 0, &mut s);
    }
    s
}
