# VisuSYS documentation

Start with the [project README](../README.md) for an overview, installation and a quick start.

## Using VisuSYS

- [codesys-integration.md](codesys-integration.md) — the CODESYS toolbar button, copy/paste with the visualization editor, single instance and IPC, install/uninstall and troubleshooting.
- [editing-tools.md](editing-tools.md) — arrange, snapping, array duplicate, find & replace, lint rules, generators, responsive anchors, style and text helpers.
- [cli.md](cli.md) — `visusys-cli`: worked examples, the live verification checklist and the full command reference.
- [screenshots/](screenshots/README.md) — end-user screenshots of the editor at 1920×1080 and how to regenerate them.

## File and clipboard formats (`format/`)

- [format/archive-xml.md](format/archive-xml.md) — the CODESYS *archive* object graph and its native XML encoding (`.export` files, cds-text-sync `project-view` files).
- [format/archive-binary.md](format/archive-binary.md) — the binary encoding of the same graph (visual element repository files, clipboard payload).
- [format/clipboard.md](format/clipboard.md) — what the visualization editor puts on the clipboard (`System.Byte[]` wrapping binary archives) and how an external program writes it.
- [format/descriptors-and-styles.md](format/descriptors-and-styles.md) — the visual element repository and visualization styles read by `visusys-schema`, and the embedded 4.10.0.0 snapshot.
- [format/property-ids.md](format/property-ids.md) — how the 32-bit property ids in `VisualElemMemberList` are derived from element members.
- [symbols-json.md](symbols-json.md) — `symbols.json` (`visusys.symbols/1`): the project declarations handed from the CODESYS script to the editor.

## Internals

- [model.md](model.md) — `visusys-model`: document model, typed properties, operations and undo, clipboard / `.export` / `.visusys` interchange, templates, known gaps.
- [rendering.md](rendering.md) — `visusys-render`: GDI+ pipeline, element fidelity tiers, text, calibration against CODESYS, known deviations, performance.
- [app-architecture.md](app-architecture.md) — `visusys-app`: module map, state and command flow, canvas pipeline, testing, platform plumbing.

## Design (`design/`)

- [design/app-shell.md](design/app-shell.md) — window layout, menus, toolbars, panels, dialogs and keyboard shortcuts ("CODESYS, modernised").
- [design/design-system.md](design/design-system.md) — visual identity (logo), icon system, design tokens (`assets/theme/tokens.toml`) and how the GUI uses them.
- Wireframes: [1920×1080 light](design/wireframe-1920x1080-light.svg), [1920×1080 dark](design/wireframe-1920x1080-dark.svg), [1280×800 light](design/wireframe-1280x800-light.svg), [1280×800 dark](design/wireframe-1280x800-dark.svg).
- [design/preview/](design/preview/) — rendered previews: the mock and the implemented app, icons, themes and logo.

## Contributing

- [development.md](development.md) — repository layout, CI jobs, dependency policy, third-party licences, release and packaging process, SmartScreen.
- [../CONTRIBUTING.md](../CONTRIBUTING.md) — prerequisites, running tests, fixture policy, how to add painters, property editors and lint rules.
- [../NOTICE.md](../NOTICE.md) — trademarks, interoperability statement and attributions.
- [../CHANGELOG.md](../CHANGELOG.md) — release history.
