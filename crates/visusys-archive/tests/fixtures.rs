//! CI-safe tests on hand-written, CODESYS-formatted fixtures.

use std::path::PathBuf;

use visusys_archive::binary::{self, BinaryArchive};
use visusys_archive::xml::{XmlDocument, XmlFlavor};
use visusys_archive::{Entry, Guid, Node, NodeKind, clipboard, convert};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/xml")
            .join(name),
    )
    .unwrap()
}

const ELEM: &str = "Object/VisualElemList/VisualElementList[0]";

#[test]
fn project_view_page_roundtrip_and_navigation() {
    let src = fixture("visu_page.xml");
    let doc = XmlDocument::parse(&src).unwrap();
    assert_eq!(doc.flavor, XmlFlavor::ProjectView);
    assert_eq!(doc.to_bytes(), src);
    // canonical CODESYS/cts formatting: no hints below the root element
    let below: usize = doc
        .root
        .children()
        .iter()
        .map(Node::count_layout_hints)
        .sum();
    assert_eq!(below, 0);

    let r = &doc.root;
    assert_eq!(r.at("MetaObject/Name").unwrap().as_str(), Some("VisuTest"));
    assert_eq!(
        r.at("MetaObject/TypeGuid").unwrap().as_guid(),
        Some(Guid::parse("f18bec89-9fef-401d-9953-2f11739a6808").unwrap())
    );
    let elem = r.at(ELEM).unwrap();
    assert_eq!(elem.kind(), NodeKind::Object);
    assert_eq!(
        elem.field("VisualElementTypeName").unwrap().as_str(),
        Some("VisuFbElemSimple")
    );
    assert_eq!(elem.field("ElementVersion").unwrap().as_u8(), Some(1));
    assert_eq!(elem.field("BringToForeground").unwrap().as_str(), Some(""));
    assert!(elem.field("TabOrder").unwrap().is_null());
    let members = elem
        .at("VisualElemMemberList/VisualElemMemberList")
        .unwrap()
        .children();
    let value = |id: i64| {
        members
            .iter()
            .find(|m| m.field("Id").and_then(Node::as_i64) == Some(id))
            .and_then(|m| m.field("Value"))
            .unwrap()
    };
    assert_eq!(value(1649127785).as_i32(), Some(20));
    assert_eq!(value(2812299069).as_u32(), Some(0xFF3080C0));
    assert_eq!(value(390574330).as_str(), Some("T < 5 & %s"));
    assert_eq!(
        value(494569607).at("[0]/CanonicalName").unwrap().as_str(),
        Some("Element-Frame-Color")
    );
    let action = elem
        .at("VisualElementInputActions/{OnMouseClick}/[0]/ToggleVariable")
        .unwrap();
    assert_eq!(action.as_str(), Some("PLC_PRG.xToggle"));

    // a fresh document from the cleaned tree is byte-identical
    let mut root = doc.root.clone();
    root.clear_layout();
    assert_eq!(XmlDocument::new_project_view(root).to_bytes(), src);
}

#[test]
fn export_page_roundtrip_and_equivalence() {
    let src = fixture("visu_page.export");
    let doc = XmlDocument::parse(&src).unwrap();
    assert_eq!(doc.flavor, XmlFlavor::Export);
    assert_eq!(doc.to_bytes(), src);
    let roots = doc.archive_roots();
    assert_eq!(roots.len(), 1);
    // same content as the project-view fixture (apart from xml:space)
    let pv = XmlDocument::parse(&fixture("visu_page.xml")).unwrap();
    let mut a = roots[0].clone();
    if let Node::Object(o) = &mut a {
        o.extra_attrs.clear();
    }
    assert_eq!(a, pv.root);
    // and a fresh .export document is byte-identical
    let mut root = pv.root.clone();
    root.clear_layout();
    let g = Guid::parse("0d6f3a52-1c7e-4b8a-9f2d-3e5a7c9b1d20").unwrap();
    assert_eq!(XmlDocument::new_export(vec![(g, root)]).to_bytes(), src);
}

