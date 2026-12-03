# `visusys-cli` — command-line tool

`visusys-cli.exe` is the headless part of VisuSYS. Use it to:

* look into visualization files and clipboard data (`inspect`, `clipboard show`);
* convert between CODESYS `.export` files, `.visusys` projects and clipboard payloads (`convert`);
* put elements on the clipboard for Ctrl+V in CODESYS, and save what was copied in CODESYS
  (`clipboard copy`, `clipboard paste`, `new … --copy`);
* edit properties from scripts (`props get` / `props set`);
* check variable bindings against the project's symbols (`symbols check`) and lint whole
  pages with automatic fixes (`lint`);
* generate faceplates, composite buttons, navigation bars and array grids (`generate`), rename
  variables everywhere (`replace`) and line elements up (`arrange`);
* install, check and remove the CODESYS toolbar integration (`codesys …`);
* collect diagnostics for bug reports (`clipboard dump`, `info`, `selftest`).

The crate is `crates/visusys-cli`. Build it with
`cargo build --release -p visusys-cli`. The binary is in the cargo target directory
(`cargo metadata --format-version 1 --no-deps` prints it as `target_directory`).

---

## 1. Basics

### Global options

| Option | Meaning |
|---|---|
| `--json` | Print one JSON document on stdout instead of text. Streaming commands (`clipboard watch`, `ipc listen`) print one JSON object per line. Errors are also printed as `{"error": {...}}` unless the command already printed its result. |
| `-v`, `-vv`, `-vvv` | More log output on stderr (info, debug, trace). `RUST_LOG` works too. |
| `-q` | Only errors on stderr. |
| `--log-file FILE` | Also append a debug log to `FILE`. Attach it to bug reports. |
| `--color auto\|always\|never` | Colours only on a terminal by default. `NO_COLOR` is honoured. JSON never contains colours. |
| `--schema auto\|installed\|builtin` | Element schema. `auto` uses the installed CODESYS visualization profile if there is one, else the built-in 4.10.0.0 snapshot (English labels only). |
| `--lang LANG` | Language of Properties-panel labels (`en`, `de`, …). Other languages than English need an installed CODESYS. |

On Windows the console output code page is switched to UTF-8 while the tool runs (and
restored afterwards), so umlauts survive redirection into files and pipes.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | Unexpected failure (I/O error, internal error). |
| 2 | Usage error (bad command line). |
| 3 | Bad input: the file cannot be read or has an unsupported format, a selector matched nothing, an unknown property, type or template, an invalid value. |
| 4 | A check found problems: `convert --check-roundtrip` differs, `selftest` failed, `symbols check` or `lint` found warnings or errors, `codesys check/install/uninstall` reported a problem, the IPC server rejected a request. The report is still printed. |
| 5 | Not available right now: no CODESYS elements on the clipboard, nobody listening on the pipe, CODESYS is running (toolbar), a feature that is not in this build (`render`, or the editing commands without the `edit` feature). |

Every error message says what failed and where (file, byte offset or element), and most
add a `hint:` line with what to try.

### Inputs

Every command that reads a visualization accepts:

| Input | How it is recognised |
|---|---|
| Native XML: CODESYS `.export`, cts `project-view` file | Starts with `<` |
| `.visusys` project | Starts with `{` |
| Clipboard payload (`.bin`) | Starts with the .NET byte-array header or the archive magic |
| Folder written by `clipboard dump` | A directory with `manifest.json`; its `System.Byte[]` file is used |

Output formats follow the extension of `-o`: `.export` / `.xml` (native XML), `.visusys` /
`.json`, `.bin` (clipboard payload).

### Pages and element selectors

`--page` takes a page name (case does not matter) or a 1-based page number.

`--element` / `-e` (and `--elements` of `clipboard copy`) take selectors. Several selectors
select the union.

| Selector | Selects |
|---|---|
| `GenElemInst_7`, `name:btnStart` | The element with this element name (instance identifier) |
| `id:5` | `VisualElementId` 5 |
| `type:Rectangle`, `type:Rechteck`, `type:Basis/Rechteck` | Elements of exactly this toolbox entry (English or German name, or template key) |
| `type:VisuFbElemSimple`, `type:Button` | Elements of this element type or toolbox name |
| `guid:…` | The element GUID |
| `text:hello` | Elements whose static text contains `hello` (case-insensitive) |
| `path:7.1`, `@7.1` | By z-order position: second child of the eighth top-level element (as printed by `inspect`) |
| `*` | Everything |

### Properties

A property can be named in three ways (all case-insensitive):

* the **label path** of the Properties panel, with `/` or `>` between the levels:
  `"Colors/Normal state/Fill color"`, `"Texts/Text"`, `"Position/X"`. The exact full path
  always wins; otherwise a unique last part is enough (`"Text variable"`). An ambiguous or
  unknown path is refused and the candidates are listed with their member paths, e.g.
  `"Line width"` → `Element look > Line width [m_StaticElementLook.iLineWidth]` and
  `Appearance variables > Line width [m_pLookVariables..LookVars.iLineWidth]`;
* the **member path**: `m_StaticPosition.iX`, `m_StaticColors.NormalColors.dwFillColor`;
* the numeric **property id**: `2812299069`.

