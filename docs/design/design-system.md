# VisuSYS design system

Visual identity, icon system and design tokens for VisuSYS. Everything here is
data in `assets/` and is exposed to Rust by the crate `visusys-assets` (no GUI
dependency). The window layout and interaction spec is in [app-shell.md](app-shell.md).

**Direction (revision 2): "CODESYS, modernised".** A CODESYS engineer must find
every panel, menu and name where CODESYS has it, rendered flatter and crisper:
light theme by default, Segoe UI, 1 px borders instead of bevels, 4 px spacing,
vector icons, blue where CODESYS uses red. Primary target: 1920 x 1080 at 100 %;
1280 x 800 is the minimum-size check. The earlier Figma-like dark direction is
retired; the dark theme remains as an option.

Preview sheets (regenerate with `python assets/tools/contact_sheet.py`):

| Sheet | Files in `docs/design/preview/` |
|---|---|
| UI icons, 16/20/24 px + 16 px zoomed 3x | `ui-icons-dark.png`, `ui-icons-light.png` |
| Toolbox element icons | `element-icons-dark.png`, `element-icons-light.png` |
| Confusable sets side by side | `confusables-dark.png`, `confusables-light.png` |
| Logo at every size, command icon, wordmark | `logo.png` |
| Token swatches, contrast contract, type scale, canvas overlay on 18 page colours | `theme-dark.png`, `theme-light.png` |
| Main window mock (token-accurate) | `app-1920x1080-{light,dark}.png` (primary), `app-1280x800-{light,dark}.png` (minimum size) |

## 1. Identity

**Concept.** An emblem followed by a heavy, tight, geometric wordmark - the lockup
type CODESYS engineers know from their IDE, so VisuSYS reads as "from the same
world" - but with our own parts: a flat blue rounded square carrying a heavy white
**V**, then **VisuSYS** in hand-drawn lettering ("Visu" deep blue `#163E94`, "SYS"
VisuSYS blue `#1F5FD8`; on dark grounds `#B8CCFF` / `#6F9CFF`).

**How it differs from the CODESYS logo (legal boundary, public repository).**
CODESYS® and its logo are registered trademarks of CODESYS GmbH. The VisuSYS mark
is not traced or derived from it:
* colour: blue only - CODESYS' red is never used, nor any red/grey pairing;
* emblem: a *letter* emblem (a geometric V on a rounded square) - CODESYS' emblem is
  not a letter V and its shape is not reproduced or approximated;
* lettering: our own geometric construction (below), mixed case "VisuSYS"; no
  letter outline from the CODESYS wordmark or from any font is copied or traced;
* name: the only shared fragment is the generic "SYS" (system), set in a different
  colour and case relationship.
The banner and About dialog carry "independent project, not affiliated with or
endorsed by CODESYS GmbH".

**Wordmark construction grid** (units of the 64-unit wordmark line; banner = x3).
All glyphs are filled outlines built from rectangles, straight polygons and
concentric circular-arc bands - no strokes, no font:

| Parameter | Value |
|---|---|
| Baseline / x-height / cap height | y 47 / 22 (top y 25) / 30 (top y 17) |
| Stem width W | 6.2 everywhere; diagonals use horizontal width W / cos(angle) so the perpendicular weight is also 6.2 |
| Round overshoot | 0.7 above the x-/cap-line and below the baseline (s, S, u bowl) |
| V / Y | width 24, flat foot 5 (V, echoes the emblem); Y arms meet the stem at y 33 |
| i | stem W x 22, square dot W x W from y 16 (gap 2.8) |
| u | width 17, bowl = half annulus with centre-line radius (17 - W) / 2, right stem to the baseline |
| s / S | two stacked arc bands, bottom bowl radius = 1.08 x top (optical balance), terminals cut radially at 28°, both bands overlap 3° at the spine |
| Side bearings (tight) | V-i 2.4 · i-s 2.2 · s-u 2.0 · u-S 2.8 (case change) · S-Y 1.2 · Y-S 1.2 |
| Emblem to lettering | 18 units (emblem 60 high, x 2-62; lettering starts at x 80) |
| Colours | "Visu" `#163E94`, "SYS" `#1F5FD8` (dark grounds `#B8CCFF` / `#6F9CFF`); mono = `currentColor` |

