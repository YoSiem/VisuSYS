//! Hostile input never panics; the JSON tree mapping is lossless.

mod common;

use proptest::prelude::*;
use visusys_archive::{ArrayContent, Attr, DictKind, Entry, Guid, ListKind, Node, Value};
use visusys_model::Document;
use visusys_model::clipboard::payload_to_elements;
use visusys_model::jsontree::{node_from_json, node_to_json};

fn mutate(base: &[u8], edits: &[(usize, u8)], cut: usize) -> Vec<u8> {
    let mut v = base.to_vec();
    for &(i, b) in edits {
        if !v.is_empty() {
            let k = i % v.len();
            v[k] = b;
        }
    }
    let n = v.len();
    v.truncate(n.saturating_sub(cut % (n + 1)));
    v
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn arbitrary_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = payload_to_elements(&bytes);
        let _ = Document::from_native(&bytes, common::schema());
        if let Ok(s) = std::str::from_utf8(&bytes) {
            let _ = Document::from_project_json(s, common::schema());
        }
    }

    #[test]
    fn mutated_fixtures_never_panic(
        which in 0usize..15,
        edits in prop::collection::vec((any::<usize>(), any::<u8>()), 0..8),
        cut in any::<usize>()
    ) {
        let p = common::payloads();
        let (_, blob) = &p[which % p.len()];
        let _ = payload_to_elements(&mutate(blob, &edits, cut % 64));
        let xml = common::native_export();
        let m = mutate(&xml, &edits, cut % 64);
        if let Ok(doc) = Document::from_native(&m, common::schema()) {
            let _ = doc.to_native();
            let _ = doc.to_project_json();
        }
        let json = Document::from_native(&xml, common::schema()).unwrap().to_project_json().unwrap();
        let mj = mutate(json.as_bytes(), &edits, cut % 64);
        if let Ok(s) = std::str::from_utf8(&mj) {
            let _ = Document::from_project_json(s, common::schema());
        }
    }

    #[test]
    fn json_tree_mapping_is_lossless(n in node_strategy()) {
        let j = node_to_json(&n);
        let text = serde_json::to_string_pretty(&j).unwrap();
        let back = node_from_json(&serde_json::from_str(&text).unwrap()).unwrap();
        prop_assert_eq!(back, n);
    }
}

fn name() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[A-Za-z][A-Za-z0-9_]{0,6}")
}

fn value() -> impl Strategy<Value = Value> {
    prop_oneof![
        ".{0,8}".prop_map(Value::Text),
        Just(Value::NullRef),
        any::<bool>().prop_map(Value::Bool),
        any::<i8>().prop_map(Value::I8),
        any::<u8>().prop_map(Value::U8),
        any::<i16>().prop_map(Value::I16),
        any::<u16>().prop_map(Value::U16),
        any::<u16>().prop_map(Value::Char),
        any::<i32>().prop_map(Value::I32),
        any::<u32>().prop_map(Value::U32),
        any::<i64>().prop_map(Value::I64),
        any::<u64>().prop_map(Value::U64),
        any::<u32>().prop_map(|b| Value::F32(f32::from_bits(b))),
        any::<u64>().prop_map(|b| Value::F64(f64::from_bits(b))),
        any::<[u8; 16]>().prop_map(|b| Value::Guid(Guid::from_bytes(b))),
        any::<u64>().prop_map(Value::DateTime),
    ]
}

fn attrs() -> impl Strategy<Value = Vec<Attr>> {
    prop::collection::vec(
        ("[a-z:]{1,6}", ".{0,4}").prop_map(|(a, b)| Attr::new(a, b)),
        0..2,
    )
}

fn node_strategy() -> impl Strategy<Value = Node> {
    let leaf = prop_oneof![
        (name(), "[a-zA-Z.]{1,8}", value(), attrs()).prop_map(|(n, t, v, a)| {
            let mut s = visusys_archive::Scalar::new(n.as_deref(), &t, v);
            s.extra_attrs = a;
            Node::Scalar(s)
        }),
        name().prop_map(|n| Node::null(n.as_deref())),
    ];
    leaf.prop_recursive(4, 48, 6, |inner| {
        prop_oneof![
            (
                name(),
                "\\{[a-f0-9-]{4,8}\\}",
                "[A-Za-z]{1,8}",
                prop::collection::vec(inner.clone(), 0..5),
                attrs()
            )
                .prop_map(|(n, t, m, f, a)| {
                    let mut o = Node::object(n.as_deref(), &t, f);
                    if let Node::Object(x) = &mut o {
                        x.method = m;
                        x.extra_attrs = a;
                    }
                    o
                }),
            (
                name(),
                prop::option::of("[A-Za-z.]{1,8}"),
                any::<bool>(),
                prop::collection::vec(inner.clone(), 0..5)
            )
                .prop_map(|(n, t, two, i)| {
                    let mut l = Node::list(n.as_deref(), "x", i);
                    if let Node::List(x) = &mut l {
                        x.ty = t;
                        x.kind = if two { ListKind::List2 } else { ListKind::List };
                    }
                    l
                }),
            (
                name(),
                "[A-Za-z.]{1,8}",
                prop::collection::vec(inner.clone(), 0..4),
                prop::option::of("[A-Za-z0-9+/=]{0,12}")
            )
                .prop_map(|(n, t, i, b64)| {
                    let mut a = Node::array(n.as_deref(), &t, i);
                    if let (Node::Array(x), Some(b)) = (&mut a, b64) {
                        x.content = ArrayContent::Base64(b);
                    }
                    a
                }),
            (
                name(),
                prop::option::of("[A-Za-z.]{1,8}"),
                any::<bool>(),
                prop::collection::vec((inner.clone(), inner.clone()), 0..3)
            )
                .prop_map(|(n, t, two, e)| {
                    let mut d = Node::dictionary(
                        n.as_deref(),
                        "x",
                        e.into_iter().map(|(k, v)| Entry::new(k, v)).collect(),
                    );
                    if let Node::Dictionary(x) = &mut d {
                        x.ty = t;
                        x.kind = if two {
                            DictKind::Dictionary2
                        } else {
                            DictKind::Dictionary
                        };
                    }
                    d
                }),
            (
                "[A-Za-z]{1,8}",
                attrs(),
                ".{0,6}",
                prop::collection::vec(inner, 0..3)
            )
                .prop_map(|(tag, a, text, c)| {
                    let mut e = visusys_archive::Element::new(tag);
                    e.attrs = a;
                    if c.is_empty() {
                        e.text = text;
                    }
                    e.children = c;
                    Node::Element(e)
                }),
        ]
    })
}
