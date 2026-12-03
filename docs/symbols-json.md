# `symbols.json` — schema `visusys.symbols/1`

`symbols.json` is how the VisuSYS CODESYS script ("Open in VisuSYS") hands a project's
declarations to the VisuSYS editor. The script only collects and serialises. It does
not parse ST. The Rust crate `visusys-symbols` does all parsing and type resolution
(`load_symbols_json` → `SymbolModel::build`). The same structure is produced in memory
by the cds-text-sync folder loader (`load_cts_folder`), and `to_symbols_json` writes it.

This document is the canonical specification. It was written from the design in
research note 02, §6.4. The schema is **frozen**: version 1 only ever gains optional
fields (see [Deviations](#deviations-from-the-research-draft)).

## General rules

| Rule | Detail |
|---|---|
| Encoding | UTF-8 JSON. A leading BOM is accepted. |
| Schema check | `schema` must be exactly `"visusys.symbols/1"`. A missing `schema` is rejected as "not a VisuSYS symbols file". `visusys.symbols/N` with N > 1 is rejected with a message that names the version found. |
| Unknown fields | Ignored at every level, so producers may add fields. |
| Optional fields | Every field except `schema` may be missing or `null`. Missing strings, lists and booleans default to empty or `false`. |
| GUIDs | Strings. Lower-case without braces is recommended; consumers compare them case-insensitively. |
| Paths | `tree_path` arrays hold the names shown in the IDE tree. These are UI-language dependent (`Plc Logic` vs `SPS-Logik`). |
| Text | Declarations are the raw ST text as the IDE shows it, with `\n` line ends. Implementations are **not** included. |

## Root object

| Field | Type | Meaning |
|---|---|---|
| `schema` | string, **required** | `"visusys.symbols/1"` |
| `generator` | object | `{ "name": string, "version": string }`, the producer (`visusys-codesys` for the script, `visusys-symbols/cts-loader` for the CTS loader). |
| `generated_utc` | string | ISO 8601 UTC time stamp, e.g. `2026-12-02T10:15:00Z`. |
| `ide` | object | The producing IDE, see below. |
| `project` | object | The project file, see below. |
| `applications` | array | One entry per PLC application (device tree). |
| `project_pool` | object | Objects of the **POUs** view. These are project-level and visible in every application. |
| `diagnostics` | array | Problems the producer ran into, `{ "guid": string?, "message": string }`. |

### `ide`

| Field | Type | Meaning |
|---|---|---|
| `exe` | string | Full path of `CODESYS.exe`. |
| `version` | string | IDE version, e.g. `3.5.22.30`. |
| `pid` | integer | Process id, used for IPC and focus hand-back. |
| `ui_language` | string | UI culture, e.g. `de-DE`. This explains localised tree names. |

### `project`

| Field | Type | Meaning |
|---|---|---|
| `path` | string | Full path of the `.project` file. The CTS loader puts the `project-view` folder here. |
| `name` | string | Project name. |
| `dirty` | bool | The IDE has unsaved changes, so the declarations may be newer than the file on disk. |

## `applications[]`

| Field | Type | Meaning |
|---|---|---|
| `guid` | string | Application object GUID. |
| `name` | string | Application name. It may be used as an optional leading qualifier in bindings (`Application.PLC_PRG.x`). |
| `tree_path` | string[] | Device-tree path **including** the application name, e.g. `["PFC200","Plc Logic","Application"]`. |
| `active` | bool | The IDE's active application. If none is marked, consumers use the first one. |
| `libraries` | array | References in the application's Library Manager. |
| `objects` | array | Text-bearing objects: POUs, methods, properties, GVLs, DUTs and so on. |
| `visus` | array | Visualizations of the application. |
| `io` | array | IO channel mappings. |
| `tasks` | array | Task configuration. Informational. |

### `libraries[]`

| Field | Type | Meaning |
|---|---|---|
| `display` | string | As shown in the Library Manager, e.g. `Standard, * (System)`. |
| `placeholder` | string? | Placeholder name, if the library is referenced through one. |
| `resolved` | string? | Effective resolution, e.g. `Standard, 3.5.17.0 (System)`. |
| `namespace` | string? | Namespace used to qualify the library's symbols. It defaults to the placeholder, then to the title. |
| `qualified_only` | bool | Symbols must be written `Namespace.Symbol`. |
| `system` | bool | System library. |

The **title** of a library is the part before the first `,` of `resolved`, else of
`display`, else the placeholder. Catalogue entries are matched by title, placeholder
or namespace.

### `objects[]`

| Field | Type | Meaning |
|---|---|---|
| `guid` | string | Object GUID. |
| `parent_guid` | string? | Parent object. For methods, properties, actions and transitions this is the owning POU. For property accessors it is the property. |
| `type_guid` | string? | CODESYS object type GUID. |
| `kind` | string | See the kind table below. Unknown values are read as `other`, and the consumer then derives the kind from `type_guid`. |
| `name` | string | Object name. |
| `tree_path` | string[] | Tree path **including** the object name. |
| `owner` | string? | Name of the owning POU (or property, for accessors). Used when `parent_guid` cannot be resolved. |
| `language` | string? | Implementation language (`ST`, `CFC`, `FBD`, `LD`, `SFC`, …). |
| `excluded_from_build` | bool | Excluded objects are skipped by default. |
| `declaration` | string? | The declaration part only, exactly as in the IDE's declaration editor, including pragmas and comments. `null` for objects without a textual declaration. |
| `decl_sha1` | string? | Lower-case hex SHA-1 of the UTF-8 bytes of `declaration`. Consumers treat it as an opaque cache key and compute it themselves when it is missing. A changed value makes the consumer re-parse that object; an unchanged value lets it reuse the previous parse. |

`kind` values, derived from `type_guid`; the POU subkind comes from the first keyword of the
declaration:

| `kind` | Object | Type GUID |
|---|---|---|
| `pou_program` | `PROGRAM` | `6f9dac99-8de1-4efc-8465-68ac443b7d08` |
| `pou_fb` | `FUNCTION_BLOCK` | same |
| `pou_function` | `FUNCTION` | same |
| `method` | method (also abstract) | `f8a58466-…`, `62ebfd1c-…` |
| `property` | property | `5a3b8626-d3e9-4f37-98b5-66420063d91e` |
| `accessor` | property `Get`/`Set` | `792f2eb6-…`, `28747452-…` |
| `action` | action | `8ac092e5-3128-4e26-9e7e-11016c6684f2` |
| `transition` | SFC transition | `a10c6218-cb94-436f-91c6-e1652575253d` |
| `itf` | `INTERFACE` | `6654496c-404d-479a-aad2-8551054e5f1e` |
| `itf_method` | interface method | `f89f7675-27f1-46b3-8abb-b7da8e774ffd` |
| `itf_property` | interface property | property GUID below an interface |
| `gvl` | GVL | `ffbfa93a-b94d-45fc-a329-229860183b1d` |
| `persistent_gvl` | persistent variables | `261bd6e6-249c-4232-bb6f-84c2fbeef430` |
| `task_local_gvl` | task-local GVL | `c2cda7a9-0ba4-4146-b563-22a42fa0eb72` |
| `nvl` | network variable list | `722bc402-e00b-490a-8138-0a7d01b3426e` |
| `dut` | DUT (struct, union, enum, alias) | `2db5746d-d284-4425-9f7f-2663a34b0ebc` |
| `visu` | visualization | `f18bec89-9fef-401d-9953-2f11739a6808` |
| `folder`, `device`, `task`, `libman`, `text_list`, `image_pool`, `other` | everything else | |

Objects of kinds without declarations, such as `folder` or `device`, may be listed
but are ignored. Visualizations belong in `visus`, not in `objects`.

Declaration conventions the parser expects:

- **POUs** start with their header (`PROGRAM`, `FUNCTION_BLOCK … EXTENDS … IMPLEMENTS …`,
  `FUNCTION F : T`, `INTERFACE`).
- **Methods, properties and actions** are separate objects whose declarations start with
  `METHOD`, `PROPERTY` or `ACTION`.
- **Accessors** usually hold only `VAR … END_VAR`. The owner and Get/Set are taken from
  `name` and `parent_guid`.
- **Persistent lists** declare instance paths (`PLC_PRG.x : INT;`). These are not new
  symbols.

### `visus[]`

| Field | Type | Meaning |
|---|---|---|
| `guid` | string | Visu GUID. |
| `name` | string | Visu name. Its interface variables are in scope when this visu is edited. |
| `size` | [number, number]? | `[width, height]` in pixels. |
| `is_start` | bool | Start visualization. |
| `interface` | string? | Interface declaration text (`VAR_INPUT … END_VAR VAR_IN_OUT … END_VAR`), from the visu's `TextDocument`. |
| `native_export` | string? | File name (relative to `symbols.json`) of a native `.export` that contains this visu. The CTS loader writes the source XML path here. |

### `io[]`

| Field | Type | Meaning |
|---|---|---|
| `device_path` | string[] | Device-tree path of the IO module. |
| `parameter` | string? | Channel or parameter name, e.g. `_IN@1`. |
| `variable` | string | Mapped variable: a new name, or the path of an existing variable. |
| `creates_variable` | bool | `true`: the mapping creates a new global variable `variable`, reachable unqualified and as `IoConfig_Globals_Mapping.variable`. `false`: it maps onto an existing variable, so no new symbol. |
| `iec_address` | string? | IEC address, e.g. `%IX2.0`. |
| `iec_type` | string? | IEC type of the channel, e.g. `BOOL`, `WORD`. If missing, the variable is typed opaque. |
| `description` | string? | Channel description (shown as documentation). |

### `tasks[]`

| Field | Type | Meaning |
|---|---|---|
| `name` | string | Task name. |
| `interval` | string? | Interval literal, e.g. `t#10ms`. |
| `pous` | string[] | Called programs. |

### `project_pool`

| Field | Type | Meaning |
|---|---|---|
| `objects` | array | Same structure as `applications[].objects`. These objects are visible in every application. |
| `libraries` | array | *Optional extension*, see Deviations. References of the project-level Library Manager, which apply to every application. |

## Example

```json
{
  "schema": "visusys.symbols/1",
  "generator": { "name": "visusys-codesys", "version": "0.1.0" },
  "generated_utc": "2026-12-02T10:15:00Z",
  "ide": { "exe": "C:\\Program Files\\CODESYS 3.5.22.30\\CODESYS\\Common\\CODESYS.exe",
           "version": "3.5.22.30", "pid": 12345, "ui_language": "de-DE" },
  "project": { "path": "C:\\V4\\Neubau.project", "name": "Neubau", "dirty": true },
  "applications": [{
    "guid": "3f0c…", "name": "Application", "tree_path": ["PFC200", "Plc Logic", "Application"],
    "active": true,
    "libraries": [{
      "display": "Standard, * (System)", "placeholder": "Standard",
      "resolved": "Standard, 3.5.17.0 (System)", "namespace": "Standard",
      "qualified_only": false, "system": true }],
    "objects": [{
      "guid": "a1b2…", "parent_guid": "3f0c…", "type_guid": "ffbfa93a-b94d-45fc-a329-229860183b1d",
      "kind": "gvl",
      "name": "GVL_Visu", "tree_path": ["PFC200","Plc Logic","Application","HMI","GVL_Visu"],
      "owner": null, "language": "ST", "excluded_from_build": false,
      "declaration": "{attribute 'qualified_only'}\nVAR_GLOBAL\n  visu_rSoll : REAL;\nEND_VAR",
      "decl_sha1": "…40 hex digits…"
    }],
    "visus": [{ "guid": "…", "name": "Start", "size": [1024, 600], "is_start": true,
                "interface": "VAR_IN_OUT\nEND_VAR", "native_export": "visus.export" }],
    "io": [{ "device_path": ["PFC200","Kbus","_8A2"], "parameter": "_IN@1",
             "variable": "xUeberspannungsschutz", "creates_variable": true,
             "iec_address": "%IX2.0", "iec_type": "BOOL", "description": "…" }],
    "tasks": [{ "name": "MainTask", "interval": "t#10ms", "pous": ["PLC_PRG"] }]
  }],
  "project_pool": { "objects": [] },
  "diagnostics": [{ "guid": "…", "message": "textual_declaration raised: …" }]
}
```

## Producer checklist (CODESYS script)

1. Write the file atomically: write `symbols.json.part`, then rename it.
2. Leave out implementation text. For graphical POUs, take the declaration from their
   textual declaration.
3. Fill `decl_sha1` if hashing is cheap. Otherwise leave it out; the consumer computes it.
4. Report every failing getter in `diagnostics` instead of aborting.
5. Put objects of the POUs view into `project_pool.objects`, not into an application.

## Deviations from the research draft

The schema keeps every field of research note 02 §6.4 unchanged. One **optional**
field was added:

| Field | Why |
|---|---|
| `project_pool.libraries` | Projects have a project-level Library Manager in the POUs view as well as the per-application one. 88 of the 96 WAGO samples in the local corpus have both. Types declared in pool objects can use libraries that only the project-level manager references. Without this field a producer must merge those references into every application, which loses where they came from. Consumers merge `project_pool.libraries` into every application; application references win on namespace conflicts. |

Clarifications made while implementing. These are not schema changes:

- `tree_path` of objects and applications **includes** the object's own name, as in the
  research example.
- `decl_sha1` is the SHA-1 of the UTF-8 bytes of `declaration`, as written.
- An unknown `kind` string is not an error. It is read as `other`, and the consumer uses
  `type_guid`.
