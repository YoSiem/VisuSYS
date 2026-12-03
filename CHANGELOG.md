# Changelog

All notable changes to VisuSYS are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Release notes on GitHub are taken from the matching section of this file.

## [Unreleased]

## [0.1.0] - 2026-12-03

First public release. Requires Windows 10/11 x64; the CODESYS integration and the
clipboard exchange require CODESYS 3.5.22.30 or newer with Visualization profile 4.10.

Verified live on CODESYS V3.5 SP22 Patch 3 (3.5.22.30): native paste of VisuSYS clipboard
payloads passes 16/16 cases (single elements, texts and tooltips with automatic
GlobalTextList registration, button input actions, bindings, multi-selection, group,
whole page); the `.export` round trip IDE → VisuSYS → IDE is identical apart from
identities and builds with 0 errors; generated pages (faceplate frame with Frames for
instances, value rows, composite button, navigation bar, array grid) import and build
with 0 errors; the IDE scripts run in the real scripting engine. Not yet verified live:
the toolbar-button installation (dry run only), the replace-on-import path of
`visusys_import.py`, and copying from the GUI window by hand.

### Added

- **Editor** (`visusys.exe`): CODESYS-style window with project tree, visualization
  editor, toolbox, properties grid and messages; light and dark theme; undo/redo with one
  step per command; autosave and crash recovery; demo project.
- **Clipboard exchange with CODESYS**: copy in VisuSYS and paste into the CODESYS
  visualization editor with Ctrl+V, and the other way round, through the IDE's own
  `System.Byte[]` clipboard format.
- **Lossless file handling**: reads and writes CODESYS `.export` files and cds-text-sync
  `project-view` XML; unchanged objects keep their exact bytes. *Export for CODESYS*
  writes pages that *Project > Import* adds as new objects.
- **`.visusys` project format** (`visusys/1`): one deterministic JSON document that
  keeps the original export for byte-exact write-back.
- **Schema from the installation**: element types, properties, property ids, panel layout
  and styles are read from the installed CODESYS element descriptors; a snapshot of
  profile 4.10.0.0 is bundled. New elements come from the IDE's 59 toolbox defaults.
- **GDI+ renderer** calibrated against the CODESYS editor, with *exact*, *approximate*
  and *placeholder* fidelity tiers.
- **Variables**: one-click import from CODESYS through the *Open in VisuSYS* toolbar
  script (`symbols.json`), or from a cds-text-sync sync folder; ST declaration parser,
  symbol index, a Variables panel (search, drag onto elements, Find Usages) and
  autocomplete in every binding field.
- **Binding lint and layout checks** with one-click fixes (unknown symbols, type
  mismatches, non-writable targets, formats, input actions, covered inputs, frame
  parameters, text overflow and more).
- **Editing tools**: align, distribute, spacing, same size, pack into grid, centre,
  z-order; smart snapping; *Multiply Visu Element* (array duplicate with binding rewrite);
  find & replace by instance path, text or regular expression.
- **Generators**: faceplate from an FB or structure (optionally as a frame visualization
  with Frames per instance), value rows, composite buttons, button and navigation bars,
  array grids, Frames for instances.
- **`visusys-cli`**: inspect, convert, clipboard copy/paste/show/watch/dump/restore,
  `new`, `props get/set`, `schema`, `symbols`, `lint`, `generate`, `replace`, `arrange`,
  `render`, `codesys list/check/install/uninstall`, `ipc`, `info`, `selftest`.
- **CODESYS IDE integration**: *Open in VisuSYS* script command and optional toolbar
  button, installed per user without admin rights (toolbars of unsupported CODESYS
  versions are left alone); experimental *Import page from VisuSYS*, which imports pages
  as new objects or replaces existing visualizations of the same name; single-instance
  hand-over between the IDE and a running VisuSYS.

[Unreleased]: https://github.com/YoSiem/VisuSYS/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/YoSiem/VisuSYS/releases/tag/v0.1.0