| File | Use |
|---|---|
| `assets/logo/visusys-mark.svg` | Master emblem, 256 grid: tile `#1F5FD8`, radius 52, white V |
| `visusys-mark-32.svg`, `-24.svg`, `-20.svg`, `-16.svg` | Pixel-hinted emblems (V vertices on whole/half pixels); `app_icon::mark_svg_for(px)` picks one (<=16, <=20, <=28, <=40, else master). The 16 px icon is just the V emblem |
| `visusys-command-16.svg` | Toolbar variant: tile inset 0.5 px with a `#15449E` rim, separates from light CODESYS toolbars; the blue fill carries it on dark ones |
| `visusys-mark-mono.svg` | One colour, 24 grid, `currentColor` (outlined tile + solid V) - also `Icon::About` |
| `visusys-wordmark.svg` / `-dark.svg` / `-mono.svg` | Emblem + wordmark for light / dark grounds; one-colour version (`currentColor`, V knocked out of the emblem) |
| `banner.svg` / `banner.png` | 1280 x 320 README banner: white card with 1 px border (works on GitHub light and dark), emblem + wordmark, tagline, disclaimer strip |
| `assets/visusys.ico` | 16/20/24/32/40/48/64 (BMP frames) + 256 (PNG) |
| `assets/visusys-command.ico` | 16/32 (BMP) for the CODESYS script command button |

Small ICO frames are 32-bit BMP on purpose (old .NET `System.Drawing.Icon` loaders
reject PNG-compressed small frames). Clear space = 1/4 of the emblem width; minimum
size 16 px; never recolour the emblem, never put the blue emblem on blue (use mono).

## 2. Icon system

### Grid and drawing rules

* 24 x 24 viewBox, live area 2-22, strokes may reach 1-23.
* Stroke **2 px** (`stroke-width="2"` on the root), round caps and joins, `fill="none"`.
  Detail strokes **1.5 px** only (checked by `custom_icons_follow_the_stroke_rules`).
* Rectangles: `rx` 2 for containers, 1-1.5 for small objects; circles never below r 1.
* Single colour `currentColor`. Element icons may use a **second tone** =
  `fill="currentColor" fill-opacity=".25"` (or `.45`/`.5` for one secondary detail),
  so one tint still colours the whole icon and GPU tinting keeps working.
* No text glyphs except `1:1`, `?`, `B` (they are the meaning).
* Optical centring over mathematical centring; filled shapes are drawn ~1 px smaller
  than outlined ones.

### Sources

* **121 UI icons**: 37 VisuSYS originals (`assets/icons/ui/*.svg`, MIT) + 84 Lucide
  icons from the crates.io data crate `lucide-static-svg` 1.85.0 (ISC, see
  `assets/THIRD_PARTY_NOTICES.md`). Originals are drawn in Lucide's grammar so the two
  sources are indistinguishable. Manifest: `assets/icons/ui.toml`
  (`source = "file"` or `source = "lucide:<name>"`); `build.rs` generates `enum Icon`.
* **63 toolbox element icons**, all VisuSYS originals (`assets/icons/elements/`),
  manifest `assets/icons/elements.toml`.

### UI icon inventory (`*` = VisuSYS original)

| Group | Icons |
|---|---|
| file | file-new, file-open, save, save-as, import, export*, folder, history* |
| edit | undo, redo, cut, copy, paste, duplicate, delete, codesys-copy*, codesys-paste*, codesys* |
| tools | tool-select, tool-pan, tool-zoom, tool-text, tool-pen, eyedropper |
| view | zoom-in, zoom-out, zoom-fit*, zoom-selection*, zoom-100*, grid, snap, rulers*, guides*, outline-mode, preview |
| arrange | align-left*, align-center-h*, align-right*, align-top*, align-middle-v*, align-bottom*, distribute-h*, distribute-v*, space-h*, space-v*, same-width*, same-height*, same-size*, bring-to-front*, bring-forward*, send-backward*, send-to-back*, group, ungroup, lock, unlock, show, hide, rotate-cw, rotate-ccw, flip-h*, flip-v* |
| panels | layers, properties, toolbox, variables, pages, problems, panel-left, panel-right, panel-bottom |
| find | search, replace, filter, command-palette* |
| status | lint*, error, warning, info, success, notification, codesys-connected, codesys-disconnected, busy |
| binding | link, unlink, import-variables*, refresh, style-token, reset |
| app | settings, theme, help, about*, external-link, keyboard |
| chrome | chevron-down/up/left/right, expand, collapse, plus, minus, close, check, pin, unpin, more, more-vertical, drag-handle |
| text | bold*, italic, underline, strikethrough, text-align-left/center/right, text-valign-top*/middle*/bottom* |

**Hero actions.** `codesys-copy` / `codesys-paste` = the ordinary copy / clipboard
glyph with the **CODESYS interop badge**: a solid disc with a knocked-out ladder
contact `-| |-` (generic PLC symbol every PLC engineer reads, not CODESYS artwork).
The same contact, unboxed, is `codesys` (integration settings / install). In the
toolbar the hero copy is a filled accent button with label; paste is a secondary
button with label (see app-shell.md).

**Families that must stay distinguishable** (reviewed on `confusables-*.png`):

