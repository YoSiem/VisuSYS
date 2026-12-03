//! Readers must never panic on malformed input.

use proptest::prelude::*;
use visusys_archive::binary::{self, BinaryArchive, BinaryReadOptions};
use visusys_archive::xml::XmlDocument;
use visusys_archive::{Node, clipboard, convert};

fn sample_archive() -> Vec<u8> {
    let tree = Node::object(
        None,
        "{x}",
        vec![
            Node::string(Some("S"), "hello"),
            Node::int(Some("I"), -7),
            Node::list(
                Some("L"),
                "System.Collections.ArrayList",
                vec![Node::bool(None, true)],
            ),
            Node::array(
                Some("A"),
                "int",
                vec![Node::int(None, 1), Node::int(None, 2)],
            ),
            Node::null(Some("N")),
        ],
    );
    binary::encode_archive(&convert::to_binary_form(&tree).unwrap()).unwrap()
}

const XML: &str = "<?xml version='1.0' encoding='utf-8'?>\n<Single Type=\"{x}\" Method=\"IArchivable\">\n      <Single Name=\"A\" Type=\"int\">5</Single>\n      <Dictionary Type=\"t\" Name=\"D\">\n        <Entry>\n          <Key>\n            <Single Type=\"string\">k</Single>\n          </Key>\n          <Value>\n            <Null />\n          </Value>\n        </Entry>\n      </Dictionary>\n    </Single>\n    ";

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn xml_reader_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        if let Ok(doc) = XmlDocument::parse(&bytes) {
            // anything that parses must round-trip
            prop_assert_eq!(doc.to_bytes(), bytes);
        }
    }

    #[test]
    fn xml_reader_never_panics_on_mutations(pos in 0usize..XML.len(), b in any::<u8>(), cut in 0usize..XML.len()) {
        let mut bytes = XML.as_bytes().to_vec();
        bytes[pos] = b;
        if let Ok(doc) = XmlDocument::parse(&bytes) {
            prop_assert_eq!(doc.to_bytes(), bytes.clone());
        }
        let _ = XmlDocument::parse(&bytes[..cut]);
    }

    #[test]
    fn binary_reader_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = BinaryArchive::parse(&bytes);
        let mut with_magic = binary::MAGIC.to_vec();
        with_magic.extend_from_slice(&bytes);
        let _ = BinaryArchive::parse(&with_magic);
        let _ = clipboard::decode_clipboard(&bytes);
    }

    #[test]
    fn binary_reader_never_panics_on_mutations(pos in 0usize..200, b in any::<u8>(), cut in 0usize..200) {
        let mut bytes = sample_archive();
        let pos = pos % bytes.len();
        bytes[pos] = b;
        let opts = BinaryReadOptions { verify_checksums: false, ..Default::default() };
        if let Ok((a, _)) = BinaryArchive::parse_prefix(&bytes, &opts) {
            let _ = a.to_bytes();
        }
        let cut = cut % bytes.len();
        let _ = BinaryArchive::parse_prefix(&bytes[..cut], &opts);
        let _ = clipboard::decode_clipboard(&clipboard::wrap_dotnet(&bytes));
    }

    #[test]
    fn guid_parse_never_panics(s in ".{0,40}") {
        let _ = visusys_archive::Guid::parse(&s);
    }
}

#[test]
fn deep_binary_nesting_is_rejected() {
    // 1000 nested single-field objects
    let mut t = binary::StringTable::new_codesys();
    let mut w = binary::TokenWriter::new(&mut t);
    for _ in 0..1000 {
        w.object_start(None, "{x}", 1);
    }
    w.null(None);
    let data = w.finish();
    let st = t.to_bytes();
    let h = binary::Header {
        string_table_len: st.len() as u32,
        string_table_crc: binary::crc32(&st),
        data_len: data.len() as u32,
        data_crc: binary::crc32(&data),
        ..Default::default()
    };
    let mut bytes = h.to_bytes().to_vec();
    bytes.extend_from_slice(&st);
    bytes.extend_from_slice(&data);
    let e = BinaryArchive::parse(&bytes).unwrap_err();
    assert_eq!(e.kind, binary::BinaryErrorKind::DepthExceeded);
}

#[test]
fn huge_counts_are_rejected_without_allocation() {
    let mut t = binary::StringTable::new_codesys();
    let mut w = binary::TokenWriter::new(&mut t);
    w.list_start(None, "L", u32::MAX);
    let data = w.finish();
    let st = t.to_bytes();
    let h = binary::Header {
        string_table_len: st.len() as u32,
        string_table_crc: binary::crc32(&st),
        data_len: data.len() as u32,
        data_crc: binary::crc32(&data),
        ..Default::default()
    };
    let mut bytes = h.to_bytes().to_vec();
    bytes.extend_from_slice(&st);
    bytes.extend_from_slice(&data);
    assert!(matches!(
        BinaryArchive::parse(&bytes).unwrap_err().kind,
        binary::BinaryErrorKind::BadCount(_)
    ));
}
