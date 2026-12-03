# Element descriptors and visualization styles

`visusys-schema` reads two kinds of data from a CODESYS installation: the **visual element
repository** (what element types exist and which properties they have) and the
**visualization styles** (named colours, fonts and images). Both are read live; a snapshot
of profile 4.10.0.0 is embedded for machines without CODESYS.

> Learned from the installed data files only; nothing was decompiled.

## Visual element repository

```text
%ProgramData%\CODESYS\Visual Elements\
  profiles\CODESYS Visualization <version>\     one directory per installed profile
    <ElementType>\description                    one per element type (binary archive)
    inputs  translatedtexts  repositoryinfo  profileinfo
    formatinfo  interfaceversioninfo  timestamp   (ASCII)
  html5controls\<vendor>\<control>\<version>\    HTML5 controls
    description  inputs  translatedtexts
```

CODESYS 3.5.18 installs profile 4.2.0.0, 3.5.19 → 4.4.0.0, 3.5.21/3.5.22.10 → 4.9.1.0,
3.5.22.30 → 4.10.0.0. All files except the ASCII ones are binary archives
([archive-binary.md](archive-binary.md)).

### `description`

Root object `{6b86a9cf-…}`:

| field | meaning | `ElementType` |
|---|---|---|
| `TypeName` | function block = XML `VisualElementTypeName` | `type_name` |
| `Name`, `LocalizedName` | toolbox name = XML `VisualElementName` | `name`, `localized_name` |
| `Category`, `LocalizedCategory` | toolbox category | `category`, `localized_category` |
| `Type` | geometry kind (`Rectangle`, `Polygon`, `Pie`, `Line`, …) | `geometry` |
| `LibName` | implementing library | `library` |
| `Inputs` | supported complex inputs (`Tap`, `Toggle`) | `inputs`, `supports_tap()` |
| `Events` | `{EventName, MethodName, categories, descriptions}` | `events` |
| `SubTypes`, `Visible`, `Attributes` | sub types, toolbox visibility, type attributes | same names |
| `TypeNodeTree.TypeTreeRootNodes` | the member tree | `members`, `roots` |

Type nodes (classes): `{f7e1e748}` leaf, `{503c5b2e}` struct, `{aa028b23}` pointer (its
single child, with empty name, is the dereference), `{6c16f79c}` dynamic array
(`DynamicArrayNodeCounterNode` + `ChildTemplate`), `{b39ad3ed}` fixed array, `{f8db32ff}`
visualization reference. Node fields used:

| field | `Member` |
|---|---|
| `TypeNodeName` | `name`; full `path` built per [property-ids.md](property-ids.md) |
| `TypeNodeIdLong` | `id` — the id used in projects |
| `TypeNodeId` | `node_number` |
| `TypeNodeType` {`TypeClass`, `QualifiedName`, `Name`} | `type_class`, `qualified_type`, `iec_type` |
| `DisplayTextId` (or attribute `DisplayTextId`/`DisplayNameId`) | `label_id` |
| `DescriptionTextID` (or attribute `DescriptionTextId`) | `description_id` |
| `BasicTypeNodeAcceptsExpression` | `accepts_expression` (value is an IEC expression string) |
| `BasicTypeNodeEnumValues`, `EnumValueDisplayTextIds` | `enum_values`, `enum_label_ids` |
| `BasicTypeNodeValue` | `default` (set on ~17 % of the nodes) |
| `Flags`, `LibraryId` | `flags`, `library` |
| `TypeNodeAttributes.TypeNodeAttributesData` | `attributes`: `Category` (`Simple|Standard|Colors`, …) → `category`, `EditorType` → `editor_type`, `Visible=False` → `visible` |

### Texts

Labels are text ids such as `TL_ElementProperties.XCoordinate`, split at the first `.` into
text list and entry. The profile's `translatedtexts` holds libraries → text lists → entries
`{Id, Default, LanguageTexts}`; an HTML5 control's `translatedtexts` is a single text list
`{Name, Entries}`. Languages in 4.10: `de en en-US es fr it ja pt-BR ru tr zh-CHS` plus
`<Default>`. `TextCatalog::get(id, lang)` falls back from `de-AT` to `de`, from `en` to
`en-US`, then to `<Default>` and the `Default` text.

### `inputs`, `repositoryinfo`, `profileinfo`

* `inputs`: the complex inputs Tap and Toggle (`ComplexInput`), each with its own member
  tree; the member ids are those of `ConfiguredComplexInputs` in projects.
* `repositoryinfo`: element index, and the category map (`CategoriesMap`,
  `CategoriesDefaults`, `CategoriesLibPaths`, `CategoriesLocalizationKeys`) →
  `Repository::categories`.
* `profileinfo`: libraries of the profile (`LibraryInfo`).

### Properties panel

