//! Frame references: regenerating what CODESYS writes.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use common::*;
use visusys_archive::Node;
use visusys_archive::xml::XmlDocument;
use visusys_model::frames::{
    self, FrameParameter, FrameReference, ParamScope, parse_interface, reference_id,
};
use visusys_model::ids::{self, class};
use visusys_model::{Document, Element, Point, access};

/// Copy with every dictionary's entries sorted (Hashtable order is not
/// stable between CODESYS serializations).
fn sorted(n: &Node) -> Node {
    let mut n = n.clone();
    sort_rec(&mut n);
    n
}

fn sort_rec(n: &mut Node) {
    if let Some(e) = n.entries_mut() {
        e.sort_by_key(|x| x.key.dump());
        for x in e {
            sort_rec(&mut x.key);
            sort_rec(&mut x.value);
        }
    } else if let Some(c) = n.children_mut() {
        for x in c {
            sort_rec(x);
        }
    }
}

fn first_element(doc: &XmlDocument, ty: &str) -> Element {
    let mut found = None;
    doc.root.walk(&mut |n| {
        if found.is_none()
            && n.type_name() == Some(class::ELEMENT)
            && n.field("VisualElementTypeName").and_then(Node::as_str) == Some(ty)
        {
            found = Some(n.clone());
        }
    });
    Element::from_node(found.unwrap()).unwrap()
}

#[test]
fn regenerates_the_codesys_3_5_22_frame_capture() {
    let frame_xml =
        XmlDocument::parse(&std::fs::read(own_fixtures().join("C_Frame_export.xml")).unwrap())
            .unwrap();
    let target_xml = XmlDocument::parse(
        &std::fs::read(own_fixtures().join("C_FrameTarget_export.xml")).unwrap(),
    )
    .unwrap();
    let itf = target_xml
        .root
        .at("TextDocument/TextBlobForSerialisation")
        .and_then(Node::as_str)
        .unwrap();
    let params = parse_interface(itf);
    assert_eq!(
        params
            .iter()
            .map(|p| (p.name.as_str(), p.iec_type.as_str(), p.scope))
            .collect::<Vec<_>>(),
        vec![
            ("rWert", "REAL", ParamScope::VarInOut),
            ("sName", "STRING", ParamScope::VarInOut),
            ("xEin", "BOOL", ParamScope::VarInput),
        ]
    );
    let orig = first_element(&frame_xml, "VisuFbFrame");
    // reading
    let refs = frames::frame_references(&orig);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].visu_name, "C_FrameTarget");
    assert_eq!(refs[0].parameters, params);
    // writing on a copy whose references were cleared first
    let mut e = orig.clone();
    frames::set_frame_references(&mut e, &[]).unwrap();
    assert!(frames::frame_references(&e).is_empty());
    assert!(!e.has_member(reference_id(0)));
    frames::set_frame_references(
        &mut e,
        &[FrameReference {
            visu_name: "C_FrameTarget".into(),
            parameters: params,
        }],
    )
    .unwrap();
    for id in [ids::REFERENCES, reference_id(0)] {
        assert_eq!(
            sorted(e.member(id).unwrap()),
            sorted(orig.member(id).unwrap()),
            "member {id}"
        );
    }
    assert_eq!(
        e.node().field("VisualElementFrameInformation"),
        orig.node().field("VisualElementFrameInformation")
    );
    // the member list was emptied and refilled: same members (order is
    // free), same trailer
    let (m, fields) = diff(&orig, &e);
    let m: Vec<u32> = m
        .into_iter()
        .filter(|id| sorted(orig.member(*id).unwrap()) != sorted(e.member(*id).unwrap()))
        .collect();
    assert!(m.is_empty() && fields.is_empty(), "{m:?} {fields:?}");
}

