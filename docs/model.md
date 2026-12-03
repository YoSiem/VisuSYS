# visusys-model — the document model

`crates/visusys-model` holds VisuSYS documents: pages of CODESYS visual
elements, a typed property layer, undoable operations, and the three
interchange paths (CODESYS clipboard, native `.export` / project-view XML,
the `.visusys` project file). It builds on `visusys-archive` (lossless
archive trees and codecs) and `visusys-schema` (element types, member trees,
labels, enums, styles).

## 1. Architecture

```
Document ─┬─ settings (style, UI language, symbols source, image pools, text lists)
          ├─ pages: Vec<Page>
          │    Page ─┬─ entry: the project-object entry {6198ad31} (MetaObject + Object), XML form,
          │          │          element list emptied
          │          ├─ element tree: ElemId → Slot { Element, parent, children }, roots in z-order
          │          └─ editor meta (guides, note)
          ├─ native source (the opened .export / project-view file, all objects)
          └─ history (bounded undo/redo of reversible edits), revision counter
```

**The archive tree is the source of truth.** An `Element` owns its element
object (`{f86c2928}`: `VisualElemMemberList` + 20 trailer fields) exactly as
read. Every typed accessor reads/writes that tree; nothing is rebuilt from an
intermediate struct. Unknown members, unknown element types (HTML5 controls,
other profiles) and unknown input-action classes are carried along
untouched.

**Forms.** XML-read trees hold scalars as text (`string` type), clipboard
trees hold typed primitives (`System.String`). Each tree stays in the form it
came in (`Form::Xml` / `Form::Binary`) so unedited data re-serializes byte
for byte; new nodes are created in the form of the tree they join. Pages
store XML form (pasted elements are converted); the clipboard writer
converts to binary form.

**Element tree.** Inside a page a group's `Elements` list is empty and its
children are separate slots; `Page::extract` reassembles the detached form
(children in `Elements`), `Page::to_entry` the full entry. `ElemId`/`PageId`
are document-unique and never reused, so undo restores the same ids.

**Modules.** `element` (Element, member access), `value` (PropValue and
colour/font/gradient codecs), `props` (schema-driven generic property API),
`access` (convenience accessors), `actions` (input actions, Tap/Toggle),
`geometry` (frames, rotation, transforms, hit-testing), `page`, `document`
(transactions, history), `ops` (operations), `panel` (Properties panel),
`templates` (toolbox templates, page template), `clipboard`, `native`,
`project` + `jsontree` (`.visusys`), `ids` (well-known property ids, all
checked against their CRC-32 path in unit tests).

## 2. Typed property layer

`props::get / set / reset_to_default / is_set / is_default` take a `PropKey`
(id or member path, `[n]` segments allowed). `props::describe` classifies a
member from the descriptor: enum (validated against the schema's member
names), expression (`accepts_expression`, with type class), colour, bool,
integer (stored width), float, text; font (3729828405), gradient
(494542316), point arrays (`m_StaticPosition` / `m_StaticPositionPolygon`
and their `pPoints`) and the image id are recognised by id.

| value | read (all historic shapes) | written (ElementVersion 1 / 3.5.22.30) |
|---|---|---|
| integers | any width, text or typed | stored width kept, range-checked; new members get the type observed in the IDE templates (`int` geometry, `uint` line width, `short` radius …), else from the IEC type |
| colour | `uint`, `List[uint]` (legacy), `List[NamedStyleColor]`, bare NamedStyleColor | `uint` or `List[NamedStyleColor{Color, CanonicalName}]` |
| font | FontDescription, NamedStyleFont, legacy list | edited in place if the class matches, else a fresh `List[FontDescription|NamedStyleFont]`; explicit colour ⇒ `NamedColor` null; flat leaves (Name/Height/Flags/Color) updated when present |
| gradient | 9-item positional list (colours may be named) | edited in place; type 0 linear / 1 radial / 2 axial, one-colour flag 0/1 |
| points | flat `…pPoints.[k].iX/iY` members | flat members; a count change also rewrites the type node (both `iPointCount` counters, instantiated `[k]` nodes with CRC ids) |
| anything else | `PropValue::Raw(node)` | the node as given |

