//! Developer tool: lists the elements of a page export with every member
//! (id, member path from the element repository, value).
//!
//! `cargo run -p visusys-render --example dump_page -- <page.export.xml> [GenElemInst_N|type]`

use visusys_archive::Node;
use visusys_render::source::{ElementNode, PageSource};
use visusys_schema::Schema;

fn short(n: &Node) -> String {
    match n {
        Node::Scalar(s) => format!("{}:{}", s.ty, s.value.to_text()),
        Node::Null(_) => "null".into(),
        other => {
            let d = other.dump();
            let one: String = d.split_whitespace().collect::<Vec<_>>().join(" ");
            one.chars().take(400).collect()
        }
    }
}

fn dump(e: &Node, schema: &Schema, filter: Option<&str>, depth: usize) {
    let Some(el) = ElementNode::new(e) else {
        return;
    };
    let show =
        filter.is_none_or(|f| el.identifier() == f || el.type_name().eq_ignore_ascii_case(f));
    if show {
        println!(
            "{:indent$}== {} {} ({})",
            "",
            el.identifier(),
            el.type_name(),
            el.element_name(),
            indent = depth * 2
        );
        let mut ids: Vec<u32> = el.member_ids().collect();
        ids.sort();
        for id in ids {
            let path = schema
                .repository
                .resolve(el.type_name(), id)
                .map(|r| r.path.to_string())
                .unwrap_or_else(|| "?".into());
            println!(
                "{:indent$}  {id:>10} {path:<50} {}",
                "",
                short(el.member(id).unwrap()),
                indent = depth * 2
            );
        }
    }
    for c in el.children() {
        dump(c, schema, filter, depth + 1);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().expect("usage: dump_page <xml> [filter]");
    let page = PageSource::from_xml_file(path.as_ref()).expect("page");
    let schema = Schema::load_installed_or_builtin();
    println!("size {:?}, {} elements", page.size, page.elements.len());
    if let Some(bg) = &page.background {
        println!("background: {}", short(bg));
    }
    for e in &page.elements {
        dump(e, &schema, args.get(1).map(String::as_str), 0);
    }
}
