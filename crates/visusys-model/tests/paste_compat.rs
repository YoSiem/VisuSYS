//! Regression for live check A (CODESYS 3.5.22.30 silently ignored the
//! VisuSYS rectangle payload): a payload built for a default rectangle from
//! the template store must have the shape of a CODESYS capture — same .NET
//! wrapper, valid archive header and CRCs, the same root and element fields,
//! the same member ids — and identity fields like CODESYS writes them
//! (element GUID distinct from its owner/editor GUID).

mod common;

use std::collections::HashSet;

use common::*;
use visusys_archive::binary::{MAGIC, crc32};
use visusys_archive::clipboard::{self, ROOT_TYPE};
use visusys_archive::{Guid, Node};
use visusys_model::clipboard::{PayloadOptions, payload_to_elements, selection_to_payload};
use visusys_model::{Document, GuidGen, Point};

fn capture() -> Vec<u8> {
    std::fs::read(archive_fixtures().join("clipboard/a_rect.bin")).unwrap()
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

/// Wrapper + header checks; returns the archive count.
fn check_envelope(blob: &[u8], cap: &[u8]) -> usize {
    // .NET wrapper: marker, NRBF header, array record header identical
    assert_eq!(&blob[..38], &cap[..38], "wrapper prefix");
    let n = u32_at(blob, 38) as usize;
    assert_eq!(n + 44, blob.len(), "wrapper length field");
    assert_eq!(blob[42], cap[42]);
    assert_eq!(*blob.last().unwrap(), 0x0B, "wrapper end byte");
    let inner = clipboard::unwrap_dotnet(blob).unwrap();
    let mut i = 0;
    let mut count = 0;
    while i < inner.len() {
        let a = &inner[i..];
        assert_eq!(&a[..8], &MAGIC, "archive magic");
        let st_len = u32_at(a, 8) as usize;
        let d_len = u32_at(a, 20) as usize;
        assert_eq!(u32_at(a, 16), 0);
        assert_eq!(u32_at(a, 28), 0);
        assert_eq!(&a[32..40], &1u64.to_le_bytes(), "archive version");
        assert_eq!(
            crc32(&a[40..40 + st_len]),
            u32_at(a, 12),
            "string table CRC"
        );
        assert_eq!(
            crc32(&a[40 + st_len..40 + st_len + d_len]),
            u32_at(a, 24),
            "data CRC"
        );
        i += 40 + st_len + d_len;
        count += 1;
    }
    assert_eq!(i, inner.len());
    count
}

fn shape(n: &Node) -> Vec<(Option<String>, Option<String>, std::mem::Discriminant<Node>)> {
    n.children()
        .iter()
        .map(|c| {
            (
                c.name().map(str::to_string),
                c.type_name().map(str::to_string),
                std::mem::discriminant(c),
            )
        })
        .collect()
}

fn guid(n: &Node, f: &str) -> Guid {
    n.field(f).and_then(Node::as_guid).unwrap()
}

fn rect_payload(doc_seed: Option<u64>, payload_seed: Option<u64>) -> (Vec<u8>, Guid) {
    let mut doc = Document::new(schema());
    if let Some(s) = doc_seed {
        doc.set_guid_generator(GuidGen::seeded(s));
    }
    let (pid, _) = doc.add_page("P", (1024, 768)).unwrap();
    let (id, _) = doc
        .create_element(pid, "Basis/Rechteck", Point::new(100, 40), None)
        .unwrap();
    let p = doc.page(pid).unwrap();
    let opts = PayloadOptions {
        seed: payload_seed,
        ..PayloadOptions::default()
    };
    (selection_to_payload(p, &[id], &opts).unwrap(), p.guid())
}

#[test]
fn capture_decodes_and_reencodes_byte_identically() {
    let cap = capture();
    let roots = clipboard::decode_clipboard(&cap).unwrap();
    assert_eq!(clipboard::encode_clipboard(&roots).unwrap(), cap);
}

#[test]
fn default_rectangle_payload_matches_codesys_capture() {
    let cap = capture();
    assert_eq!(check_envelope(&cap, &cap), 1);
    let cap_root = &clipboard::decode_clipboard(&cap).unwrap()[0];
    let cap_elem = clipboard::element_of(cap_root).unwrap();
    // `__StaticElementMember` (CRC 2597686782) is recomputed by CODESYS on
    // paste; its own capture of a rectangle never placed in an editor
    // (research template Rechteck.bin, pastes fine) lacks it too.
    let cap_members: HashSet<u32> = members(&payload_to_elements(&cap).unwrap()[0])
        .into_keys()
        .filter(|&id| id != 2_597_686_782)
        .collect();
    // the seeded cases replay the CLI's `new --seed N --copy` (same seed for
    // the document and the payload), which produced the rejected A01.bin
    let cases: Vec<(Option<u64>, Option<u64>)> = (0..16)
        .map(|s| (Some(s), Some(s)))
        .chain([(None, None), (Some(42), None), (None, Some(1))])
        .collect();
    for (ds, ps) in cases {
        let (blob, page) = rect_payload(ds, ps);
        let ctx = format!("doc seed {ds:?}, payload seed {ps:?}");
        assert_eq!(check_envelope(&blob, &cap), 1, "{ctx}");
        let root = &clipboard::decode_clipboard(&blob).unwrap()[0];
        assert_eq!(root.type_name(), Some(ROOT_TYPE));
        assert_eq!(shape(root), shape(cap_root), "{ctx}: root fields");
        let elem = clipboard::element_of(root).unwrap();
        assert_eq!(elem.type_name(), cap_elem.type_name());
        assert_eq!(shape(elem), shape(cap_elem), "{ctx}: element fields");
        let m: HashSet<u32> = members(&payload_to_elements(&blob).unwrap()[0])
            .into_keys()
            .collect();
        assert!(
            cap_members.is_subset(&m),
            "{ctx}: members missing: {:?}",
            cap_members.difference(&m)
        );
        // identity as CODESYS writes it: owner == editor, element GUID distinct
        let ident = guid(elem, "VisualElementIdentification");
        let owner = guid(elem, "VisualElementOwningObjectGuid");
        let editor = guid(root, "EditorGuid");
        assert!(!ident.is_nil(), "{ctx}");
        assert_eq!(owner, page, "{ctx}");
        assert_eq!(editor, owner, "{ctx}");
        assert_ne!(ident, owner, "{ctx}: element GUID equals its owner GUID");
        let name = elem
            .field("VisualElementIdentifier")
            .and_then(Node::as_str)
            .unwrap();
        assert!(
            name.strip_prefix("GenElemInst_")
                .is_some_and(|n| n.parse::<u32>().is_ok()),
            "{ctx}: {name}"
        );
        let id = elem
            .field("VisualElementId")
            .and_then(Node::as_i64)
            .unwrap();
        assert!(id > 0, "{ctx}");
    }
}

#[test]
fn renewed_guids_never_repeat_guids_of_the_payload() {
    // multi-element selection, document and payload seeded alike
    for s in 0..8 {
        let mut doc = Document::new(schema());
        doc.set_guid_generator(GuidGen::seeded(s));
        let (pid, _) = doc.add_page("P", (1024, 768)).unwrap();
        let mut ids = Vec::new();
        for (k, key) in [
            "Basis/Rechteck",
            "Basis/Ellipse",
            "Allgemeine_Steuerelemente/Schaltflaeche",
        ]
        .iter()
        .enumerate()
        {
            ids.push(
                doc.create_element(pid, key, Point::new(10, 10 + 60 * k as i32), None)
                    .unwrap()
                    .0,
            );
        }
        let p = doc.page(pid).unwrap();
        let before: HashSet<Guid> = ids
            .iter()
            .map(|i| p.element(*i).unwrap().guid().unwrap())
            .collect();
        let opts = PayloadOptions {
            seed: Some(s),
            ..PayloadOptions::default()
        };
        let blob = selection_to_payload(p, &ids, &opts).unwrap();
        let mut seen = HashSet::new();
        for root in clipboard::decode_clipboard(&blob).unwrap() {
            let elem = clipboard::element_of(&root).unwrap();
            let g = guid(elem, "VisualElementIdentification");
            assert_ne!(g, p.guid());
            assert!(!before.contains(&g), "GUID not renewed");
            assert!(seen.insert(g), "duplicate element GUID");
        }
    }
}