Font size is **pixels**, style bits 1 bold / 2 italic / 4 underline /
8 strikeout (verified in the IDE). Enum values are stored as member names.

Default value of a member = the IDE default from the matching toolbox
template (same type and shape variant), else the descriptor default; geometry
members have none. `reset_to_default` writes it or removes the member.

## 3. Invariants the model maintains

| invariant | rule | why |
|---|---|---|
| centre | moving moves the centre by the same delta; resizing keeps a geometric centre (±1 px) geometric, otherwise maps it like a point; a missing centre is written on insert/move/rotate | CODESYS never recomputes the centre from a payload and treats a missing one as (0,0) (verified) |
| `__StaticElementMember` | if present, recomputed after every edit: `False` when any expression member is non-empty (placeholders `<toggle/tap variable>` count as empty), any input action or complex input exists; recomputed on export | CODESYS recomputes it on paste, so the value only matters for `.export` output |
| `VisualElementIsRectangle` | follows the type geometry (False for Polygon/Pie/Line) | research 04 §1 |
| `_pstTextId` / `_pstTooltipId` | a non-empty static text (tooltip) always carries its id member (string); setting or changing the text writes `''` (unregistered, as the IDE writes it for fresh elements), clearing the text removes it; structure texts (tab titles …) use their sibling `sTextId`; payloads and `.export` writes add a missing id, existing ids are never rewritten | CODESYS 3.5.22.30 silently drops a pasted element whose text lacks the id (verified live); corpus: 6,253/6,253 texts, 72/72 tooltips; the IDE registers ids on paste |
| line elements | `access::line_width/line_style` read `_StaticLineWidth` / `_StaticPenStyle`; the rectangle-style members lines also carry are ignored by CODESYS | verified rendering |
| explicit font colour | writing an explicit colour sets `NamedColor` null | CODESYS ignores an explicit colour while a named one is set |
| member order | preserved; new members are appended (XML lists already sorted by decimal id keep that order) | order is free and preserved by CODESYS |
| identities | inserted/pasted/duplicated elements get fresh GUIDs, one per element even when several share a GUID (stamped from one template; unique GUIDs are remapped consistently with their references), owner = page GUID, `VisualElementId` = max(`UniqueIdGenerator`, max id)+1, `GenElemInst_N` = max(`LastUsedIdForIdentifier`, max N)+1; counters are raised in the page entry (undoable) | research 04 §7, export skill recipe 6 |
| element names | `rename_element` requires an IEC identifier unique on the page | identifiers are unique per page |

## 4. Coordinates

* Stored coordinates are relative to the **immediate parent group** at every
  nesting level; top-level elements are page-absolute (verified with nested
  groups). `Page::offset_of` sums the ancestors' positions,
  `absolute_frame` / `absolute_bounds` give page coordinates.
* The frame of points-based elements (polygon, polyline, Bézier, line) is the
  bounding box of the points. Their `X/Y/Width/Height` members are kept equal
  to it only if they were equal before (lines); polygons' stale 0,0,150,30
  stays untouched.
* Rotation (`m_StaticPosition.m_iAngle`) is clockwise on screen around the
  stored centre; `geometry::bounds` gives the rotation-aware AABB. Group
  rotation is not applied to children (not modelled).
* **Move** of a group moves only the group's position.
* **Resize** (`Document::resize` with a new frame): rectangles get the new
  frame, points are mapped proportionally from the old to the new bounding
  box, and for groups every child (recursively) is scaled relative to the
  group origin: `x' = round(x·w'/w)` for both edges, so sizes scale too.
  Texts, fonts and line widths are not scaled. Scaling up and back restores
  integer geometry exactly (rounding error < 0.5/s); scaling down and back
  cannot in general. CODESYS's editor also scales grouped elements with the
  group's handles; the exact IDE rounding was not measured (ASSUMED similar).