Resolution order: numeric id, exact label path, member path of the element type itself, unique
label-path suffix. A member that only another element type declares is never used, and
`new --set` refuses any id the type does not have, so no assignment is dropped silently
(`new Meter --set "Value=PLC_PRG.rActual"` binds the meter's *Value*). Labels follow the IDE:
a hidden pointer around a single *Variable* row lends it its label (Scrollbar *Minimum value*,
*Maximum value*, *Page size*; Lamp *Blink interval*).

`visusys-cli schema show <type>` lists all three for every row.

Values:

| Kind | Syntax |
|---|---|
| integer | `42`, `-5`, `0x1F`, `16#1F` |
| float | `0.5` |
| bool | `true` / `false` (also `1`/`0`) |
| text, expression | as is: `"Hello"`, `"GVL.xRun AND NOT GVL.xFault"` |
| enum | a member name, case-insensitive: `left` → `LEFT` (invalid values list the legal ones) |
| colour | `#RRGGBB`, `#AARRGGBB`, `0xAARRGGBB` or `style:<style colour name>` (`style:Element-Fill-Color`) |
| font | `"Family, size[, bold][, italic][, underline][, strikeout][, color=#RRGGBB]"` (size in pixels, as CODESYS stores it), `style:Font-Standard`, or the JSON that `props get --json` prints |
| gradient | the JSON that `props get --json` prints |
| points | `"0,0 40,0 20,30"` (with `new --at X,Y` the bounding box of the points starts at X,Y; `--size` scales them into the box; without `--at` they stay absolute) |

`props get` prints values in the same syntax, so its output can be fed back to `props set`.

---

## 2. Worked examples

The examples use PowerShell. `$cli` is the path of `visusys-cli.exe`:

```powershell
$cli = Join-Path (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory 'release\visusys-cli.exe'
```

### Copy a rectangle to CODESYS from the command line

```powershell
& $cli new Rectangle --at 100,40 --size 200x80 `
    --set "Colors/Normal state/Fill color=#FF0000" `
    --set "Texts/Text=Hello CODESYS" --copy
```

Then click into an open visualization in the CODESYS editor and press **Ctrl+V**. The
element appears at 100,40 with size 200×80. CODESYS gives it a new element name and id.

The same works with existing files and any selection:

```powershell
& $cli clipboard copy Plant.export --page Overview --elements type:Button "text:Pump" --at 20,20
```

`templates list` shows all 59 toolbox entries (`Basis/Rechteck`, `Button`, `Lampe`, …).

Polygons and input configuration:

```powershell
# the triangle's bounding box starts at 300,200
& $cli new Polygon --at 300,200 --set "Points=0,0 100,0 50,80" --set "Element look/Line width=3" --copy
# a button that toggles a variable and runs ST on click (tap/toggle/write/write-text/visu/dialog/st)
& $cli new Button --at 40,40 --set "Texts/Text=Run" --input toggle:GVL.xRun `
    --input "st:GVL.iCount := GVL.iCount + 1;" --copy
```

### Save what I copied in CODESYS

Select elements in the CODESYS visualization editor and press **Ctrl+C**, then:

```powershell
& $cli clipboard show                        # what is on the clipboard (tree, bindings)
& $cli clipboard show --props                # every property with its panel label
& $cli clipboard paste -o copied.bin         # the raw payload
& $cli clipboard paste -o copied.export --page-name Copied   # importable via Project > Import
& $cli clipboard paste -o copied.visusys
```

`clipboard watch` prints a line every time CODESYS puts elements on the clipboard;
`--save-dir DIR` keeps each payload.

### Diagnose a failed paste

1. Reproduce the copy, **then** dump the clipboard before you paste anything else:

   ```powershell
   & $cli clipboard dump dump-after-copy
   ```

   The folder holds every clipboard format as a `.bin` file plus `manifest.json` (format ids,
   names, sizes, SHA-1, a hex preview). The bug report templates ask for this zip.
2. Look into it:

   ```powershell
   & $cli inspect dump-after-copy                 # decodes System.Byte[]
   & $cli inspect dump-after-copy --raw           # the archive tree
   & $cli -vv --log-file paste.log convert dump-after-copy -o check.bin --keep-identity --check-roundtrip
   ```

   A payload that does not decode is reported with the archive index and byte offset.
   `--check-roundtrip` proves whether VisuSYS can re-encode it byte for byte.
3. Put the dump back on the clipboard to retry the paste in CODESYS:

   ```powershell
   & $cli clipboard restore dump-after-copy
   ```
4. Compare with what CODESYS itself copies: copy the same elements in CODESYS and dump
   again (`clipboard dump dump-from-codesys`). Attach both zips and `paste.log`.
5. `& $cli info` and `& $cli selftest` show the CODESYS versions, the schema in use and
   whether the installation works at all.

### Install the toolbar button

Close CODESYS first: it rewrites its toolbar files when it exits.

```powershell
& $cli codesys list                          # installed IDEs; 3.5.22.30+ are supported
& $cli codesys install --toolbar --dry-run   # what would be written
& $cli codesys install --toolbar             # do it
& $cli codesys check                         # compare the disk with the installer state
```

The path of the GUI `visusys.exe` next to `visusys-cli.exe` is written into the script.
Give another one with `--exe`. `--import` also installs the experimental "Import page
from VisuSYS" command. If CODESYS is running, `install --toolbar` refuses (exit 5) and says
how to add the button by hand. `codesys uninstall [--dry-run]` removes everything again.

For experiments, `--user-root DIR` (or `--codesys-local`, `--codesys-roaming`,
`--state-file`) installs into a fake profile instead of your own.

### Script a property edit

```powershell
& $cli props get Plant.export -e btnStart "Texts/Text"
& $cli props set Plant.export -e type:Lamp "Colors/Normal state/Fill color" "#FF00C000" -o Plant_green.export
& $cli props set Plant.export -e btnStart "Text properties/Font" "Arial, 16, bold" --in-place
& $cli props set Plant.export -e btnStart "Text properties/Font" --reset --in-place
```

Unchanged parts of an `.export` keep their exact bytes.

### Check bindings against the project

```powershell
$sym = "$env:LOCALAPPDATA\VisuSYS\exports\<project key>\symbols.json"   # written by the toolbar button
& $cli symbols import $sym --summary
& $cli symbols find pump --symbols $sym --type BOOL
& $cli symbols check Plant.export --symbols $sym
```

`symbols check` runs the four binding rules of the lint engine (`binding-syntax`,
`binding-unknown-symbol`, `binding-type-mismatch`, `binding-not-writable`), so it reports
exactly what `lint` reports for bindings. It prints one row per problem (page, element,
binding, expression, level, rule and message) and exits with 4 if there are warnings or
errors (`--all` also lists infos). Text and tooltip variables accept any type, as in CODESYS.
A cds-text-sync folder can be given instead of `symbols.json`;
`symbols import <folder> -o symbols.json` converts it.

### Lint a page and fix what can be fixed

```powershell
& $cli lint --list-rules                                    # ids, default levels, what they need
& $cli lint Plant.export --symbols $sym                     # table; exit 4 on warnings/errors
& $cli lint Plant.export --symbols $sym --rule element-covered=off --rule numeric-input-without-limits=warn
& $cli lint Plant.export --symbols $sym --fix -o Plant_fixed.export
```

Rules are those of `docs/editing-tools.md` (binding, text and format, input actions, layout,
style, frames, text overflow). The binding rules always run: each expression is resolved
against the interface of its own page first (`VAR_INPUT` / `VAR_IN_OUT` of a frame
visualization), then against the project symbols. Without `--symbols` only interface
variables are checked and references to project variables are not reported. Rules that need
symbols, a text measurer or the list of all visualizations are skipped and listed as such;
`--complete` says the file holds every visualization of the project. The fixes include
"Update frame parameters" (`frame-parameter-mismatch`: Frames whose stored parameters no
longer match the referenced visualization's interface). `action-target-has-parameters` warns
about a button that shows a frame visualization (one with `VAR_INPUT` / `VAR_IN_OUT`
parameters). Text overflow is measured with GDI+ (feature `render`;
`--no-measure` skips it). `--fix` applies the automatic fixes one at a time, re-checks after
each, and writes the result (`-o` or `--in-place`, same formats as `convert`).

### Generate a faceplate, a button, a navigation bar, an array grid

```powershell
# one row per input/output of the FB instance: label from the comment, unit from [..] or (..)
& $cli generate faceplate --instance PLC_PRG.fbPump1 --symbols $sym --title "Pump 1" --copy
& $cli generate faceplate --instance GVL.stMotor --members rSpeed,xRun --columns 2 --look clean -o motor.bin
# a frame visualization FP_ST_Motor with VAR_IN_OUT inst : ST_Motor — import via Project > Import
& $cli generate faceplate --type ST_Motor --as-frame --symbols $sym -o FP_ST_Motor.export
# --as-frame --instance: FP_FB_Pump plus a Frame with inst := PLC_PRG.fbPump1 (-o .export: both
# pages; -o .bin / --copy: the Frame)
& $cli generate faceplate --instance PLC_PRG.fbPump1 --as-frame --symbols $sym -o Pump1.export
# the same plus one Frame per instance on a second page (both pages in the .export)
& $cli generate faceplate --type ST_Motor --as-frame --frame-instances "GVL.aMotors[1],GVL.aMotors[2]" `
    --frame-columns 2 --symbols $sym -o Motors.export
# more Frames for a frame visualization that already exists (read from a file that holds it)
& $cli generate frames --from Plant.export --visu FP_ST_Motor --instances "GVL.aMotors[3],GVL.aMotors[4]" --copy
# ... or that exists only in the CODESYS project: give its interface and size
& $cli generate frames --visu FP_ST_Motor --interface "inst : ST_Motor;" --size 348x122 `
    --instances "GVL.aMotors[5],GVL.aMotors[6]" --copy

& $cli generate button --preset danger --text Stop --action toggle:GVL.xStop --size 140x44 --copy
& $cli generate nav-bar --pages Overview,Pumps,Alarms --current Pumps --vertical --copy
# the bar on a page of its own (imported as NavPage)
& $cli generate nav-bar --pages Overview,Pumps,Alarms --page-name NavPage -o Nav.export
& $cli generate nav-bar --from Plant.export --page-name Pumps -o Plant_nav.export
& $cli generate array-grid --array GVL.aMotors --first 1 --last 8 `
    --column "Run=xRun;%d;50" --column "Speed=rSpeed;%.0f;80;numpad" --copy
```

Button actions: `tap:VAR`, `toggle:VAR`, `write:VAR` (numpad), `write-text:VAR` (keyboard),
`visu:NAME`, `dialog:NAME`, `st:CODE`, `none`. Every generated element comes from the IDE's
toolbox templates. `--copy` puts the elements on the clipboard (with `--frame-instances`:
the Frames); `-o` writes `.bin`, `.export` (the page as a new object; with
`--frame-instances` the frame visualization and the page with the Frames; with
`nav-bar --from` or `frames --page` the whole edited file) or `.visusys`. `--copy` and `-o`
can be combined. Each Frame gets its instance assigned to the first `VAR_IN_OUT` parameter
(else the first parameter).

Rules shared by all generators:

* `--page-name` names the page that receives the generated elements, which is the page written
  to `.export` / `.visusys` (default `VisuSYS_Page`). With `nav-bar --from` it picks the page
  of the file (default: `--current`, else the first page). With plain `faceplate --as-frame`,
  where only the frame visualization is written, it is refused; name that page with
  `--visu-name`. It may not equal the frame visualization's name.
* `faceplate --as-frame` places Frames for `--instance` first, then for `--frame-instances`,
  with duplicates dropped (case-insensitive). `--instance X --frame-instances Y,Z` gives three
  Frames: X, Y, Z.
* `nav-bar --pages` makes one button per listed page. The highlighted button is `--current`,
  else `--page-name` when it is one of the pages, else the first. `--current` must be one of
  the pages. `navigation-bar` is an alias.
* `nav-bar` warns on stderr (exit code stays 0) about a page with interface parameters (a
  frame visualization such as `FP_*`). It knows the interfaces from `--from`, or from
  `--symbols` / `VISUSYS_SYMBOLS`. A button that shows such a page leaves its parameters
  unassigned, and CODESYS does not download that visualization with the application. Show it
  in a Frame instead. The lint rule `action-target-has-parameters` reports the same.
* Every flag a generator accepts changes its output (the test suite checks this per
  generator); flags that would have no effect are refused (`--frame-columns` without
  `--as-frame`, `frames --page` together with `--page-name`).

**`--seed` is for tests only.** `new`, `convert`, `clipboard` and `generate` accept a hidden
`--seed N`. It makes the GUIDs deterministic, so the output is byte-identical between runs, and
prints the warning "deterministic identities: for tests only, do not import into a real
project". Files made with the same seed share dozens of identities: element ids, generated
code objects, even page GUIDs. Two such pages in one CODESYS project break the build (live
run 5). Never use `--seed` for files you import.

### Rename a variable everywhere

```powershell
& $cli replace Plant.export --find PLC_PRG.fbPump1 --with PLC_PRG.fbPump2 --mode symbol --dry-run
& $cli replace Plant.export --find PLC_PRG.fbPump1 --with PLC_PRG.fbPump2 --mode symbol -o Plant2.export
& $cli replace Plant.export --find "Pumpe" --with "Pump" --in texts --in-place
& $cli replace Plant.export --find "GVL_(\w+)\.x(\w+)" --with 'GVL_$1.b$2' --mode regex --dry-run
```

`symbol` mode renames instance-path prefixes (`fbPump1` never matches `fbPump10`, strings and
comments are left alone); `text` (default) and `regex` work on any of `--in
expressions,texts,names,images,styles,all`. The hit list shows page, element, location,
before and after; hits that cannot be applied (invalid or duplicate names) carry a problem
and are skipped.

### Arrange elements

```powershell
& $cli arrange Plant.export -e type:Lamp --dry-run align top
& $cli arrange Plant.export -e type:Lamp -o Plant2.export distribute horizontal --gaps
& $cli arrange Plant.export -e "text:Pump" --in-place spacing vertical 8
& $cli arrange Plant.export -e type:Button --in-place same-size both --ref btnStart
& $cli arrange Plant.export -e type:Lamp --in-place pack-grid --rows 2 --cols 4 --gap-x 12 --gap-y 12
& $cli arrange Plant.export -e btnStart --in-place center both
```

Options (`-e`, `--page`, `--dry-run` / `-o` / `--in-place`) come before the operation. The
output lists every moved or resized element (before → after). A command that would change
nothing says why and exits with 0.

---

## 3. Feature-gated commands

| Command | Needs | In this build |
|---|---|---|
| `render` | cargo feature `render` (default on) → crate `visusys-render`, Windows GDI+ | yes; `--no-default-features` builds without it and `render` exits with 5 |
| `lint`, `generate`, `replace`, `arrange` | cargo feature `edit` (default on) → crate `visusys-edit` | yes; without the feature they exit with 5 and `symbols check` uses a simpler built-in check |
| `lint` text overflow | features `edit` + `render` (GDI+ text measurement) | yes |

---

## 4. Live verification checklist (CODESYS 3.5.22.30)

An ordered sequence that proves the end-to-end behaviour on a real CODESYS. Run it on a
machine with CODESYS 3.5.22.30 (Visualization profile 4.10.0.0). Use a **throwaway**
project. Commands are PowerShell; *manual* steps happen in the IDE. Record each result
in the table at the end.

### 4.0 Preparation

```powershell
cargo build --release -p visusys-cli
$cli  = Join-Path (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory 'release\visusys-cli.exe'
$repo = (Get-Location).Path                       # the repository root
$fx   = "$repo\crates\visusys-archive\tests\fixtures"
$work = "$env:TEMP\visusys-live"; New-Item -ItemType Directory -Force $work | Out-Null
$sym0 = "$repo\crates\visusys-cli\tests\fixtures\symbols.json"   # matches the declarations below
& $cli --version
& $cli info                                       # expect: 3.5.22.30 "supported", schema "installed"
& $cli selftest                                   # expect: "... passed, 0 failed", exit 0
& $cli codesys list                               # expect: 3.5.22.30 supported = yes
& $cli clipboard dump "$work\clip-before"         # keep the user's clipboard; restored in 4.9
```

*Manual:* in CODESYS 3.5.22.30 create a standard project with a Visualization (profile
4.10.0.0), save it as `$work\LiveTest.project`. Add these objects to the Application
(the same declarations as `$sym0`, which steps 4.3a uses before the toolbar button exists):

```
TYPE ST_Motor :
STRUCT
    xRun     : BOOL; // Running
    rSpeed   : REAL; // Speed [rpm]
    rCurrent : REAL; // Current [A]
END_STRUCT
END_TYPE

FUNCTION_BLOCK FB_Pump
VAR_INPUT
    xEnable   : BOOL; // Enable
    rSetpoint : REAL; // Setpoint (%)
END_VAR
VAR_OUTPUT
    xRunning : BOOL; // Running
    rActual  : REAL; // Actual speed [rpm]
END_VAR
VAR
    tDelay : TON;
END_VAR

VAR_GLOBAL          // GVL "GVL_Clip"
    xToggle : BOOL;
    sText   : STRING(80);
    rValue  : REAL;
    iCount  : INT;
    aMotors : ARRAY[1..4] OF ST_Motor;
END_VAR
```

In `PLC_PRG` declare `xRun : BOOL; rTemp : REAL; fbPump : FB_Pump;` and call `fbPump();`.
Rename the visualization to `VisuMain`, add a second visualization `Settings`, open
`VisuMain` in the editor. Build once (F11): 0 errors.

### 4.1 VisuSYS → CODESYS: one new element

```powershell
& $cli new Rectangle --at 100,40 --size 200x80 --set "Colors/Normal state/Fill color=#FF0000" --set "Texts/Text=VisuSYS" --copy
```

*Manual:* click into the empty area of `VisuMain`, press **Ctrl+V**.
Pass: a red rectangle with text "VisuSYS" appears; Properties shows Position X 100, Y 40,
Width 200, Height 80 (if CODESYS adds its own paste offset, note it); Fill color red.

### 4.2 VisuSYS → CODESYS: several elements, a group and bindings

```powershell
& $cli clipboard copy "$fx\clipboard\VisuMain_v2_with_group.xml" --at 20,200
```

*Manual:* Ctrl+V into `VisuMain`.
Pass: 11 top-level elements appear (rectangles, rounded rectangle, ellipse, line, button,
text field, group with label "Hallo Label" and polygon, frame, image, …); the group can be
entered; the text field's *Text variable* is `GVL_Clip.rValue`; the second rectangle's
*Toggle color* is `GVL_Clip.xToggle`. Build (F11): no errors caused by the pasted elements
(the frame and image may warn about missing references).

### 4.3 VisuSYS → CODESYS: toolbox entries one by one

Run each line, then Ctrl+V in `VisuMain` (paste into an empty area):

```powershell
& $cli new Button      --at 400,40  --set "Texts/Text=Start" --copy
& $cli new Ellipse     --at 520,40  --copy
& $cli new Polygon     --at 640,40  --copy
& $cli new Polygon     --at 760,40  --set "Points=0,0 60,0 30,50" --copy
& $cli new Button      --at 400,240 --set "Texts/Text=Toggle" --input toggle:GVL_Clip.xToggle --copy
& $cli new Line        --at 400,120 --copy
& $cli new Label       --at 520,120 --set "Texts/Text=Label" --copy
& $cli new "Text field" --at 640,120 --copy
& $cli new Lamp        --at 400,180 --copy
& $cli new "Bar display" --at 520,180 --copy
```

Pass: each paste creates one element of the named type with the IDE default look. The
second polygon is a triangle whose bounding box starts at 760,40; the last button's *Input
configuration* has *Toggle* `GVL_Clip.xToggle`.
`& $cli templates list` lists all 59 entries for further spot checks.

### 4.3a Generated faceplate, composite button, navigation bar, array grid

Run each line, then click into an empty area of `VisuMain` and press Ctrl+V:

```powershell
& $cli generate faceplate --instance PLC_PRG.fbPump --symbols $sym0 --title "Pump" --at 700,200 --copy
& $cli generate button --preset danger --text "Stop" --action toggle:GVL_Clip.xToggle --at 700,420 --copy
& $cli generate button --preset primary --text "Run" --action tap:PLC_PRG.xRun --disabled "NOT PLC_PRG.fbPump.xEnable" --at 860,420 --copy
& $cli generate nav-bar --pages VisuMain,Settings --current VisuMain --at 20,700 --copy
& $cli generate array-grid --array GVL_Clip.aMotors --first 1 --last 4 --column "Run=xRun;%d;50" --column "Speed=rSpeed;%.0f;80;numpad" --at 700,480 --copy
```

Pass, for every paste: the elements appear at the given position with the generated look
(the faceplate: title, labels "Enable", "Setpoint", "Running", "Actual speed", units "%" and
"rpm", a toggle box, a lamp and two value fields bound to `PLC_PRG.fbPump.*`; each button is
**one group** — background, caption, overlay(s) and an invisible input on top).
Then **Build (F11): 0 errors and no new warnings from the pasted elements.**
Optional online check (simulation): toggling "Stop" switches `GVL_Clip.xToggle` and shows the
pressed overlay; "Run" sets `PLC_PRG.xRun` while pressed and is greyed out while
`fbPump.xEnable` is FALSE; the navigation button "Settings" changes the visualization.

Frame faceplate:

```powershell
& $cli generate faceplate --type ST_Motor --as-frame --symbols $sym0 -o "$work\FP_ST_Motor.export"
```

*Manual:* **Project > Import…** → `$work\FP_ST_Motor.export` into the Application. Pass: a
visualization `FP_ST_Motor` with interface `VAR_IN_OUT inst : ST_Motor; END_VAR` and three
rows. Build: 0 errors.

```powershell
& $cli generate frames --from "$work\FP_ST_Motor.export" --visu FP_ST_Motor --instances "GVL_Clip.aMotors[1],GVL_Clip.aMotors[2]" --at 20,480 --copy
```

*Manual:* Ctrl+V into `VisuMain`. Pass: two Frame elements showing `FP_ST_Motor`; their
*References* assign `inst` := `GVL_Clip.aMotors[1]` / `[2]` (no "update frame parameters"
prompt). Build: 0 errors. Optional online: the toggle in each frame switches the `xRun` of
its own motor.

```powershell
& $cli generate faceplate --instance PLC_PRG.fbPump --as-frame --symbols $sym0 -o "$work\FP_FB_Pump.export"
& $cli generate frames --visu FP_ST_Motor --interface "inst : ST_Motor;" --size 348x122 --instances "GVL_Clip.aMotors[3]" --at 20,620 --copy
```

*Manual:* import `$work\FP_FB_Pump.export` (pages `FP_FB_Pump` and `VisuSYS_Page`). Pass:
`VisuSYS_Page` holds a Frame showing `FP_FB_Pump` with `inst` := `PLC_PRG.fbPump`. Then
Ctrl+V into `VisuMain`. Pass: one more Frame on `FP_ST_Motor` with `inst` :=
`GVL_Clip.aMotors[3]`. Build: 0 errors.

### 4.4 CODESYS → VisuSYS

In a **second** PowerShell window:

```powershell
& $cli clipboard watch --count 1 --save-dir "$work\watch"
```

*Manual:* in `VisuMain` select the red "VisuSYS" rectangle and the group from 4.2,
press **Ctrl+C**.
Pass: the watcher prints one line with 2 elements and exits; `$work\watch\<seq>.bin` exists.

```powershell
& $cli clipboard show                                   # pass: Rectangle + Group (2 children)
& $cli clipboard paste -o "$work\from-codesys.bin"
& $cli clipboard paste -o "$work\from-codesys.export" --page-name VisuSYS_Page
& $cli clipboard paste -o "$work\from-codesys.visusys"
& $cli inspect "$work\from-codesys.visusys"
& $cli convert "$work\from-codesys.bin" -o "$work\rt.bin" --keep-identity --check-roundtrip   # pass: byte-identical
& $cli clipboard dump "$work\dump-codesys"              # pass: manifest lists System.Byte[]
& $cli inspect "$work\dump-codesys"
```

### 4.5 CODESYS → VisuSYS → CODESYS

```powershell
& $cli clipboard copy "$work\from-codesys.bin" --at 300,320
```

*Manual:* Ctrl+V into `VisuMain`.
Pass: the same rectangle and group appear again with their top-left corner at 300,320 and
identical properties (compare a few in the Properties panel).

### 4.6 `.export` files

*Manual:* **Project > Import…** → `$work\from-codesys.export` → import into the
Application.
Pass: a new visualization `VisuSYS_Page` with the 2 elements appears; Build: no new errors.

*Manual:* select `VisuMain`, **Project > Export…** → `$work\VisuMain.export`.

```powershell
& $cli inspect "$work\VisuMain.export"                                             # pass: all elements listed
& $cli convert "$work\VisuMain.export" -o "$work\VisuMain.visusys" --check-roundtrip  # pass: byte-identical
& $cli props set "$work\VisuMain.export" -e "text:VisuSYS" "Colors/Normal state/Fill color" "#FF00C000" -o "$work\VisuMain_green.export"
```

*Manual:* **Project > Import…** → `$work\VisuMain_green.export`; CODESYS asks to replace
the existing `VisuMain` → replace.
Pass: the "VisuSYS" rectangle is now green, everything else unchanged.

### 4.7 Toolbar button, script hand-over, symbols

*Manual:* save the project and **close CODESYS**.

```powershell
& $cli codesys install --toolbar --import --dry-run     # review: config.json entries, toolbar patches
& $cli codesys install --toolbar --import               # pass: "0 problem(s)"; note the slot (ExecuteScript1n)
& $cli codesys check                                    # pass: everything "up to date"; "visusys.exe missing" is
                                                        # expected while the GUI does not exist (exit 4)
```

In a **second** PowerShell window, start the stand-in for the GUI:

```powershell
& $cli ipc listen
```

*Manual:* start CODESYS 3.5.22.30, open `$work\LiveTest.project`.
Pass: the VisuSYS icon is on the *Standard* toolbar (else add it: **Tools > Customize >
Toolbars > Standard > Add Command > ScriptEngine Commands > VisuSYS**).

*Manual:* click the VisuSYS button.
Pass: the listener prints `open` with `project: …\LiveTest.project`,
`symbols: …\VisuSYS\exports\<key>\symbols.json` (no "file not found") and `ide_pid`.

```powershell
$exp = Get-ChildItem "$env:LOCALAPPDATA\VisuSYS\exports" -Directory | Sort-Object LastWriteTime | Select-Object -Last 1
& $cli symbols import "$($exp.FullName)\symbols.json" --summary      # pass: project LiveTest, GVL_Clip present
& $cli symbols find toggle --symbols "$($exp.FullName)\symbols.json" # pass: GVL_Clip.xToggle
& $cli inspect "$($exp.FullName)\visus.export"                      # pass: VisuMain, VisuSYS_Page
& $cli symbols check "$($exp.FullName)\visus.export" --symbols "$($exp.FullName)\symbols.json"
                                                                     # pass: no unknown-variable errors for GVL_Clip.*
& $cli ipc ping                                                      # pass: ok
& $cli lint "$($exp.FullName)\visus.export" --symbols "$($exp.FullName)\symbols.json" --complete
                                                                     # pass: no binding-* findings for the
                                                                     # elements pasted in 4.1-4.3a
```

*Manual:* **Tools > Scripting > Execute Script File…** →
`%LOCALAPPDATA%\CODESYS\Script Commands\VisuSYS\visusys_open.py`.
Pass: the listener prints a second `open` (same project and symbols).

*Manual:* stop the listener (Ctrl+C), click the VisuSYS button again.
Pass: CODESYS shows a message that `visusys.exe` was not found and lists the places it
tried (the GUI does not exist yet).

### 4.8 Import page from VisuSYS (experimental)

```powershell
& $cli convert "$work\from-codesys.bin" -o "$env:LOCALAPPDATA\VisuSYS\outbox\VisuSYS_Import.export" --page-name VisuSYS_Import
```

*Manual:* run the "VisuSYS Import" Script Command (add it to a toolbar via **Tools >
Customize**, or **Tools > Scripting > Execute Script File…** →
`%LOCALAPPDATA%\CODESYS\Script Commands\VisuSYS\visusys_import.py`).
Pass: a visualization `VisuSYS_Import` appears in the active application; the file moved to
`outbox\imported\`. Run it again with a copy of the same file: CODESYS offers
"Import as VisuSYS_Import_VisuSYS" or "Cancel".

### 4.9 Uninstall and clean up

*Manual:* close CODESYS.

```powershell
& $cli codesys uninstall --dry-run
& $cli codesys uninstall                # pass: 0 problem(s); config.json back to its previous entries
& $cli codesys check                    # pass: "VisuSYS is not installed"
& $cli clipboard restore "$work\clip-before"
```

*Manual:* start CODESYS: the VisuSYS button is gone.

### 4.10 Results

| Step | Result (pass / fail + note) |
|---|---|
| 4.0 info / selftest / list | |
| 4.1 new rectangle paste | |
| 4.2 multi + group + bindings | |
| 4.3 toolbox entries | |
| 4.3a faceplate, buttons, nav bar, grid paste + build; frame faceplate import | |
| 4.4 CODESYS → VisuSYS (watch, show, paste, round trip) | |
| 4.5 re-paste of CODESYS data | |
| 4.6 import / export / props set | |
| 4.7 toolbar, hand-over, symbols, Execute Script File | |
| 4.8 import page script | |
| 4.9 uninstall | |

---

## 5. Command reference

Generated from the `--help` texts (`visusys-cli help-markdown`). A test keeps this section
in sync; after changing a command run
`VISUSYS_BLESS=1 cargo test -p visusys-cli --test files docs_reference_in_sync`.

<!-- BEGIN GENERATED REFERENCE (visusys-cli help-markdown) -->

### `visusys-cli`

```text
VisuSYS command-line tool: inspect and convert CODESYS 3.5 visualization files, exchange elements with the CODESYS clipboard, install the CODESYS IDE integration and diagnose copy/paste problems

Usage: visusys-cli [OPTIONS] <COMMAND>

Commands:
  info       Version, build, CODESYS installations, schema and styles, data folders
  inspect    Show the pages and elements of a file as a tree
  convert    Convert between .export, .visusys and clipboard payload (.bin)
  clipboard  Exchange elements with the CODESYS visualization editor clipboard
  new        Create an element from a toolbox template and copy or save it
  templates  The built-in toolbox templates (CODESYS 3.5.22.30 IDE defaults)
  props      Read and write element properties for scripted edits
  schema     Element types and their Properties-panel trees
  symbols    Project symbols (symbols.json or a cds-text-sync folder) and binding checks
  lint       Check bindings, texts, inputs and layout (lint rules with fixes)
  generate   Generate faceplates, composite buttons, navigation bars, array grids
  replace    Find & replace in bindings, texts, names, image ids and style names
  arrange    Align, distribute, space, size, centre or grid-pack elements
  render     Render a page to PNG (feature `render`)
  codesys    Install, check and remove the CODESYS IDE integration
  ipc        Single-instance pipe: listen like the GUI, send open/focus/ping
  selftest   Offline end-to-end self-test with the embedded templates
  help       Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version

Exit codes:
  0  success
  1  unexpected failure (I/O error, internal error)
  2  usage error (bad command line)
  3  bad input (unreadable or unsupported file, selector matched nothing,
     unknown property / type / template, invalid value)
  4  a check found problems (round trip differs, self-test failed, binding
     or integration problems reported)
  5  not available right now (no CODESYS elements on the clipboard, nobody
     listening on the pipe, CODESYS running, feature not in this build)

Documentation: docs/cli.md
```

### `visusys-cli info`

```text
Version, build, CODESYS installations, schema and styles, data folders

Usage: visusys-cli info [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli inspect`

```text
Show the pages and elements of a file as a tree

Accepts a native .export / project-view XML file, a .visusys project, a clipboard payload (.bin) or a folder written by `clipboard dump`.

Usage: visusys-cli inspect [OPTIONS] <FILE>

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin) or clipboard dump folder

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --page <PAGE>
          Only this page (name or 1-based number)

  -e, --element <SELECTOR>
          Only elements matching a selector (repeatable; see `docs/cli.md`): NAME, id:N, type:T, guid:G, text:S, path:0.1, *

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --props
          List every property with its Properties-panel label path

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --raw
          Dump the raw archive tree instead of the element view

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

### `visusys-cli convert`

```text
Convert between .export, .visusys and clipboard payload (.bin)

The output format follows the extension of -o: .export/.xml, .visusys/.json or .bin.

Usage: visusys-cli convert [OPTIONS] --output <FILE> <INPUT>

Arguments:
  <INPUT>
          Input file (.export, .xml, .visusys, .bin) or clipboard dump folder

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -o, --output <FILE>
          Output file; the extension selects the format

      --page <PAGE>
          Only these pages (name or 1-based number; repeatable)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --as-new
          Write .export pages so that CODESYS imports them as new objects (fresh object and element GUIDs, parent link stripped)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --keep-identity
          .bin output: keep element GUIDs (default: fresh ones, like a copy)

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --page-name <NAME>
          Page name when the input is a clipboard payload

          [default: VisuSYS_Page]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --page-size <WxH>
          Page size WxH when the input is a clipboard payload

      --check-roundtrip
          Read the output back and compare it with the input

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

### `visusys-cli clipboard`

```text
Exchange elements with the CODESYS visualization editor clipboard

Usage: visusys-cli clipboard [OPTIONS] <COMMAND>

Commands:
  dump     Save every clipboard format plus manifest.json into a folder (attach it to bug reports)
  restore  Put a dumped clipboard back
  show     Decode what CODESYS copied
  copy     Put elements of a file on the clipboard for Ctrl+V in CODESYS
  paste    Save what was copied in CODESYS (.bin, .export or .visusys)
  watch    Print a line whenever CODESYS elements appear on the clipboard
  help     Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli clipboard dump`

```text
Save every clipboard format plus manifest.json into a folder (attach it to bug reports)

Usage: visusys-cli clipboard dump [OPTIONS] <FOLDER>

Arguments:
  <FOLDER>
          Target folder (created)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli clipboard restore`

```text
Put a dumped clipboard back

Usage: visusys-cli clipboard restore [OPTIONS] <FOLDER>

Arguments:
  <FOLDER>
          Folder written by `clipboard dump`

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --with-ole
          Also restore the OLE bookkeeping formats

      --only <FORMAT>
          Only these format names (repeatable)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli clipboard show`

```text
Decode what CODESYS copied

Usage: visusys-cli clipboard show [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --props
          List every property

      --raw
          Dump the raw archive tree

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli clipboard copy`

```text
Put elements of a file on the clipboard for Ctrl+V in CODESYS

Usage: visusys-cli clipboard copy [OPTIONS] <FILE>

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin) or clipboard dump folder

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --page <PAGE>
          Page (name or 1-based number); default: the only/first page

      --elements <SELECTOR>...
          Only matching elements (repeatable selectors); default: all

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --at <X,Y>
          Move the selection's top-left corner to X,Y

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --no-text
          Do not add the plain-text summary (CF_UNICODETEXT)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli clipboard paste`

```text
Save what was copied in CODESYS (.bin, .export or .visusys)

Usage: visusys-cli clipboard paste [OPTIONS] --output <FILE>

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -o, --output <FILE>
          Output file; the extension selects the format

      --page-name <NAME>
          Page name for .export / .visusys output

          [default: VisuSYS_Page]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --page-size <WxH>
          Page size WxH for .export / .visusys output

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli clipboard watch`

```text
Print a line whenever CODESYS elements appear on the clipboard

Usage: visusys-cli clipboard watch [OPTIONS]

Options:
      --count <N>
          Stop after N payloads

      --json
          Print machine-readable JSON on stdout instead of text

      --all
          Report every clipboard change, not only CODESYS payloads

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --save-dir <DIR>
          Save each payload as DIR\SEQUENCE.bin

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli new`

```text
Create an element from a toolbox template and copy or save it

Usage: visusys-cli new [OPTIONS] <--copy|--output <FILE>> <ENTRY>

Arguments:
  <ENTRY>
          Toolbox entry: key (Basis/Rechteck), English or German name (Rectangle, Rechteck) or element type

Options:
      --at <X,Y>
          Top-left corner X,Y (default 10,10). With --set Points the points are moved so that their bounding box starts here

      --json
          Print machine-readable JSON on stdout instead of text

      --size <WxH>
          Size WxH (default: the IDE default size)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --set <PROP=VALUE>
          Set a property: "Label path=value", "member.path=value" or "id=value" (repeatable). An exact label path wins over a shorter suffix; an ambiguous one is refused with the candidates

      --input <ACTION>
          Input configuration (repeatable): tap:VAR, toggle:VAR, write:VAR (numpad), write-text:VAR, visu:NAME, dialog:NAME or st:CODE. Tap and toggle are the Tap / Toggle inputs, the others run in order on OnMouseClick

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --name <NAME>
          Element name (IEC identifier, e.g. btnStart)

      --copy
          Put the element on the clipboard

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -o, --output <FILE>
          Save to a file (.bin, .export, .visusys)

      --page-name <NAME>
          Page name for .export / .visusys output

          [default: VisuSYS_Page]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli templates`

```text
The built-in toolbox templates (CODESYS 3.5.22.30 IDE defaults)

Usage: visusys-cli templates [OPTIONS] <COMMAND>

Commands:
  list  List the toolbox entries by category
  help  Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli templates list`

```text
List the toolbox entries by category

Usage: visusys-cli templates list [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli props`

```text
Read and write element properties for scripted edits

Usage: visusys-cli props [OPTIONS] <COMMAND>

Commands:
  get   Print one property (or all) of the selected elements
  set   Set (or reset) one property of the selected elements and save
  help  Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli props get`

```text
Print one property (or all) of the selected elements

Usage: visusys-cli props get [OPTIONS] --element <SELECTOR> <FILE> [PROPERTY]

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin) or clipboard dump folder

  [PROPERTY]
          Label path ("Colors/Normal state/Fill color"), member path (m_StaticPosition.iX) or numeric id; omit for all

Options:
  -e, --element <SELECTOR>
          Element selector (repeatable)

      --json
          Print machine-readable JSON on stdout instead of text

      --page <PAGE>
          Page (name or 1-based number)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli props set`

```text
Set (or reset) one property of the selected elements and save

Usage: visusys-cli props set [OPTIONS] --element <SELECTOR> <FILE> <PROPERTY> [VALUE]

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin)

  <PROPERTY>
          Label path, member path or numeric id

  [VALUE]
          New value (see docs/cli.md for colours, fonts, points)

