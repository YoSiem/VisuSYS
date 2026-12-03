# Notices

VisuSYS is licensed under the [MIT License](LICENSE).
Copyright (c) 2026 VisuSYS contributors.

## Trademarks and affiliation

CODESYS® is a registered trademark of CODESYS GmbH. WAGO® is a registered
trademark of WAGO GmbH & Co. KG. Other names may be trademarks of their
respective owners and are used only to describe compatibility.

VisuSYS is an independent community project. It is **not** affiliated with,
sponsored by or endorsed by CODESYS GmbH, WAGO or any other vendor. Mentioning
a product name does not imply any such relationship.

## Interoperability

VisuSYS reads and writes CODESYS 3.5 visualization data so that users can edit
their own projects and paste elements into their own CODESYS installation.

- The file and clipboard formats were documented by observing the data that a
  licensed CODESYS installation writes when its user exports objects or copies
  visualization elements (see [`docs/format/`](docs/format/)).
- No CODESYS program code is included in VisuSYS, and no CODESYS binary was
  decompiled or disassembled to write it.
- The bundled schema snapshot (`crates/visusys-schema/data/*.json.gz`) contains
  only what is needed to read, display and write compatible data: element and
  property identifiers, type names, English property labels, enumeration
  values, default values and the colour/font values of the standard styles.
- Test fixtures were authored by the project contributors in throwaway
  projects. They do not contain customer projects or vendor sample projects.
  Clipboard captures may contain short type-description strings that CODESYS
  itself embeds in every copied element; they are kept unchanged because the
  byte-exact round trip is what the tests verify.

Users need their own CODESYS licence to use the CODESYS integration.

## IDE integration

The way VisuSYS integrates with the CODESYS IDE (IronPython scripts registered
as CODESYS *Script Commands*, the optional toolbar button, and the exchange of
exported data through files below `%LOCALAPPDATA%`) follows the approach of
[cds-text-sync](https://github.com/ArthurkaX/cds-text-sync), which is
released under the MIT License. Where VisuSYS ports logic from that project
(for example the script-command and toolbar registration), the cds-text-sync
copyright and permission notice applies to those parts:

> MIT License
>
> Copyright (c) 2026 Arthur
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in
> all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

No file of cds-text-sync that was derived from CODESYS binaries is used.

## Third-party components

Release archives contain `THIRD_PARTY_LICENSES.html`, generated with
[`cargo-about`](https://github.com/EmbarkStudios/cargo-about) from the
dependency tree of the shipped binaries (see `about.toml` and
`docs/development.md`). It lists every Rust crate compiled into
`visusys.exe` and `visusys-cli.exe` together with its licence text.

Icons:

- UI icons marked `source = "lucide:…"` in `assets/icons/ui.toml` come from
  [Lucide](https://lucide.dev/) through the `lucide-static-svg` crate
  (ISC License, with MIT-licensed parts inherited from Feather); their notices
  are part of `THIRD_PARTY_LICENSES.html`.
- All other icons in `assets/icons/`, the application icons and the logo in
  `assets/logo/` are original VisuSYS artwork under the MIT License.

Fonts are not bundled; VisuSYS uses the fonts installed on the system and the
default fonts compiled into egui, whose licences (OFL / Ubuntu Font Licence)
are listed in `THIRD_PARTY_LICENSES.html`.
