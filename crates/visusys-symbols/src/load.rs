//! Loaders producing a [`ProjectSource`]: `symbols.json` and cds-text-sync (CTS) folders.

use crate::source::*;
use crate::xmlscan::{XmlEvent, scan};
use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

/// Errors of the loaders.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// File system error.
    #[error("cannot read {path}: {source}")]
    Io {
        /// Path.
        path: String,
        /// Cause.
        source: std::io::Error,
    },
    /// Malformed JSON.
    #[error("symbols file is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// No `schema` field.
    #[error("not a VisuSYS symbols file: the 'schema' field is missing (expected '{SCHEMA_ID}')")]
    MissingSchema,
    /// A different schema or version.
    #[error("{0}")]
    UnsupportedSchema(String),
    /// Folder is not a CTS sync folder.
    #[error("{0} is not a cds-text-sync folder (no 'project-view' directory found)")]
    NotACtsFolder(String),
}

// ---------------------------------------------------------------------------
// symbols.json

/// Reads and validates a `symbols.json` file.
pub fn load_symbols_json(path: &Path) -> Result<ProjectSource, LoadError> {
    let text = std::fs::read_to_string(path).map_err(|e| LoadError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    parse_symbols_json(&text)
}

/// Parses and validates `symbols.json` text.
///
/// Unknown fields are ignored and every field except `schema` is optional. The schema
/// must be `visusys.symbols/1`; other versions are rejected with a message that says
/// which version was found.
pub fn parse_symbols_json(text: &str) -> Result<ProjectSource, LoadError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: serde_json::Value = serde_json::from_str(text)?;
    let schema = value
        .get("schema")
        .and_then(|s| s.as_str())
        .ok_or(LoadError::MissingSchema)?;
    check_schema(schema)?;
    Ok(serde_json::from_value(value)?)
}

fn check_schema(schema: &str) -> Result<(), LoadError> {
    if schema == SCHEMA_ID {
        return Ok(());
    }
    if let Some(ver) = schema.strip_prefix("visusys.symbols/") {
        let msg = match ver.parse::<u32>() {
            Ok(v) if v > 1 => format!(
                "symbols file uses schema version {v} ('{schema}'), but this VisuSYS build reads only \
                 version 1 ('{SCHEMA_ID}'); update VisuSYS"
            ),
            _ => format!("unsupported symbols schema version '{schema}' (expected '{SCHEMA_ID}')"),
        };
        return Err(LoadError::UnsupportedSchema(msg));
    }
    Err(LoadError::UnsupportedSchema(format!(
        "not a VisuSYS symbols file: schema is '{schema}', expected '{SCHEMA_ID}'"
    )))
}

