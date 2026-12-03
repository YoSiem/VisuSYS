# CODESYS integration

VisuSYS plugs into the CODESYS 3.5 IDE (3.5.22.30 or newer) in three ways:

1. **A VisuSYS button in the CODESYS toolbar.** One click opens the current project in
   VisuSYS and imports all project variables.
2. **Copy and paste of visualization elements** between VisuSYS and the CODESYS
   visualization editor with the normal Ctrl+C / Ctrl+V.
3. **One VisuSYS window.** Starting VisuSYS again, or clicking the button again, reuses the
   running VisuSYS instead of opening a second one.

Nothing in this integration needs administrator rights or writes to the registry. Everything
is per Windows user. The Rust implementation is in `crates/visusys-platform`. The scripts
that run inside CODESYS are in `integration/codesys`.

---

## 1. What gets installed where

`visusys-cli codesys install` installs the integration. The app calls
`visusys_platform::codesys::install`. The command only writes inside your own user profile:

| Location | What | Why |
|---|---|---|
| `%LOCALAPPDATA%\CODESYS\Script Commands\VisuSYS\visusys_open.py` | the "Open in VisuSYS" script, with the full path of `visusys.exe` written into it | the toolbar button runs it |
| `…\Script Commands\VisuSYS\visusys_import.py` | "Import page from VisuSYS" (experimental) | optional second command |
| `…\Script Commands\VisuSYS\visusys.ico` | 16/24/32/48 px icon | button and menu icon |
| `…\Script Commands\config.json` | VisuSYS entries are **added at the end** | CODESYS reads its Script Commands from here |
| `%APPDATA%\CODESYS\UserOptions-*\*.opt.tbar` | one button on the *Standard* toolbar of every CODESYS profile (optional) | the visible icon |
| `…\*.opt.tbar.visusys-backup` | a one-time copy made before the first toolbar change | lets you go back |
| `%LOCALAPPDATA%\VisuSYS\codesys-integration.json` | a record of what was written and patched | lets uninstall remove exactly that |

At run time the button writes to `%LOCALAPPDATA%\VisuSYS\exports\<project key>\`:
`symbols.json`, `visus.export` and `io-*.csv`. The "Import page" command reads
`%LOCALAPPDATA%\VisuSYS\outbox\*.export`. The *project key* is the lower-case SHA-1 of the
project path, after `/` is replaced by `\` and the path is lower-cased.

`config.json` and the Script Commands folder are per user, not per CODESYS version. All
installed CODESYS versions from SP19 on read the same file. Only versions **3.5.22.30 and
newer** are supported. `visusys_platform::codesys::discover_installations` lists the
installed IDEs (from `Program Files\CODESYS <version>`, with their profiles and ScriptEngine
plug-in versions) and marks the supported ones.

### Why VisuSYS only ever appends to `config.json`

CODESYS gives the *n*-th entry of `config.json` the fixed command `ExecuteScript1n`. Each of
these commands has a fixed GUID, and a toolbar button stores only that GUID. If an entry in
the middle were removed, every later entry would move to another GUID, and the buttons of
other tools would start running the wrong script. For that reason the installer follows four
rules:

* It finds its own entries by their `Path` (`VisuSYS\visusys_open.py`,
  `VisuSYS\visusys_import.py`). It never reorders entries. It copies other tools' entries
  byte for byte.
* It appends new entries, or reuses a slot that an earlier VisuSYS uninstall left as a
  placeholder.
* It refuses to install when `config.json` already has 16 entries (the CODESYS maximum), or
  when the file is not a JSON array. In both cases it changes nothing.
* It rewrites `config.json` through a temporary file and a rename.

---

## 2. The toolbar button

### Automatic (`--toolbar`)

The installer adds this item to the `Items` list of the toolbar named **Standard** in every
`%APPDATA%\CODESYS\UserOptions-*\*.opt.tbar`:

```xml
<Single Type="{d7c09fff-b12f-47d8-bd4f-3d60b8672b7f}" Method="IArchivable">
  <Single Name="CommandGuid" Type="System.Guid">…GUID of our ExecuteScript slot…</Single>
  <Single Name="InfoCache" Type="string">…</Single>
