# CODESYS binary archives

The binary encoding of the archive object graph (see [archive-xml.md](archive-xml.md) for
the object model). It is used by

* the visual element repository under
  `%ProgramData%\CODESYS\Visual Elements\profiles\<profile>\` and
  `…\html5controls\<vendor>\<control>\<version>\`: `<Type>\description`, `inputs`,
  `translatedtexts`, `repositoryinfo`, `profileinfo`
  (`formatinfo`, `interfaceversioninfo` and `timestamp` are plain ASCII);
* the visualization editor clipboard ([clipboard.md](clipboard.md)).

> Learned from the files themselves; nothing was decompiled.

## Layout

All integers little-endian.

| offset | size | content |
|---|---|---|
| 0x00 | 8 | magic `21 1D 30 85 6A FC 6F 07` |
| 0x08 | u32 | S = byte length of the string table |
| 0x0C | u32 | CRC-32 of the string table |
| 0x10 | u32 | 0 |
| 0x14 | u32 | D = byte length of the data section |
| 0x18 | u32 | CRC-32 of the data section |
| 0x1C | u32 | 0 |
| 0x20 | u64 | 1 (format version) |
| 0x28 | S | string table |
| 0x28 + S | D | data: exactly one root token |

The checksums are the standard CRC-32 (IEEE 802.3, as zlib's `crc32`). This holds for all
324 repository files and all clipboard captures examined. Whether CODESYS rejects a wrong
checksum is untested; the writer always computes them.

### Varints

Unsigned LEB128: 7 bits per byte, least significant group first, high bit = more bytes.
Used for every string index, length and count.

### String table

A sequence of `varint index, varint byteLength, UTF-16LE bytes`, indexes 1, 2, 3, … without
gaps. Index 0 is never stored and means "no string" (unnamed list items, keys, values,
the root).

Numbering rule (verified by re-encoding every file): index 1 is always `System.String`,
registered up front even when unused; all other strings are numbered in order of first use
while the tree is written depth-first, using for each token its name, then its type, then
its string value, then its children. There are no duplicates. Several archives written in
one operation (clipboard) share one table, and each archive contains the whole table as it
stood after writing it (cumulative).

### Tokens

`name` and `type` are string indexes.

| tag | layout | XML equivalent |
|---|---|---|
| `D0` | `name type AD raw` | primitive scalar; width from the type name |
| `D0` | `name type 2D index` | string-valued scalar: `System.String`, `System.Guid` (text), enum (member name) |
| `D0` | `name type 1A n token×n` | object with n fields |
| `DA` | `name` | `<Null>` |
| `06` | `name type n token×n` | `<List>` |
| `45` | `name elemtype n …` | `<Array>`: n raw primitives back to back if the element type is a .NET primitive, else n tokens |
| `9A` | `name type n (key value)×n` | `<Dictionary>` |

Primitive widths: `bool` 1 (0/1), `byte`/`sbyte` 1, `short`/`ushort`/`char` 2,
`int`/`uint`/`float` 4, `long`/`ulong`/`double` 8; additionally `System.Guid` 16 (.NET byte
order) and `System.DateTime` 8 are accepted after `AD`. In all files examined, scalar GUIDs
are string references and raw typed arrays only use `int`; that `System.Guid` arrays use
tokens is an assumption (only empty ones were seen). Other tags never occurred and are
reported as errors.

### Differences to XML

| | XML | binary |
|---|---|---|
| string type name | `string` | `System.String` |
| primitives | text (`True`, `-5`) | raw bytes |
| byte arrays | base64 text | raw bytes |
| `List2`, `Dictionary2`, `xml:space` | exist | not observed |

`visusys_archive::convert::{to_binary_form, to_xml_form}` convert whole trees; converting
there and back yields an equal tree.

## Crate mapping

| type / function | purpose |
|---|---|
| `binary::Header` | parse / serialize the 40-byte header |
| `binary::StringTable` | parse / serialize / intern (`new_codesys()` pre-registers `System.String`) |
| `binary::read_varint`, `write_varint` | LEB128 |
| `binary::TokenReader` | pull parser over a data section (`Token::Primitive`, `StringRef`, `ObjectStart`, `Null`, `ListStart`, `ArrayStart`, `DictionaryStart`) |
| `binary::TokenWriter` | push writer interning strings in first-use order |
| `binary::BinaryArchive` | archive ⇄ `Node` tree; `to_bytes()` starts from the archive's own table and reproduces the input exactly |
| `binary::encode_archive` | canonical encoding with a fresh table |
| `binary::encode_with_table` | encoding with a shared (cumulative) table |

Reading is bounded: nesting depth (default 256), counts are checked against the remaining
input before allocating, checksums are verified (can be disabled with
`BinaryReadOptions::verify_checksums`).

## Verification

```text
cargo test --release -p visusys-archive --test corpus -- --nocapture
```

reads every `description`, `inputs`, `translatedtexts`, `repositoryinfo` and `profileinfo`
below `%ProgramData%\CODESYS\Visual Elements` (override: `VISUSYS_VISUAL_ELEMENTS`). On
the development machine (profiles 4.2.0.0, 4.4.0.0, 4.9.1.0, 4.10.0.0 plus 26 HTML5
controls): **324 / 324 archives byte-identical** when re-encoded with their own table, and
**324 / 324 identical with a freshly built canonical table** (which confirms the numbering
rule). One zero-length placeholder file is skipped. The 1.5 MB `translatedtexts` of 4.10
parses in ~27 ms (release).