| Family | Distinguishing rule |
|---|---|
| align vs distribute vs spacing | align = outlined objects against a *key line*; distribute = three solid bars + *centre ticks on a baseline*; spacing = three solid bars + *gap markers between* them |
| z-order | arrow direction (up/down) + bar for "to front/back"; the moved object is solid (to front/back) or tinted (one step) |
| zoom | fit page = corners + outlined page; selection = corners + solid square; 100 % = `1:1`; zoom tool = Lucide zoom-in |
| polygon / polyline / Bezier | closed + tinted fill / open + vertex dots / curve + two handle lines with knobs |
| meters | 90° = quarter arc with pivot in the corner, 180° = half arc, Meter = full ring with 4 ticks |
| knobs | potentiometer = tinted knob + pointer + scale arc (active part solid); round slider = arc + knob *on* the arc, no centre knob; rotary switch = knob + pointer + two discrete position dots |
| switches | dip = lever with ball on a base; power = ⏻ in a disc; push = side view + down arrow; push LED = side view with a lit (solid) cap and rays; rocker = I/O rocker in a frame; lamp = bulb with base and rays |

### Element icon mapping

`element_icon_svg(type_name, variant)` resolves: exact type + variant (CODESYS sub
type, frame reference or file suffix, case-insensitive) -> type default -> alias ->
`html5.svg` for HTML5 controls (type names of the form `<Element>_<Library>`, any
library) -> `unknown.svg`.