Options:
  -e, --element <SELECTOR>
          Element selector (repeatable)

      --json
          Print machine-readable JSON on stdout instead of text

      --page <PAGE>
          Page (name or 1-based number)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --reset
          Reset to the IDE default instead of setting a value

      --log-file <FILE>
          Also write a debug log to this file (appended)

  -o, --output <FILE>
          Write the result here (same format as the input)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --in-place
          Overwrite the input file

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli schema`

```text
Element types and their Properties-panel trees

Usage: visusys-cli schema [OPTIONS] <COMMAND>

Commands:
  list-types  List the element types of the schema
  show        The Properties-panel tree of a type with ids, IEC types and enums
  help        Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli schema list-types`

```text
List the element types of the schema

Usage: visusys-cli schema list-types [OPTIONS]

Options:
      --all
          Include invisible / internal types

      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli schema show`

```text
The Properties-panel tree of a type with ids, IEC types and enums

Usage: visusys-cli schema show [OPTIONS] <TYPE>

Arguments:
  <TYPE>
          Type name (VisuFbElemButton), toolbox name (Button) or template key

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli symbols`

```text
Project symbols (symbols.json or a cds-text-sync folder) and binding checks

Usage: visusys-cli symbols [OPTIONS] <COMMAND>

Commands:
  import  Load symbols.json or a cds-text-sync folder and list the symbols
  find    Fuzzy search for variables
  check   Validate every binding expression of a visu file against the symbols
  help    Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli symbols import`

```text
Load symbols.json or a cds-text-sync folder and list the symbols