/// Serialises a [`ProjectSource`] as pretty `symbols.json`.
pub fn to_symbols_json(src: &ProjectSource) -> String {
    serde_json::to_string_pretty(src).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// CTS folder

const TG_APPLICATION: &str = "639b491f-5557-464c-af91-1471bac9f549";

/// Kinds whose XML holds nothing the loader needs beyond the object header.
fn header_only(type_guid: &str) -> bool {
    matches!(
        type_guid,
        "9001d745-b9c5-4d77-90b7-b29c3f77a23b" // embedded file
            | "bb0b9044-714e-4614-ad3e-33cbdf34d16b" // image pool
            | "8e687a04-7ca7-42d3-be06-fcbda676c5ef" // hidden image pool
            | "2bef0454-1bd3-412a-ac2c-af0f31dbc40f" // text list
            | "63784cbb-9ba0-45e6-9d69-babf3f040511" // global text list
            | "a56744ff-693f-4597-95f9-0e1c529fffc2" // external file
            | "f7aa3620-8073-4c91-b6ec-86ed9eb60303" // trace
            | "085afe48-c5d8-4ea5-ab0d-b35701fa6009" // project info
            | "8753fe6f-4a22-4320-8103-e553c4fc8e04" // workspace
            | "0fdbf158-1ae0-47d9-9269-cd84be308e9d" // web visu
            | "4d3fdb8f-ab50-4c35-9d3a-d4bb9bb9a628" // visu manager
            | "98a2708a-9b18-4f31-82ed-a1465b24fa2d" // task
            | "ae1de277-a207-4a28-9efb-456c06bd52f3" // task config
    )
}

/// Information extracted from one CompactXml object file.
#[derive(Debug, Default, Clone)]
struct XmlObject {
    guid: String,
    parent_guid: String,
    type_guid: String,
    name: String,
    path: Vec<String>,
    declaration: Option<String>,
    lib_items: Vec<BTreeMap<String, String>>,
    io: Vec<IoHit>,
    file: PathBuf,
}

/// One mapped IO variable: (variable, creates_variable, IEC type, channel name, description).
type IoHit = (String, bool, Option<String>, Option<String>, Option<String>);

#[derive(Default)]
struct Frame {
    name: Option<String>,
    io_vars: Vec<(String, bool)>,
    type_text: Option<String>,
    visible: Option<String>,
    desc: Option<String>,
    lib_item: Option<BTreeMap<String, String>>,
}

fn scan_object(xml: &str) -> Result<XmlObject, String> {
    let mut o = XmlObject::default();
    let mut stack: Vec<Frame> = Vec::new();
    let mut blob: Option<String> = None;
    let mut in_blob = false;
    let mut header_done = false;
    let mut skip_body = false;
    let res = scan(xml, |ev| {
        match ev {
            XmlEvent::Start { name, .. } => {
                let name = name.map(|n| n.into_owned());
                in_blob = false;
                let depth = stack.len();
                if name.as_deref() == Some("TextBlobForSerialisation")
                    && blob.is_none()
                    && stack.last().and_then(|f| f.name.as_deref()) == Some("TextDocument")
                    && !stack
                        .iter()
                        .any(|f| f.name.as_deref() == Some("Implementation"))
                {
                    in_blob = true;
                    blob = Some(String::new());
                }
                let mut fr = Frame {
                    name,
                    ..Default::default()
                };
                // library manager item: root/Object/List Items/Single
                if depth == 3
                    && stack[1].name.as_deref() == Some("Object")
                    && stack[2].name.as_deref() == Some("Items")
                {
                    fr.lib_item = Some(BTreeMap::new());
                }
                stack.push(fr);
            }
            XmlEvent::End => {
                in_blob = false;
                let Some(fr) = stack.pop() else {
                    return ControlFlow::Continue(());
                };
                if fr.name.as_deref() == Some("MetaObject") && stack.len() == 1 {
                    header_done = true;
                    if header_only(&o.type_guid) {
                        skip_body = true;
                    }
                }
                if let Some(item) = fr.lib_item {
                    o.lib_items.push(item);
                }
                if fr.name.as_deref() == Some("IoMapping") {
                    if let Some(p) = stack.last_mut() {
                        p.io_vars.extend(fr.io_vars);
                    }
                } else if !fr.io_vars.is_empty() {
                    // the channel element that contained the IoMapping: emit with its type
                    for (v, create) in fr.io_vars {
                        o.io.push((
                            v,
                            create,
                            fr.type_text.clone(),
                            fr.visible.clone(),
                            fr.desc.clone(),
                        ));
                    }
                }
            }
            XmlEvent::Text(t) => {
                if in_blob {
                    if let Some(b) = blob.as_mut() {
                        b.push_str(&t);
                    }
                    return ControlFlow::Continue(());
                }
                let depth = stack.len();
                let cur = stack.last().and_then(|f| f.name.clone());
                let parent = if depth >= 2 {
                    stack[depth - 2].name.clone()
                } else {
                    None
                };
                // header
                if !header_done && depth == 3 && parent.as_deref() == Some("MetaObject") {
                    let v = t.trim().to_string();
                    match cur.as_deref() {
                        Some("Guid") => o.guid = v.to_ascii_lowercase(),
                        Some("ParentGuid") => o.parent_guid = v.to_ascii_lowercase(),
                        Some("Name") => o.name = t.into_owned(),
                        Some("TypeGuid") => {
                            o.type_guid = v
                                .trim_matches(|c| c == '{' || c == '}')
                                .to_ascii_lowercase()
                        }
                        _ => {}
                    }
                    return ControlFlow::Continue(());
                }
                // tree path: root/Array Path/Single
                if depth == 3 && parent.as_deref() == Some("Path") {
                    o.path.push(t.into_owned());
                    return ControlFlow::Continue(());
                }
                // library item field
                if depth >= 5
                    && let Some(item) = stack[depth - 2].lib_item.as_mut()
                    && let Some(k) = cur.clone()
                {
                    item.insert(k, t.into_owned());
                    return ControlFlow::Continue(());
                }
                // IO mapping variable: IoMapping/Mappings/List2 Mappings/Single/Single Variable
                if cur.as_deref() == Some("Variable") && depth >= 4 {
                    let in_mapping = stack[..depth - 1]
                        .iter()
                        .rev()
                        .take(4)
                        .any(|f| f.name.as_deref() == Some("IoMapping"));
                    if in_mapping
                        && let Some(io_idx) = stack
                            .iter()
                            .rposition(|f| f.name.as_deref() == Some("IoMapping"))
                    {
                        // CreateVariable is a sibling written before Variable
                        let create = stack[depth - 2]
                            .type_text
                            .as_deref()
                            .map(|s| s.eq_ignore_ascii_case("true"))
                            .unwrap_or(true);
                        stack[io_idx].io_vars.push((t.trim().to_string(), create));
                        return ControlFlow::Continue(());
                    }
                }
                if cur.as_deref() == Some("CreateVariable") && depth >= 2 {
                    // stash on the mapping frame
                    stack[depth - 2].type_text = Some(t.trim().to_string());
                    return ControlFlow::Continue(());
                }
                if cur.as_deref() == Some("Type") && depth >= 2 {
                    stack[depth - 2].type_text = Some(t.trim().to_string());
                    return ControlFlow::Continue(());
                }
                if cur.as_deref() == Some("Default") && depth >= 3 {
                    match parent.as_deref() {
                        Some("VisibleName") => {
                            stack[depth - 3].visible = Some(t.trim().to_string())
                        }
                        Some("Description") => stack[depth - 3].desc = Some(t.trim().to_string()),
                        _ => {}
                    }
                }
            }
        }
        if skip_body {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    if let Err(e) = res {
        // keep what was read; report the error only if nothing useful was found
        if o.guid.is_empty() {
            return Err(format!("XML error at byte {}: {}", e.offset, e.message));
        }
    }
    o.declaration = blob;
    Ok(o)
}

fn read_text_lossy(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let s = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            // CTS writes UTF-8; fall back to Windows-1252-ish decoding for stray bytes
            e.into_bytes().iter().map(|b| *b as char).collect()
        }
    };
    Ok(s.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(s))
}

fn collect_xml(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == ".dump" || n == ".git") {
                continue;
            }
            collect_xml(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
            out.push(p);
        }
    }
}