#[test]
fn set_read_sync_and_undo_in_a_document() {
    let (mut doc, page) = doc_with_page();
    let (target, _) = doc.add_page("Target", (400, 300)).unwrap();
    doc.set_page_interface(target, "VAR_IN_OUT\n\trValue : REAL; (* the value *)\nEND_VAR\nVAR_INPUT\n\txOn, xOff : BOOL := TRUE;\n\tsText : STRING(80);\nEND_VAR\n")
        .unwrap();
    let (f, _) = doc
        .create_element(page, "Basis/Frame", Point::new(10, 10), None)
        .unwrap();
    doc.clear_history();
    let before = doc.clone();
    let mut params = parse_interface(doc.page(target).unwrap().interface());
    assert_eq!(params.len(), 4);
    params[0].value_expression = Some("GVL.rTemp".into());
    params[1].value_expression = Some("TRUE".into());
    doc.set_frame_references(
        page,
        f,
        &[FrameReference {
            visu_name: "Target".into(),
            parameters: params.clone(),
        }],
    )
    .unwrap();
    let e = doc.page(page).unwrap().element(f).unwrap();
    assert_eq!(frames::frame_references(e)[0].parameters, params);
    assert_eq!(
        e.member_str(frames::parameter_id(0, "rValue")),
        Some("GVL.rTemp")
    );
    assert!(!e.has_member(frames::parameter_id(0, "sText")));
    assert_eq!(
        frames::parameter_id(0, "rValue"),
        visusys_schema::Repository::frame_parameter_id(0, "rValue")
    );
    let a = &access::frame_references(e)[0];
    assert_eq!(a.parameters[0].type_class, "Reference");
    assert_eq!(a.parameters[2].type_class, "Bool");
    assert_eq!(a.parameters[3].iec_type, "STRING(80)");
    // the interface changes: rValue renamed, new parameter; sync keeps
    // values by name
    doc.set_page_interface(
        target,
        "VAR_IN_OUT\n\trOther : LREAL;\nEND_VAR\nVAR_INPUT\n\txOn : BOOL;\n\tiNew : INT;\nEND_VAR",
    )
    .unwrap();
    let rep = doc.sync_frame_references(None).unwrap();
    assert!(!rep.is_empty());
    let e = doc.page(page).unwrap().element(f).unwrap();
    let r = &frames::frame_references(e)[0];
    let names: Vec<_> = r.parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["rOther", "xOn", "iNew"]);
    assert_eq!(r.parameters[1].value_expression.as_deref(), Some("TRUE"));
    assert_eq!(r.parameters[0].value_expression, None);
    assert!(!e.has_member(frames::parameter_id(0, "rValue")));
    // nothing more to sync
    assert!(doc.sync_frame_references(Some(page)).unwrap().is_empty());
    while doc.can_undo() {
        doc.undo().unwrap();
    }
    assert!(doc == before);
}

#[test]
fn tab_control_keeps_tab_structs() {
    let (mut doc, page) = doc_with_page();
    let (t, _) = doc
        .create_element(
            page,
            "Allgemeine_Steuerelemente/Registerkarten",
            Point::new(0, 0),
            None,
        )
        .unwrap();
    let refs = vec![
        FrameReference {
            visu_name: "A".into(),
            parameters: vec![FrameParameter {
                name: "x".into(),
                iec_type: "BOOL".into(),
                scope: ParamScope::VarInput,
                value_expression: Some("TRUE".into()),
            }],
        },
        FrameReference {
            visu_name: "B".into(),
            parameters: Vec::new(),
        },
    ];
    doc.set_frame_references(page, t, &refs).unwrap();
    let e = doc.page(page).unwrap().element(t).unwrap();
    assert_eq!(frames::frame_references(e), refs);
}

