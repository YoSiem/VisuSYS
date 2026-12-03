# Property ids of visual elements

Every visual element in a project stores its properties as a flat list of
`(Id, Value)` entries (`VisualElemMemberList`, class `{c694e3a2-…}`), only for the members
that are set. The `Id` is a 32-bit number derived from the member's position in the
element's IEC function block.

> Found by testing hash functions against ids in descriptor files and project exports;
> nothing was decompiled.

## The rule

```text
Id = CRC-32(UTF-8(member path))          (IEEE 802.3 CRC-32, as zlib's crc32)
```

The member path joins the IEC member names from the element function block down to the
member with `.`:

| construct | path segment | example | Id |
|---|---|---|---|
| member | its name | `m_StaticPosition.iX` | 1649127785 |
| pointer dereference | empty | `m_pTextChanges..pVarText` | 2477733581 |
| dynamic-array element | `[n]` | `m_StaticPosition.pPoints.[0].iX` | 1697884386 |
| frame parameter | `[k]` + parameter name | `m_References.pReferences.[0].IEventList` | 2047142152 |

More: `m_StaticPosition.iY` 357335551, `.iWidth` 2422045748, `.iHeight` 2134141914,
`m_StaticCenter.iX` 550940142, `m_StaticTexts.pstText` 390574330,
`m_pVariable..pVariable` 743958181, `m_pStaticTextProperties..Font` 3729828405,
`_pstTextId` 823443203, `m_References.pReferences.[0]` 2473092364.

In `visusys-schema`: `property_id(path)` and the `MemberPath` builder/parser
(`MemberPath::new().field("a").deref().field("b").index(3)` ↔ `"a..b.[3]"`, template
placeholder `[n]`).

## What the descriptors say

The visual element repository (see [descriptors-and-styles.md](descriptors-and-styles.md))
stores each member's id explicitly (`TypeNodeIdLong`). Checked against the rule:

* profile 4.10.0.0: **4,685 of 4,700** descriptor nodes have `id == CRC-32(path)`
  (4.2: 4,161/4,172, 4.4: 4,176/4,191, 4.9.1: 4,496/4,511);
* the element template of a dynamic array is numbered with an **empty** segment in place
  of the index (`m_StaticPosition.pPoints..iX` → 3545132378); projects use the concrete
  index (`.[0].iX`);
* the element counter of a dynamic array is a sibling of the array
  (`m_StaticPosition.iPointCount` → 2567711679);
* with these two rules all 1,122 template and counter nodes of 4.10 are consistent.

The 15 exceptions in 4.10 are deliberate re-uses: a pointer and the single value behind it
share one id because the Properties panel shows them as one row (e.g. `m_pSwitchFrameVariable`
and `m_pSwitchFrameVariable..pVarNumber` on Frame/TabControl both use 1311860368;
`m_ControlVariables.pVarUrl..pVariable` of WebBrowser uses the id of
`m_ControlVariables.pVarUrl`; SpinControl `m_ValueRange.m_pMinVariable`/`…Max…`; a few
AlarmTable, RuntimeTrace and TextEditor variables). HTML5 controls re-use standard ids
(e.g. their font member uses 3729828405). **Always take the id from the descriptor;
compute it only for array elements.**

## Ids that no descriptor declares

| Id | path | type | seen on |
|---|---|---|---|
| 2597686782 | `__StaticElementMember` | BOOL | all element types |
| 1013868361 | `__StaticElementFrameDeactivateBackgroundDrawing` | BOOL | Frame |
| 3069297334 | `m_bHeadline` | BOOL | GroupBox |
| 1255297995 | `FirstRowIndex` | INT | Table |
| 1988609688 | `@@IVisualElemDelegate` | STRING | AlarmTable |

They are CRC-32 values of names that occur as plain strings in the visualization plug-in's
data. `visusys-schema` exposes them as `SYNTHETIC_MEMBERS` and resolves them with
`Resolution::Synthetic`. Their semantics are not fully known: `__StaticElementMember`
appears on almost every element in exports (assumed: "element has nothing dynamic"), but a
clipboard copy of a group lacked it while the exported group had it.

Projects also contain *legacy members*: ids of members that today only another element
type declares (for example colour members that moved between library versions). They are
resolved as `Resolution::OtherType`. Six ids seen on TabControl elements are still
unresolved; callers must keep unknown ids verbatim.

## Resolution order in `Repository::resolve(type, id)`

1. the type's own descriptor (`ElementType::member_by_id`, preferring a CRC-consistent
   member when an id is re-used);
2. dynamic-array elements of the type, index 0…1023 (`ArrayElement { index }`, with the
   concrete path);
3. synthetic members;
4. any other element type of the repository;
5. otherwise `None`.

Frame parameters (`m_References.pReferences.[k].<param>`) depend on the interface of the
referenced visualization, which the descriptor does not know:
`Repository::frame_parameter_id(k, param)` computes them.

## Verification

```text
cargo test -p visusys-schema                 # CRC table, builtin snapshot (CI)
cargo test -p visusys-schema --test live     # live repository, gated on installation
```