| Category | Toolbox entry | CODESYS type name | Variant | Icon file |
|---|---|---|---|---|
| Basic | Rectangle | `VisuFbElemSimple` | `VISU_ST_RECTANGLE` | `VisuFbElemSimple-rectangle.svg` |
| Basic | Rounded rectangle | `VisuFbElemSimple` | `VISU_ST_ROUNDRECT` | `VisuFbElemSimple-roundrect.svg` |
| Basic | Ellipse | `VisuFbElemSimple` | `VISU_ST_CIRCLE` | `VisuFbElemSimple-ellipse.svg` |
| Basic | Line | `VisuFbElemLine` | | `VisuFbElemLine.svg` |
| Basic | Polygon | `VisuFbElemPolygon` | `VISU_PT_POLYGON` | `VisuFbElemPolygon-polygon.svg` |
| Basic | Polyline | `VisuFbElemPolygon` | `VISU_PT_POLYLINE` | `VisuFbElemPolygon-polyline.svg` |
| Basic | Bézier curve | `VisuFbElemPolygon` | `VISU_PT_POLYBEZIERS` | `VisuFbElemPolygon-bezier.svg` |
| Basic | Pie | `VisuFbElemPie` | | `VisuFbElemPie.svg` |
| Basic | Image | `VisuFbElemImage` | | `VisuFbElemImage.svg` |
| Basic | Frame | `VisuFbFrame` | | `VisuFbFrame.svg` |
| Common controls | Label | `VisuFbLabel` | | `VisuFbLabel.svg` |
| Common controls | Combo box, integer | `VisuFbComboBoxInteger` | | `VisuFbComboBoxInteger.svg` |
| Common controls | Combo box, array | `VisuFbComboBoxArray` | | `VisuFbComboBoxArray.svg` |
| Common controls | Tabs | `VisuFbTabControl` | | `VisuFbTabControl.svg` |
| Common controls | Button | `VisuFbElemButton` | | `VisuFbElemButton.svg` |
| Common controls | Group box | `VisuFbGroupBox` | | `VisuFbGroupBox.svg` |
| Common controls | Table | `VisuFbElemTable` | | `VisuFbElemTable.svg` |
| Common controls | Text field | `VisuFbElemTextfield` | | `VisuFbElemTextfield.svg` |
| Common controls | Scroll bar | `VisuFbElemScrollbar` | | `VisuFbElemScrollbar.svg` |
| Common controls | Slider | `VisuFbElemSlider` | | `VisuFbElemSlider.svg` |
| Common controls | Spin box | `VisuFbElemSpinControl` | | `VisuFbElemSpinControl.svg` |
| Common controls | Invisible input | `VisuFbElemInvisibleInput` | | `VisuFbElemInvisibleInput.svg` |
| Common controls | Check box | `VisuFbCheckbox` | | `VisuFbCheckbox.svg` |
| Common controls | Progress bar | `VisuFbProgressBar` | | `VisuFbProgressBar.svg` |
| Common controls | Radio buttons | `VisuFbRadioButton` | | `VisuFbRadioButton.svg` |
| Alarm manager | Alarm table | `VisuFbElemAlarmTable` | | `VisuFbElemAlarmTable.svg` |
| Alarm manager | Alarm banner | `VisuFbElemAlarmBanner` | | `VisuFbElemAlarmBanner.svg` |
| Measurement | Bar display | `VisuFbElemBarDisplayImage` | | `VisuFbElemBarDisplayImage.svg` |
| Measurement | Meter 90° | `VisuFbElemMeter90` | | `VisuFbElemMeter90.svg` |
| Measurement | Meter 180° | `VisuFbElemMeter180` | | `VisuFbElemMeter180.svg` |
| Measurement | Meter (360°) | `VisuFbElemMeter360` | | `VisuFbElemMeter360.svg` |
| Measurement | Potentiometer | `VisuFbElemPotentiometer360` | | `VisuFbElemPotentiometer360.svg` |
| Measurement | Donut chart | `VisuFbDonutChart` | | `VisuFbDonutChart.svg` |
| Measurement | Round slider | `VisuFbRoundSlider` | | `VisuFbRoundSlider.svg` |
| Measurement | Histogram | `VisuFbHistogram` | | `VisuFbHistogram.svg` |
| Lamps/switches | Image switcher | `VisuFbImageSwitcher` | | `VisuFbImageSwitcher.svg` |
| Lamps/switches | Lamp | `VisuFbElemLamp` | | `VisuFbElemLamp.svg` |
| Lamps/switches | Dip switch | `VisuFbElemDipSwitch` | | `VisuFbElemDipSwitch.svg` |
| Lamps/switches | Power switch | `VisuFbElemPowerSwitch` | | `VisuFbElemPowerSwitch.svg` |
| Lamps/switches | Push switch | `VisuFbElemPushSwitch` | | `VisuFbElemPushSwitch.svg` |
| Lamps/switches | Push switch LED | `VisuFbElemPushSwitchLed` | | `VisuFbElemPushSwitchLed.svg` |
| Lamps/switches | Rocker switch | `VisuFbElemRockerSwitch` | | `VisuFbElemRockerSwitch.svg` |
| Lamps/switches | Rotary switch | `VisuFbElemRotarySwitch` | | `VisuFbElemRotarySwitch.svg` |
| Special | Trace | `VisuFbElemRuntimeTrace` | | `VisuFbElemRuntimeTrace.svg` |
| Special | Trend | `VisuFbElemTrend` | | `VisuFbElemTrend.svg` |
| Special | Legend | `VisuFbElemLegendDisplayer` | | `VisuFbElemLegendDisplayer.svg` |
| Special | ActiveX | `VisuFbNativeElement` | | `VisuFbNativeElement.svg` |
| Special | Web browser | `VisuFbWebBrowser` | | `VisuFbWebBrowser.svg` |
| Special | Busy symbol, cube | `VisuFbWaitingCube` | | `VisuFbWaitingCube.svg` |
| Special | Busy symbol, flower | `VisuFbWaitingFlower` | | `VisuFbWaitingFlower.svg` |
| Special | Text editor | `VisuFbElemTextEditor` | | `VisuFbElemTextEditor.svg` |
| Special | Path3D | `VisuFb3DPathViewElement` | | `VisuFb3DPathViewElement.svg` |
| Special | Control panel | `VisuFbFrame` | `VisuElem3DPath.ControlPanel` | `VisuFbFrame-controlpanel.svg` |
| Special | Cartesian XY chart | `VisuFbElemXYChart` | | `VisuFbElemXYChart.svg` |
| Special (hidden in 4.10) | Cam displayer | `VisuFbCamDisplayer` | | `VisuFbCamDisplayer.svg` |
| Date/time | Date range picker | `VisuFbElemDateRangeSelector` | | `VisuFbElemDateRangeSelector.svg` |
| Date/time | Time range picker | `VisuFbElemTimeSelector` | | `VisuFbElemTimeSelector.svg` |
| Date/time | Date picker | `VisuFbCalendarElement` | | `VisuFbCalendarElement.svg` |
| Date/time | Analog clock | `VisuFbAnalogClockElement` | | `VisuFbAnalogClockElement.svg` |
| Date/time | Date/time picker | `VisuFbDateTimePicker` | | `VisuFbDateTimePicker.svg` |
| Other | Group | `VisuFbGroup` | | `VisuFbGroup.svg` |
| Fallback | HTML5 control (any `<Element>_<Library>` type) | - | | `html5.svg` |
| Fallback | Unknown element | - | | `unknown.svg` |
| (hidden alias) | Bar display, free configurable | `VisuFbElemBarDisplay` | | `VisuFbElemBarDisplayImage.svg` |
| (hidden alias) | Meter, free configurable | `VisuFbElemMeter` | | `VisuFbElemMeter360.svg` |
| (hidden alias) | Potentiometer, free configurable | `VisuFbElemPotentiometer` | | `VisuFbElemPotentiometer360.svg` |

