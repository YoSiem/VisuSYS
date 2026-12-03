use super::*;
use crate::Node;

fn rt(src: &str) -> XmlDocument {
    let doc = XmlDocument::parse(src.as_bytes()).unwrap();
    assert_eq!(doc.to_xml_string(), src, "round trip");
    doc
}

#[test]
fn project_view_layout() {
    let src = "<?xml version='1.0' encoding='utf-8'?>\n<Single Type=\"{6198ad31-4b98-445c-927f-3258a0e82fe3}\" Method=\"IArchivable\">\n      <Single Name=\"IsRoot\" Type=\"bool\">False</Single>\n      <Single Name=\"Empty\" Type=\"string\" />\n      <Dictionary Type=\"{2c41fa04-1834-41c1-816e-303c7aa2c05b}\" Name=\"Properties\">\n        <Entry>\n          <Key>\n            <Single Type=\"System.Guid\">97c1f2ea-5995-48b9-abd5-a3ab983c5def</Single>\n          </Key>\n          <Value>\n            <Null />\n          </Value>\n        </Entry>\n      </Dictionary>\n      <Array Name=\"Path\" Type=\"string\">\n        <Single Type=\"string\">a &amp; b &lt;c&gt;</Single>\n      </Array>\n    </Single>\n    ";
    let doc = rt(src);
    assert_eq!(doc.flavor, XmlFlavor::ProjectView);
    let r = &doc.root;
    assert_eq!(r.field("IsRoot").unwrap().as_bool(), Some(false));
    assert_eq!(r.field("Empty").unwrap().as_str(), Some(""));
    assert!(
        r.at("Properties/{97c1f2ea-5995-48b9-abd5-a3ab983c5def}")
            .unwrap()
            .is_null()
    );
    assert_eq!(r.at("Path[0]").unwrap().as_str(), Some("a & b <c>"));
    // a fresh document built from the same tree is identical
    let mut root = doc.root.clone();
    root.clear_layout();
    let fresh = XmlDocument::new_project_view(root);
    assert_eq!(fresh.to_xml_string(), src);
}

#[test]
fn export_layout() {
    let src = "<ExportFile>\r\n  <StructuredView Guid=\"{21af5390-2942-461a-bf89-951aaf6999f1}\">\r\n<Single xml:space=\"preserve\" Type=\"{3daac5e4-660e-42e4-9cea-3711b98bfb63}\" Method=\"IArchivable\">\r\n  <Null Name=\"Profile\" />\r\n  <Single Name=\"S\" Type=\"string\"></Single>\r\n  <Dictionary Type=\"{2c41fa04-1834-41c1-816e-303c7aa2c05b}\" Name=\"Properties\" />\r\n</Single>  </StructuredView>\r\n</ExportFile>\r\n";
    let doc = rt(src);
    assert_eq!(doc.flavor, XmlFlavor::Export);
    let roots = doc.archive_roots();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].field("S").unwrap().as_str(), Some(""));
    let mut root = roots[0].clone();
    root.clear_layout();
    let g = crate::Guid::parse("21af5390-2942-461a-bf89-951aaf6999f1").unwrap();
    let fresh = XmlDocument::new_export(vec![(g, root)]);
    assert_eq!(fresh.to_xml_string(), src);
}

#[test]
fn deviations_are_preserved() {
    // odd quoting, attribute order, spacing, entities, comments, tabs, CDATA
    let src = "\u{FEFF}<?xml version=\"1.0\"?>\r\n<!-- c -->\r\n<Root a='1'  b=\"x&quot;y\">\r\n\t<Single Type=\"int\" Name=\"N\">5</Single>\r\n  <Single Name=\"T\" Type=\"string\">x&#10;y&apos;<![CDATA[<z>]]></Single>\r\n  <Null Name=\"A\"/>\r\n  <List Name=\"L\" Type=\"t\">\r\n  </List>\r\n  <Leaf>  </Leaf >\r\n  <!-- between -->\r\n  <Single Name=\"E\" Type=\"string\" Method=\"IArchivable\"></Single>\r\n</Root>\r\n<!-- tail -->\r\n";
    let doc = rt(src);
    let r = &doc.root;
    assert_eq!(r.field("N").unwrap().as_i32(), Some(5));
    assert_eq!(r.field("T").unwrap().as_str(), Some("x\ny'<z>"));
    assert_eq!(r.children().len(), 6);
}

#[test]
fn edits_become_canonical() {
    let src = "<?xml version='1.0' encoding='utf-8'?>\n<Single Type=\"{x}\" Method=\"IArchivable\">\n      <Single Name=\"T\" Type=\"string\">a&#62;b</Single>\n      <Null Name=\"N\"/>\n    </Single>\n    ";
    let mut doc = rt(src);
    doc.root.field_mut("T").unwrap().set_str("q>r").unwrap();
    doc.root
        .children_mut()
        .unwrap()
        .push(Node::int(Some("New"), 3));
    let out = doc.to_xml_string();
    assert!(out.contains("<Single Name=\"T\" Type=\"string\">q&gt;r</Single>"));
    assert!(out.contains("      <Null Name=\"N\"/>\n"));
    assert!(out.contains("\n      <Single Name=\"New\" Type=\"int\">3</Single>\n    </Single>"));
}

#[test]
fn errors_have_positions() {
    for (src, line) in [
        ("<a>\n<b></c></a>", 2),
        ("<a x=1/>", 1),
        ("<a>\n\n&bogus;</a>", 3),
        ("<a></a>junk", 1),
        ("", 1),
        ("<a", 1),
        ("<a b=\"1\" b=\"2\"/>", 1),
    ] {
        let e = XmlDocument::parse(src.as_bytes()).unwrap_err();
        assert_eq!(e.line, line, "{src:?}: {e}");
    }
    let e = XmlDocument::parse(&[b'<', b'a', b'>', 0xFF, b'<']).unwrap_err();
    assert_eq!(e.offset, 3);
}

#[test]
fn depth_limit() {
    let deep = "<a>".repeat(300) + &"</a>".repeat(300);
    let e = XmlDocument::parse(deep.as_bytes()).unwrap_err();
    assert!(e.message.contains("depth"));
    let ok = "<a>".repeat(100) + &"</a>".repeat(100);
    assert!(XmlDocument::parse(ok.as_bytes()).is_ok());
}
