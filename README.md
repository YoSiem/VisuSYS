<p align="center">
  <img src="assets/logo/banner.png" alt="VisuSYS" width="720">
</p>

<p align="center">
  <strong>A fast, native editor for CODESYS V3.5 visualizations — edit outside the IDE, then paste into CODESYS with Ctrl+V.</strong>
</p>

<p align="center">
  <a href="https://github.com/YoSiem/VisuSYS/actions/workflows/ci.yml"><img src="https://github.com/YoSiem/VisuSYS/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64-0078d4.svg" alt="Platform: Windows 10/11 x64">
  <img src="https://img.shields.io/badge/CODESYS-3.5.22.30%2B-e30613.svg" alt="CODESYS 3.5.22.30+">
</p>

---

VisuSYS is a desktop editor for CODESYS V3.5 visualization pages, written in Rust. It
opens your project's visualizations, lets you build and change them quickly, and hands the
result back to CODESYS through the IDE's own clipboard format: select, **Ctrl+C** in
VisuSYS, **Ctrl+V** in the CODESYS visualization editor.

Element types and their properties are not hard-coded. VisuSYS reads them from the element
descriptors of the installed CODESYS visualization profile, so the toolbox, the property
names and the property ids match your CODESYS 1:1. New elements come from the IDE's own
toolbox defaults, and everything VisuSYS does not understand is kept and written back
unchanged.

## Contents