#[test]
fn editing_writes_canonical_formatting() {
    let src = fixture("visu_page.xml");
    let mut doc = XmlDocument::parse(&src).unwrap();
    let elem = doc.root.at_mut(ELEM).unwrap();
    elem.field_mut("VisualElementId")
        .unwrap()
        .set_i32(7)
        .unwrap();
    let list = elem
        .at_mut("VisualElemMemberList/VisualElemMemberList")
        .unwrap()
        .children_mut()
        .unwrap();
    list.push(Node::object(
        None,
        "{c694e3a2-5c0b-4177-ab35-cb06bd5a6a02}",
        vec![
            Node::long(Some("Id"), 3719097617),
            Node::int(Some("Value"), 45),
        ],
    ));
    let out = doc.to_xml_string();
    assert!(
        out.contains("              <Single Name=\"VisualElementId\" Type=\"int\">7</Single>\n")
    );
    assert!(out.contains(
        "                  <Single Type=\"{c694e3a2-5c0b-4177-ab35-cb06bd5a6a02}\" Method=\"IArchivable\">\n                    <Single Name=\"Id\" Type=\"long\">3719097617</Single>\n                    <Single Name=\"Value\" Type=\"int\">45</Single>\n                  </Single>\n                </List>\n"
    ));
    // everything else unchanged
    let again = XmlDocument::parse(out.as_bytes()).unwrap();
    assert_eq!(again.to_xml_string(), out);
}

#[test]
fn page_element_through_clipboard() {
    let doc = XmlDocument::parse(&fixture("visu_page.xml")).unwrap();
    let mut elem = doc.root.at(ELEM).unwrap().clone();
    elem.clear_layout();
    let bin = convert::to_binary_form(&elem).unwrap();
    assert_eq!(
        bin.field("VisualElementName").unwrap().type_name(),
        Some("System.String")
    );
    let blob = clipboard::encode_clipboard(&[clipboard::element_root(bin, Guid::NIL)]).unwrap();
    assert_eq!(&blob[..16], &clipboard::DOTNET_MARKER);
    let roots = clipboard::decode_clipboard(&blob).unwrap();
    let mut back = convert::to_xml_form(clipboard::element_of(&roots[0]).unwrap()).unwrap();
    back.set_name(None);
    assert_eq!(back, elem);
}

#[test]
fn synthetic_binary_archives_roundtrip() {
    // a descriptor-like tree built through the public API
    let node = |name: &str, id: i64, children: Vec<Node>| {
        Node::object(
            None,
            "{f7e1e748-ea0f-4fcb-b563-94837ee17e8d}",
            vec![
                Node::string(Some("TypeNodeName"), name),
                Node::long(Some("TypeNodeIdLong"), id),
                Node::null(Some("DisplayTextId")),
                Node::list(
                    Some("TypeNodeChildren"),
                    "System.Collections.ArrayList",
                    children,
                ),
                Node::dictionary(
                    Some("TypeNodeAttributesData"),
                    "System.Collections.Hashtable",
                    vec![Entry::new(
                        Node::string(None, "Category"),
                        Node::string(None, "Simple"),
                    )],
                ),
            ],
        )
    };
    let tree = Node::object(
        None,
        "{6b86a9cf-4281-461c-97bf-f6ddbf058f3c}",
        vec![
            Node::array(
                Some("TypeTreeRootNodes"),
                "{f7e1e748-ea0f-4fcb-b563-94837ee17e8d}",
                vec![node(
                    "m_StaticPosition",
                    1,
                    vec![node("iX", 1649127785, vec![])],
                )],
            ),
            Node::string(Some("TypeName"), "VisuFbElemSimple"),
            Node::array(
                Some("Version"),
                "int",
                vec![Node::int(None, 4), Node::int(None, 10)],
            ),
            Node::bool(Some("Visible"), true),
        ],
    );
    let bin = convert::to_binary_form(&tree).unwrap();
    let bytes = binary::encode_archive(&bin).unwrap();
    let a = BinaryArchive::parse(&bytes).unwrap();
    assert_eq!(a.root, bin);
    assert_eq!(a.to_bytes().unwrap(), bytes);
    assert_eq!(binary::encode_archive(&a.root).unwrap(), bytes);
    assert_eq!(convert::to_xml_form(&a.root).unwrap(), tree);
    assert_eq!(
        a.root
            .at("TypeTreeRootNodes[0]/TypeNodeChildren[0]/TypeNodeIdLong")
            .unwrap()
            .as_i64(),
        Some(1649127785)
    );
    let dump = a.root.dump();
    assert!(dump.contains("TypeName : System.String = \"VisuFbElemSimple\""));
}
