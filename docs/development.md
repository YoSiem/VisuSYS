# Development, CI and releases

This page is for maintainers and contributors. Start with
[CONTRIBUTING.md](../CONTRIBUTING.md) for prerequisites, tests and the
fixture policy.

## Repository layout

```text
crates/              Rust workspace members (crates/*)
integration/codesys/ IronPython scripts that run inside CODESYS (+ CPython unit tests)
assets/              icons, logo, design tokens
docs/                documentation (index: docs/README.md)
scripts/             PowerShell helpers used locally and in CI
.github/             workflows, issue/PR templates, Dependabot
about.toml           cargo-about config (third-party licence file)
deny.toml            cargo-deny config (licences, advisories, bans, sources)
```

## Local builds

```powershell
cargo build --workspace                       # debug
cargo build --release -p visusys-app -p visusys-cli
```

Release profile: thin LTO, one codegen unit, stripped, `panic = "abort"`.
Debug builds optimise dependencies (`opt-level = 2`) so the editor stays
usable while you develop.

If the checkout path is long, set `CARGO_TARGET_DIR` to a short folder
outside the repository (see CONTRIBUTING.md). The scripts find the target
directory through `cargo metadata`, so they follow it automatically.

## Continuous integration

`.github/workflows/ci.yml` runs on every push to `main`, on pull requests and
in the merge queue. A newer push to the same PR cancels the older run.
Workflows get a read-only token (`permissions: contents: read`).

| Job | Runner | What it does |
|---|---|---|
| Hygiene | `windows-2025` | `scripts/check-hygiene.ps1 -NoLocalNames`: fails on user profile paths, scratch/temp paths, e-mail addresses, UNC paths and private terms in any tracked file (text, binary, UTF-16LE, gzip). |
| Rust | `windows-2025` | `cargo fmt --check`, WARP install, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` (with `VISUSYS_SKIP_CLIPBOARD_TESTS=1`), `cargo doc --workspace --no-deps` with `RUSTDOCFLAGS=-D warnings`. On failure, snapshot and golden diffs (`*.new.png`, `*.diff.png`, `*.snap.new`, `target/golden/`) are uploaded as the artifact `snapshot-diffs-*`. |
| Python | `windows-2025` | `python -m unittest discover -s integration/codesys/tests`. |
| cargo-deny | `ubuntu-latest` | `cargo deny check bans licenses sources` (blocking) and `cargo deny check advisories` (reported, not blocking). The action is a Linux container action; `deny.toml` restricts the graph to the Windows target. |

Notes:

- **Runner pinned to `windows-2025`**, not `windows-latest`, so GDI+ golden
  images do not change when GitHub moves the `latest` label. When the image
  is updated, regenerate goldens in a dedicated PR and review the uploaded
  diffs.
- **WARP**: hosted runners have no GPU. `scripts/install-warp.ps1` downloads
  Microsoft's WARP software rasteriser (NuGet `Microsoft.Direct3D.WARP`, as
  in wgpu's CI) and puts `d3d10warp.dll` next to the test binaries, so
  wgpu-based `egui_kittest` snapshots run. It must run after `rust-cache`.
- **Tests that need local data** (XML corpus, installed CODESYS, the real
  clipboard) skip themselves when the data is missing. Do not add tests that
  fail on a clean runner.
- **Hygiene secret**: set the repository secret `HYGIENE_TERMS` to a
  semicolon-separated list of private words (customer or plant names) that
  must never be committed. Secrets are not available to PRs from forks; the
  other rules still run there.
- Action versions are pinned to major tags (`actions/checkout@v7`,
  `Swatinem/rust-cache@v2`, `actions/upload-artifact@v7`,
  `actions/setup-python@v7`, `EmbarkStudios/cargo-deny-action@v2`,
  `taiki-e/install-action@v2`, `softprops/action-gh-release@v3`);
  Dependabot proposes updates weekly.

## Dependencies

- `deny.toml` allows licences that can be redistributed in an MIT binary
  release: MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, BSL-1.0, 0BSD, CC0,
  Unicode, and OFL-1.1 / UFL-1.0 for the fonts compiled into egui. MPL-2.0 is
  allowed per crate only (currently `nucleo-matcher`). Keep `about.toml` in
  sync with it.
- Duplicate crate versions are warnings. Check the list when you bump
  dependencies; a second copy of `windows`, `wgpu`, `egui`, `image`, `syn` or
  similar is a real size and compile-time cost.
- Dependabot (`.github/dependabot.yml`) opens grouped weekly PRs for Cargo
  and GitHub Actions.

### Upgrading egui

The GUI is pinned to the egui 0.37 family: `egui`, `eframe`, `egui_extras`,
`egui_kittest` 0.37, `egui_dock` 0.22, `egui_ltreeview`, `egui_table` and the
matching `wgpu`. egui's 0.x minor releases are breaking and the dock, tree
and table crates follow each new egui release with a delay, so Dependabot
ignores minor and major bumps of this family. Upgrade it by hand, all
together, in one PR, once every crate of the family supports the new egui;
run the UI snapshot tests and review the diffs.

## Third-party licences

Release archives contain `THIRD_PARTY_LICENSES.html`, made by
[cargo-about](https://github.com/EmbarkStudios/cargo-about) from `about.toml`
and the template `scripts/about.hbs`:

```powershell
cargo install cargo-about --locked
cargo about generate --workspace -c about.toml -o THIRD_PARTY_LICENSES.html scripts/about.hbs
```

`scripts/package.ps1` runs this automatically when `cargo about` is
installed, and the release workflow requires it (`-RequireLicenses`). The
file lists every crate compiled into the Windows binaries (dev and build
dependencies and the workspace's own crates are left out) with the full
licence texts. If a new dependency uses a licence that is not accepted,
cargo-about fails: decide whether the licence is acceptable, then add it to
both `about.toml` and `deny.toml`.

## Releases

1. Move the `[Unreleased]` entries in `CHANGELOG.md` to a new section
   `## [X.Y.Z] - YYYY-MM-DD` and add the compare link at the bottom.
