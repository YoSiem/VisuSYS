# Third-party notices: visual assets

Everything under `assets/` (logo, wordmark, banner, `assets/icons/ui/*.svg`,
`assets/icons/elements/*.svg`, design tokens) is original VisuSYS work under the
project's MIT licence.

## Lucide icons (via the `lucide-static-svg` crate)

84 of the UI icons listed in `assets/icons/ui.toml` with `source = "lucide:<name>"`
are not stored in this repository. They are compiled into `visusys-assets` from the
crates.io data crate **`lucide-static-svg` 1.85.0** (crate code: MIT; icon artwork:
ISC, Lucide 1.85.0 - https://github.com/lucide-icons/lucide). Binary distributions
of VisuSYS must ship the following notice (e.g. in the About dialog's licence list):

```
ISC License

Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of
Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2022.

Permission to use, copy, modify, and/or distribute this software for any purpose
with or without fee is hereby granted, provided that the above copyright notice and
this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD
TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN
NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR
CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR
PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

The `lucide-static-svg` crate itself is MIT-licensed (c) its authors
(https://github.com/scottcg/lucide-svg-static).

## Trademarks

CODESYS is a registered trademark of CODESYS GmbH. VisuSYS is an independent
open-source project, not affiliated with or endorsed by CODESYS GmbH. No CODESYS
artwork, logo or icon is copied or traced. The VisuSYS lockup (blue letter-V emblem +
wordmark) is an original drawing in blue only; see docs/design/design-system.md section 1
for how it differs from the CODESYS logo. The "CODESYS interop" badge (a ladder-logic
contact `-| |-` in a disc) is generic PLC iconography drawn for VisuSYS. The repository
contains no screenshots of the CODESYS IDE.

## Fonts

No font files are distributed. The banner and wordmark lettering are hand-drawn
paths; `banner.png` was rasterised with the system's Segoe UI for the tagline only.
