use super::*;
use crate::{Entry, Guid, Node, convert};

fn sample() -> Node {
    let xml = Node::object(
        None,
        "{6b86a9cf-4281-461c-97bf-f6ddbf058f3c}",
        vec![
            Node::string(Some("Name"), "Button"),
            Node::null(Some("Description")),
            Node::long(Some("TypeNodeIdLong"), 1649127785),
            Node::short(Some("TypeNodeId"), -3),
            Node::bool(Some("Visible"), true),
            Node::scalar(
                Some("TypeClass"),
                "{16f7aa24-038f-444e-9d81-b001bc091d35}",
                "Int",
            ),
            Node::guid(
                Some("G"),
                Guid::parse("3f0cb170-ad60-4e3d-803f-9676b88f799e").unwrap(),
            ),
            Node::array(
                Some("Inputs"),
                "string",
                vec![Node::string(None, "Tap"), Node::string(None, "Toggle")],
            ),
            Node::array(
                Some("Version"),
                "int",
                vec![Node::int(None, 4), Node::int(None, 10)],
            ),
            Node::list(
                Some("TypeNodeChildren"),
                "System.Collections.ArrayList",
                vec![Node::object(
                    None,
                    "{f7e1e748-ea0f-4fcb-b563-94837ee17e8d}",
                    vec![],
                )],
            ),
            Node::dictionary(
                Some("LocalizedName"),
                "System.Collections.Hashtable",
                vec![Entry::new(
                    Node::string(None, "de"),
                    Node::string(None, "Schaltfläche €"),
                )],
            ),
            Node::scalar(Some("F"), "float", "12.5"),
            Node::scalar(Some("D"), "double", "-20"),
            Node::scalar(Some("U"), "ulong", "8606777344"),
            Node::string(Some("Empty"), ""),
        ],
    );
    convert::to_binary_form(&xml).unwrap()
}

#[test]
fn varints() {
    for v in [
        0u64,
        1,
        127,
        128,
        300,
        16383,
        16384,
        u32::MAX as u64,
        u64::MAX,
    ] {
        let mut b = Vec::new();
        write_varint(v, &mut b);
        let mut p = 0;
        assert_eq!(read_varint(&b, &mut p).unwrap(), v);
        assert_eq!(p, b.len());
    }
    let mut p = 0;
    assert_eq!(
        read_varint(&[0xFF; 11], &mut p).unwrap_err().kind,
        BinaryErrorKind::VarintOverflow
    );
    let mut p = 0;
    assert_eq!(
        read_varint(&[0x80], &mut p).unwrap_err().kind,
        BinaryErrorKind::Truncated
    );
}

#[test]
fn roundtrip_and_string_order() {
    let tree = sample();
    let bytes = encode_archive(&tree).unwrap();
    let a = BinaryArchive::parse(&bytes).unwrap();
    assert_eq!(a.root, tree);
    assert_eq!(a.to_bytes().unwrap(), bytes);
    // index 1 is System.String, then first-use order: root type, "Name", "Button", …
    let s: Vec<&str> = a.strings.iter().map(|(_, s)| s).take(5).collect();
    assert_eq!(
        s,
        [
            "System.String",
            "{6b86a9cf-4281-461c-97bf-f6ddbf058f3c}",
            "Name",
            "Button",
            "Description"
        ]
    );
    let h = Header::parse(&bytes).unwrap();
    assert_eq!(h.version, 1);
    assert_eq!(
        h.string_table_crc,
        crc32(&bytes[40..40 + h.string_table_len as usize])
    );
    // back to XML form
    let xml = convert::to_xml_form(&a.root).unwrap();
    assert_eq!(xml.field("Visible").unwrap().as_str(), Some("True"));
    assert_eq!(convert::to_binary_form(&xml).unwrap(), tree);
}

#[test]
fn edits_append_strings() {
    let bytes = encode_archive(&sample()).unwrap();
    let mut a = BinaryArchive::parse(&bytes).unwrap();
    let n = a.strings.len();
    a.root
        .field_mut("Name")
        .unwrap()
        .set_str("NewName")
        .unwrap();
    let b2 = a.to_bytes().unwrap();
    let a2 = BinaryArchive::parse(&b2).unwrap();
    assert_eq!(a2.strings.len(), n + 1);
    assert_eq!(a2.root.field("Name").unwrap().as_str(), Some("NewName"));
}

#[test]
fn checksum_and_structure_errors() {
    let bytes = encode_archive(&sample()).unwrap();
    let mut bad = bytes.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    assert!(matches!(
        BinaryArchive::parse(&bad).unwrap_err().kind,
        BinaryErrorKind::ChecksumMismatch("data")
    ));
    let opts = BinaryReadOptions {
        verify_checksums: false,
        ..Default::default()
    };
    // with checksums off the damaged tail is caught structurally or decodes
    let _ = BinaryArchive::parse_prefix(&bad, &opts);
    assert_eq!(
        BinaryArchive::parse(&bytes[..30]).unwrap_err().kind,
        BinaryErrorKind::Truncated
    );
    let mut extra = bytes.clone();
    extra.push(0);
    assert_eq!(
        BinaryArchive::parse(&extra).unwrap_err().kind,
        BinaryErrorKind::TrailingData
    );
}

#[test]
fn unsupported_nodes() {
    let e = Node::Element(crate::Element::new("ExportFile"));
    assert!(matches!(
        encode_archive(&e),
        Err(EncodeError::Unsupported(_))
    ));
    let bad = Node::scalar(Some("x"), "int", "abc");
    assert!(matches!(encode_archive(&bad), Err(EncodeError::Value(_))));
}

#[test]
fn token_reader_walks_flat() {
    let bytes = encode_archive(&sample()).unwrap();
    let a = BinaryArchive::parse(&bytes).unwrap();
    let h = a.header;
    let data = &bytes[40 + h.string_table_len as usize..];
    let mut r = TokenReader::new(data, &a.strings);
    let mut n = 0;
    while !r.is_at_end() {
        r.next_token().unwrap();
        n += 1;
    }
    assert!(n > 15);
}