Usage: visusys-cli symbols import [OPTIONS] <SOURCE>

Arguments:
  <SOURCE>
          symbols.json or cds-text-sync folder

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --summary
          Only counts and diagnostics

  -o, --output <FILE>
          Also write the source as normalised symbols.json

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli symbols find`

```text
Fuzzy search for variables

Usage: visusys-cli symbols find [OPTIONS] --symbols <PATH> <QUERY>

Arguments:
  <QUERY>
          Search text (fuzzy; a trailing '.' lists members)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --symbols <PATH>
          symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS)

          [env: VISUSYS_SYMBOLS=]

      --type <TYPE>
          Expected type

          [possible values: BOOL, numeric, integer, real, string, time]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --visu <VISU>
          Visualization whose interface variables are in scope

      --limit <LIMIT>
          Maximum number of hits

          [default: 20]

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli symbols check`

```text
Validate every binding expression of a visu file against the symbols

Usage: visusys-cli symbols check [OPTIONS] --symbols <PATH> <FILE>

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --symbols <PATH>
          symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS)

          [env: VISUSYS_SYMBOLS=]

      --page <PAGE>
          Only this page

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --all
          Also list warnings and notes (default: errors and warnings)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli lint`

```text
Check bindings, texts, inputs and layout (lint rules with fixes)

