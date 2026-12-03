# visusys-app — application architecture (stages 1 and 2)

`crates/visusys-app` builds `visusys.exe`, the egui/eframe 0.37 desktop editor in the
approved "CODESYS, modernised" design (`docs/design/app-shell.md`,
`docs/design/design-system.md`). The crate is a library plus a thin binary: the whole
UI is `AppState::ui(&mut egui::Ui)`, hosted by eframe in `main.rs` and by
`egui_kittest` in `tests/ui.rs`.

## 1. Module map

| Module | Role |
|---|---|
| `main.rs` | CLI (`<file>`, `--project`, `--symbols`, `--ide-pid`, `--demo`, `--renderer glow\|wgpu`, `--theme`, `--size WxH`, `--screenshot out.png`, `--smoke`), rolling log, panic hook, single instance + IPC server, clipboard watcher, renderer selection, eframe `App` (close guard, raw-input hook, screenshots) |
| `app.rs` | `AppState` (everything), `StartOptions`, `FileDialogs` (`NativeDialogs` / `ScriptedDialogs`), per-frame `ui()`, file open/save, unsaved guard, **clipboard flows** (`copy_for_codesys`, `paste_from_codesys`), shortcut dispatch, autosave |
| `commands.rs` | **the command registry**: `Cmd` enum, `Cmd::spec()` (label, menu path, icon, shortcut(s), scope), shortcut formatting, chord-conflict unit test |
| `exec.rs` | `AppState::availability(cmd) -> Result<(), reason>` and `AppState::execute(cmd)`; `visusys-edit` plan glue (`arrange_plan`, `apply_plan`, cached plan availability) |
| `edit.rs` | app-level undoable transactions with **labels** ("Move 3 elements") and **per-gesture coalescing keys** (move, resize incl. group scaling, rotate, set/reset property, rename) |
| `project.rs` | `Project` (document, paths, dirty = revision ≠ saved revision, symbols path) and `PageView` (selection — first = primary, zoom, offset, entered group, upper strip) |
| `docio.rs` | open `.visusys` / `.export` / project-view XML, atomic save, `export_pages_as_new`, CODESYS hand-over export lookup, recovery snapshots |
| `recovery.rs` | in-memory latest project JSON for the panic hook |
| `clip.rs` | `ClipboardService` trait: `WinClipboard` (visusys-platform), `MemoryClipboard` (tests, can simulate *busy*) |
| `theme.rs` | tokens → `egui::Style`, `Pal` (all UI colours), Segoe UI / Segoe UI Semibold / Cascadia Mono→Consolas loading |
| `icons.rs` | SVG → texture at device pixels (resvg via `visusys-assets`), pixel-snapped painting |
| `settings.rs` | `Settings` (`settings.toml`), `AppPaths` (config / data / recovery / logs) |
| `messages.rs` | Messages log (severity, source, page/element/position) and toasts |
| `dialogs.rs` | modal dialogs (unsaved, recovery, page properties, add/rename/delete page, export, **Input configuration**, About, shortcuts, notices) and the command palette |
| `demo.rs` | `--demo` / File > Open Demo Project (AHU pages built from templates) and the demo `symbols.json` (`data/demo_symbols.json`, written to `%TEMP%\visusys-demo`) |
| `binding.rs` | variable drag payload (`VarDrag`), bind targets per element type (text variable with format, variable, Tap, Toggle), one-step binding, value row on empty canvas |
| `symbols.rs` | `SymbolsState` (import on a worker, reload, project link), completion context, validation, type filters per property |
| `expr_edit.rs` | the expression field used everywhere (properties, Frame Selection, generators): autocomplete popup (↑/↓/Enter/Tab/Esc, Ctrl+Space), validation squiggle + reason |
| `checks.rs` | VisuSYS checks: persistent worker thread (`visusys_edit::lint` with GDI+ text measurement), 700 ms debounce, rule levels, quick fixes, check-before-copy |
| `startup.rs` | renderer fallback (`with_fallback`) and the `Handover` slot that keeps the IPC server and clipboard watcher for the retry |
| `tools/` | modeless tool windows: `find.rs` Find/Replace + Find Results, `generators.rs` faceplate / composite button / button bar / navigation bar / array grid / frames for instances / Multiply, `settings_ui.rs` Options, CODESYS Integration, cheat sheet, image-pool mapping, texts table, style convert/detach, `frames.rs` Frame Selection, `arrange.rs` Pack into Grid, Tidy Up, anchors, Send Page to CODESYS |
| `shell/` | `mod.rs` menu bar, two toolbar rows (with `»` overflow), status bar, auto-hide strips, panel menu; `dock.rs` egui_dock layout + `TabViewer`; `widgets.rs` custom-painted tool/hero buttons, title bars, bottom tabs, search field, menu rows, empty states; `toasts.rs` |
| `canvas/` | `mod.rs` editor tab (upper strip, canvas, tools, gestures, text editor, scrollbars, zoom box); `backend.rs` the `CanvasBackend` seam (`GdiBackend`, `SimpleBackend`); `overlay.rs` selection/handles/marquee/guides/grid/rulers |
| `panels/` | `project_tree`, `variables` (tree, fuzzy search, type filter, drag, context menu), `toolbox`, `properties` (+ `editors.rs`), `messages` (+ Find Results), `element_list`, `interface` (+ Hotkeys), `start` (welcome cards + empty state) |