#[test]
fn interface_parser_is_tolerant() {
    let p = parse_interface(
        "{attribute 'x'}\nVAR_IN_OUT CONSTANT\n  a : INT; // c\nEND_VAR\nVAR\n  hidden : INT;\nEND_VAR\n(* VAR_INPUT x : BOOL; END_VAR *)\nVAR_INPUT\n  b,c : ARRAY[0..2] OF BOOL;\n  d : Lib.FbX := (a := 1);\nEND_VAR\nVAR_OUTPUT q : INT; END_VAR",
    );
    let v: Vec<_> = p
        .iter()
        .map(|x| (x.name.as_str(), x.iec_type.as_str(), x.scope))
        .collect();
    assert_eq!(
        v,
        vec![
            ("a", "INT", ParamScope::VarInOut),
            ("b", "ARRAY[0..2] OF BOOL", ParamScope::VarInput),
            ("c", "ARRAY[0..2] OF BOOL", ParamScope::VarInput),
            ("d", "Lib.FbX", ParamScope::VarInput),
            ("q", "INT", ParamScope::VarOutput),
        ]
    );
    assert!(parse_interface("garbage ;;: END_VAR VAR_INPUT").is_empty());
    // last declaration without ';', REFERENCE TO stored like VAR_IN_OUT
    let p = parse_interface(
        "VAR_INPUT
	r : REFERENCE TO Lib.T;
	x : BOOL
END_VAR",
    );
    assert_eq!(
        p.iter()
            .map(|x| (x.name.as_str(), x.iec_type.as_str(), x.scope))
            .collect::<Vec<_>>(),
        vec![
            ("r", "Lib.T", ParamScope::VarInOut),
            ("x", "BOOL", ParamScope::VarInput)
        ]
    );
}

// ------------------------------------------------------------------ corpus

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == ".dump") {
                continue;
            }
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml")) {
            out.push(p);
        }
    }
}

/// The project a file belongs to: the parent of its `project-view`
/// ancestor, else its directory.
fn project_of(p: &Path) -> PathBuf {
    let mut cur = p.parent();
    while let Some(d) = cur {
        if d.file_name().is_some_and(|n| n == "project-view") {
            return d.parent().unwrap_or(d).to_path_buf();
        }
        cur = d.parent();
    }
    p.parent().unwrap_or(p).to_path_buf()
}

/// Per parameter: name, Flags, TypeClass, QualifiedName, Name, TypeNodeId,
/// TypeNodeIdLong, AcceptsExpression, value.
fn signature(vn: &Node) -> Vec<String> {
    let t = |n: &Node, p: &str| {
        n.at(p)
            .map(|x| match x.value() {
                Some(v) => v.to_text().into_owned(),
                None if x.is_null() => "<null>".into(),
                None => "<node>".into(),
            })
            .unwrap_or_else(|| "<absent>".into())
    };
    let mut v = vec![
        format!("refs={}", t(vn, "VisNodeRefs33")),
        format!("name={}", t(vn, "TypeNodeName")),
        format!("id={}", t(vn, "TypeNodeIdLong")),
    ];
    for c in vn
        .field("TypeNodeChildren")
        .map(Node::children)
        .unwrap_or(&[])
    {
        if c.type_name() != Some(class::BASIC_TYPE_NODE) {
            v.push(format!("struct {}", t(c, "TypeNodeName")));
            continue;
        }
        v.push(
            [
                "TypeNodeName",
                "Flags",
                "TypeNodeType/TypeClass",
                "TypeNodeType/QualifiedName",
                "TypeNodeType/Name",
                "TypeNodeId",
                "TypeNodeIdLong",
                "BasicTypeNodeAcceptsExpression",
                "BasicTypeNodeValue",
            ]
            .iter()
            .map(|p| t(c, p))
            .collect::<Vec<_>>()
            .join("|"),
        );
    }
    v
}

fn strip_attrs(n: &Node) -> Node {
    let mut n = n.clone();
    fn rec(n: &mut Node) {
        if let Some(a) = n.at_mut("TypeNodeAttributes/TypeNodeAttributesData")
            && let Some(e) = a.entries_mut()
        {
            e.clear();
        }
        if let Some(c) = n.children_mut() {
            for x in c {
                rec(x);
            }
        }
    }
    rec(&mut n);
    sorted(&n)
}