Control panel is not its own type: CODESYS inserts a `VisuFbFrame` referencing
`VisuElem3DPath.ControlPanel` (observed in the IDE experiments), hence the variant.

## 3. Design tokens (`assets/theme/tokens.toml`)

One file, both themes. The Rust structs use `deny_unknown_fields`, so TOML and API
cannot drift. `Theme::dark()` / `Theme::light()` return a typed `Theme`;
`Tokens::embedded()` exposes everything including the contrast contract.

### Colour

Light is the default (`meta.default_theme = "light"`, `Theme::default()`).

| Role | Light (default) | Dark (option) | Use |
|---|---|---|---|
| `surface.backdrop` | `#E9ECF0` | `#0F1115` | editor area around the visualization page |
| `surface.chrome` | `#F3F4F6` | `#16181D` | menu bar, both toolbars, dock title bars, tab strips, property group rows, status bar |
| `surface.panel` | `#FFFFFF` | `#1B1E24` | tree, toolbox, property grid, messages (white like CODESYS) |
| `surface.raised` / `_hover` / `_active` | `#FFFFFF` / `#E8F0FD` / `#D3E2FB` | `#23272F` / `#2A2F38` / `#323844` | inputs / hover rows, tiles, buttons / pressed, toggled tools |
| `surface.overlay` | `#FFFFFF` | `#262A33` | menus, popovers, tooltips, dialogs, toasts |
| `text.primary / secondary / tertiary / disabled` | `#1B1F24 / #4B5563 / #5F6773 / #A1A8B3` | `#E6E9EF / #A3ABBA / #8A93A3 / #5A6273` | four levels; tertiary still AA, disabled WCAG-exempt |
| `border.subtle / default / strong / focus` | `#E1E4E8 / #C5CBD3 / #98A1AE / #1F5FD8` | `#262A32 / #353B47 / #4A5263 / #5B94FF` | grid lines / input + dock frames / hover / focus |
| **accent** `base / hover / active` | `#1F5FD8 / #1A52BE / #15449E` | `#2766E8 / #2F6FED / #1F56CC` | the only accent ("VisuSYS blue", CODESYS uses red here): hero button, toggled tools, selected toolbox category, active tab marker |
| `accent.subtle / subtle_hover / text` | `#1F5FD81F / #1F5FD82E / #1C55C8` | `#3D7BFF29 / #3D7BFF3D / #7AA7FF` | selected rows, toggled tool background, links |
| semantic `success / warning / error / info` | `#166F30 / #8A5C00 / #BB1F2A / #0860C8` | `#3FB950 / #D29922 / #FF6A61 / #58A6FF` | + `*_subtle` fills at 10-14 % alpha; Messages panel icons |
| `binding` base / text | `#7C3AED / #6D28D9` | `#B392F0 / #C9B2FF` | property bound to a PLC variable (violet chip) |
| `style_token` base / text | `#0F766E / #0B6159` | `#3CCBBE / #5ED9CE` | property taken from a named CODESYS style entry (teal chip) |
| `focus.ring` | `#1F5FD840` | `#5B94FF4D` | 2 px outer glow around `border.focus` |

### Canvas overlay - CODESYS-like, two-tone

Selection looks like the CODESYS editor, modernised: each selected element gets a
**dotted outline** and **8 square handles (7 px)**; the *primary* (first-clicked)
element's handles are filled `canvas.selection` (`#1F5FD8`), the others' are dark
(`canvas.handle_fill` `#1B1F24`), every handle has a 1 px white rim; the primary
element shows the rotation-centre marker (circle + cross). The grid is a dot grid
(`grid_major`, 32 % neutral grey). Rulers exist but are off by default (CODESYS has none).

Visibility on any page colour (two-tone technique):
* the dotted outline and the marquee alternate dash A `#FFFFFF` / dash B
  `#000000CC` (2/2 px), so one of the two always contrasts;
* lines that carry meaning (hover outline, smart guides `#E5195F`, user guides
  `#0097A7`) are a 1 px core over a 3 px light halo (`#FFFFFFD9`) over a 5 px dark
  halo (`#00000099`);
* handles: white rim + coloured/dark fill.
`canvas_overlay_is_visible_on_every_test_page` checks all roles against 20 page
colours (black, white, greys, pure RGB/CMY, CODESYS' default `#C0C0C0`, the
selection colours themselves).

### Spacing, radii, sizes

* Spacing (4 px base): 2, 4, 8, 12, 16, 20, 24, 32, 40.
* Radii are IDE-restrained: xs 2 (handles, chips in rows), sm 3 (editors, tool
  buttons, category buttons), md 4 (buttons, tiles), lg 6 (menus, dialogs, toasts).
  No pill chips.
