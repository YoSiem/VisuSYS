# Visualization editor clipboard

When visual elements are copied in the CODESYS visualization editor (verified on
CODESYS 3.5.22.30 with Visualization 4.10.0.0), the clipboard receives one useful format,
the registered format **`System.Byte[]`** (plus two OLE bookkeeping formats that a writer
does not need). Its content is a .NET byte-array wrapper around one
[binary archive](archive-binary.md) per copied top-level element. An external program that
puts only this format on the clipboard gets a normal paste.

> Learned from captured clipboard data and exports of a throwaway test project; nothing was
> decompiled. Accessing the Windows clipboard is not part of `visusys-archive`; the crate
> only encodes and decodes the bytes.

## Wrapper

| offset | bytes | meaning |
|---|---|---|
| 0 | `96 A7 9E FD 13 3B 70 43 A6 79 56 10 6B B2 88 FB` | GUID `{FD9EA796-3B13-4370-A679-56106BB288FB}` (.NET "serialized object" marker) |
| 16 | `00 01000000 FFFFFFFF 01000000 00000000` | .NET binary-formatter header |
| 33 | `0F 01000000 <i32 len> 02` | byte array record, `len` bytes |
| 43 | `len` bytes | payload |
| 43 + len | `0B` | end of message |

## Payload

One archive per top-level selected element, back to back in z-order, without count or
separator; a group is one archive whose children are nested. CODESYS uses one string table
for the whole copy operation, and archive *k* contains the table as it stood after writing
archives 0…*k* (cumulative). Independent tables per archive are accepted on paste as well.

Root of each archive: class `{11e21b55-ad96-4a26-93ee-d77f4590ff42}` with the fields
`Hotkeys` (null), `Elem` (the visual element, class `{f86c2928-…}`) and `EditorGuid`
(GUID of the source visualization; ignored on paste). `Elem` is the same object as the
element inside `VisualElemList/VisualElementList` of the visualization's native XML.
CODESYS regenerates the element GUID, `VisualElementId`, `GenElemInst_N` identifier and
owner GUID on paste.

## XML ⇄ clipboard

The object model is identical; the encodings differ only in typing
(see [archive-binary.md](archive-binary.md)): `string` ↔ `System.String`, primitives as text
↔ raw bytes. When an element from an export is compared with its clipboard copy, these
differences remain and are not format differences:

* **member order** — exports list `VisualElemMemberList` sorted by the decimal id text, the
  clipboard keeps the editor's order (both are accepted on paste);
* **hashtable order** — `System.Collections.Hashtable` and the type-node attribute
  dictionary `{02a85e84-…}` enumerate in no stable order;
* **line breaks** — cts project-view files turn every CRLF inside strings into LF;
* `__StaticElementMember` (id 2597686782) was present on an exported group but missing in
  its clipboard copy.

With these normalizations, of the 16 copied elements in the 14 payloads captured on
3.5.22.30, 12 equal their counterpart in the export of the source visualization, the group
equals it except for `__StaticElementMember`, and three were changed after the copy (one
moved and recoloured, two grouped, which makes their coordinates group-relative).

## API (`visusys_archive::clipboard`)

| item | purpose |
|---|---|
| `FORMAT_NAME` | `"System.Byte[]"` — register this name; never persist the numeric format id |
| `decode_clipboard(bytes) -> Vec<Node>` | one root per archive (wrapper optional) |
| `encode_clipboard(&[Node]) -> Vec<u8>` | canonical CODESYS encoding with shared cumulative table, wrapped; accepts XML- or binary-form trees |
| `ClipboardPayload::parse` / `to_bytes` | lossless: each archive keeps its own table |
| `element_root(elem, editor_guid)` / `element_of(root)` | build / open the `{11e21b55}` root |
| `unwrap_dotnet` / `wrap_dotnet` | the .NET wrapper alone |

```rust
use visusys_archive::{clipboard, convert, xml::XmlDocument, Guid};

let doc = XmlDocument::parse(&std::fs::read("Visu.xml")?)?;
let elem = doc.root.at("Object/VisualElemList/VisualElementList[0]").unwrap();
let blob = clipboard::encode_clipboard(&[clipboard::element_root(
    convert::to_binary_form(elem)?, Guid::NIL)])?;
// put `blob` on the clipboard as "System.Byte[]"
```

## Verification

`crates/visusys-archive/tests/fixtures/clipboard/` holds the 15 captured payloads
(14 from 3.5.22.30, one group copied in 3.5.21.50 kept for the format round trip only) and
the native XML export of the source visualization. `cargo test -p visusys-archive --test
clipboard` checks:

* all 15 payloads re-encode byte-identically, both losslessly and through the canonical
  encoder (which confirms the string numbering rule, including cumulative tables);
* XML elements equal their clipboard copies (12 of 16 exactly, the rest explained above);
* every element of the export survives XML → clipboard → XML unchanged and serializes to
  the same XML text.

Open questions: whether CODESYS validates the archive checksums; the paste offset rule
(+10/+20 px observed); behaviour of releases after 3.5.22.30.
