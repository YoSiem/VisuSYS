# CODESYS archive XML

CODESYS 3.5 serializes project objects (POUs, visualizations, folders, devices …) through
one generic mechanism, the *archive*. The same object graph appears in three encodings:

* **native XML** — the IDE's `.export` files (*Project → Export*), and the per-object XML
  files that the `cts` text-sync tool writes into its `project-view` folder;
* **binary archives** — the visual element repository and the clipboard
  (see [archive-binary.md](archive-binary.md) and [clipboard.md](clipboard.md)).

This page describes the XML encoding and how `visusys-archive` reads and writes it.

> Everything here was learned from data files written by CODESYS (exports, project-view
> files, repository files). Nothing was decompiled.

## Object model

| XML | meaning | `visusys_archive::Node` |
|---|---|---|
| `<Single Name="X" Type="int">5</Single>` | scalar field | `Node::Scalar` |
| `<Single Name="X" Type="{class-guid}" Method="IArchivable">…</Single>` | nested object; children are its fields, in order | `Node::Object` |
| `<Null Name="X" />` | field explicitly null | `Node::Null` |
| `<List Name="X" Type="System.Collections.ArrayList">…</List>` | list | `Node::List` (`ListKind::List`) |
| `<List2 Name="X">…</List2>` | list without element type | `Node::List` (`ListKind::List2`) |
| `<Array Name="X" Type="System.Guid">…</Array>` | typed array (`Type` = element type) | `Node::Array` |
| `<Array Name="X" Type="byte">base64</Array>` | byte array as base64 text | `Node::Array` with `ArrayContent::Base64` |
| `<Dictionary Type="T" Name="X"><Entry><Key>…</Key><Value>…</Value></Entry>…</Dictionary>` | dictionary / hashtable | `Node::Dictionary` (`DictKind::Dictionary`) |
| `<Dictionary2 Name="X">…</Dictionary2>` | dictionary without type | `Node::Dictionary` (`DictKind::Dictionary2`) |
| anything else (`ExportFile`, `StructuredView`, irregular constructs) | — | `Node::Element` (generic, lossless) |

List items, array elements, dictionary keys and values have no `Name`.

**Scalar types.** `Type` holds a .NET type name: `string`, `bool`, `byte`, `short`, `ushort`,
`int`, `uint`, `long`, `ulong`, `float`, `double`, `System.Guid`, `System.DateTime`, or the
class id of an enumeration (`{16f7aa24-…}`), whose value is the member name (`Int`,
`HCENTER`). Value text: booleans `True`/`False`, decimal numbers, GUIDs in lower-case
`8-4-4-4-12` form, `System.DateTime` as `MM/dd/yyyy HH:mm:ss`. The crate keeps every
scalar as text in XML form; typed getters (`as_i32`, `as_bool`, `as_guid` …) parse on demand
and setters keep the declared type (`set_i64` on a `short` is range-checked).

**Empty, null, absent** are distinct: an empty string is `<Single … Type="string" />` (or
`<Single …></Single>`), a null is `<Null Name="…" />`, an absent field is not written.

Class ids identify .NET classes and are the same in every project, e.g.
`{f86c2928-8614-4cca-824b-e819ac4d58c4}` is a visual element and
`{c694e3a2-5c0b-4177-ab35-cb06bd5a6a02}` one `(Id, Value)` property entry of an element.

## File layouts

Two tools write this XML, with different but fully regular layouts. Both indent by two
spaces per level, put every element on its own line, and escape only `&`, `<`, `>` in text
(`&amp; &lt; &gt;`). Attribute order is fixed per element: `Name Type Method` for `Single`,
`Type Name` for `Dictionary`, extra attributes such as `xml:space` first.

### `.export` (IDE)

* UTF-8 without BOM, no XML declaration, CRLF line endings, final CRLF.
* Root `<ExportFile>`, one `<StructuredView Guid="{…}">` per exported object.
* Inside each view the archive root `<Single xml:space="preserve" …>` **starts again at
  column 0**, and the view's end tag follows the root's end tag on the same line:
  `</Single>  </StructuredView>`.
* An empty scalar is written `<Single Name="X" Type="string"></Single>`; every other empty
  element self-closes with a space: `<Null Name="X" />`.
* Strings keep their line breaks verbatim (CRLF or LF, as the source had them).

### cts `project-view` files

* `<?xml version='1.0' encoding='utf-8'?>` + LF, LF line endings, no final line break.
* The root (one object entry `{6198ad31-…}`) is at column 0, its children at column 6,
  its end tag at column 4, and the file ends with a line break plus four spaces — the
  traces of cutting the entry out of a deeper document.
* Every empty element self-closes: `<Single Name="X" Type="string" />`.
* **cts normalizes line breaks inside strings to LF**; CODESYS itself keeps CRLF where the
  source had it. Content compared across the two must be normalized
  (`convert::normalize_line_breaks`).

## How the crate guarantees byte-identical round trips

`XmlDocument::parse` keeps the text before and after the root verbatim (BOM, declaration,
comments, final line break). The writer re-implements the rules above. While reading, every
element is compared with what the writer would produce; only where a file deviates, a small
**layout hint** is stored on that node:

* the raw start tag (other attribute order, quoting, spacing),
* the raw end tag,
* the empty-element form (`<a />` vs `<a></a>`),
* the raw escaped text (character references, CDATA, comments inside text),
* the child / end-tag column if not `own column + 2` / `own column`,
* the raw whitespace between children if it is not "newline + spaces".

When writing, each hint is validated against the current node (same attributes, same child
count, text that decodes to the current value …) and ignored if it no longer fits. Edited
and newly created nodes are therefore written in canonical CODESYS formatting, untouched
nodes byte-for-byte as read. Hints never take part in equality (`Node: PartialEq` is
structural). `Node::clear_layout` drops them; `Node::count_layout_hints` counts them.

New documents: `XmlDocument::new_project_view(root)` and
`XmlDocument::new_export(vec![(guid, root)])` produce exactly the layouts above.

## API sketch

```rust
use visusys_archive::{xml::XmlDocument, Node};

let mut doc = XmlDocument::parse(&std::fs::read("Visu.xml")?)?;
let elems = doc.root.at_mut("Object/VisualElemList/VisualElementList").unwrap();
for e in elems.children_mut().unwrap() {
    let name = e.field("VisualElementName").and_then(Node::as_str);
    // …
}
std::fs::write("Visu.xml", doc.to_bytes())?;
```

Path syntax of `Node::at`: field names separated by `/`, `[n]` for the n-th child,
`{key}` for a dictionary value by key text.

Readers never panic on malformed input: errors carry byte offset, line and column; nesting
depth (default 256) and input size (default 1 GiB) are limited (`xml::ReadOptions`).

## Verification

```text
cargo test --release -p visusys-archive --test corpus -- --nocapture
```

The test reads every `*.xml` file below the directories in `VISUSYS_CORPUS`
(semicolon-separated) and requires `to_bytes(parse(file)) == file`. On the development
machine the corpus was 5,907 files (1.5 GB: 5,796 project-view files, 96 IDE exports and
15 other XML files such as style and HTML5-control definitions): **5,907 / 5,907
byte-identical**, 13.4 million nodes of which 6,294 carry a layout hint; 5,755 files need no
hint below their root element. Hand-written fixtures in
`crates/visusys-archive/tests/fixtures/xml/` cover both layouts in CI, and a property test
writes random trees in both layouts and reads them back.

Performance (release build): the largest file, a 33.7 MB `.export` with 292 k nodes, parses
in ~145 ms and is written in ~55 ms.