/// First keyword of a declaration (skipping comments and pragmas), upper-case.
fn first_keyword(decl: &str) -> String {
    let l = crate::lexer::lex(decl);
    l.tokens
        .iter()
        .find(|t| t.kind == crate::lexer::TokenKind::Ident)
        .map(|t| t.text(decl).to_ascii_uppercase())
        .unwrap_or_default()
}

/// Loads a cds-text-sync sync folder (the folder containing `project-view/`, or
/// `project-view/` itself).
///
/// Reads ST declarations from `.st` files, falls back to `TextBlobForSerialisation` inside
/// the CompactXml of graphical POUs, visu interfaces from visualization XML, library
/// references from Library Manager XML and IO-created variables from device XML.
/// Unreadable files are reported in [`ProjectSource::diagnostics`], never fatal.
pub fn load_cts_folder(path: &Path) -> Result<ProjectSource, LoadError> {
    let pv = if path.file_name().is_some_and(|n| n == "project-view") {
        path.to_path_buf()
    } else if path.join("project-view").is_dir() {
        path.join("project-view")
    } else {
        return Err(LoadError::NotACtsFolder(path.display().to_string()));
    };
    let project_name = pv
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut files = Vec::new();
    collect_xml(&pv, &mut files);

    let mut src = ProjectSource {
        schema: SCHEMA_ID.into(),
        generator: Some(Generator {
            name: "visusys-symbols/cts-loader".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }),
        project: ProjectInfo {
            path: Some(pv.display().to_string()),
            name: project_name,
            dirty: false,
        },
        ..Default::default()
    };

    let mut objects: Vec<XmlObject> = Vec::new();
    for f in &files {
        let text = match read_text_lossy(f) {
            Ok(t) => t,
            Err(e) => {
                src.diagnostics.push(SourceDiagnostic {
                    guid: None,
                    message: format!("{}: {e}", f.display()),
                });
                continue;
            }
        };
        match scan_object(&text) {
            Ok(mut o) => {
                if o.guid.is_empty() {
                    continue;
                }
                o.file = f.clone();
                objects.push(o);
            }
            Err(e) => src.diagnostics.push(SourceDiagnostic {
                guid: None,
                message: format!("{}: {e}", f.display()),
            }),
        }
    }

    // .st sibling overrides the XML text blob
    let mut excluded: HashMap<String, bool> = HashMap::new();
    for o in &mut objects {
        let st = o.file.with_extension("st");
        if o.file.file_name().is_some_and(|n| n != ".cds-object.xml") && st.is_file() {
            match read_text_lossy(&st) {
                Ok(t) => {
                    let first = t.lines().next().unwrap_or("");
                    if first.contains("cds-text-sync:") && first.contains("ExcludeFromBuild") {
                        excluded.insert(o.guid.clone(), true);
                    }
                    o.declaration = Some(t);
                }
                Err(e) => src.diagnostics.push(SourceDiagnostic {
                    guid: Some(o.guid.clone()),
                    message: format!("{}: {e}", st.display()),
                }),
            }
        }
    }

    let by_guid: HashMap<String, usize> = objects
        .iter()
        .enumerate()
        .map(|(i, o)| (o.guid.clone(), i))
        .collect();
    // application of every object (walk the parent chain)
    let mut app_of: Vec<Option<usize>> = vec![None; objects.len()];
    for (i, slot) in app_of.iter_mut().enumerate() {
        let mut cur = Some(i);
        let mut steps = 0;
        while let Some(c) = cur {
            if objects[c].type_guid == TG_APPLICATION {
                *slot = Some(c);
                break;
            }
            steps += 1;
            if steps > 256 {
                break;
            }
            cur = by_guid.get(&objects[c].parent_guid).copied();
        }
    }
    let app_indices: Vec<usize> = (0..objects.len())
        .filter(|i| objects[*i].type_guid == TG_APPLICATION)
        .collect();
    let mut apps: Vec<ApplicationSource> = app_indices
        .iter()
        .enumerate()
        .map(|(k, i)| {
            let o = &objects[*i];
            let mut tp = o.path.clone();
            tp.push(o.name.clone());
            ApplicationSource {
                guid: o.guid.clone(),
                name: o.name.clone(),
                tree_path: tp,
                active: k == 0,
                ..Default::default()
            }
        })
        .collect();
    let app_slot = |obj_app: Option<usize>| -> Option<usize> {
        obj_app.and_then(|a| app_indices.iter().position(|x| *x == a))
    };

    for (i, o) in objects.iter().enumerate() {
        let kind_raw = ObjectKind::from_type_guid(&o.type_guid);
        let slot = app_slot(app_of[i]);
        let mut tree_path = o.path.clone();
        tree_path.push(o.name.clone());
        // libraries
        if kind_raw == ObjectKind::Libman {
            let refs: Vec<LibraryRef> = o
                .lib_items
                .iter()
                .filter_map(|it| {
                    let ns = it.get("Namespace").cloned();
                    let placeholder = it.get("PlaceholderName").cloned().filter(|s| !s.is_empty());
                    let name = it.get("Name").cloned().filter(|s| !s.is_empty());
                    let default = it
                        .get("DefaultResolution")
                        .cloned()
                        .filter(|s| !s.is_empty());
                    if ns.is_none() && placeholder.is_none() && name.is_none() {
                        return None;
                    }
                    let display = name
                        .clone()
                        .or(default.clone())
                        .or_else(|| placeholder.clone())
                        .unwrap_or_default();
                    Some(LibraryRef {
                        display,
                        placeholder,
                        resolved: name.or(default),
                        namespace: ns,
                        qualified_only: it
                            .get("QualifiedOnly")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true")),
                        system: it
                            .get("SystemLibrary")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true")),
                    })
                })
                .collect();
            match slot {
                Some(s) => apps[s].libraries.extend(refs),
                None => src.project_pool.libraries.extend(refs),
            }
            continue;
        }
        // IO mappings (devices)
        if !o.io.is_empty() {
            let target = apps
                .iter()
                .position(|a| a.tree_path.first() == tree_path.first())
                .or(if apps.is_empty() { None } else { Some(0) });
            if let Some(t) = target {
                for (var, create, ty, visible, desc) in &o.io {
                    apps[t].io.push(IoEntry {
                        device_path: tree_path.clone(),
                        parameter: visible.clone(),
                        variable: var.clone(),
                        creates_variable: *create,
                        iec_address: None,
                        iec_type: ty.clone(),
                        description: desc.clone(),
                    });
                }
            }
        }
        if kind_raw == ObjectKind::Visu {
            let v = VisuSource {
                guid: o.guid.clone(),
                name: o.name.clone(),
                size: None,
                is_start: false,
                interface: o.declaration.clone(),
                native_export: Some(o.file.display().to_string()),
            };
            match slot {
                Some(s) => apps[s].visus.push(v),
                None => {
                    if let Some(a) = apps.first_mut() {
                        a.visus.push(v)
                    }
                }
            }
            continue;
        }
        let Some(decl) = o.declaration.clone() else {
            continue;
        };
        if !kind_raw.has_declaration()
            || kind_raw == ObjectKind::Other && !is_text_type(&o.type_guid)
        {
            continue;
        }
        let kind = if kind_raw == ObjectKind::PouProgram {
            match first_keyword(&decl).as_str() {
                "FUNCTION_BLOCK" => ObjectKind::PouFb,
                "FUNCTION" => ObjectKind::PouFunction,
                _ => ObjectKind::PouProgram,
            }
        } else if kind_raw == ObjectKind::Property
            && by_guid
                .get(&o.parent_guid)
                .is_some_and(|p| objects[*p].type_guid == "6654496c-404d-479a-aad2-8551054e5f1e")
        {
            ObjectKind::ItfProperty
        } else {
            kind_raw
        };
        let owner = by_guid.get(&o.parent_guid).and_then(|p| {
            let po = &objects[*p];
            matches!(
                ObjectKind::from_type_guid(&po.type_guid),
                ObjectKind::PouProgram | ObjectKind::Itf | ObjectKind::Property
            )
            .then(|| po.name.clone())
        });
        let obj = ObjectSource {
            guid: o.guid.clone(),
            parent_guid: Some(o.parent_guid.clone()),
            type_guid: Some(o.type_guid.clone()),
            kind,
            name: o.name.clone(),
            tree_path,
            owner,
            language: None,
            excluded_from_build: excluded.get(&o.guid).copied().unwrap_or(false),
            decl_sha1: Some(decl_sha1(&decl)),
            declaration: Some(decl),
        };
        match slot {
            Some(s) => apps[s].objects.push(obj),
            None => src.project_pool.objects.push(obj),
        }
    }
    src.applications = apps;
    Ok(src)
}

