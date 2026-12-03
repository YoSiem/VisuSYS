# Editing tools

VisuSYS automates the tedious parts of building CODESYS visualizations:
lining up and spacing many elements, duplicating them with new bindings,
renaming variables, finding binding mistakes before CODESYS does, and
generating whole faceplates and buttons. Everything on this page is
implemented in the crate `visusys-edit` and used by both the editor and the
command line.

## How every command behaves

- **One step to undo.** Each command, however many elements it touches,
  becomes a single entry in the undo history.
- **Preview first.** Before anything changes you see where the elements
  will go and a summary such as *"12 elements, 24 bindings will change;
  11 new elements, 1 problem"*.
- **Nothing silent.** If a command would change nothing, it says why
  ("already aligned", "select at least two elements", "the selection
  contains only locked or hidden elements").
- **Pixel-exact.** Positions and sizes stay whole pixels, computed the way
  CODESYS computes them (the centre of a 31 px wide element is at
  `x + 15`). Nothing is ever off by one or rounded to odd sizes.
- **Rotation-aware.** Rotated elements are arranged by the box they really
  occupy on screen.
- **Groups.** Selecting a group moves the group; children follow. Inside a
  group (enter-group selection) the children are arranged in page
  coordinates and stored relative to their group, as CODESYS expects.
- **Locked and hidden elements are never touched**, also when their group
  is locked or hidden.
- **Ties are deterministic.** Elements at the same position are ordered by
  their z-order, so a command always gives the same result.

## Arrange

| Command | What it does |
|---|---|
| **Align left / centre / right / top / middle / bottom** | Aligns the selected elements to the **selection bounds**, to a **key object** (which stays put) or to the **page**. Running it twice changes nothing. |
| **Distribute centres** (horizontal/vertical) | Spaces the centres evenly between the outermost two elements (at least 3 elements). |
| **Distribute spacing** (horizontal/vertical) | Makes the gaps between neighbours equal; the outer edges of the selection stay where they are. When the gaps cannot be equal to the pixel, the first gaps get one pixel more. Refused if the elements are wider than the available space (use *distribute centres* then). |
| **Set spacing N px** | Places the elements one after another with exactly N pixels between neighbours; the first element stays. |
| **Remove spacing** | The same with N = 0: neighbours touch. |
| **Same width / height / size** | To the **key object**, the **largest** or the **smallest** element. The top-left corner of each element stays; groups scale their content. |
| **Pack into grid** | Arranges the selection in R rows × C columns with gaps, row by row or column by column, in reading order. Each cell is as large as the largest element, so nothing can overlap. |
| **Centre on page** | Centres the selection as a whole, horizontally, vertically or both. |
| **Flip positions** | Mirrors the positions of the elements inside the selection bounds (the shapes themselves are not mirrored). |
| **Swap** | Exchanges the positions of two elements. |
| **Tidy up (snap to grid)** | Moves every selected element to the nearest grid position and, optionally, rounds widths and heights to the grid. |
| **Bring to front / send to back / forward / backward** | Changes the z-order of a multi-selection while keeping the selected elements in their relative order. *Forward* moves each selected run one step past the next unselected element. |

## Snapping

While you drag or resize, VisuSYS snaps to:

- the **edges and centres** of other elements,
- the **page edges and the page centre**,
- **ruler guides**,
- **equal spacing** — when the gap to a neighbour equals a gap that already
  exists in that row or column, or when the element sits exactly in the
  middle between two neighbours; the equal gaps are labelled,
- the **sizes of other elements** while resizing ("same width as …"), with
  the matching elements highlighted,
- the **grid**, if one is set (only when nothing else is in reach).

Guide lines show what an edge or centre snapped to. The snap distance is
set in screen pixels (default 5, like CODESYS) and stays the same at every
zoom level. A snap never moves an edge further than that distance, and
sizes are always whole pixels (no "multiple of 4 plus 1" effect). On a page
with 2,000 elements one snap takes a few microseconds.

## Duplicate

**Duplicate with offset** copies the selection (groups with their content)
and places each copy directly above its original, shifted by the offset.

**Array duplicate** fills a grid of R rows × C columns with copies of the
selection (the selection is the top-left cell; the pitch is the selection
size plus the gap) and rewrites each copy:

| Binding rule | Copy *n* (the original is copy 0) |
|---|---|
| Increment array indices | `GVL.aPump[1].xRun` → `GVL.aPump[1+n].xRun`; optionally only below a path, only the first/last/all indices, only one dimension, with a step. |
| Increment name suffix | `PLC_PRG.fbPump1.xRun` → `PLC_PRG.fbPump2.xRun`, … (zero padding kept: `Pump09` → `Pump10`). `fbPump1` never matches `fbPump10`. |
| Substitute from a list | Copy *n* uses the *n*-th instance path of a list you provide. |
| `$FIRSTDIM$` / `$SECONDDIM$` | Replaced like CODESYS's *Multiply visu element*: 1-D grids use start + *n*, 2-D grids the row and column index. The original is rewritten too. |

| Text rule | Effect |
|---|---|
| Counter | A token such as `{n}` in texts and tooltips becomes start + *n* · step (with zero padding). |
| Increment last number | `Pump 1` → `Pump 2`, … (numbers inside `%` formats are never touched). |

All bindings are rewritten: expression properties, frame parameter values,
input-action fields and Tap/Toggle variables, also inside groups. Strings
and comments inside expressions are left alone. The **preview table** lists
every binding of every copy (before → after). When project symbols are
loaded, every rewritten reference is checked first: a copy that would bind
to a variable that does not exist or to an array index out of bounds is
flagged before you apply. Copies get no GlobalTextList id of their own;
CODESYS assigns fresh ones on paste or import.

## Find & replace

Search in the **selection**, the **page** or the **whole document**, in any
combination of:

- **variable expressions** (all bindings, as above),
- **static texts and tooltips**,
- **element names**,
- **image ids**,
- **style colour and font names**.

Three modes:

- **Instance path** — replaces a variable path prefix the way a symbol
  rename would: `PLC_PRG.fbPump1` → `PLC_PRG.fbPump2` changes
  `PLC_PRG.fbPump1.xRun` but not `PLC_PRG.fbPump10.xRun`, not text inside
  `'strings'` and not comments.
- **Plain text** — with or without match case and whole words.
- **Regular expression** — `$1`, `${name}` in the replacement refer to
  groups.

The result is a list of hits with location, before and after. Apply all of
them or only the ones you tick. Renaming elements is checked: names must
be IEC identifiers and stay unique on the page, otherwise the hit is
marked and skipped.

## Lint: binding validation and layout checks

The lint panel lists problems sorted by page and z-order. Each rule can be
set to *off*, *info*, *warning* or *error*. Rules that need text
measurement or the full list of visualizations are skipped (and say so)
when that information is not available. Many findings come with a
one-click fix.

**Name resolution.** A binding on a page is resolved in that page's own
interface declaration first (its `VAR_INPUT` / `VAR_IN_OUT` / `VAR_OUTPUT`
variables, read from the document — also for pages the project symbols do
not know yet, such as a freshly generated frame faceplate), then in the
project symbols. Without project symbols only interface variables can be
checked; everything else is not reported. Members of an interface variable
whose type is unknown are accepted unchecked.

| Rule id | Default | What it checks | Fix |
|---|---|---|---|
| `binding-syntax` | error | An expression cannot be parsed. | – |
| `binding-unknown-symbol` | error | An expression references a variable, member or function that does not exist, or a constant array index outside the declared bounds. | – |
| `binding-type-mismatch` | warning/error | The type does not fit the property (e.g. a REAL for a BOOL colour toggle). Number-to-number mismatches are warnings, like in CODESYS 4.11. | – |
| `binding-not-writable` | error | A write target (Tap/Toggle variable, write/toggle variable, switch variable, VAR_IN_OUT frame parameter) is CONSTANT, a GET-only property, no variable at all, or the page's own `VAR_INPUT` variable itself. Writing a *member* of a structured `VAR_INPUT` variable, and passing a `VAR_INPUT` variable on to a frame's `VAR_IN_OUT`, are common in real projects and not reported. | – |
| `text-placeholder-without-variable` | warning | The text or tooltip contains a `%` placeholder but no text/tooltip variable is set (texts from text lists are exempt). | – |
| `text-variable-without-placeholder` | warning | A text/tooltip variable is set but the text has no `%` placeholder, so the value is never shown (exempt when the variable is the target of a *Write variable* action). | – |
| `format-invalid` | warning | The format of a text with a text variable is malformed or has more than one placeholder. | – |
| `format-type-mismatch` | warning/error | The placeholder does not fit the variable's type (e.g. `%d` for a REAL). | Replace the placeholder by the default format for the type (`%.1f`, `%d`, `%s` …). |
| `toggle-placeholder-without-input` | off | The colours follow `<toggle/tap variable>`, alarm colours were changed, but no Tap/Toggle input is configured, so they never show. Off by default: the IDE pre-fills the placeholder and real projects contain many such elements. | – |
| `action-missing-field` | error | An input action lacks a required field: *Write variable* without a variable (and no text variable), *Toggle variable* without a variable, *Change shown visualization* without a target, *Open dialog* without a dialog, *Change language* without a language; *Execute ST code* without code is reported as info. | – |
| `action-unknown-target` | warning | *Change shown visualization* or *Open dialog* targets a visualization that does not exist (library dialogs such as `VisuDialogs.Numpad` count as existing). *Needs symbols or a complete document.* | – |
| `action-target-has-parameters` | warning | *Change shown visualization* shows a visualization with `VAR_INPUT` / `VAR_IN_OUT` parameters (a frame visualization): nothing assigns them, and CODESYS does not download it with the application. Interfaces come from the document pages, else the project symbols. | – |
| `numeric-input-without-limits` | info | A numeric input (numpad, or a write action on a numeric variable) has neither minimum nor maximum. | – |
| `element-off-page` | warning | The element lies completely outside the page (warning) or extends beyond it (info). | – |
| `element-zero-size` | warning | The element has zero width or height (lines: both). | – |
| `element-covered` | warning | The element is completely hidden behind a later, opaque, unrotated rectangle without a visibility expression. | – |
| `input-covered` | warning | At least 25 % of the input area of an element with input actions or Tap/Toggle is covered by later elements (sampled on an 8×8 grid with shape- and rotation-aware hit tests; the message gives the percentage and the covering elements). In the WebVisu the click goes to the top element and the action does not fire there. | – |
| `duplicate-element-name` | error | Two elements of a page share a name. | Rename to `<name>_2` (first free). |
| `inconsistent-fonts` | info | The texts in one group use different fonts or sizes. | – |
| `literal-color-matches-style` | info | A fixed colour equals a style colour that other elements of the same type use for this property. | Use the style colour. |
| `font-color-ignored` | info | A font has an explicit colour but still names a style colour; CODESYS draws the style colour. | Use the explicit colour (clears the style colour). |
| `line-rectangle-members` | warning | A Line element has a changed rectangle-style line width, line style or frame colour; CODESYS draws lines with their own members and ignores these. | Copy the value to the line's own member (or reset the ignored one). |
| `frame-missing-visu` | error | A frame references a visualization that does not exist. *Needs symbols or a complete document.* | – |
| `frame-parameter-mismatch` | warning | The parameters stored in a frame reference do not match the VAR_INPUT/VAR_IN_OUT interface of the referenced visualization. | *Update frame parameters* (when the target is in the document): re-derives the parameters from the interface, keeping assigned values by name — like CODESYS's dialog. |
| `frame-too-many-references` | warning | A frame switched by index (switch-frame variable or *Switch frame visualization* action) has more than 21 references; CODESYS supports at most 21 for "switch to any visualization". | – |
| `text-overflow` | warning | A static text does not fit into its element (texts with *ellipsis* are exempt). *Needs text measurement from the renderer.* | – |

Default levels were tuned on 960 real projects (30,472 elements): without
symbols the rules report about 80 findings per 1,000 elements, most of them
info-level style suggestions.

## Generators

All generated elements come from the IDE's own toolbox templates, so they
are exactly what CODESYS would create, just configured. Every generator
inserts its elements as one undo step.

### Faceplate from a type

Pick a function block or structure (or an instance, whose type is looked up
in the project symbols) and VisuSYS builds one row per member:

- the **label** comes from the declaration comment (`rTemp : REAL; //
  Supply temperature [°C]` → *Supply temperature*), else the member name;
- the **unit** is taken from `[°C]` or `(%)` in the comment;
- the **value** is a text field with the default format for the type
  (`%.1f`, `%d`, `%s` …); writable members get an input dialog (numpad for
  numbers, keyboard for strings);
- writable BOOLs become a **toggle box**, read-only BOOLs a **lamp**;
- by default an FB shows its inputs, outputs and in-outs, a structure all
  members; you can choose members and their order;
- layout: number of columns, row height and gap, label/value/unit widths,
  optional title, look (*CODESYS defaults* or *clean* white boxes).

Optionally the faceplate becomes a new **frame visualization** with a
`VAR_IN_OUT` interface of the type (`stPump : ST_Pump;`) and bindings to
that interface variable. The **Frame element** referencing it is created on
the current page with the instance assigned to the `VAR_IN_OUT` parameter —
or one Frame per instance for a list of instances ("one faceplate, many
pumps"), laid out in rows. The faceplate survives copy and paste to
CODESYS unchanged.

### Frames for instances

Stamps one Frame per instance path for an existing visualization of the
document: each Frame references it, gets the instance assigned to the
first `VAR_IN_OUT` parameter (else the first parameter) and the
visualization's size; the Frames are laid out in rows with gaps. *Array
duplicate* of a Frame rewrites its parameter values like any other
binding, so `PLC_PRG.fbPump1` becomes `fbPump2`, `fbPump3` … in the copies.

### Value row

A label, a value field with a format and an optional unit, with optional
numpad (with limits) or keyboard input.

### Composite button

A good-looking button made of several elements — painful to build and
move in CODESYS — created as one group:

1. background (rounded) rectangle in the fill and frame colour,
2. optional icon image left of the caption,
3. caption label (colour, size, bold),
4. *pressed* overlay, visible while the Tap/Toggle variable (or an
   expression of your choice) is TRUE,
5. *disabled* overlay, visible while a disable expression is TRUE,
6. an invisible input on top that carries the action: **Tap**, **Toggle**,
   **write variable** (numpad), **show visualization**, **open dialog** or
   **execute ST code**; it is deactivated by the disable expression.

Presets: *Primary*, *Secondary*, *Danger*, *Outline*.

### Button bar and navigation bar

A row or column of composite buttons from a list of captions and actions.
The navigation bar creates one button per visualization page of the
document (dialogs, numpads and login pages excluded) that shows that
page; the button of the current page is highlighted.

### Array grid

A table of value fields over `array[i].member` for an index range: optional
header row, optional index column, one column per member with its own
format, width and input.

## Responsive layout (anchors)

CODESYS has no anchor property; responsive pages use *Absolute movement*
and *Relative movement* expressions with `Container.Width/Height` and
`Visu.Width/Height` (Visualization 4.7 or newer, option *Use visualization
and container size properties* in the Visualization Manager; not available
in the integrated visualization). VisuSYS writes them for you:

| Anchor | Expression written |
|---|---|
| right | Absolute movement X = `Container.Width - Visu.Width` |
| bottom | Absolute movement Y = `Container.Height - Visu.Height` |
| centre horizontally / vertically | Absolute movement X/Y = `(Container.Width - Visu.Width) / 2` (Height) |
| stretch horizontally / vertically | Relative movement, bottom-right X/Y = `Container.Width - Visu.Width` (Height) |

*Remove anchors* deletes these expressions again, and the anchor report
lists every element whose movement uses `Container.*`, `Visu.*` or
`CurrentClient.*` expressions, with the recognised anchor.

## Styles

- **Convert to style tokens** replaces fixed colours by the style colour
  with the same value (or the nearest one within a tolerance per colour
  channel; transparency must match). When several style colours share the
  value, the toolbox default for that property wins, then the colour the
  document already uses most for it. Optionally explicit fonts that equal a
  style font become that style font.
- **Detach from style** does the opposite: style colours become their
  current values, style fonts explicit fonts.
- **Copy look (format painter)** copies fill, frame, line, font, text
  alignment and corner settings from one element to others — only the
  properties each target element actually has.

## Texts

**Export texts** lists every static text and tooltip of a selection, page
or document as a table (page, element, text/tooltip, text) and writes it as
CSV (`;`-separated, quotes where needed). **Import texts** applies an
edited table: rows are matched by page and element name, changed texts are
written in one undo step, unknown or ambiguous rows are reported. Use it
for bulk renaming, spell checks or translation hand-offs.