</Single>
```

The installer edits the file as text. The encoding, byte order mark, line endings and
indentation stay exactly as they were. The file is checked to re-encode to the same bytes
before it is touched. Running the installer again does not add a second button.

The installer patches toolbars **only while no `CODESYS.exe` runs**, because CODESYS
rewrites these files when it exits. If CODESYS is running, the installer skips the toolbar,
says so in its report, and you run it again later. A profile that has never been started has
no `UserOptions` folder yet: start that CODESYS once, close it, and run the installer again.

### Manual

In CODESYS, open **Tools > Customize > Toolbars**, select the *Standard* toolbar, then
choose **Add Command > ScriptEngine Commands > VisuSYS**. The report of
`visusys-cli codesys install` names the command slot (`ExecuteScript11` and so on).

---

## 3. One click: open the project and import all variables

When you click the button, `visusys_open.py` runs inside CODESYS. It only reads the project.
It never saves, builds or goes online. The script:

1. Takes `projects.primary`. If no project is open, or the project has never been saved,
   it shows a short message and stops.
2. Walks the whole project tree. For every object it records the GUID, parent, type GUID,
   *kind* (`pou_program`, `pou_fb`, `gvl`, `dut`, `visu`, `device`, …), name, tree path,
   owner (for methods, properties and actions), exclude-from-build flag and the **raw
   textual declaration**. Graphical POUs (CFC, FBD, LD, SFC) are included, because they
   also have a textual declaration.
3. Reads the library references of every Library Manager: name, placeholder, resolved
   version, namespace, `qualified_only` and whether it is a system library.
4. Exports the IO mappings of each top-level device (`export_io_mappings_as_csv`). This
   covers variables that the IO mapping creates.
5. Exports all visualizations natively in **one** `export_native` call, into a new file name
   (writing over an existing file would make CODESYS ask about overwriting). From that export
   it reads each page's size, start-page flag and interface. VisuSYS also uses
   `visus.export` as the source of element templates for the installed visualization
   profile.
6. Writes `symbols.json` with the frozen schema `visusys.symbols/1`. The file is UTF-8
   without a byte order mark, written to `.part` and then renamed.
7. Hands over to VisuSYS. If VisuSYS is running, the script sends one `open` message over the
   pipe (§5). Otherwise it starts `visusys.exe --project "<p>" --symbols "<json>" --ide-pid
   <pid>`. It looks for the exe in this order:
   1. the path written into the script by the installer;
   2. `%VISUSYS_EXE%`;
   3. `HKCU`, then `HKLM`, `Software\VisuSYS\InstallDir` (read only);
   4. `visusys.json` (`{"exe": "…"}`) next to the script.

   If none of these exists, the script shows an error that lists the places it tried.

The script contains no type resolution. VisuSYS parses the declarations itself, so the
script works the same on every CODESYS version. Two kinds of information are not in
`symbols.json`:

* the types of library function blocks (VisuSYS uses a library catalog for these);
* implicit variables that the compiler creates.

---

## 4. Import page from VisuSYS (experimental)

`visusys_import.py` takes each `%LOCALAPPDATA%\VisuSYS\outbox\*.export` and imports it into
the **active application** with `import_native`:

* A page whose name does not exist yet is imported as it is.
* If a page with the same name already exists, nothing is overwritten. CODESYS asks you to
  choose between:
  * **Import as `<name>_VisuSYS`**: the page gets a new object GUID. If that name is also
    taken, `_VisuSYS_2`, `_VisuSYS_3` and so on are used.
  * **Cancel this file**: the file stays in the outbox.
* Imported files move to `outbox\imported\`. The script lists what it imported. It never
  saves, builds or downloads.

---

## 5. Single instance and the IPC protocol

* **Pipe**: `\\.\pipe\visusys-<k>`, where `<k>` is the first 16 hex digits of the SHA-1 of
  the user's SID string (for example `S-1-5-21-…`). The pipe's DACL grants access to the
  current user only, and remote clients are rejected. The server uses overlapped I/O on
  plain threads, with no async runtime. Every request it receives goes through a channel to
  the app, followed by a wake-up callback (for example egui's `request_repaint`).
* **Mutex**: `Local\VisuSYS-<k>`. The first process owns it and serves the pipe. A second
  `visusys.exe` sends its command line through the pipe (`open` with the arguments, or
  `focus` when there are none) and exits.
* **Foreground**: the forwarding process calls `AllowSetForegroundWindow(<server pid>)`. The
  kernel reports that pid through `GetNamedPipeServerProcessId`. The CODESYS script calls
  `AllowSetForegroundWindow(ASFW_ANY)` instead. VisuSYS then calls
  `bring_window_to_foreground`. If Windows still refuses, the taskbar button flashes.

The protocol (v1) is one UTF-8 JSON object per line. A `\r` before the `\n` is ignored.

```text
→ {"v":1,"cmd":"open","project":"C:\\P\\Plant.project","symbols":"C:\\Users\\…\\symbols.json","ide_pid":4242}
← {"v":1,"ok":true,"pid":9876,"app":"visusys","version":"0.1.0"}
→ {"v":1,"cmd":"ping","id":7}
← {"v":1,"id":7,"ok":true,"pid":9876,"app":"visusys","version":"0.1.0"}
→ {"v":1,"cmd":"reboot"}
← {"v":1,"ok":false,"app":"visusys","error":{"code":"unknown_command","message":"…"}}
```

| Field | Meaning |
|---|---|
| `v` | Protocol major version. Missing means 1. Any other value is answered with `unsupported_version`. |
| `cmd` | `open`, `ping` or `focus`. |
| `id` | Optional. Copied unchanged into the reply. |
| `open` arguments | `project`, `symbols`, `ide_pid`, and optionally `argv` and `cwd` (sent when a second instance forwards its command line). |
| error codes | `bad_json`, `bad_request`, `unsupported_version`, `unknown_command`, `too_large` (lines over 1 MiB), `shutting_down` |

After an error reply the connection stays open. The server drops a client that sends nothing
for 5 seconds. The script waits at most 300 ms to connect and 1 s for the reply.

---

## 6. Clipboard (for contributors)

CODESYS copies visualization elements as **one** registered clipboard format named
`System.Byte[]`. It is a .NET `DataObject` envelope around the CODESYS archive. Writing only
this format with plain `EmptyClipboard` / `SetClipboardData` is enough for a native paste in
CODESYS, and an OLE `IDataObject` is not needed. `visusys_platform::clipboard` provides the
following. It handles the transport only; the payload codec is in `visusys-archive`.

* `write_codesys_payload(bytes, also_text)` and `read_codesys_payload()`.
* `write_items` writes several formats in one `EmptyClipboard`: registered raw formats,
  `CF_UNICODETEXT`, `PNG` and `CF_DIB`. This function is the single place where an OLE
  transport would be added if one is ever needed.
* `ClipboardWatcher` uses `AddClipboardFormatListener` on a message-only window and reports
  `{sequence, has_codesys_payload}`. Without a thread, you can poll `sequence_number()` and
  `has_codesys_payload()` instead.
* `dump(dir)` and `restore(dir)` use a `manifest.json` that lists the id, name, size, SHA-1
  and a hex preview of each format. They can read and write dumps of the research tool
  `cliptool.py`.

---

## 7. Uninstall

`visusys-cli codesys uninstall` calls `visusys_platform::codesys::uninstall`. Close CODESYS
first. It does the following:

1. Removes VisuSYS toolbar buttons from every `*.opt.tbar` by their GUID. It does **not**
   restore old backups blindly, because you may have changed your toolbars since. It deletes
   the `.visusys-backup` only if it is identical to the cleaned file. Otherwise it keeps the
   backup and tells you so.
2. In `config.json`, removes VisuSYS entries if they are at the end. Otherwise it replaces
   them with a small placeholder, **"VisuSYS (removed)"** (`VisuSYS.removed\removed.py`),
   so the entries after them keep their slot and their toolbar buttons. A later VisuSYS
   install reuses that slot. Placeholders at the end of the file are removed automatically.
3. Deletes the VisuSYS files and the state file. It deletes `config.json` only if VisuSYS
   created it and the file is now empty.

If CODESYS is running, the toolbar buttons stay. Until you close CODESYS and run uninstall
again, they run the harmless placeholder. The state file keeps a record that the uninstall is
unfinished, and `check` reports it.

`--dry-run` works for install and uninstall: it reports and writes nothing.
`visusys-cli codesys check` compares the disk with the state file and reports drift: a missing
or edited script, a moved slot, a missing `visusys.exe`, or a removed toolbar button. Every
report lists each item as written, up to date, patched, backed up, removed, placeholder,
skipped, note or problem, so the CLI and the GUI dialog show the same thing.

---

## 8. Troubleshooting

| Symptom | Cause / fix |
|---|---|
| No VisuSYS button | Either the toolbar was not patched (CODESYS was running, or the profile had never been started), or this CODESYS version is older than 3.5.22.30. Close CODESYS and run `visusys-cli codesys install --toolbar` again, or add the button manually (§2). |
| Install says "16 entries" | CODESYS allows at most 16 Script Commands. Remove an unused one in `config.json`, but only from the end, or other buttons shift. |
| Install says "not a JSON array" | Another tool damaged `config.json`. Fix it, or move it away, and install again. |
| "visusys.exe was not found" | VisuSYS moved after it was installed. Run `visusys-cli codesys install` again, or set `VISUSYS_EXE`. |
| VisuSYS opens but stays behind CODESYS | Windows refused the focus change. Click the flashing taskbar button. |
| Visualizations are missing in VisuSYS | Look at `diagnostics` in `symbols.json`. `export_native` errors are listed there. |
| A button of another tool runs the wrong script | Something removed a `config.json` entry from the middle. Restore the order, for example from the other tool's installer. VisuSYS itself never does this. |
| "VisuSYS (removed)" entry | This placeholder is left after an uninstall. Keep it: it holds the slot for the entries after it. |

---

## 9. For contributors

* Rust: run `cargo test -p visusys-platform`.
  * The installer tests work only on temporary folders built from hand-written, cleaned
    fixtures in `crates/visusys-platform/tests/fixtures/codesys/`. The goldens are in
    `expected/`. Regenerate them with `VISUSYS_BLESS=1`.
  * The clipboard tests use the real clipboard. They run one at a time and put the previous
    content back afterwards. Set `VISUSYS_SKIP_CLIPBOARD_TESTS=1` to skip them.
  * The IPC tests use unique pipe and mutex names.
* Scripts: run `python -m unittest discover -s integration/codesys/tests`.
  * The scripts are valid IronPython 2.7 and CPython 3. All their logic runs with a fake
    ScriptEngine object tree (`tests/fakes.py`).
  * A test rejects syntax that only exists in Python 3.
  * The header of each script lists the checks that still need a live IDE.
* Icons: `python assets/tools/make_icons.py` rebuilds `assets/visusys.ico` and
  `assets/visusys-command.ico`. These are provisional icons.

## Attribution

The Script Commands / toolbar mechanism and its installer logic were re-implemented in Rust
from **cds-text-sync** (© 2026 Arthur, MIT licence). This covers:

* the `config.json` merge rules;
* the table of the 16 `ExecuteScript1n` command GUIDs;
* the toolbar item format, including the `InfoCache` layout;
* the rule to patch toolbar files only while CODESYS is closed;
* the CODESYS object type-GUID table used for object kinds.

No code or data files of cds-text-sync are included. In particular, its scripting-API digest
(which comes from decompiled CODESYS binaries) is not used. CODESYS is a trademark of
CODESYS GmbH. VisuSYS is not affiliated with CODESYS GmbH.