fn is_text_type(type_guid: &str) -> bool {
    // text-bearing kinds not covered by ObjectKind (check functions, ...)
    matches!(type_guid, "c3fc9989-e24b-4002-a2c7-827a0a2595f4")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_checks() {
        assert!(matches!(
            parse_symbols_json("{}").unwrap_err(),
            LoadError::MissingSchema
        ));
        let e = parse_symbols_json(r#"{"schema":"visusys.symbols/2"}"#).unwrap_err();
        assert!(e.to_string().contains("version 2"), "{e}");
        let e = parse_symbols_json(r#"{"schema":"something/1"}"#).unwrap_err();
        assert!(e.to_string().contains("not a VisuSYS symbols file"), "{e}");
        assert!(parse_symbols_json("not json").is_err());
        let ok = parse_symbols_json(
            "\u{feff}{\"schema\":\"visusys.symbols/1\",\"extra\":1,\"applications\":null}",
        )
        .unwrap();
        assert!(ok.applications.is_empty());
    }

    #[test]
    fn scan_object_extracts_header_blob_and_path() {
        let xml = r#"<?xml version='1.0' encoding='utf-8'?>
<Single Type="{6198ad31-4b98-445c-927f-3258a0e82fe3}" Method="IArchivable">
  <Single Name="MetaObject" Type="{m}" Method="IArchivable">
    <Single Name="Guid" Type="System.Guid">AAAA</Single>
    <Single Name="ParentGuid" Type="System.Guid">bbbb</Single>
    <Single Name="Name" Type="string">PLC_PRG</Single>
    <Single Name="TypeGuid" Type="System.Guid">6f9dac99-8de1-4efc-8465-68ac443b7d08</Single>
  </Single>
  <Single Name="Object" Type="{o}" Method="IArchivable">
    <Single Name="Implementation" Type="{i}" Method="IArchivable">
      <Single Name="TextDocument" Type="{t}"><Single Name="TextBlobForSerialisation" Type="string">x := 1;</Single></Single>
    </Single>
    <Single Name="Interface" Type="{i}" Method="IArchivable">
      <Single Name="TextDocument" Type="{t}" Method="IArchivable">
        <Single Name="TextBlobForSerialisation" Type="string">PROGRAM PLC_PRG
VAR
  a : INT; // &lt;doc&gt;
END_VAR
</Single>
      </Single>
    </Single>
  </Single>
  <Array Name="Path" Type="string">
    <Single Type="string">PLC</Single>
    <Single Type="string">Application</Single>
  </Array>
</Single>"#;
        let o = scan_object(xml).unwrap();
        assert_eq!(o.guid, "aaaa");
        assert_eq!(o.name, "PLC_PRG");
        assert_eq!(o.path, vec!["PLC", "Application"]);
        let d = o.declaration.unwrap();
        assert!(d.starts_with("PROGRAM PLC_PRG"), "{d}");
        assert!(d.contains("// <doc>"));
    }
}