[Status](#status) · [Features](#features) · [Screenshots](#screenshots) ·
[Requirements](#requirements) · [Install](#install) ·
[CODESYS integration](#codesys-integration) · [Quick start](#quick-start) ·
[Typical workflows](#typical-workflows) · [Command line](#command-line) ·
[Compatibility and limitations](#compatibility-and-limitations) ·
[How it works](#how-it-works) · [Project layout](#project-layout) ·
[Contributing](#contributing) · [License and trademarks](#license-and-trademarks)

## Status

**v0.1.0 — first public release.** Expect rough edges; please report what breaks (see
[Contributing](#contributing)).

### Verification status

Checked live on **CODESYS V3.5 SP22 Patch 3 (3.5.22.30)**, Visualization profile 4.10.0.0,
with a throwaway project:

| Area | Result |
|---|---|
| Native Ctrl+V of VisuSYS clipboard payloads | **16/16 cases pass**: single elements, texts and tooltips (registered in the GlobalTextList automatically), button input actions, variable bindings, multi-selection, group, whole page |
| `.export` round trip IDE → VisuSYS → IDE | Identical apart from object and element identities; the application builds with **0 errors** |
| Generated pages: faceplate frame with Frames for instances, value rows, composite button, navigation bar, array grid | Import and build with **0 errors** |
| IDE scripts: variable import, hand-over to the app | Run in the real CODESYS scripting engine |

Not yet verified in a live IDE:

- installing the toolbar button into a real CODESYS profile (dry run only);
- the replace-on-import path of `visusys_import.py` (unit-tested against fakes);
- copying from the GUI window by hand (same code path as the CLI; covered by automated UI
  tests only).

## Features

**Clipboard round trip with CODESYS**
- Copy elements in VisuSYS and paste them into CODESYS with Ctrl+V; copy in CODESYS and
  paste into VisuSYS. Groups, bindings and input configuration come along.
- Unchanged data is re-encoded byte for byte; CODESYS assigns fresh element ids on paste.
- *Export for CODESYS* writes an `.export` that *Project > Import* adds as new objects.

**Faithful to your CODESYS installation**
- Toolbox, property grid and property ids come from the installed element descriptors and
  visualization styles; a snapshot of profile 4.10.0.0 is bundled for machines without
  CODESYS.
- The 59 standard toolbox entries are created from the IDE's own defaults.
- The canvas is drawn with GDI+, like the CODESYS editor. Common elements are rendered
  pixel-accurate, controls approximately, the rest as labelled placeholders
  ([fidelity tiers](#compatibility-and-limitations)).

**Variables and bindings**
- One click on the VisuSYS button in the CODESYS toolbar exports the project's
  declarations, IO mappings and visualizations, and opens them in VisuSYS
  (*Open in VisuSYS*).
- Alternatively, import the variables of a [cds-text-sync](https://github.com/ArthurkaX/cds-text-sync)
  sync folder (*Tools > Import Variables from cds-text-sync Folder*).
- Autocomplete over all project variables in every binding field (Ctrl+Space), with inline
  validation.
- Binding lint: unknown variables, type mismatches, write targets that are not writable,
  broken formats, missing input-action targets, covered inputs, frame parameter mismatches
  and more — with one-click fixes where possible.

**Editing tools**
- Arrange: align to selection, key object or page; distribute; set or remove spacing; same
  size; pack into grid; centre; z-order. All pixel-exact and one undo step each.
- Smart snapping to edges, centres, page, guides, equal spacing and sizes.
- *Multiply Visu Element*: array duplicate with rewritten bindings (array indices, name
  suffixes, instance lists, `$FIRSTDIM$`/`$SECONDDIM$`) and a preview of every change.
- Find & replace in expressions, texts, names, image ids and style names — by instance
  path (`fbPump1` never matches `fbPump10`), plain text or regular expression.
- Generators: faceplate from an FB or structure (optionally as a frame visualization with
  one Frame per instance), value rows, composite buttons, button and navigation bars,
  array grids, Frames for instances.

**Files and automation**
- Opens CODESYS `.export` files and cds-text-sync `project-view` XML; saves `.visusys`
  projects (one deterministic, diff-friendly JSON file) that keep the original export for
  byte-exact write-back.
- `visusys-cli` does all of the above headless: inspect, convert, clipboard copy/paste/dump,
  property get/set, lint, generate, replace, arrange, render to PNG, and CODESYS
  integration management.

## Screenshots

<p align="center">
  <img src="docs/screenshots/01-editor.png" alt="The VisuSYS editor: project tree, visualization page, toolbox, properties and messages" width="960">
  <br><em>The editor, laid out like CODESYS: project tree, page, toolbox, properties, messages.</em>
</p>

| | |
|---|---|
| <img src="docs/screenshots/03-variables-autocomplete.png" alt="Variables panel and autocomplete in an expression field" width="460"><br>Imported variables and autocomplete in binding fields | <img src="docs/screenshots/05-generate-faceplate.png" alt="Faceplate from Type dialog with preview" width="460"><br>*Generate > Faceplate from Type* with live preview |
| <img src="docs/screenshots/06-find-replace.png" alt="Find and Replace with the Find Results list" width="460"><br>Find & replace across bindings and texts | <img src="docs/screenshots/07-checks.png" alt="Checks in the Messages panel with quick fixes" width="460"><br>Binding and layout checks with quick fixes |
| <img src="docs/screenshots/04-copy-to-codesys-toast.png" alt="Copy for CODESYS and its notification" width="460"><br>*Copy for CODESYS*, then Ctrl+V in the IDE | <img src="docs/screenshots/08-dark-theme.png" alt="The editor in the dark theme" width="460"><br>Dark theme |

All screenshots (1920×1080, made from the demo project) are in
[`docs/screenshots/`](docs/screenshots/).

## Requirements

- Windows 10 or 11, x64.
- For the clipboard exchange and the IDE button: **CODESYS V3.5 SP22 Patch 3 (3.5.22.30)
  or newer** with **Visualization profile 4.10** or newer. Older versions are not
  supported.
- No administrator rights are needed for anything.

## Install

### Release archive

Download `VisuSYS-<version>-windows-x64.zip` from
[GitHub Releases](https://github.com/YoSiem/VisuSYS/releases), check it against the
published SHA-256 checksum, and unzip it anywhere you can write to (for example
`%LOCALAPPDATA%\Programs\VisuSYS`). Start `visusys.exe`.

The binaries are not code-signed yet, so Windows SmartScreen may warn on first start
(*More info > Run anyway*). See [docs/development.md](docs/development.md#code-signing-and-smartscreen).

### Build from source

Requires Rust 1.95 or newer and the MSVC build tools (see [CONTRIBUTING.md](CONTRIBUTING.md)).

```powershell
git clone https://github.com/YoSiem/VisuSYS.git
cd VisuSYS
cargo build --release -p visusys-app -p visusys-cli
```

The executables `visusys.exe` and `visusys-cli.exe` are in the `release` folder of the
cargo target directory.

## CODESYS integration

The integration adds an **Open in VisuSYS** command and, optionally, a button on the
*Standard* toolbar of CODESYS. **Close CODESYS first** — it rewrites its toolbar files
when it exits.

```powershell
visusys-cli codesys list                          # installed IDEs; 3.5.22.30+ are supported
visusys-cli codesys install --toolbar --dry-run   # show what would be written
visusys-cli codesys install --toolbar             # install
visusys-cli codesys check                         # verify
```

The same is available in the editor under *Tools > CODESYS Integration…*. Everything is
written inside your own user profile:

- `%LOCALAPPDATA%\CODESYS\Script Commands\VisuSYS\` — the IronPython scripts and the icon;
- `%LOCALAPPDATA%\CODESYS\Script Commands\config.json` — VisuSYS entries appended at the end;
- `%APPDATA%\CODESYS\UserOptions-*\*.opt.tbar` — the toolbar button (`--toolbar`), with a
  one-time backup;
- `%LOCALAPPDATA%\VisuSYS\codesys-integration.json` — what was installed, for uninstall.

`visusys-cli codesys uninstall` removes it again. Details, the manual toolbar setup and
troubleshooting: [docs/codesys-integration.md](docs/codesys-integration.md).

## Quick start

1. Install the integration as above, then start CODESYS and open your project.
2. Click the **VisuSYS** button in the toolbar. The script reads the project (it never
   saves, builds or goes online) and VisuSYS opens with all visualizations and variables.
3. Open a page in VisuSYS. Add elements from the toolbox or a generator, bind them with
   autocomplete, and arrange them.
4. Checks run in the background; *Visualization > Check Visualization* (Ctrl+Shift+B)
   runs them now. Fix what the Messages panel reports — many findings have a one-click
   fix, and VisuSYS warns before you copy a page that still has errors.
5. Select the elements and press **Ctrl+C**.
6. In CODESYS, open the target visualization, click into the editor and press **Ctrl+V**.
7. Going the other way: Ctrl+C in CODESYS, Ctrl+V in VisuSYS.

Without CODESYS you can still try the editor: *File > Open Demo Project* or
`visusys.exe --demo`.

## Typical workflows

**A composite button.** *Visualization > Generate > Composite Button…*: pick a preset
(Primary, Secondary, Danger, Outline), caption, optional icon and the action (tap, toggle,
write variable, show visualization, open dialog, ST code). VisuSYS builds one group of
background, caption, pressed and disabled overlays and an invisible input. Ctrl+C,
Ctrl+V in CODESYS — no more moving six elements by hand.

**A whole page.** Build or rework the page in VisuSYS, select all (Ctrl+A), Ctrl+C, and
paste into an empty visualization in CODESYS. To add it as a new object instead, use
*File > Export for CODESYS…* and import the file with *Project > Import* in CODESYS.

**Rebind a copied page to another instance.** Copy the page content for `fbPump1` in
CODESYS and paste it into VisuSYS. *Edit > Replace…* in *instance path* mode
`PLC_PRG.fbPump1` → `PLC_PRG.fbPump2` rewrites every binding (expressions, frame
parameters, input actions, Tap/Toggle variables) and leaves `fbPump10`, strings and
comments alone. Check the page against the project's variables, then Ctrl+C and paste
the copy into CODESYS. For many instances, a faceplate frame with one Frame per instance
is usually the better structure — see *Generate > Faceplate from Type…*.

## Command line

`visusys-cli.exe` covers the editor's engine without a window:

```powershell
visusys-cli new Rectangle --at 100,40 --size 200x80 --set "Texts/Text=Hello CODESYS" --copy
visusys-cli new Button --at 40,40 --set "Texts/Text=Run" --input toggle:GVL.xRun --copy
visusys-cli clipboard show                      # what CODESYS just copied
visusys-cli lint Plant.export --symbols symbols.json
visusys-cli replace Plant.export --find PLC_PRG.fbPump1 --with PLC_PRG.fbPump2 --mode symbol -o Plant2.export
visusys-cli generate nav-bar --pages Overview,Pumps,Alarms --current Pumps --copy
visusys-cli clipboard dump dump-after-copy      # attach to bug reports
```

Full reference with worked examples: [docs/cli.md](docs/cli.md).

## Compatibility and limitations

- **Rendering fidelity.** Rectangles, ellipses, lines, polygons, pies, labels, text fields,
  buttons, group boxes, images and groups are calibrated against the CODESYS editor
  (*Exact* tier). Check boxes, switches, lamps, meters, sliders, bar displays and similar
  controls are *Approximate*. Trends, charts, alarm tables, date/time controls, web,
  ActiveX and HTML5 controls are drawn as *placeholders*. The canvas shows the normal
  state at 100 % in the Flat style; other styles are untested and WebVisu renders
  differently anyway. See [docs/rendering.md](docs/rendering.md#6-known-deviations-from-codesys).
- **Frames and tab controls** show the editor's "Will be a Frame" box, not the content of
  the referenced visualization.
- **All data is preserved, not all of it is editable.** Elements VisuSYS cannot render or
  edit in detail (HTML5 controls, other profiles, unknown input actions) are carried
  through unchanged.
- **Model gaps:** group rotation is ignored for children; resizing does not scale fonts;
  frame references to visualizations in libraries or other projects need their interface
  from the project symbols. See [docs/model.md](docs/model.md#10-known-gaps).
- **Without CODESYS installed** the bundled 4.10.0.0 schema is used, with English property
  labels only.
- **Variables:** `symbols.json` contains the project's own declarations; library function
  block types come from a built-in catalog, and implicit compiler variables are not
  included.
- *Import page from VisuSYS* (an IDE script that imports exported pages) is experimental;
  its replace-on-import path has not been run in a live IDE yet.
- The toolbar-button installation has only been dry-run against a real CODESYS profile
  (see [Verification status](#verification-status)).
- CODESYS allows at most 16 Script Commands; the installer reports when none is free.

## How it works

CODESYS stores visualizations as an *archive*: a generic object graph that is written as
XML in `.export` files and in a compact binary form in the element repository and on the
clipboard. VisuSYS reads and writes both encodings losslessly; element properties are
`(id, value)` pairs whose ids are derived from the element's IEC member paths. Copied
elements travel as one binary archive per element inside a registered `System.Byte[]`
clipboard format.

- [docs/format/archive-xml.md](docs/format/archive-xml.md) — the archive object graph and its XML form
- [docs/format/archive-binary.md](docs/format/archive-binary.md) — the binary encoding
- [docs/format/property-ids.md](docs/format/property-ids.md) — how property ids are computed
- [docs/format/clipboard.md](docs/format/clipboard.md) — the clipboard format
- [docs/format/descriptors-and-styles.md](docs/format/descriptors-and-styles.md) — element descriptors and styles

All of this was learned from data written by a licensed CODESYS installation; no CODESYS
code is included or was decompiled ([NOTICE.md](NOTICE.md)). The full documentation index
is [docs/README.md](docs/README.md).

## Project layout

| Path | Purpose |
|---|---|
| `crates/visusys-archive` | Lossless reader/writer for the CODESYS archive: `.export` / project-view XML, binary archives, clipboard payload |
| `crates/visusys-schema` | Element types, property ids, property-panel layout and styles, read from the installation with a bundled fallback |
| `crates/visusys-model` | Document model: pages and elements as archive trees, typed properties, undoable operations, clipboard / `.export` / `.visusys` interchange |
| `crates/visusys-edit` | Editing tools: arrange, snapping, duplication, find & replace, lint, generators |
| `crates/visusys-symbols` | ST declaration parser, symbol index, completion and binding analysis |
| `crates/visusys-render` | GDI+ page renderer with fidelity tiers and calibration |
| `crates/visusys-platform` | Windows clipboard, single instance and IPC, CODESYS integration installer |
| `crates/visusys-assets` | Icons, application icons, design tokens |
| `crates/visusys-app` | The editor, `visusys.exe` (egui/eframe) |
| `crates/visusys-cli` | The command-line tool, `visusys-cli.exe` |
| `integration/codesys` | IronPython scripts that run inside CODESYS |
| `docs/` | Documentation ([index](docs/README.md)) |

## Contributing

Contributions are welcome — bug reports, fidelity fixes, docs and code. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first; it covers building, tests and the fixture
policy (never attach or commit customer projects). Please follow the
[Code of Conduct](CODE_OF_CONDUCT.md). For a failed paste, use the
*Paste into CODESYS failed* issue template and attach a `visusys-cli clipboard dump`.

Security problems: report them privately as described in [SECURITY.md](SECURITY.md).

## License and trademarks

VisuSYS is released under the [MIT License](LICENSE). Third-party notices are in
[NOTICE.md](NOTICE.md) and, in release archives, `THIRD_PARTY_LICENSES.html`.

CODESYS® is a registered trademark of CODESYS GmbH. VisuSYS is an independent community
project and is not affiliated with, sponsored or endorsed by CODESYS GmbH or WAGO. You need
your own licensed CODESYS installation to use the integration.

[cds-text-sync](https://github.com/ArthurkaX/cds-text-sync) is an independent MIT-licensed
tool for syncing CODESYS projects with text files; VisuSYS can import its sync folders and
uses an IDE-integration approach that follows it.