* Density for 1920 x 1080 at 100 %: menu bar 24, **two toolbar rows of 30**
  (24 px buttons, 16 px icons), dock title bar 24, tab strips 26, tree / messages rows
  20, **property rows 22** (editor 20, label column 150), toolbox tiles 152 x 56 in two
  columns (icon 32), status bar 24. 150 properties = 3300 px, about 30 rows visible in
  the Properties dock at 1080.

### Typography

UI: Segoe UI Variable Text -> Segoe UI -> Inter -> Noto Sans. Display (titles):
Segoe UI Variable Display. Mono (variable expressions, values, hex, paths): Cascadia
Mono -> Consolas -> JetBrains Mono.

| Style | Size / line | Weight | Use |
|---|---|---|---|
| caption | 11/14 | 400 | status bar, ruler numbers, badges, shortcut hints, category headers (600) |
| body | 12/16 | 400 | property grid, trees, tables, menus |
| body_strong | 12/16 | 600 | modified-property labels, group headers, active tab |
| ui | 13/18 | 400 | dialogs, buttons with labels, toasts |
| subtitle | 15/20 | 600 | dialog section headers, empty-state titles |
| title | 18/24 | 600 | dialog titles |
| display | 28/36 | 600 | About / welcome |
| mono / mono_small | 12/16, 11/14 | 400 | expressions, values, IDs |

egui note: weights need separate faces (load `seguisb.ttf` as the 600 family).

### Icons, elevation, motion

* Icon sizes: 12 (inline row affordances), 16 (menus, trees, tabs, status), 20
  (toolbar, panel headers), 24 (toolbox tiles), 32 (toasts, dialogs), 48 (empty states).
* Shadows (`offset_y / blur / colour`): popover 4/16, dialog 16/48, toast 8/24; dark
  theme uses black 45-55 %, light theme `#101828` at 12-18 %.
* Motion: 90 ms colour (hover/press), 150 ms popovers/collapse, 220 ms dialogs/toasts,
  ease-out `cubic-bezier(0.2,0,0,1)`, tooltip delay 450 ms, toasts 4 s (8 s with an
  action; errors stay). Reduce-motion -> all 0.

### Contrast contract (computed by `cargo run -p visusys-assets --example contrast_report`, enforced by `themes_load_and_meet_the_contrast_contract`)

Translucent backgrounds are composited over `surface.panel` first.

| Foreground | Background | Min | Dark | Light |
|---|---|---:|---:|---:|
| `text.primary` | `surface.panel` | 4.5 | 13.73 | 16.56 |
| `text.primary` | `surface.chrome` | 4.5 | 14.60 | 15.05 |
| `text.primary` | `surface.raised` | 4.5 | 12.31 | 16.56 |
| `text.primary` | `surface.raised_hover` | 4.5 | 11.05 | 14.44 |
| `text.primary` | `surface.raised_active` | 4.5 | 9.67 | 12.65 |
| `text.primary` | `surface.overlay` | 4.5 | 11.82 | 16.56 |
| `text.primary` | `surface.backdrop` | 4.5 | 15.54 | 13.97 |
| `text.primary` | `accent.subtle` | 4.5 | 11.30 | 13.94 |
| `text.primary` | `accent.subtle_hover` | 4.5 | 10.14 | 12.71 |
| `text.secondary` | `surface.panel` | 4.5 | 7.23 | 7.56 |
| `text.secondary` | `surface.chrome` | 4.5 | 7.69 | 6.87 |
| `text.secondary` | `surface.raised` | 4.5 | 6.48 | 7.56 |
| `text.secondary` | `surface.overlay` | 4.5 | 6.22 | 7.56 |
| `text.tertiary` | `surface.panel` | 4.5 | 5.39 | 5.72 |
| `text.tertiary` | `surface.chrome` | 4.5 | 5.74 | 5.19 |
| `text.tertiary` | `surface.raised` | 4.5 | 4.84 | 5.72 |
| `text.accent` | `surface.panel` | 4.5 | 7.00 | 6.60 |
| `text.accent` | `accent.subtle` | 4.5 | 5.76 | 5.55 |
| `text.on_accent` | `accent.base` | 4.5 | 5.06 | 5.70 |
| `text.on_accent` | `accent.hover` | 4.5 | 4.55 | 7.01 |
| `text.on_accent` | `accent.active` | 4.5 | 6.44 | 8.93 |
| `semantic.success` | `surface.panel` | 4.5 | 6.57 | 6.27 |
| `semantic.warning` | `surface.panel` | 4.5 | 6.61 | 5.81 |
| `semantic.error` | `surface.panel` | 4.5 | 5.95 | 6.28 |
| `semantic.info` | `surface.panel` | 4.5 | 6.61 | 5.97 |
| `semantic.success` | `semantic.success_subtle` | 4.5 | 5.21 | 5.39 |
| `semantic.warning` | `semantic.warning_subtle` | 4.5 | 5.25 | 5.26 |
| `semantic.error` | `semantic.error_subtle` | 4.5 | 4.86 | 5.30 |
| `semantic.info` | `semantic.info_subtle` | 4.5 | 5.21 | 5.14 |
| `text.primary` | `semantic.error_subtle` | 4.5 | 11.20 | 13.97 |
| `semantic.error` | `surface.overlay` | 4.5 | 5.12 | 6.28 |
| `semantic.success` | `surface.overlay` | 4.5 | 5.66 | 6.27 |
| `binding.text` | `surface.raised` | 4.5 | 8.05 | 7.10 |
| `binding.text` | `binding.subtle` | 4.5 | 6.78 | 6.12 |
| `style_token.text` | `surface.raised` | 4.5 | 8.76 | 7.32 |
| `style_token.text` | `style_token.subtle` | 4.5 | 7.45 | 6.36 |
| `canvas.snap_text` | `canvas.snap` | 4.5 | 4.53 | 4.53 |
| `canvas.ruler_text` | `canvas.ruler_bg` | 4.5 | 5.74 | 5.19 |
| `border.focus` | `surface.panel` | 3.0 | 5.66 | 5.70 |
| `border.focus` | `surface.raised` | 3.0 | 5.08 | 5.70 |
| `text.secondary` | `surface.raised_active` | 3.0 | 5.09 | 5.77 |
| `accent.base` | `surface.panel` | 3.0 | 3.30 | 5.70 |
| `binding.base` | `surface.raised` | 3.0 | 5.91 | 5.70 |
| `style_token.base` | `surface.raised` | 3.0 | 7.47 | 5.47 |