Usage: visusys-cli lint [OPTIONS] [FILE]

Arguments:
  [FILE]
          File to lint (.export, .xml, .visusys, .bin or a dump folder)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --symbols <PATH>
          symbols.json or cds-text-sync folder: enables the binding rules (or env VISUSYS_SYMBOLS)

          [env: VISUSYS_SYMBOLS=]

      --rule <ID=LEVEL>
          Rule level: ID=off|info|warn|error (repeatable)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --page <PAGE>
          Only this page

  -q, --quiet
          Only errors on stderr; no progress or notes

      --complete
          The file holds every visualization of the project (references to missing pages are then reported without symbols)

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --no-measure
          Do not measure texts (skips text-overflow)

      --fix
          Apply the automatic fixes, then report what is left

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -o, --output <FILE>
          Write the fixed file here

      --in-place
          Overwrite the input with the fixed file

      --list-rules
          List the rules with their default levels and exit

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli generate`

```text
Generate faceplates, composite buttons, navigation bars, array grids

Usage: visusys-cli generate [OPTIONS] <COMMAND>

Commands:
  faceplate   One row per member of an FB or STRUCT instance (label, value, unit)
  button      A composite button (background, caption, overlays, input on top)
  nav-bar     One composite button per visualization page that shows that page
  array-grid  A table of value fields: one row per array element, one column per member
  frames      One Frame per instance referencing an existing frame visualization
  help        Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli generate faceplate`

```text
One row per member of an FB or STRUCT instance (label, value, unit)

