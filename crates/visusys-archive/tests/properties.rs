//! Property tests: randomly built trees survive every codec.

use proptest::prelude::*;
use visusys_archive::xml::{XmlDocument, XmlFlavor};
use visusys_archive::{Entry, Node, binary, clipboard, convert};

fn name() -> impl Strategy<Value = Option<String>> {
    proptest::option::of("[A-Za-z_][A-Za-z0-9_]{0,8}")
}

fn scalar() -> impl Strategy<Value = Node> {
    let text = "[ -~\u{e4}\u{20ac}\t\r\n]{0,12}";
    prop_oneof![
        (name(), text).prop_map(|(n, t)| Node::string(n.as_deref(), t)),
        (name(), any::<i32>()).prop_map(|(n, v)| Node::int(n.as_deref(), v)),
        (name(), any::<i64>()).prop_map(|(n, v)| Node::long(n.as_deref(), v)),
        (name(), any::<bool>()).prop_map(|(n, v)| Node::bool(n.as_deref(), v)),
        (name(), any::<u32>()).prop_map(|(n, v)| Node::uint(n.as_deref(), v)),
        (name(), any::<[u8; 16]>())
            .prop_map(|(n, g)| Node::guid(n.as_deref(), visusys_archive::Guid::from_bytes(g))),
        name().prop_map(|n| Node::null(n.as_deref())),
    ]
}

fn tree() -> impl Strategy<Value = Node> {
    scalar().prop_recursive(4, 48, 6, |inner| {
        prop_oneof![
            (name(), proptest::collection::vec(inner.clone(), 0..6)).prop_map(|(n, f)| {
                Node::object(n.as_deref(), "{0b465b1a-56f7-4156-af53-ee076758cd13}", f)
            }),
            (name(), proptest::collection::vec(inner.clone(), 0..6)).prop_map(|(n, f)| Node::list(
                n.as_deref(),
                "System.Collections.ArrayList",
                f
            )),
            (name(), proptest::collection::vec(any::<i32>(), 0..6)).prop_map(|(n, v)| {
                Node::array(
                    n.as_deref(),
                    "int",
                    v.into_iter().map(|x| Node::int(None, x)).collect(),
                )
            }),
            (
                name(),
                proptest::collection::vec(("[a-z]{1,6}", inner), 0..4)
            )
                .prop_map(|(n, e)| Node::dictionary(
                    n.as_deref(),
                    "System.Collections.Hashtable",
                    e.into_iter()
                        .map(|(k, v)| Entry::new(Node::string(None, k), v))
                        .collect()
                )),
        ]
    })
}

fn root() -> impl Strategy<Value = Node> {
    proptest::collection::vec(tree(), 0..6)
        .prop_map(|f| Node::object(None, "{6198ad31-4b98-445c-927f-3258a0e82fe3}", f))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn xml_writer_and_reader_agree(t in root()) {
        for doc in [XmlDocument::new_project_view(t.clone()), XmlDocument::new_export(vec![(visusys_archive::Guid::NIL, t.clone())])] {
            let text = doc.to_bytes();
            let back = XmlDocument::parse(&text).unwrap();
            prop_assert_eq!(back.to_bytes(), text.clone());
            let mut roots = back.archive_roots().into_iter().cloned().collect::<Vec<_>>();
            let mut r = roots.remove(0);
            if let Node::Object(o) = &mut r { o.extra_attrs.clear(); }
            prop_assert_eq!(&r, &t);
            // no layout hints below the root: the output is canonical
            if doc.flavor == XmlFlavor::ProjectView {
                let hints: usize = back.root.children().iter().map(Node::count_layout_hints).sum();
                prop_assert_eq!(hints, 0);
            }
        }
    }

    #[test]
    fn binary_and_clipboard_roundtrip(t in root()) {
        let bin = convert::to_binary_form(&t).unwrap();
        let bytes = binary::encode_archive(&bin).unwrap();
        let a = binary::BinaryArchive::parse(&bytes).unwrap();
        prop_assert_eq!(&a.root, &bin);
        prop_assert_eq!(a.to_bytes().unwrap(), bytes);
        prop_assert_eq!(convert::to_xml_form(&a.root).unwrap(), t.clone());
        let blob = clipboard::encode_clipboard(&[t.clone(), t.clone()]).unwrap();
        let roots = clipboard::decode_clipboard(&blob).unwrap();
        prop_assert_eq!(roots.len(), 2);
        prop_assert_eq!(&roots[1], &bin);
        prop_assert_eq!(clipboard::encode_clipboard(&roots).unwrap(), blob);
    }
}
