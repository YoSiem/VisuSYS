# VisuSYS app shell - layout and interaction spec ("CODESYS, modernised")

Companion to [design-system.md](design-system.md). Numbers are tokens from
`assets/theme/tokens.toml`, logical px at 100 % scaling. **Primary target: 1920 x 1080**
(the user's screen); 1280 x 800 is the minimum window size and must stay usable.

Token-accurate mocks (real icons and colours; `cargo run -p visusys-assets --example app_mock`):

* `docs/design/wireframe-1920x1080-light.svg` (default) and `-dark.svg`; PNG previews in
  `docs/design/preview/app-1920x1080-{light,dark}.png`
* `wireframe-1280x800-{light,dark}.svg` - minimum-size check

Guiding rule: **a CODESYS engineer finds every panel, menu and name where CODESYS has
it**. Modern = flat surfaces, 1 px borders, Segoe UI, crisp 16 px vector icons,
proper hover/focus states, HiDPI. Not modern = floating dark panels, pill chips, big tiles.
Where this text and the mock disagree, this text wins.

## 1. Window layout

```
1920 x 1080 (client area)                                                       VisuSYS blue = accent
+------------------------------------------------------------------------------------------------------------+
|[V] File  Edit  View  Visualization  Tools  Window  Help                                                    | menu 24
|[new][open][save] | [undo][redo] | [cut][copy][paste][del] | [find][replace] | [## Copy for CODESYS ##]     | toolbar 1 (30)
|  [Paste from CODESYS] | [check][preview]                                                                  |
|[sel][pan][text][pen] | align L C R T M B | same W H S, space H V | order x4 | group/ungroup | grid snap    | toolbar 2 (30)
|  rulers | zoom in/out/fit/100                                                                            |
+--------------------+-----------------------------------------------------------+---------------------------+
| Project       v # x| Overview x | AHU1_Supply* x | Alarms x                    v| Visualization Toolbox v#x | title 24
| v AHU_Plant        | > Interface Editor | > Hotkeys Configuration | > Element List| [Basic][Common Controls].. | category grid
|  v Visualizations  |+--------------------------------------+                   | [ icon ] [ icon ]          |
|     Overview       ||  page (top-left anchored, 100 %)     |                   |  Rect.    Rounded R.      | 2-column tiles
|   > AHU1_Supply    ||  [sel][sel][sel]  dotted + handles   |                   |  ...                      | 152 x 56
|     ...            |+--------------------------------------+     [100 %][zoom]| [search......] o--- 10 it.|
|  > Image pool      |-----------------------------------------------------------+ Properties          v # x | title 24
|  > Text lists      | Messages - Total 1 error(s), 2 warning(s), 1 message(s) v#x| Filter v Sort by v Sort.. | CODESYS toolbar
|    Style           | [VisuSYS checks   v] [x 1 error(s)][! 2 warning(s)][i 1..] | [search properties......] |
|    Symbols         | Description                  | Page  | Element | Position | Property    | Value       | header 22
|                    | x Unknown variable ...       | ...   | ...     | ...      | Element name| btnStart    | rows 22
|  300 px            |                     210 px high, centre column only       | v Position              |
| [Project][Variables]| [Messages][Find Results]                                 | description area 44  340px|
+--------------------+-----------------------------------------------------------+---------------------------+
| Ready   3 elements selected · W 520 H 48              Last check x1 !2 | * CODESYS V3.5 SP22 · connected | X: 846, Y: 577 | status 24
+------------------------------------------------------------------------------------------------------------+
```

| Region | 1920 x 1080 | 1280 x 800 | Min | CODESYS equivalent |
|---|---|---|---|---|
| Menu bar | 24 | 24 | - | menu bar |
| Toolbars | 2 rows x 30 | 2 rows x 30 (overflow `>>`) | - | standard + visualization toolbars |
| Left dock "Project" / "Variables" | 300 | 220 | 180 | Devices / POUs tree with bottom tabs |
| Centre: document tabs + visu editor | rest | rest | 400 x 240 | visualization editor |
| Editor upper strip (Interface Editor, Hotkeys Configuration, Element List) | 22 collapsed | 22 | - | the editor's collapsible upper area |
| Bottom dock "Messages" (centre column only) | 210 | 150 | 96 | Messages window |
| Right dock top "Visualization Toolbox" | 458 | 330 | 220 | Visualization Toolbox |
| Right dock bottom "Properties" | rest (~514) | rest | 240 | Properties |
| Right dock width | 340 | 290 | 260 | (CODESYS ~300 at 1920) |
| Status bar | 24 | 24 | - | status bar |

**Intentional deviations from CODESYS** (each keeps the CODESYS place, changes the arrangement):
1. Toolbox and Properties are **stacked** in the right dock instead of being tabs of one
   dock (CODESYS: "Properties | Visualization Toolbox | Tools" tabs at the bottom of the dock).
   At 1080 px both fit, and a visu designer needs both at once. Users can drag them into
   tabs (egui_dock); View > Reset Window Layout restores the stacked default.
2. The navigator shows the **VisuSYS project** (visualizations, dialogs, image pool, text
   lists, style, imported symbols) instead of the PLC device tree; the second tab is
   **Variables** (symbol browser) instead of POUs.
3. Menus are reduced to what an offline visu editor needs (no Project/Build/Online/Debug).
   "Visualization" sits after "View" instead of after "Help" (where the CODESYS plug-in
   appends it).
4. The page is drawn top-left anchored with an 8 px margin and a soft shadow on a light grey
   backdrop, so its boundary is visible (CODESYS draws on white with no boundary).

Docking uses `egui_dock`; every dock has a CODESYS-style title bar (24, chrome, title 12
regular, `chevron-down` (menu) / `pin` (auto-hide) / `close` icons at 14 px) and optional
bottom tabs (24, active tab white with a 2 px accent underline). Layout persists in
`layout.ron`; Window > Reset Window Layout restores this table.

## 2. Menus (full command lists)

Names follow the CODESYS English UI; VisuSYS additions are marked *(VisuSYS)*.

**File**: New Project… · Open Project… · Recent Projects ▸ · Close Project · Save Project ·
Save Project As… · Import CODESYS Export (*.export / PLCopenXML)… *(VisuSYS)* · Export for
CODESYS… *(VisuSYS)* · Page Setup… · Print… · Exit.

**Edit**: Undo · Redo · Cut · Copy · Paste · Delete · **Copy for CODESYS** *(VisuSYS)* ·
**Paste from CODESYS** *(VisuSYS)* · Duplicate *(VisuSYS)* · Select All · Find… · Replace… ·
Find Next · Find Previous · Bookmarks ▸ · Input Assistant… · Go to Definition.

**View**: Project (navigator) · Variables · Visualization Toolbox · Properties · Messages ·
Element List · Find Results · Full Screen · Zoom ▸ (Zoom In, Zoom Out, Zoom to Fit, 100 %,
Zoom to Selection) · Grid · Snap to Grid · Rulers *(VisuSYS)* · Guides *(VisuSYS)* · Outline
Mode *(VisuSYS)* · Theme ▸ (Light, Dark, Follow Windows) *(VisuSYS)*.

**Visualization**:
* Alignment ▸ Align Left · Align Top · Align Right · Align Bottom · Align Vertical Center ·
  Align Horizontal Center · Make Same Width · Make Same Height · Make Same Size ·
  Make Horizontal Spacing Equal · Make Vertical Spacing Equal · Distribute Horizontally
  (centres) *(VisuSYS)* · Distribute Vertically (centres) *(VisuSYS)*
* Order ▸ Bring to Front · Bring One to Front · Send One to Back · Send to Back
* Group · Ungroup
* Background… · Multiply Visu Element… · Frame Selection… · Edit Frame References…
* Interface Editor · Hotkeys Configuration · Element List
* Activate Keyboard Usage · Lock / Unlock Element *(VisuSYS)* · Show / Hide Element *(VisuSYS)*
* Rotate 90° Clockwise / Counterclockwise *(VisuSYS)* · Flip Horizontal / Vertical *(VisuSYS)*
* Bind to Variable… *(VisuSYS)* · Remove Binding *(VisuSYS)* · Check Visualization *(VisuSYS lint)*
* Preview (simulate values) *(VisuSYS)*

**Tools**: Import Variables (Symbol Configuration)… *(VisuSYS)* · Refresh Variables ·
CODESYS Integration… *(VisuSYS)* · Customize… (toolbars, keyboard) · Options…

**Window**: Close All Editors · Close All But This · Reset Window Layout · Next Editor ·
Previous Editor · open editors list.

**Help**: Contents · Keyboard Shortcuts · Release Notes · Report an Issue · Third-Party
Notices · About VisuSYS.

Command palette (Ctrl+Shift+P) lists every command above by its menu path; it is our
discovery aid, not a replacement for the menus.

## 3. Toolbars

Two rows of 30 on `surface.chrome`; buttons 24 x 24, icons 16 px in `text.secondary`;
hover = `raised_hover`; pressed = `raised_active`; toggled (tool active, Grid, Snap) =
`accent.subtle` fill + 1 px accent border + accent icon. Groups separated by 1 x 18 px
`border.default` dividers. Tooltips: command name + shortcut ("Align Left (Ctrl+Alt+Left)").

* **Row 1 (Standard)**: New, Open, Save | Undo, Redo | Cut, Copy, Paste, Delete | Find,
  Replace | **Copy for CODESYS** (accent button with label, 16 px `codesys-copy`, 12/600
  white) and **Paste from CODESYS** (bordered button with label) | Check Visualization,
  Preview.
* **Row 2 (Visualization)**: Select, Pan, Text, Pen | the six alignments | same
  width/height/size, equal spacing H/V | Order x4 | Group, Ungroup | Grid, Snap, Rulers |
  Zoom In, Zoom Out, Zoom to Fit, 100 %.
* At narrow widths groups collapse right-to-left into a `>>` overflow menu; the two
  labelled CODESYS buttons never collapse.

## 4. Visualization editor (centre)

* Document tabs (26): page icon + name, `*` when modified, close `x`; active tab white with
  a 2 px accent top line; overflow drop-down at the right (`chevron-down`), as in CODESYS.
* Upper strip (22, collapsed by default): "Interface Editor | Hotkeys Configuration |
  Element List" expanders; each opens a resizable pane above the canvas (CODESYS places
  these in the editor's upper area).
* Canvas: backdrop `surface.backdrop`; page top-left anchored at 8 px, shadow
  `canvas.page_shadow`; dot grid when Grid is on; zoom box (`100 %` field + `zoom-in`
  button) at the bottom-right corner of the editor, as in CODESYS; thin scrollbars.
* Selection (CODESYS look, see design-system §3): dotted two-tone outline per element, 8
  handles of 7 px, primary element blue handles, others dark, centre marker on the
  primary; multi-selection size in the status bar.
* Smart guides/distance pills appear only while dragging (VisuSYS addition), magenta.

## 5. Visualization Toolbox (right, top)

* Title bar "Visualization Toolbox".
* **Category button grid**, same names and order as CODESYS: Basic · Common Controls ·
  Alarm Manager · Measurement Controls · Lamps/Switches/Bitmaps · Special Controls ·
  Date/Time Controls · HTML5 Controls (any installed HTML5 element libraries) · Image Pool
  Dialogs · Current Project · Visu Dialogs · Favorites. Buttons 20 high, flat
  `surface.chrome` with a 1 px `border.subtle`, rows justified to the full width; the
  selected category = `accent.subtle` + accent border + 11/600 accent text.
* **Element tiles**: two columns, 152 x 56 at 1920 (icon 32 px in `text.secondary`, label
  11 px centred below, one line, ellipsis); hover = `raised_hover` + accent border at 35 %.
  The size slider in the footer switches tiles (32 px icon) <-> compact tiles (24 px) <->
  list rows (24 high, 16 px icon + label).
* Footer (28): search field ("Search toolbox", matches English/German label and type name),
  size slider, item count ("10 items"), as in CODESYS.
* Insert: drag a tile onto the canvas; click arms the creation tool (crosshair, Esc
  cancels); double-click inserts at the top-left of the visible area.

## 6. Properties (right, bottom) - classic two-column grid

```
| Filter v | Sort by v | Sort order v | [x] Advanced           |   toolbar 24 (as CODESYS)
| [search properties.................................]          |   VisuSYS addition
| Property                  | Value                            |   header 22, chrome
| Element name   (bold)     | btnStartPump (mono)            ~ |   row 22
| Type of element           | Button                           |
| v Position                                                   |   group row: chrome, chevron, 12/600
|     X          (bold)     | 20                             ~ |   indent 14 per level
|     Y                     | (mixed)                          |
| v Colors > v Normal state                                    |
|       Fill color (bold)   | [##][palette] Element-Fill-Color ~ |   style chip (teal)
| v Text variables                                             |
|     Text variable (bold)  | [link] PLC_PRG.fbPump.rSpeed     unlink | binding chip (violet)
| v Input configuration                                        |
|     Toggle                | [PLC_PRG.xStrat            /!\]  |   invalid: red 1 px border
|--------------------------------------------------------------|
| Fill color                                                   |   description area 44 (as CODESYS)
| Fill colour in normal state. From style: Element-Fill-Color. |
```

* Toolbar exactly as CODESYS: **Filter** (All / Modified / Bound to variable / From style /
  Has errors), **Sort by** (Category / Name), **Sort order** (Ascending / Descending),
  **Advanced** check box (shows the full property set; default on, like the reference).
  Search field below: filters by label, German label and CODESYS property path.
* Columns **Property | Value**, resizable divider (label default 150, min 96); rows 22,
  1 px `border.subtle` lines like the CODESYS grid; group rows on `surface.chrome` with a
  chevron (12 px) and 12/600 text; nesting indent 14. Group names and order are CODESYS'
  (Element name, Type of element, Position, Center, Colors > Normal state / Alarm state,
  Gradient, Appearance, Texts, Text properties, Absolute movement, Relative movement, Text
  variables, Dynamic texts, Font variables, Color variables, Appearance variables, State
  variables, Input configuration, Access rights …); expansion state persisted per path.
* **Label**: `text.secondary` regular when default; `text.primary` 600 when modified.
* **Value editors** (editor 20 high inside the row, 0 px radius until focused, then 1 px
  `border.focus` + focus ring): number (arithmetic allowed `120+16`), text, enum
  (`chevron-down`), check box (13 px), colour (14 px swatch + hex in mono), font, image,
  list. Long values truncate with an ellipsis, full text in the tooltip.
* **Bound to variable**: violet chip (`binding.subtle`, `link` 14 px, expression in mono 11
  `binding.text`); click edits with autocomplete over imported symbols (Ctrl+Space / F2 =
  Input Assistant); `unlink` icon in the trailing 20 px slot. Unbound bindable rows show
  a `link` icon on hover.
* **Style token**: teal chip (`style_token.subtle`, swatch, `style-token` icon, entry name
  11/600) for values taken from the CODESYS style (`Element-Fill-Color`); menu: Use fixed
  value / Pick another style entry.
* **Reset to default**: `reset` 12 px in the trailing slot, visible on modified rows
  (tertiary) and on hover (secondary).
* **Mixed values** (multi-selection): "(mixed)" in `text.tertiary`; typing applies to all
  selected elements in one undo step.
* **Invalid**: 1 px `semantic.error` border + `warning` icon; the message also appears in
  Messages; typing is never blocked.
* **Description area** (44, `surface.chrome`): property name 12/600 + help text 11, as in
  CODESYS.

## 7. Messages (bottom, centre column)

Title bar "Messages - Total n error(s), n warning(s), n message(s)" (CODESYS wording).
Toolbar (28): source drop-down ("VisuSYS checks", "Copy/Paste", "Import"), toggle
buttons `error` "n error(s)", `warning` "n warning(s)", `info` "n message(s)" (pressed =
shown), clear. Columns **Description | Page | Element | Position** (CODESYS: Description,
Project, Object, Position), rows 20, double-click selects the element on its page.
Bottom tabs: Messages · Find Results.

## 8. Status bar (24)

Left: "Ready" / progress text, selection summary ("3 elements selected · W 520 H 48").
Right (CODESYS order, cursor position at the far right): **Last check** `error` n `warning`
n (click = Messages) · CODESYS link: 8 px dot (`success` connected, `text.tertiary` idle,
`warning` version mismatch, `error` failed) + "CODESYS V3.5 SP22 · connected" (click =
CODESYS Integration dialog) · **X: 846, Y: 577** (page coordinates).

## 9. Empty states

Centred in the panel, max width 360: 32 px icon (`text.tertiary`), one sentence (13,
`text.secondary`), one button (28 high), optional link. No illustrations.

| Where | Text | Primary action | Secondary |
|---|---|---|---|
| No project open (editor) | "Open a VisuSYS project or a CODESYS export, or paste visualization elements." | **Open Project…** (Ctrl+O) | Import CODESYS Export…, Paste from CODESYS (Ctrl+Shift+V), recent projects (max 8) |
| No variables (Variables tab) | "Import the symbol configuration to bind elements to PLC variables." | **Import Variables…** | Connect to CODESYS |
| Nothing selected (Properties) | shows the page (visualization) properties; first line "No element selected" in tertiary | - | - |
| No messages | "No messages." | - | - |
| Toolbox search without hits | "No element matches "abc"." | Clear search | - |

## 10. Notifications

Toasts are rare and quiet: bottom-right of the editor above the zoom box, width 360,
`surface.overlay`, 1 px `border.default`, radius 6, toast shadow, 3 px semantic stripe,
16 px icon, title 12/600 + one line 12 secondary, close `x`; max 3 stacked; info/success
4 s, with action 8 s, errors stay (and are also written to Messages).
* Copy for CODESYS: **"Copied 12 elements for CODESYS"** / "Press Ctrl+V in the CODESYS
  visualization editor." Partial: warning toast "Copied 12 elements - 2 need attention",
  action "Show Messages".
* Paste from CODESYS: "Pasted 8 elements from CODESYS", action "Undo".
* CODESYS link changes are status-bar only.

## 11. Dialogs

Classic Windows dialogs, flat: title bar by the OS; content padding 16; footer with
right-aligned buttons 28 high, **OK / Cancel** order (CODESYS convention), Enter = OK,
Esc = Cancel (asks when dirty).
* **Options…** (Tools; 760 x 560, min 640 x 480): CODESYS-style category list on the left
  (General, Visualization Editor, Grid and Snap, Keyboard, CODESYS Integration, Theme,
  Files), property-sheet pages on the right; label column 160 + 16.
* **CODESYS Integration…** (560 x 440): detected CODESYS installations (version, status
  icon), "Install toolbar command" (shows the `visusys-command.ico` preview and the exact
  files that will change), inline progress and result; uninstall link.
* **About VisuSYS** (480 x 340): emblem 64 + wordmark, version/commit, "Independent
  open-source project, not affiliated with or endorsed by CODESYS GmbH. CODESYS is a
  registered trademark of CODESYS GmbH.", MIT licence, third-party notices (Lucide ISC,
  crate licences), "Copy version info", "Open repository".