Dependencies: `visusys-model` (document, ops, panel model, clipboard codec, native/project
I/O), `visusys-render` (GDI+ canvas, fidelity tiers; feature `gdi-render`, default on),
`visusys-edit` (snapping, arrange, duplicate), `visusys-platform` (clipboard, single
instance, IPC, paths), `visusys-assets` (tokens, icons, logo), `visusys-schema`.

## 2. State and command flow

```
input (keys, pointer, IPC, dropped files)
   │
   ├─ shortcuts ──► Cmd ──► state.pending ─┐
   ├─ menus / toolbars / palette / context menus ──► state.pending
   ├─ canvas gestures ──► edit.rs / visusys-edit plans ──► Document::transaction
   └─ property editors ──► edit::set_property(_each) ──► Document::transaction
                                            │
end of frame: execute(pending) ─────────────┘
every change: ChangeReport ──► AppState::changed() ──► dirty rects (renderer), prune selection,
                                                       property-grid cache key = revision
```

* **One registry.** A command exists once in `commands.rs`; menus (`widgets::menu_item`),
  toolbars (`tool_button` / `hero_button`), context menus, shortcuts and the palette read
  its `Spec`. Disabled entries show `availability()`'s reason as tooltip; nothing is a dead
  button. Plan-based commands (arrange, z-order) are disabled with the exact
  `EditError::NoOp` reason ("Nothing to do: already aligned."); their availability is
  cached per (revision, selection).
* **Shortcuts** are CODESYS-first (app-shell §12). eframe runs with
  `clipboard_shortcuts = false`, so Ctrl+C / Ctrl+V reach the app as keys even when the
  clipboard holds no text (the CODESYS format is not text); `raw_input_hook` turns them back
  into Copy/Paste events only while a text field has focus (`text_input_focused`).
* **Undo** labels come from the transaction label: "Undo Move btnReset",
  "Undo Align top", "Undo Set X". Gestures use a unique coalescing key per gesture (so
  one drag = one step and two drags never merge); nudges coalesce per selection; typing in
  a property field commits once on Enter/focus loss; drag-scrubbing a number label
  coalesces under one session key.

## 3. Canvas pipeline

1. `PageView` gives zoom and offset → `ViewXf` (origin snapped to physical pixels).
2. **Backend** (`CanvasBackend::paint`): `GdiBackend` builds a `visusys_render::Scene`
   from the model page once per revision (hidden elements filtered), computes the visible
   world rectangle aligned to device pixels and submits a `RenderJob` to the
   `PageRenderer` worker (dirty rectangles from the change reports → partial repaint →
   `TextureHandle::set_partial`; pans reuse pixels). While the selection is **moved**, the
   page job excludes the dragged items and one drag-layer job renders them; the layer
   texture is translated on the GPU every frame (500 selected elements: 9.8 ms per frame
   in the debug test build, without GPU time). Tests and `--screenshot` use the synchronous
   path (`render_page_bgra`). `SimpleBackend` (shapes + texts + element icons) is the
   fallback without the `gdi-render` feature.
3. Dot grid (step doubles below 8 px), then the overlay: dotted two-tone outlines, 7 px
   handles (primary blue, others dark, white rim), centre marker, haloed hover outline,
   entered-group outline, marquee, `visusys-edit` smart guides / distance labels /
   same-size hints, arrange previews (dashed accent frames from `Plan::geometry_preview`
   while a toolbar/menu arrange command is hovered), live value pill.
