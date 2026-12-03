# VisuSYS screenshots

End-user screenshots of the VisuSYS editor at 1920 × 1080, made from the demo
project (`File > Open Demo Project`).

| File | Shows |
|---|---|
| `01-editor.png` | The editor: project tree, page, toolbox, properties, messages |
| `02-properties-multi-select.png` | Three buttons selected: shared properties, `(mixed)` values |
| `03-variables-autocomplete.png` | Variables panel and autocomplete in an expression field |
| `04-copy-to-codesys-toast.png` | Copy for CODESYS and its notification |
| `05-generate-faceplate.png` | Visualization > Generate > Faceplate from Type |
| `06-find-replace.png` | Find and Replace with the Find Results list |
| `07-checks.png` | VisuSYS checks in Messages with quick fixes |
| `08-dark-theme.png` | The dark theme |
| `09-welcome.png` | The welcome panel shown when no project is open |

## Regenerating

The images are rendered headless by an ignored test (egui_kittest with wgpu,
the same code path as the app, GDI+ canvas rendering included). From the
repository root:

```powershell
cargo test -p visusys-app --test screenshots -- --ignored
```

The test writes the PNG files into this folder and checks that each one is
exactly 1920 × 1080. It needs a GPU or the WARP software renderer and the
Windows fonts (Segoe UI, Consolas). It does not start CODESYS and writes no
user settings.
