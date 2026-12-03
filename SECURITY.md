# Security policy

## Supported versions

VisuSYS is pre-1.0. Security fixes go into the latest release only.

## Reporting a vulnerability

Please **do not open a public issue** for security problems.

Report them privately through GitHub:
**[Report a vulnerability](https://github.com/YoSiem/VisuSYS/security/advisories/new)**
(repository tab *Security* → *Report a vulnerability*).

Include the VisuSYS version, the CODESYS version if involved, the steps to
reproduce, and a minimal file or clipboard dump made from a throwaway project
(never a customer project). We aim to acknowledge reports within a week and
will agree on a disclosure date with you. Credit is given in the advisory
unless you prefer otherwise.

## Scope

VisuSYS processes data that may come from untrusted sources. In scope are,
for example:

- **Project and export files** (`.export`, PLCopenXML, `symbols.json`, image
  files) opened in VisuSYS or `visusys-cli`: crashes, hangs, excessive memory
  use or file writes outside the chosen location caused by a crafted file.
- **Clipboard data** read when pasting: any clipboard content from any
  application is untrusted input to the clipboard decoder.
- **The IDE integration**: the IronPython scripts in `integration/codesys/`
  run *inside CODESYS* with the user's rights and can modify the open project.
  Problems such as command injection through project or object names, or
  writing files outside `%LOCALAPPDATA%\VisuSYS`, are in scope. So are the
  installer's edits to `%LOCALAPPDATA%\CODESYS\Script Commands` and the
  toolbar files.
- **Local IPC**: the named pipe used for the single-instance hand-over
  (another user on the same machine must not be able to drive it).
- The release pipeline and the published archives.

Out of scope: vulnerabilities in CODESYS itself (report those to CODESYS
GmbH), and attacks that already require control of the user's account.

The release binaries are not code-signed yet. Verify downloads with the
SHA-256 checksums published with each release.