`Repository::panel(type, lang)` builds the tree the IDE's Properties view shows. It
reproduces the label paths collected during the format research (e.g. 2812299069 →
*Colors › Normal state › Fill color* / *Farben › Normalzustand › Füllfarbe*); the row
order and the treatment of hidden members are inferred, not yet compared with the IDE
screen by screen. Rules:

* a member gets a row if its label resolves and it is not `Visible=False`;
* unlabelled or hidden members, and members whose label repeats the parent row's
  (pointer → dereference), get no row; their children move up to the nearest row;
* array template members are not listed; order is descriptor order (assumed to be the
  IDE's order).

`Repository::label_path(type, id, lang)` gives the row path of one property. Hidden and
internal members remain available through `ElementType::members`.

### API outline

```rust
let repo = Repository::load(&RepositoryOptions {
    root: default_visual_elements_root().unwrap(),
    profile: ProfileSelector::Newest,         // or Name(..) / Version("4.10.0.0")
    html5: true,
})?;
let button = repo.element("VisuFbElemButton").unwrap();
let r = repo.resolve("VisuFbElemPolygon", 1697884386).unwrap();  // pPoints.[0].iX
let rows = repo.panel("VisuFbElemSimple", "de").unwrap();
let label = repo.enum_value_label("VisuEnumHorizontalAlignment", "HCENTER", "en");
```

`discover_profiles(root)` lists the installed profiles. Loading profile 4.10.0.0 with all
HTML5 controls takes ~80 ms (release build).

## Visualization styles

```text
%ProgramData%\CODESYS\Visualization Styles\<Company>\<Style>\<Version>\styledef.xml
```

```xml
<VisualizationStyle>
  <General baseStyle="FlatCommon, 4.10.0.0 (CODESYS)" partialOnly="true">
    <Strings><Language lang="de"><String identifier="Black">Schwarz</String>…</Language></Strings>
    <StyleInfo><Name>…</Name><Company>…</Company><Version>…</Version></StyleInfo>
  </General>
  <StyleDefinition>
    <Fonts><Font name="Font-Standard"><FontName>Segoe UI</FontName><FontSize>12</FontSize><FontStyle>Bold</FontStyle></Font></Fonts>
    <Colors><Color name="Element-Frame-Color">0xFF000000</Color></Colors>
    <Images><Image name="RadioButtonChecked">RadioButtonChecked.svg</Image></Images>
    <AdditionalStyles><Value name="Style" type="string">STYLE9_FLAT</Value></AdditionalStyles>
  </StyleDefinition>
</VisualizationStyle>
```

* Styles are identified as `Name, Version (Company)` — the same text a project's
  visualization manager stores as its selected style.
* A style lists only what it changes; `baseStyle` names the next style in the chain, and
  the derived style wins. `partialOnly="true"` styles are not selectable. Example:
  *Flat style 4.10* → *FlatCommon 4.10* → *FlatImages 4.9*, giving 153 colours and 6 fonts
  (`Font-Standard` = Segoe UI 12; `Font-HeadingLarge` and `Font-Title` bold).
* Colours are `0xAARRGGBB`. Projects reference style entries by canonical name
  (`NamedStyleColor.CanonicalName`) and cache the colour value next to it.
* `FontStyle` holds `System.Drawing.FontStyle` names (`Bold`, `Italic`, …).

API: `StyleCatalog::discover(root)` / `StyleCatalog::installed()`, `list()`, `find(name)`,
`resolve(&StyleRef)` → `ResolvedStyle { chain, colors, fonts, images, values, strings }`
with `color(name)`, `font(name)`, `image(name)`, `value(name)`, `display_name(name, lang)`.

## Bundled snapshot

`crates/visusys-schema/data/` holds gzip-compressed JSON:

* `profile-4.10.0.0.json.gz` (~140 kB): the 59 standard element types of profile
  4.10.0.0 with member paths, ids, IEC types, roles, enumeration member names, flags,
  categories, defaults and **English labels only** (no descriptions, no other languages,
  no HTML5 controls), plus the complex inputs and the category map;
* `styles-4.10.0.0.json.gz`: resolved colour and font tables of *Flat style* and
  *Default* 4.10.0.0.

`Schema::load_installed_or_builtin()` uses the installation when present, else the
snapshot (`Snapshot::to_repository()` gives the same API; all languages fall back to
English). Regenerate on a machine with CODESYS 3.5.22.30:

```text
cargo run --release -p visusys-schema --example generate_builtin
```

## Verification

```text
cargo test -p visusys-schema --test builtin   # CI: snapshot content
cargo test -p visusys-schema --test live      # installation (skipped if absent)
```

The live test checks profile 4.10.0.0 against the format research: 59 standard element
types, 4,685/4,700 id-consistent nodes, Button ids 1649127785 and 390574330, English and
German label paths, enum labels, complex inputs, id resolution (descriptor, array element,
synthetic, other type), the panel tree, the Flat style chain, and that the embedded
snapshot equals a snapshot of the live repository field by field.
