//! The Properties-panel tree of every toolbox template matches the
//! descriptor panel view (`Repository::panel`).

mod common;

use common::*;
use visusys_model::ids;
use visusys_model::panel::{EditorKind, PanelModel, PanelRow};
use visusys_model::{Point, PropValue, TemplateStore};
use visusys_schema::PanelNode;

/// Compares one level; returns a description of the first difference.
fn compare(rows: &[PanelRow], nodes: &[PanelNode], path: &str) -> Result<(), String> {
    let rows: Vec<&PanelRow> = rows.iter().filter(|r| r.id != ids::ANGLE).collect();
    let r_ids: Vec<u32> = rows.iter().map(|r| r.id).collect();
    let nodes: Vec<&PanelNode> = nodes.iter().filter(|n| n.id != ids::ANGLE).collect();
    let n_ids: Vec<u32> = nodes.iter().map(|n| n.id).collect();
    if r_ids != n_ids {
        return Err(format!("{path}: rows {r_ids:?} vs descriptor {n_ids:?}"));
    }
    for (r, n) in rows.iter().zip(nodes.iter().copied()) {
        let p = format!("{path} › {}", n.label);
        if r.label != n.label {
            return Err(format!("{p}: label {:?}", r.label));
        }
        match r.editor {
            // collapsed editors: the descriptor children are the editor's
            // fields (flat font leaves, gradient fields)
            EditorKind::Font | EditorKind::Gradient | EditorKind::Points => {}
            EditorKind::Group => compare(&r.children, &n.children, &p)?,
            _ => {
                if !n.children.is_empty() {
                    return Err(format!(
                        "{p} ({}): descriptor group shown as {:?}",
                        r.id, r.editor
                    ));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn every_template_panel_matches_the_descriptor_view() {
    let repo = &schema().repository;
    let (mut doc, page) = doc_with_page();
    let mut checked = 0;
    for t in TemplateStore::builtin()
        .entries()
        .iter()
        .filter(|e| e.record.toolbox)
    {
        let (id, _) = doc
            .create_element(page, &t.record.key, Point::new(0, 0), None)
            .unwrap();
        let panel = PanelModel::build(&doc, page, &[id], "en").unwrap();
        let nodes = repo.panel(&t.record.type_name, "en").unwrap();
        compare(&panel.rows, &nodes, &t.record.key).unwrap_or_else(|e| panic!("{e}"));
        let has_points = matches!(
            t.record.type_name.as_str(),
            "VisuFbElemPolygon" | "VisuFbElemLine"
        );
        for r in panel.all_rows() {
            if r.editor == EditorKind::Points {
                assert!(has_points, "{}: points row {}", t.record.key, r.id);
            }
            if [ids::X, ids::Y, ids::WIDTH, ids::HEIGHT, ids::ANGLE].contains(&r.id) {
                assert!(
                    matches!(r.editor, EditorKind::Number(_)),
                    "{}: row {} is {:?}",
                    t.record.key,
                    r.id,
                    r.editor
                );
            }
        }
        if has_points {
            assert!(
                panel
                    .all_rows()
                    .iter()
                    .any(|r| r.editor == EditorKind::Points),
                "{}: no points row",
                t.record.key
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 59);
}

#[test]
fn rectangle_position_rows_are_scalar_and_editable() {
    let (mut doc, page) = doc_with_page();
    let (id, _) = doc
        .create_element(page, "Basis/Rechteck", Point::new(10, 20), None)
        .unwrap();
    let panel = PanelModel::build(&doc, page, &[id], "en").unwrap();
    let pos = panel.find(ids::POLYGON_POSITION).unwrap();
    assert_eq!(pos.editor, EditorKind::Group);
    let kids: Vec<u32> = pos.children.iter().map(|r| r.id).collect();
    assert_eq!(kids, [ids::X, ids::Y, ids::WIDTH, ids::HEIGHT, ids::ANGLE]);
    panel
        .set(&mut doc, ids::WIDTH, PropValue::int(200))
        .unwrap();
    panel.set(&mut doc, ids::ANGLE, PropValue::int(30)).unwrap();
    let e = doc.page(page).unwrap().element(id).unwrap();
    assert_eq!(e.member_i64(ids::WIDTH), Some(200));
    assert_eq!(e.member_i64(ids::ANGLE), Some(30));
    // polygons: Position › Points
    let (p, _) = doc
        .create_element(page, "Basis/Polygon", Point::new(10, 20), None)
        .unwrap();
    let panel = PanelModel::build(&doc, page, &[p], "en").unwrap();
    let pos = panel.find(ids::POLYGON_POSITION).unwrap();
    assert_eq!(pos.editor, EditorKind::Group);
    assert_eq!(pos.children[0].editor, EditorKind::Points);
}