Usage: visusys-cli generate faceplate [OPTIONS] --symbols <PATH> <--copy|--output <FILE>>

Options:
      --instance <PATH>
          Instance path (PLC_PRG.fbPump1, GVL.stMotor)

      --json
          Print machine-readable JSON on stdout instead of text

      --type <TYPE>
          FB or STRUCT type (default: the type of --instance)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --symbols <PATH>
          symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS)

          [env: VISUSYS_SYMBOLS=]

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --members <NAMES>
          Members in this order (comma-separated; default: inputs/outputs of an FB, all members of a STRUCT)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --columns <COLUMNS>
          Number of columns

          [default: 1]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --title <TEXT>
          Title row

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --look <LOOK>
          Look

          [default: codesys]
          [possible values: codesys, clean]

      --as-frame
          Generate a frame visualization with a VAR_IN_OUT interface of the type instead of bindings to the instance; with --instance a Frame referencing it (instance assigned) is placed on --page-name as well

      --visu-name <NAME>
          Name of the frame visualization (default FP_TYPE)

      --parameter <NAME>
          Name of the VAR_IN_OUT parameter (default: inst)

      --frame-instances <PATHS>
          With --as-frame: also place one Frame per instance (comma-separated) on --page-name, each with its instance assigned to the parameter. With --instance too, Frames are placed for --instance first, then these (duplicates dropped, case-insensitive)

      --frame-columns <N>
          Frames per row

          [default: 4]

      --copy
          Put the elements on the clipboard (Ctrl+V in CODESYS)

  -o, --output <FILE>
          Save to a file (.bin, .export, .visusys)

      --page-name <NAME>
          Name of the page that receives the generated elements (default VisuSYS_Page); it is the page written to .export / .visusys output

      --at <X,Y>
          Top-left corner X,Y

          [default: 10,10]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli generate button`

```text
A composite button (background, caption, overlays, input on top)