#[test]
fn corpus_frames_regenerate_from_target_interfaces() {
    let Ok(var) = std::env::var("VISUSYS_CORPUS") else {
        eprintln!("VISUSYS_CORPUS not set: frame corpus test skipped");
        return;
    };
    let mut files = Vec::new();
    for d in var.split(';').filter(|s| !s.is_empty()) {
        walk(Path::new(d), &mut files);
    }
    // project → visu name → interface text; plus the frames
    let mut interfaces: HashMap<PathBuf, HashMap<String, String>> = HashMap::new();
    let mut frame_elems: Vec<(PathBuf, Element)> = Vec::new();
    for f in &files {
        let Ok(bytes) = std::fs::read(f) else {
            continue;
        };
        if !bytes
            .windows(36)
            .any(|w| w == b"f18bec89-9fef-401d-9953-2f11739a6808")
        {
            continue;
        }
        let Ok(doc) = Document::from_native(&bytes, schema()) else {
            continue;
        };
        let proj = project_of(f);
        for p in doc.pages() {
            interfaces
                .entry(proj.clone())
                .or_default()
                .insert(p.name().to_string(), p.interface().to_string());
            for id in p.all_ids() {
                let e = p.element(id).unwrap();
                if e.has_member(ids::REFERENCES) {
                    frame_elems.push((proj.clone(), e.clone()));
                }
            }
        }
    }
    let mut total = 0usize;
    let mut resolvable = 0usize;
    let mut semantic = 0usize;
    let mut exact = 0usize;
    let mut tree_copy_equal = 0usize;
    let mut tree_copy_values_only = 0usize;
    let mut tree_semantic = 0usize;
    let mut tree_reasons: BTreeMap<&str, usize> = BTreeMap::new();
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for (proj, e) in &frame_elems {
        let tree = e.member(ids::REFERENCES).unwrap();
        let Some(template) = tree
            .field("TypeNodeChildren")
            .and_then(|c| {
                c.children()
                    .iter()
                    .find(|x| x.type_name() == Some(class::DYNAMIC_ARRAY_NODE))
            })
            .and_then(|d| d.field("ChildTemplate"))
            .cloned()
        else {
            continue;
        };
        let tree_items: Vec<Node> = tree
            .field("TypeNodeChildren")
            .and_then(|c| {
                c.children()
                    .iter()
                    .find(|x| x.type_name() == Some(class::DYNAMIC_ARRAY_NODE))
            })
            .and_then(|d| d.field("TypeNodeChildren"))
            .map(|c| c.children().to_vec())
            .unwrap_or_default();
        for r in access::frame_references(e) {
            total += 1;
            let Some(stored) = e.member(reference_id(r.index)) else {
                continue;
            };
            let mut sv = stored.clone();
            sv.set_name(None);
            if let Some(t) = tree_items.get(r.index) {
                if sorted(t) == sorted(&sv) {
                    tree_copy_equal += 1;
                } else {
                    let novalue = |n: &Node| {
                        signature(n)
                            .into_iter()
                            .map(|l| l.rsplit_once('|').map_or(l.clone(), |(a, _)| a.to_string()))
                            .collect::<Vec<_>>()
                    };
                    if novalue(t) == novalue(&sv) {
                        tree_copy_values_only += 1;
                    }
                }
            }
            let Some(itf) = interfaces.get(proj).and_then(|m| m.get(&r.visualization)) else {
                continue;
            };
            resolvable += 1;
            let values: HashMap<String, Option<String>> = r
                .parameters
                .iter()
                .map(|p| (p.name.clone(), p.value.clone()))
                .collect();
            let spec = FrameReference {
                visu_name: r.visualization.clone(),
                parameters: frames::interface_frame_parameters(itf)
                    .into_iter()
                    .map(|mut p| {
                        p.value_expression = values.get(&p.name).cloned().flatten();
                        p
                    })
                    .collect(),
            };
            let tab = stored
                .field("TypeNodeChildren")
                .and_then(|c| {
                    c.children()
                        .iter()
                        .find(|x| x.type_name() != Some(class::BASIC_TYPE_NODE))
                })
                .cloned();
            if let Some(stored_tree) = tree_items.get(r.index) {
                let blank = FrameReference {
                    visu_name: spec.visu_name.clone(),
                    parameters: spec
                        .parameters
                        .iter()
                        .map(|p| FrameParameter {
                            value_expression: None,
                            ..p.clone()
                        })
                        .collect(),
                };
                let g = frames::reference_node(&template, r.index, &blank, tab.clone());
                if signature(&g) == signature(stored_tree) {
                    tree_semantic += 1;
                } else {
                    let nv = |n: &Node| {
                        signature(n)
                            .into_iter()
                            .map(|l| l.rsplit_once('|').map_or(l.clone(), |(a, _)| a.to_string()))
                            .collect::<Vec<_>>()
                    };
                    let k = if nv(&g) == nv(stored_tree) {
                        "tree copy: stored values present"
                    } else {
                        "tree copy: structure differs"
                    };
                    if std::env::var("VISUSYS_FRAME_DEBUG").is_ok()
                        && tree_reasons.get(k).copied().unwrap_or(0) < 2
                    {
                        let (a, b) = (signature(&g), signature(stored_tree));
                        eprintln!(
                            "    tree {k}: gen {a:?}
         stored {b:?}"
                        );
                    }
                    *tree_reasons.entry(k).or_default() += 1;
                }
            }
            let generated = frames::reference_node(&template, r.index, &spec, tab);
            let (a, b) = (signature(&generated), signature(&sv));
            if a == b {
                semantic += 1;
                if strip_attrs(&generated) == strip_attrs(&sv) {
                    exact += 1;
                } else {
                    *reasons.entry("other field differs".into()).or_default() += 1;
                }
                continue;
            }
            let pa: Vec<&str> = a
                .iter()
                .skip(3)
                .map(|s| s.split('|').next().unwrap_or(""))
                .collect();
            let pb: Vec<&str> = b
                .iter()
                .skip(3)
                .map(|s| s.split('|').next().unwrap_or(""))
                .collect();
            let reason = if pa != pb {
                "parameter list differs (interface changed after the frame was configured)"
            } else {
                let diff = a
                    .iter()
                    .zip(&b)
                    .skip(3)
                    .find(|(x, y)| x != y)
                    .map(|(x, y)| {
                        let fx: Vec<&str> = x.split('|').collect();
                        let fy: Vec<&str> = y.split('|').collect();
                        let names = [
                            "name",
                            "Flags",
                            "TypeClass",
                            "QualifiedName",
                            "Name",
                            "TypeNodeId",
                            "IdLong",
                            "AcceptsExpression",
                            "Value",
                        ];
                        fx.iter()
                            .zip(&fy)
                            .position(|(p, q)| p != q)
                            .map(|i| names[i])
                            .unwrap_or("?")
                    })
                    .unwrap_or("header");
                match diff {
                    "Value" => "stored value differs (stale BasicTypeNodeValue)",
                    "QualifiedName" | "Name" => "type text differs",
                    "TypeClass" => "type class differs",
                    "Flags" => "scope differs",
                    "TypeNodeId" => "TypeNodeId numbering differs",
                    _ => "other",
                }
            };
            if std::env::var("VISUSYS_FRAME_DEBUG").is_ok()
                && reasons.get(reason).copied().unwrap_or(0) < 3
            {
                let d: Vec<_> = a.iter().zip(&b).filter(|(x, y)| x != y).collect();
                eprintln!(
                    "    generated {pa:?}
    stored    {pb:?}"
                );
                eprintln!("  example [{reason}] {}: {d:?}", r.visualization);
            }
            *reasons.entry(reason.into()).or_default() += 1;
        }
    }
    let pct = |n: usize, d: usize| {
        if d == 0 {
            0.0
        } else {
            100.0 * n as f64 / d as f64
        }
    };
    eprintln!(
        "frames: {} elements, {} references, {} with target interface in the same project; \
         semantic match {} ({:.2} %), structural match ignoring attribute dictionaries {} ({:.2} %); \
         m_References tree copy equal to the reference member: {} ({:.2} %), differing only in parameter values: {}",
        frame_elems.len(),
        total,
        resolvable,
        semantic,
        pct(semantic, resolvable),
        exact,
        pct(exact, resolvable),
        tree_copy_equal,
        pct(tree_copy_equal, total),
        tree_copy_values_only
    );
    eprintln!(
        "frames: generated m_References tree copies matching the stored ones: {} ({:.2} % of resolvable)",
        tree_semantic,
        pct(tree_semantic, resolvable)
    );
    for (k, v) in &tree_reasons {
        eprintln!("  {k}: {v}");
    }
    for (k, v) in &reasons {
        eprintln!("  mismatch: {k}: {v}");
    }
    assert!(resolvable > 0);
}