Not in the contract on purpose: `text.disabled` (WCAG exempts inactive controls) and
control *outlines* (`border.default` ~1.5:1) - controls are identified by fill +
outline + label together, focus by the 5:1 focus border.

## 4. Using it from the GUI

```rust
use visusys_assets::{theme::Theme, Icon, IconCache, Rgba8};
let theme = Theme::dark();                       // or Theme::light()
let mut icons = IconCache::new();
let img = icons.icon(Icon::CodesysCopy, (20.0 * ppp) as u32, Rgba8::WHITE);
// egui: ColorImage::from_rgba_unmultiplied(img.size(), &img.pixels) -> texture,
//       then Image::new(tex).tint(theme_color) for normal/hover/disabled/accent.
```

Rasterise at physical pixels (`size_pt * pixels_per_point`), cache per size, clear the
cache on DPI change. Element icons: `icons.element(type_name, variant, px, tint)`.

## 5. Review notes (self-review loop)

Revision 1 (Figma-like dark direction, retired) is kept below for the record; revision 2 (CODESYS, modernised) follows it.

Sheets were rendered with the production rasteriser and critiqued after each round.

**Round 1** (first full render)
* Logo read as a "fork"/node-graph icon: arms short, anchors too big. -> V lengthened
  (apex 190 of 256), anchors 38 px with 10 px rim, amber anchor 52 px.
* 24 px frame (scaled from the 32 master) blurred the hollow anchors. -> added
  hand-hinted 20 and 24 px masters; 16 px now uses 1 px-rim hollow anchors on whole
  pixels; `mark_svg_for` picks per size.
* `space-h`/`space-v` gap markers were 1 px long and vanished at 16 px. -> narrower
  bars, 2 px gap markers.
* `zoom-fit`, `zoom-selection` and `tool-zoom` (Lucide scan-search) were three
  corner-bracket glyphs. -> selection = solid inner square; zoom tool = zoom-in.
* Element icons: Tabs read as a folder (one tab + body) -> three tabs, active one
  tinted. Radio buttons touched and read as "8" -> smaller, separated circles.
  Potentiometer's dashed scale became noise at 16 px -> solid scale arc with an
  active segment. Lamp looked like a "brightness" sun -> bulb with base. Cam
  displayer looked like a lollipop -> larger cam + roller follower.
* Theme: dark `error` on `error_subtle`/`overlay` failed AA (4.24/4.29) -> `#FF6A61`.
  Light success/error/info on their subtle fills failed (4.19-4.29) -> darkened.
  Light style-token text 4.49 -> `#0B6159`. Selection overlay on a page painted in
  the selection colour failed 3:1 -> dark halo 50 % -> 60 %.
* Sheet tooling bug: labels containing the word "currentColor" were recoloured by the
  tint substitution; logo sheet overlapped - fixed.

**Round 2**
* Rotary switch redrawn as a knob with a diagonal bar read as a "prohibited" sign ->
  knob + pointer + two discrete position dots (a later pass removed a top tick that
  made it look like a stopwatch).
