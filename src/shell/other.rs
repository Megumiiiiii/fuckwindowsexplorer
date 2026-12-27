//! Non-Windows fallbacks (development preview only).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{FileOp, FileOpKind};

static CLIPBOARD: Mutex<Option<(Vec<PathBuf>, bool)>> = Mutex::new(None);

pub fn open(_path: &Path) -> Result<(), String> {
    Ok(())
}

pub fn open_with(_path: &Path) -> Result<(), String> {
    Ok(())
}

pub fn open_properties(_path: &Path) -> Result<(), String> {
    Ok(())
}

pub fn clipboard_set_files(paths: &[PathBuf], cut: bool) -> Result<(), String> {
    *CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()) = Some((paths.to_vec(), cut));
    Ok(())
}

pub fn clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn clipboard_has_files() -> bool {
    CLIPBOARD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
}

pub fn clipboard_clear() {
    *CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(super) fn query_type_name(ext: &str, is_dir: bool) -> String {
    if is_dir {
        "File folder".into()
    } else if ext.is_empty() {
        "File".into()
    } else {
        format!("{} File", ext.to_uppercase())
    }
}

pub fn system_dark_mode() -> bool {
    std::env::var("FWE_THEME")
        .map(|v| v == "dark")
        .unwrap_or(false)
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        if dst.starts_with(src) {
            return Err(std::io::Error::other("destination is inside the source"));
        }
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_tree(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
    }
    Ok(())
}

pub fn file_operation(kind: FileOpKind, ops: &[FileOp]) -> Result<(), String> {
    for op in ops {
        let res: std::io::Result<()> = match (kind, &op.dest) {
            (FileOpKind::Copy, Some(d)) => copy_tree(&op.src, d),
            (FileOpKind::Move, Some(d)) if d.exists() => {
                Err(std::io::Error::other("destination already exists"))
            }
            (FileOpKind::Move, Some(d)) => std::fs::rename(&op.src, d),
            (FileOpKind::Recycle, _) => {
                trash::delete(&op.src).map_err(|e| std::io::Error::other(e.to_string()))
            }
            (FileOpKind::Delete, _) if op.src.is_dir() => std::fs::remove_dir_all(&op.src),
            (FileOpKind::Delete, _) => std::fs::remove_file(&op.src),
            _ => Ok(()),
        };
        res.map_err(|e| format!("{}: {e}", op.src.display()))?;
    }
    Ok(())
}

pub fn explorer_prefs() -> super::ExplorerPrefs {
    super::ExplorerPrefs::default()
}

pub fn format_datetime(secs: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(secs, 0)
        .single()
        .map(|d| d.format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_default()
}

pub fn thousands_separator() -> char {
    ','
}

pub fn recent_files(_limit: usize) -> Vec<PathBuf> {
    Vec::new()
}

pub fn set_default_explorer(_on: bool) -> Result<(), String> {
    Err("Replacing File Explorer is only available on Windows".into())
}

pub fn is_default_explorer() -> bool {
    false
}

pub fn set_search_hotkey(_on: bool) -> Result<(), String> {
    Err("The Alt+Space search is only installable on Windows".into())
}

pub fn search_hotkey_enabled() -> bool {
    false
}

pub fn send_targets() -> Vec<super::SendTarget> {
    Vec::new()
}

pub fn send_to(_target: &super::SendTarget, _paths: &[PathBuf]) -> Result<(), String> {
    Ok(())
}