4. In-place text editor (F2 / double-click), rulers (optional), thin scrollbars, zoom box.

Gestures: click/Shift-click (primary = first), marquee (left→right contains,
right→left touches), click on a group selects it, double-click/Enter enters, Esc leaves,
move (Shift = axis lock, Alt = no snapping), 8 resize handles (Shift = keep ratio), rotation
band outside the corners (Shift = 15°), Space-drag / middle-drag / Pan tool, Ctrl+wheel
zoom at cursor, CODESYS zoom steps, arrows 1 px / Shift 10 px, Esc cancels a gesture (live
resize/rotate edits are undone). Locked elements are not picked, hidden ones not drawn.
Tools: Select, Pan, Text (places a Label and edits it), Pen (polyline, Enter/double-click
finishes), Create (armed from the toolbox: click = default size, drag = drawn size) and
drag-and-drop from toolbox tiles.

## 4. How to add …

* **a command**: add a `Cmd` variant, put it into `Cmd::ALL` and `spec()` (label, menu,
  icon, shortcut, scope), give it an `availability` arm (with a reason for every disabled
  state) and an `execute` arm, then place it in a menu / toolbar via `menu_item` /
  `tool_button`. The chord-conflict unit test checks the shortcut.
* **a panel**: add a `Tab` variant (`shell/dock.rs`: name, icon, side), a module in
  `panels/` with `pub fn ui(state, ui)`, a dispatch arm in `panel_frame`, a default place in
  `default_layout` / `show_panel`, and a `View` command. Title bar, pin/close, bottom tabs
  and persistence come for free.
* **a property editor**: rows come from `visusys_model::panel::PanelModel`
  (`panels::properties::model_rows`); add a branch for the `EditorKind` in
  `value_editor`, write values through `commit` / `edit::set_property_each` (one undo step,
  coalescing key per edit session) and show mixed values as "(mixed)".
* **a canvas backend**: implement `CanvasBackend` (`paint`, `fidelity`, `busy`,
  `invalidate`) and return it from `canvas::backend::create`.

## 5. Testing

