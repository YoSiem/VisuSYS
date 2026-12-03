//! Opening, saving, exporting and recovering projects.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use visusys_model::native::ExportOptions;
use visusys_model::{Document, PageId};
use visusys_schema::Schema;

use crate::project::Project;
use crate::settings::write_atomic;

/// What kind of file a path is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// `.visusys` project.
    Project,
    /// CODESYS native export / project-view XML / PLCopenXML.
    Native,
}

/// Classifies a path by extension (unknown extensions are sniffed).
pub fn kind_of(path: &Path, bytes: &[u8]) -> FileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "visusys" | "json" => FileKind::Project,
        "export" | "xml" => FileKind::Native,
        _ => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]);
            if head.trim_start().starts_with('{') {
                FileKind::Project
            } else {
                FileKind::Native
            }
        }
    }
}

/// Opens a project file or a CODESYS export.
pub fn open(path: &Path, schema: Arc<Schema>) -> Result<Project, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    match kind_of(path, &bytes) {
        FileKind::Project => {
            let text = String::from_utf8(bytes)
                .map_err(|_| format!("{} is not a UTF-8 project file.", path.display()))?;
            let doc = Document::from_project_json(&text, schema)
                .map_err(|e| format!("{} is not a valid VisuSYS project: {e}", path.display()))?;
            let mut p = Project::new(doc, "Untitled");
            p.path = Some(path.to_path_buf());
            p.active = p.doc.pages().first().map(visusys_model::Page::id);
            Ok(p)
        }
        FileKind::Native => {
            let doc = Document::from_native(&bytes, schema).map_err(|e| {
                format!(
                    "{} could not be imported as a CODESYS export: {e}",
                    path.display()
                )
            })?;
            if doc.pages().is_empty() {
                return Err(format!(
                    "{} contains no visualization. Export a visualization object from CODESYS \
                     (Project > Export) and open that file.",
                    path.display()
                ));
            }
            let mut p = Project::new(doc, "Untitled");
            p.imported_from = Some(path.to_path_buf());
            p.active = p.doc.pages().first().map(visusys_model::Page::id);
            Ok(p)
        }
    }
}

/// Saves the project as `.visusys` JSON (atomic write).
pub fn save(project: &mut Project, path: &Path) -> Result<(), String> {
    let json = project
        .doc
        .to_project_json()
        .map_err(|e| format!("The project could not be serialised: {e}"))?;
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    }
    write_atomic(path, json.as_bytes())
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    project.path = Some(path.to_path_buf());
    project.mark_saved();
    Ok(())
}

/// Writes the pages as a native `.export` that CODESYS imports as new objects.
pub fn export(doc: &Document, pages: &[PageId], path: &Path) -> Result<usize, String> {
    let bytes = doc
        .export_pages_as_new(pages, &ExportOptions::default())
        .map_err(|e| format!("Export failed: {e}"))?;
    write_atomic(path, &bytes).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(bytes.len())
}

/// `%LOCALAPPDATA%\VisuSYS\outbox` (read by the CODESYS "Import page from
/// VisuSYS" command).
pub fn outbox_dir() -> Option<PathBuf> {
    visusys_platform::paths::VisusysDirs::from_env()
        .ok()
        .map(|d| d.outbox())
}

/// The `visus.export` written by the CODESYS toolbar button for `project`
/// (a `.project` path), if it exists.
pub fn codesys_handover_export(project: &str) -> Option<PathBuf> {
    let dirs = visusys_platform::paths::VisusysDirs::from_env().ok()?;
    let p = dirs
        .export_dir_for_project(project)
        .join(visusys_platform::paths::VISUS_EXPORT_FILE);
    p.exists().then_some(p)
}

// ------------------------------------------------------------ recovery

/// Writes a recovery snapshot; returns its path.
pub fn write_recovery(dir: &Path, session: &str, project: &Project) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json = project.doc.to_project_json().map_err(|e| e.to_string())?;
    let path = dir.join(format!("{session}.visusys"));
    write_atomic(&path, json.as_bytes()).map_err(|e| e.to_string())?;
    let meta = serde_json::json!({
        "name": project.name(),
        "path": project.path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "imported_from": project.imported_from.as_ref().map(|p| p.to_string_lossy().to_string()),
    });
    let _ = write_atomic(
        &dir.join(format!("{session}.json")),
        meta.to_string().as_bytes(),
    );
    Ok(path)
}

/// Recovery snapshots left by earlier sessions (newest first).
pub fn list_recovery(dir: &Path, current_session: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "visusys"))
        .filter(|p| p.file_stem().is_none_or(|s| s != current_session))
        .map(|p| {
            let t = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (t, p)
        })
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.0));
    v.into_iter().map(|x| x.1).collect()
}

/// Removes a recovery snapshot and its metadata.
pub fn remove_recovery(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("json"));
}

/// Original name stored next to a snapshot.
pub fn recovery_name(path: &Path) -> String {
    std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .unwrap_or_else(|| "Untitled".into())
}