## 12. Keyboard shortcuts - CODESYS first

Source column: **CODESYS** = the CODESYS standard assignment, kept so muscle memory works;
**VisuSYS** = no CODESYS default exists, taken from Figma/Illustrator where it does not
clash. CODESYS assignments marked (A) are assumed from CODESYS 3.5 defaults and must be
re-checked against Tools > Customize > Keyboard of the target version before release.
Alt+letter stays reserved for menu mnemonics. Scopes: Global, Editor (canvas focused),
Text (in-place text edit), Grid (property grid focused).

| Command | Shortcut | Scope | Source |
|---|---|---|---|
| New Project / Open Project / Save Project | Ctrl+N / Ctrl+O / Ctrl+S | Global | CODESYS |
| Print | Ctrl+P | Global | CODESYS |
| Undo / Redo | Ctrl+Z / Ctrl+Y | Global | CODESYS |
| Cut / Copy / Paste / Delete | Ctrl+X / Ctrl+C / Ctrl+V / Del | Editor | CODESYS (copy also writes the CODESYS clipboard format) |
| Select All | Ctrl+A | Editor | CODESYS |
| Find / Replace / Find Next / Find Previous | Ctrl+F / Ctrl+H / F3 / Shift+F3 | Global | CODESYS |
| Input Assistant (variable picker) | F2 | Grid, Text | CODESYS |
| Go to Definition | F12 | Grid | CODESYS (A) |
| Close editor / next editor | Ctrl+F4 / Ctrl+Tab | Global | CODESYS (A) |
| Move selection 1 px / grid step | Arrows / Shift+Arrows | Editor | CODESYS (A) |
| Rename (tree) | F2 | Project tree | Windows |
| **Copy for CODESYS** | Ctrl+Shift+C | Editor | VisuSYS |
| **Paste from CODESYS** | Ctrl+Shift+V | Editor | VisuSYS (plain Ctrl+V also detects CODESYS data) |
| Duplicate | Ctrl+D | Editor | VisuSYS (Figma) |
| Group / Ungroup | Ctrl+G / Ctrl+Shift+G | Editor | VisuSYS (Figma/Illustrator) |
| Bring One to Front / Bring to Front | Ctrl+] / Ctrl+Shift+] | Editor | VisuSYS (Figma) |
| Send One to Back / Send to Back | Ctrl+[ / Ctrl+Shift+[ | Editor | VisuSYS (Figma) |
| Align Left / Right / Top / Bottom | Ctrl+Alt+Left / Right / Up / Down | Editor | VisuSYS |
| Align Horizontal / Vertical Center | Ctrl+Alt+H / Ctrl+Alt+V | Editor | VisuSYS |
| Make Horizontal / Vertical Spacing Equal | Ctrl+Alt+Shift+H / Ctrl+Alt+Shift+V | Editor | VisuSYS |
| Select / Pan / Text / Pen tool | V / H / T / P (Esc = Select) | Editor | VisuSYS (Figma) |
| Pan temporarily | Space+drag, middle mouse | Editor | VisuSYS |
| Zoom In / Out | Ctrl+Plus / Ctrl+Minus, Ctrl+wheel at cursor | Editor | VisuSYS |
| 100 % / Zoom to Fit / Zoom to Selection | Ctrl+0 / Shift+1 / Shift+2 | Editor | VisuSYS (Figma) |
| Grid / Snap to Grid / Rulers | Ctrl+' / Ctrl+Shift+' / Ctrl+R | Editor | VisuSYS (Illustrator) |
| Outline Mode | Ctrl+Shift+Y | Editor | VisuSYS (Ctrl+Y is Redo in CODESYS) |
| Enter group / select parent | Enter / Shift+Enter | Editor | VisuSYS (Figma) |
| Bind to Variable / Remove Binding | Ctrl+K / Ctrl+Shift+K | Grid | VisuSYS |
| Reset property to default | Ctrl+Backspace | Grid | VisuSYS |
| Bold / Italic / Underline | Ctrl+B / Ctrl+I / Ctrl+U | Text | Windows |
| Check Visualization (lint) | Ctrl+Shift+B | Global | VisuSYS (F11 is reserved for CODESYS Build) |
| Preview (simulate values) | Ctrl+F5 | Global | VisuSYS (F5 is CODESYS Start; not reused to avoid surprises) |
| Command palette / Go to page, element, variable | Ctrl+Shift+P / Ctrl+Shift+O | Global | VisuSYS (Ctrl+P stays Print) |
| Options | Tools menu (no default) | Global | CODESYS |
| Help | F1 | Global | CODESYS |

A unit test in the app asserts no chord appears twice in one scope; user overrides live in
`keymap.toml` (Tools > Customize… > Keyboard, like CODESYS).

## 13. States

Hover 90 ms colour fade (`raised_hover`), pressed `raised_active`, focus = `border.focus`
+ 2 px `focus.ring`, disabled = `text.disabled` without hover, selection in lists and
trees = `accent.subtle` (text stays primary). Reduce-motion sets all durations to 0. Long
operations show progress text in the status bar; modal progress only above 1 s with Cancel.