Usage: visusys-cli generate button [OPTIONS] --text <TEXT> <--copy|--output <FILE>>

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --preset <PRESET>
          Colour preset

          [default: primary]
          [possible values: primary, secondary, danger, outline]

      --text <TEXT>
          Caption

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --action <ACTION>
          tap:VAR, toggle:VAR, write:VAR (numpad), write-text:VAR, visu:NAME, dialog:NAME, st:CODE or none

          [default: none]

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --size <WxH>
          Size WxH

          [default: 120x40]

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --disabled <EXPR>
          Expression that disables the button

      --pressed <EXPR>
          Expression that shows the pressed overlay (default: the tap/toggle variable)

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --icon <ID>
          Image id (Pool.Id) of an icon left of the caption

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --font-size <PX>
          Caption font size in pixels

      --copy
          Put the elements on the clipboard (Ctrl+V in CODESYS)

  -o, --output <FILE>
          Save to a file (.bin, .export, .visusys)

      --page-name <NAME>
          Name of the page that receives the generated elements (default VisuSYS_Page); it is the page written to .export / .visusys output

      --at <X,Y>
          Top-left corner X,Y

          [default: 10,10]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli generate nav-bar`

```text
One composite button per visualization page that shows that page

Usage: visusys-cli generate nav-bar [OPTIONS] <--copy|--output <FILE>> <--pages <NAMES>|--from <FILE>>

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --pages <NAMES>
          Page names (comma-separated), one button each; the bar is placed on --page-name

      --from <FILE>
          Take the pages from a file (.export, .xml, .visusys); the bar is placed on its page --page-name (default: --current, else the first) and the whole file is written

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --current <PAGE>
          The highlighted button (default: --page-name when it is one of the pages, else the first page)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --vertical
          Vertical bar

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --size <WxH>
          Button size WxH

          [default: 120x40]

      --gap <GAP>
          Gap between buttons

          [default: 8]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --symbols <PATH>
          symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS): warn about pages that have interface parameters (frame visualizations)

          [env: VISUSYS_SYMBOLS=]

      --copy
          Put the elements on the clipboard (Ctrl+V in CODESYS)

  -o, --output <FILE>
          Save to a file (.bin, .export, .visusys)

      --page-name <NAME>
          Name of the page that receives the generated elements (default VisuSYS_Page); it is the page written to .export / .visusys output

      --at <X,Y>
          Top-left corner X,Y

          [default: 10,10]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli generate array-grid`

```text
A table of value fields: one row per array element, one column per member

Usage: visusys-cli generate array-grid [OPTIONS] --array <PATH> --first <N> --last <N> --column <SPEC> <--copy|--output <FILE>>

Options:
      --array <PATH>
          Array path (GVL.aMotors)

      --json
          Print machine-readable JSON on stdout instead of text

      --first <N>
          First index

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --last <N>
          Last index

  -q, --quiet
          Only errors on stderr; no progress or notes

      --column <SPEC>
          Column: HEADER=MEMBER[;FORMAT[;WIDTH[;none|numpad|keypad]]] (repeatable; MEMBER empty for arrays of scalars)

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --no-header
          No header row

      --index-width <INDEX_WIDTH>
          Width of the index column (0 = none)

          [default: 40]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --row-height <ROW_HEIGHT>
          Row height

          [default: 28]

      --gap <GAP>
          Gap between cells

          [default: 4]

      --copy
          Put the elements on the clipboard (Ctrl+V in CODESYS)

  -o, --output <FILE>
          Save to a file (.bin, .export, .visusys)

      --page-name <NAME>
          Name of the page that receives the generated elements (default VisuSYS_Page); it is the page written to .export / .visusys output

      --at <X,Y>
          Top-left corner X,Y

          [default: 10,10]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli generate frames`

```text
One Frame per instance referencing an existing frame visualization

Usage: visusys-cli generate frames [OPTIONS] --visu <PAGE> --instances <PATHS> <--copy|--output <FILE>> <--from <FILE>|--interface <TEXT>>

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --visu <PAGE>
          The frame visualization (its VAR_IN_OUT / VAR_INPUT interface decides the parameters)

      --instances <PATHS>
          Instance paths (comma-separated), one Frame each

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --from <FILE>
          File holding the frame visualization (.export, .xml, .visusys)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --interface <TEXT>
          Instead of --from: the interface of a frame visualization that already exists in the CODESYS project, e.g. "VAR_IN_OUT inst : ST_Motor; END_VAR" (needs --size)

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --page <PAGE>
          Put the Frames on this page of the --from file and write the whole file (default: a new page named --page-name)

      --columns <COLUMNS>
          Frames per row

          [default: 4]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --gap <GAP>
          Gap between Frames

          [default: 10]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --size <WxH>
          Frame size WxH (default: the size of the visualization)

      --copy
          Put the elements on the clipboard (Ctrl+V in CODESYS)

  -o, --output <FILE>
          Save to a file (.bin, .export, .visusys)

      --page-name <NAME>
          Name of the page that receives the generated elements (default VisuSYS_Page); it is the page written to .export / .visusys output

      --at <X,Y>
          Top-left corner X,Y

          [default: 10,10]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli replace`

```text
Find & replace in bindings, texts, names, image ids and style names

Usage: visusys-cli replace [OPTIONS] --find <TEXT> --with <TEXT> <--dry-run|--output <FILE>|--in-place> <FILE>

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin)

Options:
      --find <TEXT>
          Search text, pattern or instance path

      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --with <TEXT>
          Replacement

      --mode <MODE>
          Matching mode

          Possible values:
          - symbol: Instance-path prefix in expressions (symbol rename)
          - text:   Plain text
          - regex:  Regular expression ($1, ${name} in the replacement)

          [default: text]

  -q, --quiet
          Only errors on stderr; no progress or notes

      --case-sensitive
          Match case (text and regex modes)

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --whole-word
          Whole words only (text mode)

      --in <TARGETS>
          What to search (comma-separated)

          [default: expressions]
          [possible values: expressions, texts, names, images, styles, all]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --page <PAGE>
          Only this page

      --dry-run
          Only print what would change

  -o, --output <FILE>
          Write the result here

      --in-place
          Overwrite the input file

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

### `visusys-cli arrange`

```text
Align, distribute, space, size, centre or grid-pack elements

Usage: visusys-cli arrange [OPTIONS] --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> <COMMAND>

Commands:
  align       Align edges or centres
  distribute  Distribute centres evenly (or make the gaps equal with --gaps)
  spacing     Exactly N pixels between neighbours (0 = touching)
  same-size   Same width / height / size
  pack-grid   Arrange in R rows x C columns (cells as large as the largest element)
  center      Centre the selection on the page
  help        Print this message or the help of the given subcommand(s)

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin)

Options:
  -e, --elements <SELECTOR>
          Elements to arrange (selector, repeatable)

      --json
          Print machine-readable JSON on stdout instead of text

      --page <PAGE>
          Page (name or 1-based number)

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --dry-run
          Only print what would change

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

  -o, --output <FILE>
          Write the result here

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --in-place
          Overwrite the input file

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli arrange align`

```text
Align edges or centres

Usage: visusys-cli arrange --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> align [OPTIONS] <EDGE>

Arguments:
  <EDGE>
          Edge or centre line

          [possible values: left, hcenter, right, top, vcenter, bottom]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --to <TARGET>
          selection, page, or a selector of the key element (which stays)

          [default: selection]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli arrange distribute`

```text
Distribute centres evenly (or make the gaps equal with --gaps)

Usage: visusys-cli arrange --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> distribute [OPTIONS] <AXIS>

Arguments:
  <AXIS>
          Direction

          [possible values: horizontal, vertical]

Options:
      --gaps
          Equal gaps instead of evenly spaced centres

      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli arrange spacing`

```text
Exactly N pixels between neighbours (0 = touching)

Usage: visusys-cli arrange --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> spacing [OPTIONS] <AXIS> <GAP>

Arguments:
  <AXIS>
          Direction

          [possible values: horizontal, vertical]

  <GAP>
          Gap in pixels

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli arrange same-size`