* **Group** requires a common parent; the group box is the union of the
  children's rotation-aware bounds, children are translated by −origin;
  **ungroup** translates back and inserts the children at the group's
  z-position. Both are exact (property-tested, also nested).
* **Paste** keeps coordinates exactly unless a target point is given (then
  the selection's top-left frame corner is placed there). The IDE's own
  paste offset ((n−1)·10 px for the n-th paste since the last IDE copy) is
  outside our control; payloads carry exact coordinates.
* **Copy** out of a group converts the copied elements to page coordinates.

## 5. Operations, undo and change reports

Every operation runs `Document::transaction(label, coalesce_key, f)`: `f`
applies primitive reversible edits (`SetElement`, `InsertSubtree`,
`RemoveSubtree`, `Reparent`, `SetPageEntry`, `InsertPage`, `RemovePage`),
each returning its inverse. On error the transaction rolls back. A non-empty
transaction bumps `revision`, clears redo and pushes one history entry
(bounded, default 500); consecutive transactions with the same coalescing key
merge (moves, resizes, rotations and property edits of the same selection).
The returned `ChangeReport` lists one `Dirty {page, element, old, new}`
(page bounds before/after) per primitive edit plus `structure_changed` /
`pages_changed`. Undo and redo report the same way.

Operations: `insert_elements`, `create_element` (template), `paste`,
`delete`, `move_by`, `resize`, `scale`, `rotate`, `set_pivot`,
`set_property` / `reset_property` (multi-selection, skips elements whose type
lacks the member), `reorder` (front/back/forward/backward), `group`,
`ungroup`, `duplicate`, `rename_element`, `set_editor_meta`,
`set_input_actions`, `set_complex_input`, `replace_expressions`
(caller-supplied `&dyn Fn(&str) -> Option<String>` over every expression
member, action field and Tap/Toggle variable of the selection and its
group children), `add_page`, `remove_page`, `rename_page`, `resize_page`,
`set_page_interface`, `set_page_usage`, `set_page_background`,
`set_page_meta`, and the generic `edit_element`.

## 6. Interchange

**Clipboard** (`clipboard`): `selection_to_payload` writes one archive per
top-level selected element (z-order, children inside groups) with the shared
cumulative string table CODESYS uses; `PayloadOptions::default()` gives fresh
element GUIDs, `keep_identity()` keeps everything (byte-identical round
trip). `payload_to_elements` returns detached binary-form elements;
`payload_summary` is a plain-text companion for `CF_UNICODETEXT`.

**Native XML** (`native`): `Document::from_native` finds every visualization
entry (`{6198ad31}` with TypeGuid `f18bec89…`) in an `.export` (per-object
`StructuredView` or `EntryList`) or a project-view file. `to_native` rewrites
only changed entries (unchanged ones keep their exact bytes, unchanged parts
of changed ones keep their layout), drops removed pages and appends new pages
as new `StructuredView`s linked like the file's first visualization.
`export_pages_as_new` writes a fresh `.export` that CODESYS imports as **new**
objects: new object GUID (replaced everywhere in the page, owner GUIDs
included), new element GUIDs (references remapped), new
`GeneratedLMMDescriptions` GUIDs, `ParentObjects` (`829a18f2…`) property
stripped, optional parent GUID / `Path` (`ExportOptions`), duplicate
`VisualElementId`s renumbered, `UniqueIdGenerator` /
`LastUsedIdForIdentifier` raised to cover all ids, `__StaticElementMember`
recomputed, canonical CRLF export formatting. New pages come from
`data/page_template.xml` (the IDE-written page object of the ClipA test
project, elements removed, counters 0, GUID replaced on use).

**Export shape.** `import_native` of CODESYS 3.5.22.30 accepts only the
IDE's shape (verified live): `ExportFile` › one `StructuredView` (own GUID)
› `{3daac5e4}` container with `Null Profile`, `List2 EntryList` of object
entries with `IsRoot = True`, `Null ProfileName`. One `StructuredView` per
object is ignored (`no_changes`). `export_pages_as_new` writes that shape,
`to_native` appends new pages to the file's `EntryList` and rewrites files
in the old per-object shape. Both heal shared element identities (GUID,
`VisualElementId`, `GenElemInst_N`: the first occurrence keeps its
identity) — CODESYS rejects shared element GUIDs with C0000/C0087.

**`.visusys` project file** (`project`): one UTF-8 JSON document,
pretty-printed, keys sorted, LF, trailing newline:

```json
{
  "format": "visusys/1",
  "settings": { "style": "Flat style", "ui_language": "de", "symbols_source": "…",
                "image_pools": ["…"], "text_lists": ["…"] },
  "pages": [ {
      "editor": { "guides": [ { "vertical": true, "pos": 100 } ], "note": "…" },
      "entry": <node>,                 // page object, element list emptied
      "source_path": [0, 3],           // optional: location in native_source
      "elements": [ { "editor": { "locked": true, "hidden": true, "note": "…" },
                      "node": <node>,  // element object, Elements emptied
                      "children": [ … ] } ] } ],
  "native_source": { "xml": "…", "page_paths": [[…]] }     // optional
}
```

`<node>` is the lossless tree mapping of `jsontree` (kind tag `k`:
`s` scalar, `null`, `o` object, `l`/`l2` list, `arr` array, `d`/`d2`
dictionary, `x` generic XML element; `n` name, `t` type, extra attributes in
`a`; scalar values as JSON string (text), `null` (binary no-string), or a
one-key object naming the binary type: `{"i32":5}`, `{"bool":true}`,
`{"guid":"…"}`, floats as exact decimal text `{"f64":"0.1"}`, non-finite as
`{"f64bits":"0x…"}`). Tree → JSON → tree is identity (property-tested with
random trees); XML layout hints are not stored (unchanged pages still write
back byte-identically through `native_source`, because unchanged entries are
taken from the stored file).

Forward compatibility: readers accept `visusys/1` and `visusys/1.x`; unknown
keys at top level, in `settings`, page `editor` and element `editor` are
preserved and written back; another major version is rejected.

## 7. Templates

`data/templates/` holds the IDE defaults of the 59 standard toolbox entries
(CODESYS 3.5.22.30, Visualization 4.10, drag-and-drop with untouched
defaults; 7 categories) plus the group shell `Intern/Gruppe` (outer group of
the nested-group capture, children removed). `examples/import_templates.rs`
regenerates them from the research harvest, normalising only identity fields
(element GUIDs → deterministic per-template GUIDs, owner/editor → nil, id 0,
`GenElemInst_0`). The 4 third-party HTML5 HVAC controls are not embedded.
`TemplateStore::toolbox()` lists entries by category with German capture
names, English names (variants: Rectangle / Rounded rectangle / Ellipse,
Polygon / Polyline / Bezier curve) and default sizes; the icon key is
`type` or `type/variant`.

## 8. Panel

`PanelModel::build(doc, page, ids, lang)` merges the schema panel trees of
all selected element types (descriptor order) into the **union**; each row
has its editor kind, value or `Mixed`, `is_default`, `present_in` and
`common`. `common_only()` gives the CODESYS intersection view; `set` /
`reset` apply to every selected element that has the row. Unknown element
types contribute one raw row per stored member.

**Position rows.** `m_StaticPosition` (1223594359) is the point-array
structure of polygons *and* the X/Y/Width/Height structure of every
rectangle-type element (same path, same id). It is therefore classified by
the descriptor (a group); only the `pPoints` members (1602607585 polygon,
1976098288 line) are point-list rows, and `props::get/set` treat the
structure id as a point list only for elements that really have points
(`props::addresses_points`). The descriptor hides `m_StaticPosition.m_iAngle`,
but the IDE shows *Angle* after *Height*; the panel inserts that row.
Every gradient structure (`VisuStructGradientColour`, also those of table
cells) is a `Gradient` row and every `VisuStructFont` a `Font` row.
`tests/panel.rs` checks the panel tree of all 59 templates against
`Repository::panel`.

**Pages.** `move_page(page, index)` and `duplicate_page(page)` (also as
`Tx` methods) are single undo steps. A duplicate gets a fresh object GUID
(replaced wherever the page refers to itself), fresh element and
generated-code GUIDs, the name `<name>_1` (`_2`, … / an existing numeric
suffix is continued), cleared static text ids, the same element ids and
names, and unchanged frame references; it is inserted after the original.

## 9. Frame and tab-control references

`frames::set_frame_references(elem, &[FrameReference { visu_name,
parameters: [FrameParameter { name, iec_type, scope, value_expression }] }])`
(also `Document::set_frame_references` and `Tx::set_frame_references`, one
undo step) writes what CODESYS writes, derived from the 3.5.22.30 capture
and the WAGO corpus:

* `m_References` (363316305): `iCount` = n in both counter nodes, the
  `pReferences` dynamic array with one VisualizationNode `[k]` per
  reference (built from the element's own `ChildTemplate`);
* member `crc32("m_References.pReferences.[k]")` per reference: the same
  VisualizationNode with `VisNodeRefs33` = name and one `BasicTypeNode`
  per parameter — `Flags` 1 `VAR_INPUT` / 2 `VAR_IN_OUT`, `TypeClass`
  `Reference` for in/out else the class of the type, `QualifiedName` =
  `Name` = type text, `TypeNodeId` 255+i, `TypeNodeIdLong`
  `crc32("m_References.pReferences.[k].<param>")`, `BasicTypeNodeValue` =
  the assigned expression or null, attribute `Editor_TypeMatchVariable`;
  tab controls get the `Tabs.Tabs.[k]` struct as first child;
* the copy inside the type tree carries no values (that copy is a stale
  snapshot in older projects: 4,907 of 5,369 corpus parameters have a null
  value there while the reference member holds the value);
* flat parameter members (string) for assigned parameters only; stale
  reference/parameter members are removed;
* `VisualElementFrameInformation/ContainedVisualizations33` = the names.

A `REFERENCE TO T` interface member is stored like `VAR_IN_OUT` of `T`
(`Flags` 2, `Reference`, type text without the prefix). `VAR_OUTPUT` was
never observed as a frame parameter (written with `Flags` 4 only if passed;
`interface_frame_parameters` and the sync leave outputs out).

Reading: `access::frame_references(elem)` (index, name, parameters with id,
type class, IEC type, scope, value = flat member, else the reference
member's `BasicTypeNodeValue`); `frames::frame_references` returns the same
in the writer's input form.

`frames::parse_interface(text)` is a **fallback** for callers without a
symbol model: a tolerant scanner for `VAR_INPUT` / `VAR_IN_OUT`
(`CONSTANT`) / `VAR_OUTPUT` `name[, name] : type [:= init]` declarations
(comments, pragmas, initial values skipped; a last declaration without `;`
accepted). `Document::sync_frame_references(page | all)` re-derives the
parameters of every frame that references a page of the same document from
that page's interface, keeping assigned expressions by parameter name.

Corpus check (`tests/frames.rs`, `VISUSYS_CORPUS=C:\WR`): 3,100 frame /
tab elements, 3,471 references, 742 of them with the target interface in
the same project. Regenerating the reference member from the parsed
interface (values taken over) matches what CODESYS stored for **727
(97.98 %)**, including every field except the version-dependent attribute
dictionaries. The 15 mismatches: 11 frames whose target interface changed
after the frame was configured (CODESYS would offer "Update frame
parameters"), 4 parameters with a stored empty-string value where the
writer writes null.

## 10. Known gaps

* Tap/Toggle and hotkey input variants were not captured in the IDE; the
  complex-input model follows corpus data (`pVariable` etc.).
* Frame references to visualizations outside the document (libraries,
  other projects) need the caller to supply the interface;
  `sync_frame_references` only knows the document's own pages.
* Group rotation is ignored for children; resize does not scale fonts.
* The builtin schema snapshot has English labels only; other UI languages
  need an installed CODESYS.
