## What and why

<!-- What does this change, and which problem does it solve? Link issues: "Fixes #123". -->

## How it was tested

<!-- Commands you ran, and anything checked by hand (CODESYS version + Visualization profile for paste/IDE changes). -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `python -m unittest discover -s integration/codesys/tests` (if `integration/` changed)
- [ ] Checked in CODESYS 3.5.22.30+ by hand (if clipboard, export or IDE behaviour changed)

## Checklist

- [ ] New or changed fixtures are self-authored or captured from a throwaway project (no customer or vendor sample projects).
- [ ] `./scripts/check-hygiene.ps1` passes (no user names, local paths or e-mail addresses).
- [ ] `CHANGELOG.md` has an entry under `[Unreleased]` for user-visible changes.
- [ ] Docs in `docs/` updated if formats, behaviour or contributor workflow changed.
- [ ] UI changes: screenshot or snapshot diff attached.