```text
Same width / height / size

Usage: visusys-cli arrange --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> same-size [OPTIONS] <DIM>

Arguments:
  <DIM>
          Which dimension

          [possible values: width, height, both]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --ref <REF>
          largest, smallest, or a selector of the key element

          [default: largest]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli arrange pack-grid`

```text
Arrange in R rows x C columns (cells as large as the largest element)

Usage: visusys-cli arrange --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> pack-grid [OPTIONS] --rows <ROWS> --cols <COLS>

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --rows <ROWS>
          Rows

      --cols <COLS>
          Columns

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --gap-x <GAP_X>
          Horizontal gap

          [default: 8]

  -q, --quiet
          Only errors on stderr; no progress or notes

      --gap-y <GAP_Y>
          Vertical gap

          [default: 8]

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --column-major
          Fill column by column

      --at <X,Y>
          Top-left of the grid (default: the selection's)

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli arrange center`

```text
Centre the selection on the page

Usage: visusys-cli arrange --elements <SELECTOR> <--dry-run|--output <FILE>|--in-place> <FILE> center [OPTIONS] <DIM>

Arguments:
  <DIM>
          Which direction

          [possible values: width, height, both]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli render`

```text
Render a page to PNG (feature `render`)

Usage: visusys-cli render [OPTIONS] --output <FILE> <FILE>

Arguments:
  <FILE>
          File (.export, .xml, .visusys, .bin)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --page <PAGE>
          Page (name or 1-based number); default: the first page

  -o, --output <FILE>
          Output PNG

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --zoom <ZOOM>
          Zoom factor (0.1 - 32)

          [default: 1]

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli codesys`

```text
Install, check and remove the CODESYS IDE integration

Usage: visusys-cli codesys [OPTIONS] <COMMAND>

Commands:
  list       Installed CODESYS IDEs and whether they are supported
  check      Compare the installed integration with its state file
  install    Install the Script Commands (and optionally the toolbar button)
  uninstall  Remove everything the installer wrote
  help       Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli codesys list`

```text
Installed CODESYS IDEs and whether they are supported

Usage: visusys-cli codesys list [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --program-files <DIR>
          Search these folders instead of the Program Files folders

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli codesys check`

```text
Compare the installed integration with its state file

Usage: visusys-cli codesys check [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --user-root <DIR>
          Use a fake user profile: DIR\Local\CODESYS, DIR\Roaming\CODESYS and DIR\Local\VisuSYS\codesys-integration.json

      --codesys-local <DIR>
          Override %LOCALAPPDATA%\CODESYS (holds "Script Commands")

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --codesys-roaming <DIR>
          Override %APPDATA%\CODESYS (holds UserOptions-*\*.opt.tbar)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --state-file <FILE>
          Override %LOCALAPPDATA%\VisuSYS\codesys-integration.json

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --ignore-running-codesys
          Treat CODESYS as not running (only allowed with directory overrides)

      --exe <EXE>
          GUI executable to check for (default: the one recorded at install)

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli codesys install`

```text
Install the Script Commands (and optionally the toolbar button)

Usage: visusys-cli codesys install [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --user-root <DIR>
          Use a fake user profile: DIR\Local\CODESYS, DIR\Roaming\CODESYS and DIR\Local\VisuSYS\codesys-integration.json

      --codesys-local <DIR>
          Override %LOCALAPPDATA%\CODESYS (holds "Script Commands")

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --codesys-roaming <DIR>
          Override %APPDATA%\CODESYS (holds UserOptions-*\*.opt.tbar)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --state-file <FILE>
          Override %LOCALAPPDATA%\VisuSYS\codesys-integration.json

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --ignore-running-codesys
          Treat CODESYS as not running (only allowed with directory overrides)

      --exe <EXE>
          GUI executable baked into the script (default: visusys.exe next to this program)

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

      --toolbar
          Also add the button to the Standard toolbar of every profile (CODESYS must be closed)

      --import
          Also install the experimental "Import page from VisuSYS" command

      --dry-run
          Report what would change; write nothing

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli codesys uninstall`

```text
Remove everything the installer wrote

Usage: visusys-cli codesys uninstall [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --user-root <DIR>
          Use a fake user profile: DIR\Local\CODESYS, DIR\Roaming\CODESYS and DIR\Local\VisuSYS\codesys-integration.json

      --codesys-local <DIR>
          Override %LOCALAPPDATA%\CODESYS (holds "Script Commands")

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --codesys-roaming <DIR>
          Override %APPDATA%\CODESYS (holds UserOptions-*\*.opt.tbar)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --state-file <FILE>
          Override %LOCALAPPDATA%\VisuSYS\codesys-integration.json

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --ignore-running-codesys
          Treat CODESYS as not running (only allowed with directory overrides)

      --dry-run
          Report what would change; write nothing

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc`

```text
Single-instance pipe: listen like the GUI, send open/focus/ping

Usage: visusys-cli ipc [OPTIONS] <COMMAND>

Commands:
  listen  Serve the pipe like the GUI would and print every request
  send    Send a request
  ping    Ask whether a VisuSYS instance is listening
  help    Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc listen`

```text
Serve the pipe like the GUI would and print every request

Usage: visusys-cli ipc listen [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --pipe <NAME>
          Pipe name (default: the per-user VisuSYS pipe)

      --count <N>
          Exit after N requests

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --idle-exit <SECS>
          Exit after this many seconds without a request

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc send`

```text
Send a request

Usage: visusys-cli ipc send [OPTIONS] <COMMAND>

Commands:
  open   open: what the CODESYS toolbar button sends
  focus  focus: bring the window to the front
  raw    Send one raw protocol line (for protocol tests)
  help   Print this message or the help of the given subcommand(s)

Options:
      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc send open`

```text
open: what the CODESYS toolbar button sends

Usage: visusys-cli ipc send open [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --project <PATH>
          CODESYS project path

      --symbols <PATH>
          symbols.json path

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

      --ide-pid <PID>
          Process id of the CODESYS IDE

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --pipe <NAME>
          Pipe name (default: the per-user VisuSYS pipe); a bare name gets the \\.\pipe\ prefix

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --timeout <SECS>
          Seconds to wait for the connection and the reply

          [default: 3]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc send focus`

```text
focus: bring the window to the front

Usage: visusys-cli ipc send focus [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --pipe <NAME>
          Pipe name (default: the per-user VisuSYS pipe); a bare name gets the \\.\pipe\ prefix

      --timeout <SECS>
          Seconds to wait for the connection and the reply

          [default: 3]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc send raw`

```text
Send one raw protocol line (for protocol tests)

Usage: visusys-cli ipc send raw [OPTIONS] <LINE>

Arguments:
  <LINE>
          JSON line

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --pipe <NAME>
          Pipe name (default: the per-user VisuSYS pipe); a bare name gets the \\.\pipe\ prefix

      --timeout <SECS>
          Seconds to wait for the connection and the reply

          [default: 3]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli ipc ping`

```text
Ask whether a VisuSYS instance is listening

Usage: visusys-cli ipc ping [OPTIONS]

Options:
      --json
          Print machine-readable JSON on stdout instead of text

      --pipe <NAME>
          Pipe name (default: the per-user VisuSYS pipe); a bare name gets the \\.\pipe\ prefix

      --timeout <SECS>
          Seconds to wait for the connection and the reply

          [default: 3]

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```

### `visusys-cli selftest`

```text
Offline end-to-end self-test with the embedded templates

Usage: visusys-cli selftest [OPTIONS]

Options:
      --filter <TEXT>
          Only templates whose key contains this text

      --json
          Print machine-readable JSON on stdout instead of text

  -v, --verbose...
          More log output on stderr (-v info, -vv debug, -vvv trace)

  -q, --quiet
          Only errors on stderr; no progress or notes

      --log-file <FILE>
          Also write a debug log to this file (appended)

      --color <COLOR>
          Coloured output: auto = only on a terminal (honours NO_COLOR)

          [default: auto]
          [possible values: auto, always, never]

      --schema <SCHEMA>
          Element schema: auto = the installed CODESYS profile if present, else the built-in 4.10.0.0 snapshot

          [default: auto]
          [possible values: auto, installed, builtin]

      --lang <LANG>
          Language of Properties-panel labels (en, de, ...; non-English needs an installed CODESYS)

          [default: en]

  -h, --help
          Print help

  -V, --version
          Print version
```
<!-- END GENERATED REFERENCE -->