* Confirmed at 16 px: align vs distribute vs spacing, the z-order quartet, the three
  meters, the five switches + lamp, polygon/polyline/Bezier and the hero copy/paste
  pair are separable; the badge reads as "special copy" at 16 px and as a PLC contact
  at 24 px.
* App mock: selection outlines were offset from the selected buttons, long variable
  and style names overflowed the property editor -> fixed; spec now says editors
  truncate with an ellipsis and show the full value in a tooltip.

**Revision 2 - "CODESYS, modernised" (user feedback: closer to CODESYS, logo like CODESYS but blue with a V)**

Reference: CODESYS V3.5 SP22 Patch 3 screenshots (visu editor with the Basic toolbox
category, the full-screen render references and the Properties panel with Advanced
on). Observed and adopted: menu bar + two rows of 16 px toolbars; Devices tree left
with bottom tabs; document tabs over the editor with a collapsible upper area
(interface editor / hotkeys); Messages panel at the bottom of the centre column with
a source drop-down and Errors / Warnings / Messages toggle buttons and the columns
Description, Project, Object, Position; Visualization Toolbox on the right with a
grid of category buttons, two-column large-icon element list, size slider, search
and item count; Properties as a two-column grid with Filter / Sort by / Sort order /
Advanced, grey group rows and a description area at the bottom; status bar with the
cursor position `X: …, Y: …` at the far right; selection with small square handles,
blue on the primary element, black on the others, dotted outline, centre marker.

*Round 1* (mock compared region by region with the CODESYS visu editor, "would a CODESYS user find every panel?")
* All seven regions line up (menus/toolbars, navigator, editor, messages, toolbox,
  properties, status). Differences found: the toolbox was too short and cut off two
  of the ten Basic elements -> toolbox dock 458 px; category buttons wrapped raggedly
  -> justified rows like the CODESYS button grid; collapsed tree folders showed open
  chevrons -> chevron state follows children; menu spacing was uneven (width
  estimate) -> per-glyph width table.
* Logo: the first wordmark's "s" was too narrow and looked lighter than the stems ->
  elliptical bowls, wider s/S, uniform 6.5 weight.

*Round 2*
* Properties next to toolbox: CODESYS shows them as tabs in one dock; at 1920 x 1080
  VisuSYS stacks Toolbox (top) over Properties (bottom) so a designer sees both while
  placing elements - the only intentional layout change; tabbing them back is one
  drag (egui_dock).
* Toolbox glyphs: CODESYS uses grey filled 3-D shapes; ours stay flat line icons
  with a 30 % fill (raised from 25 % for this revision) in `text.secondary`, so the
  silhouettes match the CODESYS vocabulary (rectangle, rounded rectangle, ellipse,
  line, polygon, polyline, Bezier, pie, image, frame) without copying artwork.
* 16 px toolbar icons on the light toolbar: crisp at 100 %, toggled state (Grid,
  Snap) uses `accent.subtle` + accent border, distinguishable from hover.
* 1280 x 800: everything fits; long tree labels and property values must truncate
  with an ellipsis (spec'd in app-shell.md).

**Wordmark redraw (revision 2.1)** - the hand-drawn monoline letters had uneven weight,
wobbly s/S/u curves and irregular spacing. Redrawn as constructed outlines on the grid
above. Review at banner size and at 24 px: round 1 showed the i-dot colliding with the
V's arm (gap had been measured at the x-height) and an anti-aliasing seam where the u's
stem met its bowl -> gap now measured at the V's top corner, stem overlaps the bowl by 1
unit. Round 2: weight even across straight, diagonal and round strokes; s/S read as one
family; spacing even; legible down to the 24 px wordmark.

**Known weaknesses after review**
* `flip-v` reads less clearly than `flip-h` at 16 px (rotated triangles).
* `combo box integer` vs `combo box array` differ only by `#` vs `[ ]`, legible at 24
  px (toolbox) but not at 16 px.
* Lucide icons are 2 px strokes on 24 px; at 16 px they become 1.33 px and slightly
  soft (standard for Lucide). A 16 px-hinted set would be a future improvement.
* The comparison reference is a downscaled JPEG (2560 x 1440 -> 1456 px wide), so the
  CODESYS side is softer than the VisuSYS side.
* The menu set is reduced to File, Edit, View, Visualization, Tools, Window, Help;
  CODESYS users will miss Project/Build/Online/Debug (VisuSYS has no PLC runtime).
* The banner tagline uses system Segoe UI (rendered into the PNG; the SVG falls back
  to the viewer's sans-serif).
* `lucide-static-svg` compiles all ~2 200 Lucide strings into the match tables
  (~1.5 MB of string data before LTO); only the referenced ones survive in release
  builds if the linker strips them, otherwise expect ~1 MB binary growth.
