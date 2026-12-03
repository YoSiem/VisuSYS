//! Clipboard payloads captured from CODESYS 3.5.22.30 (throwaway test
//! project) and the native XML export of the visualization they were copied
//! from. `f_sp21_group_copied_in_SP21.bin` was captured with 3.5.21.50 and is
//! included for the format-level round trip only.

use std::collections::HashMap;
use std::path::PathBuf;

use visusys_archive::clipboard::{self, ClipboardPayload};
use visusys_archive::xml::XmlDocument;
use visusys_archive::{Guid, Node, convert};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clipboard")
}

fn payloads() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(fixtures())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "bin"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn all_payloads_reencode_byte_identically() {
    let all = payloads();
    assert_eq!(all.len(), 15);
    for (name, blob) in &all {
        // lossless path: each archive with its own (cumulative) table
        let p = ClipboardPayload::parse(blob).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(p.wrapped);
        assert_eq!(&p.to_bytes().unwrap(), blob, "{name}: lossless re-encode");
        // canonical path: fresh shared string table, as CODESYS builds it
        let roots = clipboard::decode_clipboard(blob).unwrap();
        assert_eq!(
            &clipboard::encode_clipboard(&roots).unwrap(),
            blob,
            "{name}: canonical encode"
        );
        for r in &roots {
            assert_eq!(r.type_name(), Some(clipboard::ROOT_TYPE));
            assert_eq!(
                clipboard::element_of(r).unwrap().type_name(),
                Some(clipboard::ELEMENT_TYPE)
            );
        }
    }
    let multi = &all.iter().find(|(n, _)| n == "d_multi3").unwrap().1;
    assert_eq!(clipboard::decode_clipboard(multi).unwrap().len(), 3);
}

/// Element with its member list sorted by Id, every dictionary sorted by
/// key and its own name cleared. Two serializations of the same element
/// differ in exactly these orders: the XML export sorts members by decimal
/// Id text while the clipboard keeps editor order, and .NET `Hashtable`
/// enumeration order is not stable between the two serializers.
fn normalized(elem: &Node) -> Node {
    let mut e = elem.clone();
    e.set_name(None);
    sort_members(&mut e);
    sort_hashtables(&mut e);
    e
}

fn sort_members(e: &mut Node) {
    if let Some(list) = e.at_mut("VisualElemMemberList/VisualElemMemberList")
        && let Some(items) = list.children_mut()
    {
        items.sort_by_key(|m| m.field("Id").and_then(Node::as_i64));
    }
    if let Some(children) = e.field_mut("Elements").and_then(Node::children_mut) {
        for c in children {
            sort_members(c);
        }
    }
}

fn sort_hashtables(n: &mut Node) {
    // System.Collections.Hashtable and the type-node attribute dictionary
    // {02a85e84-ef2d-46fc-93f2-acb0bbff3eda} are both hash based.
    if let Some(entries) = n.entries_mut() {
        entries.sort_by_key(|e| e.key.dump());
    }
    if let Some(entries) = n.entries_mut() {
        for e in entries {
            sort_hashtables(&mut e.key);
            sort_hashtables(&mut e.value);
        }
    } else if let Some(children) = n.children_mut() {
        for c in children {
            sort_hashtables(c);
        }
    }
}

fn xml_elements(doc: &XmlDocument) -> HashMap<Guid, Node> {
    let mut map = HashMap::new();
    doc.root.walk(&mut |n| {
        if n.type_name() == Some(clipboard::ELEMENT_TYPE)
            && let Some(g) = n
                .field("VisualElementIdentification")
                .and_then(Node::as_guid)
        {
            let mut c = n.clone();
            c.clear_layout();
            map.insert(g, c);
        }
    });
    map
}

#[test]
fn xml_elements_equal_clipboard_elements() {
    let src = std::fs::read(fixtures().join("VisuMain_v2_with_group.xml")).unwrap();
    let doc = XmlDocument::parse(&src).unwrap();
    assert_eq!(doc.to_bytes(), src);
    let xml = xml_elements(&doc);
    assert!(xml.len() >= 10);
    let mut matched = 0;
    let mut mismatched = Vec::new();
    let mut static_member_only = Vec::new();
    for (name, blob) in payloads() {
        if name.starts_with("f_") {
            continue;
        }
        for root in clipboard::decode_clipboard(&blob).unwrap() {
            let elem = clipboard::element_of(&root).unwrap();
            let g = elem
                .field("VisualElementIdentification")
                .and_then(Node::as_guid)
                .unwrap();
            let Some(x) = xml.get(&g) else { continue };
            // the export is a cts project-view file: cts turns every CRLF
            // inside strings into LF, while CODESYS keeps the original line
            // breaks (both occur), so compare with LF on both sides
            let mut from_xml = convert::to_binary_form(x).unwrap();
            let mut clip = elem.clone();
            convert::normalize_line_breaks(&mut from_xml, convert::LineBreaks::Lf);
            convert::normalize_line_breaks(&mut clip, convert::LineBreaks::Lf);
            if normalized(&from_xml) == normalized(&clip) {
                matched += 1;
                continue;
            }
            // the exported group carries the synthetic member
            // __StaticElementMember (2597686782) that its clipboard copy lacks
            if let Some(items) = from_xml
                .at_mut("VisualElemMemberList/VisualElemMemberList")
                .and_then(Node::children_mut)
            {
                items.retain(|m| m.field("Id").and_then(Node::as_i64) != Some(2597686782));
            }
            if normalized(&from_xml) == normalized(&clip) {
                static_member_only.push(name.clone());
            } else {
                mismatched.push(name.clone());
            }
        }
    }
    eprintln!(
        "{matched} clipboard elements matched their XML counterpart; mismatched: {mismatched:?}"
    );
    // a2: moved and recoloured after the export was taken;
    // c_label, c_polygon: copied before they were grouped (the export holds
    // them inside the group with group-relative coordinates).
    assert_eq!(
        mismatched,
        ["a2_rect_moved_recolored", "c_label", "c_polygon"]
    );
    assert_eq!(static_member_only, ["e_group"]);
    assert_eq!(matched, 12);
}

#[test]
fn xml_to_clipboard_to_xml_is_identity() {
    let src = std::fs::read(fixtures().join("VisuMain_v2_with_group.xml")).unwrap();
    let doc = XmlDocument::parse(&src).unwrap();
    let elems = xml_elements(&doc);
    let mut roots = Vec::new();
    let mut originals = Vec::new();
    for x in elems.values() {
        roots.push(clipboard::element_root(
            convert::to_binary_form(x).unwrap(),
            Guid::NIL,
        ));
        originals.push(x.clone());
    }
    let blob = clipboard::encode_clipboard(&roots).unwrap();
    let back = clipboard::decode_clipboard(&blob).unwrap();
    assert_eq!(back.len(), originals.len());
    for (b, orig) in back.iter().zip(&originals) {
        let mut x = convert::to_xml_form(clipboard::element_of(b).unwrap()).unwrap();
        x.set_name(None);
        assert_eq!(&x, orig);
        // and the element serializes to the same XML as in the export
        let a = visusys_archive::xml::write_fragment(
            &x,
            0,
            visusys_archive::xml::XmlFlavor::ProjectView,
        );
        let o = visusys_archive::xml::write_fragment(
            orig,
            0,
            visusys_archive::xml::XmlFlavor::ProjectView,
        );
        assert_eq!(a, o);
    }
}