2. Set `version = "X.Y.Z"` in `[workspace.package]` in `Cargo.toml`, run
   `cargo build` so `Cargo.lock` follows, and merge both to `main`.
3. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`.

`.github/workflows/release.yml` then, on `windows-2025`:

- extracts the notes for `X.Y.Z` from `CHANGELOG.md`
  (`scripts/release-notes.ps1`; fails if the section is missing),
- runs `scripts/package.ps1 -Build -RequireLicenses`, which builds
  `visusys-app` and `visusys-cli` with `--release --locked` for
  `x86_64-pc-windows-msvc`, checks that the tag matches the Cargo version,
  and writes `dist/VisuSYS-X.Y.Z-windows-x64.zip`, its `.sha256` and
  `SHA256SUMS.txt`,
- creates the GitHub Release with those files. Tags with a hyphen
  (`v0.2.0-rc.1`) are published as pre-releases.

The zip contains `visusys.exe`, `visusys-cli.exe`, `integration/codesys/*.py`,
`icons/*.ico`, `LICENSE`, `NOTICE.md`, `CHANGELOG.md`,
`THIRD_PARTY_LICENSES.html` and a `README.txt` quick start.

### Packaging locally

```powershell
./scripts/package.ps1 -WhatIf          # dry run: checks inputs, prints the plan
./scripts/package.ps1 -Build           # build + package into dist/
./scripts/package.ps1 -BinDir D:\out\release -OutDir D:\pkg   # package existing binaries
```

Without `visusys-app` and `visusys-cli` in the workspace, `-Build` stops with
a message saying so; `-WhatIf` lists the problems without failing.

### Code signing and SmartScreen

The binaries are **not code-signed**. Windows SmartScreen therefore shows
"Windows protected your PC" for new downloads until a release has built up
reputation. Users can choose *More info → Run anyway* after checking the
SHA-256 checksum from the release page (`Get-FileHash .\VisuSYS-…zip`).
Unzipping with Windows Explorer marks the files as downloaded; *Properties →
Unblock* on the zip before extracting avoids repeated prompts.

Signing options for later: Azure Trusted Signing, or SignPath (free for
open-source projects). Add the signing step to `release.yml` between
"Build and package" and "Create GitHub Release", and sign the executables
before they are zipped.

### winget (future)

`release.yml` contains a commented-out `wingetcreate` step. Enable it once
releases are signed and stable; it needs a `WINGET_TOKEN` secret.

## Scripts

| Script | Purpose |
|---|---|
| `scripts/check-hygiene.ps1` | Personal-data / local-path scan of tracked files; allow-list in `scripts/hygiene-allow.txt`. |
| `scripts/package.ps1` | Assemble the release zip and checksums (supports `-WhatIf`). |
| `scripts/release-notes.ps1` | Print the `CHANGELOG.md` section of one version. |
| `scripts/install-warp.ps1` | Put WARP (`d3d10warp.dll`) next to test binaries. |
| `scripts/about.hbs` | cargo-about template for `THIRD_PARTY_LICENSES.html`. |

The scripts run in Windows PowerShell 5.1 and PowerShell 7.