`cargo test -p visusys-app`: unit tests (registry, arithmetic, colours, renderer
fallback), the stage-2 suites (`variables`, `checks`, `find`, `generators`, `settings_ui`,
`stage2`, `gestures`, see §9) and `tests/ui.rs` — 31 `egui_kittest` tests hosting `AppState` at 1920×1080 / 1280×800:
toolbox click-to-place and drag-and-drop, property edit + undo, relative input on a mixed
selection, mixed values, copy → payload decodes to the same elements, Ctrl+C, paste cascade
and paste in place, busy clipboard + Retry, drag move = one undo step, nudges, arrange via
`visusys-edit`, open fixture `.export`, export → reopen, save/load `.visusys` round trip,
every command without panic (and every disabled one has a reason), group/enter/ungroup, F2
text edit, pen tool, Input configuration dialog, lock/hide, recovery restore, 500-element
drag timing. `real_clipboard_roundtrip` uses the Windows clipboard (saves and restores the
user's clipboard); skip it with `VISUSYS_SKIP_CLIPBOARD_TESTS=1`.

Snapshots (wgpu, `tests/snapshots/*.png`): `empty_app`, `page_selection_1920x1080`,
`page_selection_1280x800`, `properties_button`, `toolbox_common_controls`, `dark_theme`.
Update with `UPDATE_SNAPSHOTS=1`. The snapshot harness turns automatic checks off and
masks the clock-dependent right part of the status bar, so the images are stable.
End-user screenshots: `docs/screenshots/README.md`. `VISUSYS_WRITE_PREVIEWS=1` additionally renders the
mock's state and writes `docs/design/preview/implementation-*.png`, to compare by eye
with the mock (`app-*.png`).

Real window: `visusys --demo --size 1920x1080 --screenshot out.png` (deterministic
capture through `ViewportCommand::Screenshot`), `visusys --demo --smoke` (starts, renders
five frames, prints the start-up time, exits).

## 6. Platform plumbing

* **Single instance / IPC**: `single_instance::startup(args)`; a second launch forwards
  its argv (+ cwd; relative paths are resolved against it) and exits; the primary opens the
  file / the CODESYS hand-over export (`--project <x.project>` → `%LOCALAPPDATA%\VisuSYS\exports\<key>\visus.export`),
  stores `--symbols` for stage 2 (`Project::symbols`) and comes to the foreground
  (`bring_window_to_foreground`). Verified manually: second launch returned in 152 ms and
  the running instance imported the file.
* **Renderer**: glow first; if `run_native` returns an error, wgpu (DX12 backend compiled
  in; DX12 can fall back to the WARP software adapter) — the working one is stored in
  `settings.toml`; `--renderer` forces one. eframe 0.37 returns a recoverable
  `eframe::Error` for window/GL-context creation failures, which is what the retry covers;
  a driver crash inside a running renderer is not recoverable. The IPC server and clipboard
  watcher wait in a `startup::Handover` slot; the app-creation closure takes them only when
  it runs, so a renderer that fails before creating the app leaves them for the retry
  (unit tests in `startup.rs`).
* **Start-up**: the element schema (~90 ms with an installed CODESYS) loads on a worker
  thread while the window and GL context are created (`SchemaJob` in `main.rs`).
* **Persistence**: `settings.toml` and `layout.ron` (dock without document tabs + auto-hidden
  panels) under `ProjectDirs("org","VisuSYS","VisuSYS")`; Window > Reset Window Layout.
* **Autosave / crash recovery**: when dirty, the project JSON is cached in memory every 10 s
  and written to `recovery\<session>.visusys` every 60 s; the panic hook writes the cached copy
  (`crash-<ts>.visusys`), a crash report (`logs\crash-<ts>.txt`) and shows a dialog; the next
  start offers Restore / Discard. Snapshots are removed on save, close and clean exit.
* **Logging**: `tracing` → `logs\visusys.<date>.log` (daily, 7 files), `VISUSYS_LOG` filter.
* **Executable**: `build.rs` embeds `assets/visusys.ico`, version info and a manifest
  (PerMonitorV2, long paths, UTF-8, common controls 6); release builds use
  `windows_subsystem = "windows"`.

## 7. Stage-2 features

| Area | Where | Notes |
|---|---|---|
| Variables | `symbols.rs`, `panels/variables.rs`, `binding.rs` | Tools/File > Import Variables (file or folder), Reload, remembered per project; status-bar indicator (count, age, click = panel / reload); drag a variable onto an element (Alt = choose the target) or onto empty canvas (value row) |
| Autocomplete and validation | `expr_edit.rs` | every expression field: properties, Tap/Toggle variables, Frame Selection parameters, generator fields; type filter from the property's type class, write targets need writable symbols |
| Checks | `checks.rs`, `panels/messages.rs` | source "VisuSYS checks"; rule, element, location, **Fix** button (one undo step, then re-check); Options > rule levels (off/info/warning/error); status bar "Last check"; Copy for CODESYS warns with a "Show" action when checks find problems |
| Find / Replace | `tools/find.rs` | instance-path, text and regex modes, scope selection/page/all, per-hit tick boxes in Find Results, Replace Selected / All as one step, Find Usages from the variables panel |
| Generators | `tools/generators.rs` | Visualization > Generate (faceplate from type, composite button, button bar, navigation bar, array grid, frames for instances), Multiply; preview + one undo step |
| Style / anchors / texts / arrange | `tools/settings_ui.rs`, `tools/arrange.rs` | Style convert/detach, format painter, Anchors submenu (+ "Anchors" row in Properties), Texts table, Pack into Grid, Tidy Up, Swap, flips |
| Frames and pages | `tools/frames.rs`, `exec.rs` | Frame Selection (add/remove/order references, parameters with autocomplete, Update Parameters, OK = one step); page Move Up/Down and Duplicate use `move_page` / `duplicate_page` (one step each) |
| CODESYS integration | `tools/settings_ui.rs`, `tools/arrange.rs`, `app.rs` | Integration dialog (install into a chosen target; tests use a temp target), File > Send Page to CODESYS (outbox export + instructions), start from the toolbar button (`--project x.project`): reopens the `.visusys` saved for that CODESYS project and offers **Add CODESYS pages** (File > Open Pages from CODESYS Project adds the hand-over pages that are missing, one step); welcome panel |
| Images | `images.rs`, properties | image-id picker (ids of the document + mapped ids), Image Pool Preview Mapping dialog |
| Options and help | `tools/settings_ui.rs`, `dialogs.rs` | Options (theme incl. Follow Windows, UI density, grid/snap, rule levels, copy options), keyboard shortcuts viewer, cheat sheet, About with notices |
| Properties | `panels/properties.rs` | editable gradient (type, colours, one-colour/brightness, angle, centre; one step per popup session), submenus indented like items |

## 8. Known gaps

* egui_dock's dock splitters have no accessible name, so the kittest accessibility check is
  off; VisuSYS's own widgets are all labelled.
* See "Stage 2 status" below for what is not done.

## 9. Stage 2 status

Evidence = automated tests in `crates/visusys-app/tests/` (egui_kittest at 1920×1080
unless noted) or a manual run of the release build. Last full run: **111 passed,
0 failed** (`cargo test -p visusys-app`, incl. `real_clipboard_roundtrip`); 3 ignored
image generators (`tests/screenshots.rs`). `cargo fmt --check` and
`cargo clippy -p visusys-app --all-targets -- -D warnings` are clean.

**Works end to end (with evidence)**

| Flow | Evidence |
|---|---|
| Import variables, panel tree/search/filter, insert into the last expression field, drag onto elements / canvas, type check on drop, bind chooser, Find Usages | `tests/variables.rs` (12) |
| Autocomplete popup and validation in expression fields | `variables.rs::autocomplete_popup_inserts_members_and_validation_flags_unknowns` |
| Checks: findings with rule/element/fix, fix = one undo step + re-check, rule levels, debounced background run, GDI+ text overflow, click selects element and focuses the property, check-before-copy warning, toast "Show" action | `tests/checks.rs` (6), `stage2.rs::check_toast_show_action_opens_messages_and_runs_checks` |
| Find / Replace incl. selective replace in one step, path/text/regex modes | `tests/find.rs` (5) |
| Generators and Multiply | `tests/generators.rs` (9) |
| Options (theme, lint level, Cancel restores), CODESYS Integration dry run + install into a temp target, texts table edit (one step) + CSV round trip, image-pool mapping, style convert, cheat sheet search, About | `tests/settings_ui.rs` (10) |
| Frame Selection (add, OK = one step, Esc/Cancel keeps), Pack into Grid, Tidy Up, anchors + Properties row, Send Page (private outbox in tests), Open Pages from CODESYS project (adds missing pages once, keeps usage/interface/elements, one step), start from CODESYS with/without a saved project, save remembers the CODESYS project, gradient angle (one step), image picker → mapping dialog, Visualization submenus, welcome panel (cards, buttons, Don't show again), UI density | `tests/stage2.rs` (18) |
| Stage-1 gaps: resize by handle (one step), Shift keeps ratio, Esc cancels resize and move, rotate with Shift = 15° steps, dropped file opens, Auto Hide strip + overlay + click-outside, Follow Windows theme switch while running, page move up/down/duplicate (one step), toolbox fidelity badges (labelled) | `tests/gestures.rs` (10) |
| glow → wgpu retry keeps IPC server and clipboard watcher | `startup.rs` unit tests (4); the real window path itself was not forced to fail |
| End-user screenshots 1920×1080 | `docs/screenshots/01…09` from `tests/screenshots.rs`, reviewed visually |

**Start-up and size** (release build, this machine, warm, `visusys --smoke`, time to first
frame, glow): 282–441 ms, median about 330 ms over 8 runs without a document; 294–371 ms
with `--demo`. Before moving the schema load to a worker: median about 420 ms. First
(cold) run after a build: about 1 s. `visusys.exe`: 24.1 MB (23.0 MiB).

**Not done / limits**

* The renderer retry is tested through `startup::with_fallback`, not by making glow fail
  in a real window.
* The demo is the stage-1 demo plus a symbols file and a bound text field; no separate
  faceplate page in the demo itself (the faceplate generator creates one).
* "Snap to elements and the page" in Options switches element and page snapping together.
* The submenu test checks the row geometry; the indentation itself was checked on a
  rendered image.
* Single-instance forwarding with `--project` and the toolbar button inside CODESYS were
  not run in this stage (CODESYS was not started); the `.project` handling is covered by
  `AppState::start_from_codesys` tests.

**Known bugs**

* The `text-overflow` check reports the demo's 40 px supply-temperature text
  (148×58 needed, 314×56 offered): the measured line height exceeds the frame by 2 px, a
  borderline finding from `visusys_edit::lint`.
* Quick-fix buttons in Messages can cover the end of a long finding text (full text in the
  tooltip).
