use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use rayon::prelude::*;
use sysinfo::Disks;
use walkdir::WalkDir;

use crate::models::{IndexedEntry, SearchHit, SearchResponse};

fn cache_file() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("fuckwindowsexplorer");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("index-v1.json")
}

pub fn load_cached_index() -> Vec<IndexedEntry> {
    let path = cache_file();
    if !path.exists() {
        return Vec::new();
    }
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_cached_index(entries: &[IndexedEntry]) {
    let path = cache_file();
    if let Ok(json) = serde_json::to_string(entries) {
        let _ = std::fs::write(path, json);
    }
}

pub fn list_drive_roots() -> Vec<String> {
    let disks = Disks::new_with_refreshed_list();
    let mut roots: Vec<String> = disks
        .list()
        .iter()
        .map(|d| d.mount_point().to_string_lossy().to_string())
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

fn skip_dirs() -> HashSet<&'static str> {
    [
        "$recycle.bin",
        "system volume information",
        "winsxs",
        "servicing",
        "assembly",
        "installer",
        "node_modules",
        ".git",
        ".hg",
        ".svn",
        "__pycache__",
        ".cargo",
        ".rustup",
    ]
    .into_iter()
    .collect()
}

fn build_entry(path: &Path, is_dir: bool, drive: &str, size_bytes: u64, modified_ms: i64) -> Option<IndexedEntry> {
    let name = path.file_name()?.to_string_lossy().to_string();
    if name.is_empty() {
        return None;
    }
    let path_str = path.to_string_lossy().to_string();
    let parent_dir = path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let extension = if is_dir {
        String::new()
    } else {
        path.extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };

    Some(IndexedEntry {
        name_lower: name.to_lowercase(),
        path_lower: path_str.to_lowercase(),
        name,
        path: path_str,
        parent_dir,
        drive: drive.to_string(),
        extension,
        is_dir,
        size_bytes,
        modified_ms,
    })
}

/// Multi-core parallel full-disk indexer across all mounted Windows drives.
pub fn build_full_index() -> (Vec<IndexedEntry>, Vec<String>) {
    let drives = list_drive_roots();
    let skip = skip_dirs();

    // Collect top-level entries from every drive so Rayon can balance work across all CPU cores
    let mut seeds: Vec<(PathBuf, String)> = Vec::new();
    let mut top_entries: Vec<IndexedEntry> = Vec::new();

    for drive in &drives {
        let drive_label = drive.trim_end_matches('\\').to_uppercase();
        let root = Path::new(drive);
        if let Ok(rd) = std::fs::read_dir(root) {
            for entry in rd.filter_map(|e| e.ok()) {
                let Ok(ft) = entry.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                let p = entry.path();
                let lower = entry.file_name().to_string_lossy().to_lowercase();
                if skip.contains(lower.as_str()) {
                    continue;
                }
                let meta = entry.metadata().ok();
                let size = if ft.is_dir() { 0 } else { meta.as_ref().map(|m| m.len()).unwrap_or(0) };
                let mod_ms = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);

                if let Some(item) = build_entry(&p, ft.is_dir(), &drive_label, size, mod_ms) {
                    top_entries.push(item);
                }

                if ft.is_dir() {
                    // On C:\Windows only index depth 2 so we don't bloat the index with 150k system DLLs
                    seeds.push((p, drive_label.clone()));
                }
            }
        }
    }

    let nested: Vec<IndexedEntry> = seeds
        .into_par_iter()
        .flat_map(|(seed_dir, drive_label)| {
            let lower_seed = seed_dir.to_string_lossy().to_lowercase();
            let max_depth = if lower_seed.ends_with("\\windows") || lower_seed.contains("\\appdata\\") {
                3
            } else {
                9
            };

            let mut local = Vec::with_capacity(512);
            let mut it = WalkDir::new(&seed_dir)
                .min_depth(1)
                .max_depth(max_depth)
                .follow_links(false)
                .into_iter();

            while let Some(Ok(entry)) = it.next() {
                let is_dir = entry.file_type().is_dir();
                let path = entry.path();
                let lower = entry.file_name().to_string_lossy().to_lowercase();

                if is_dir && skip.contains(lower.as_str()) {
                    it.skip_current_dir();
                    continue;
                }

                let meta = entry.metadata().ok();
                let size = if is_dir { 0 } else { meta.as_ref().map(|m| m.len()).unwrap_or(0) };
                let mod_ms = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);

                if let Some(item) = build_entry(path, is_dir, &drive_label, size, mod_ms) {
                    local.push(item);
                }
            }
            local
        })
        .collect();

    top_entries.extend(nested);
    (top_entries, drives)
}

fn matches_category(ext: &str, is_dir: bool, category: &str) -> bool {
    match category {
        "all" | "" => true,
        "folders" => is_dir,
        "files" => !is_dir,
        "video" => matches!(ext, "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv"),
        "image" => matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "psd" | "bmp"),
        "docs" => matches!(ext, "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv"),
        "code" => matches!(ext, "ts" | "tsx" | "js" | "jsx" | "rs" | "py" | "go" | "cs" | "java" | "json" | "toml" | "html" | "css"),
        "archive" => matches!(ext, "zip" | "rar" | "7z" | "tar" | "gz" | "iso"),
        _ => true,
    }
}

/// Sub-5ms parallel multi-token ranked search across the in-memory index.
pub fn search_index(
    entries: &[IndexedEntry],
    raw_query: &str,
    category: &str,
    drive_filter: &str,
    limit: usize,
) -> SearchResponse {
    let start = Instant::now();
    let trimmed = raw_query.trim().to_lowercase();
    let drive_norm = drive_filter.trim().to_uppercase();

    // Parse smart inline prefixes: folder:, file:, ext:mp4
    let mut only_folders = false;
    let mut only_files = false;
    let mut ext_filter: Option<String> = None;
    let mut tokens: Vec<String> = Vec::new();

    for part in trimmed.split_whitespace() {
        if part == "folder:" || part == "dir:" {
            only_folders = true;
        } else if part == "file:" {
            only_files = true;
        } else if let Some(ext) = part.strip_prefix("ext:") {
            if !ext.is_empty() {
                ext_filter = Some(ext.trim_start_matches('.').to_string());
            }
        } else {
            tokens.push(part.to_string());
        }
    }

    let mut scored: Vec<(i32, &IndexedEntry)> = entries
        .par_iter()
        .filter_map(|e| {
            if !drive_norm.is_empty() && drive_norm != "ALL" && e.drive != drive_norm {
                return None;
            }
            if only_folders && !e.is_dir {
                return None;
            }
            if only_files && e.is_dir {
                return None;
            }
            if !matches_category(&e.extension, e.is_dir, category) {
                return None;
            }
            if let Some(ref ext) = ext_filter {
                if e.extension != *ext {
                    return None;
                }
            }

            if tokens.is_empty() {
                // Recent / top-level folders when query is empty
                let score = if e.is_dir { 50 } else { 10 } - (e.path.len() as i32 / 8);
                return Some((score, e));
            }

            let mut score = 0i32;
            for tok in &tokens {
                if e.name_lower == *tok {
                    score += 120;
                } else if e.name_lower.starts_with(tok.as_str()) {
                    score += 80;
                } else if e.name_lower.contains(tok.as_str()) {
                    score += 50;
                } else if e.path_lower.contains(tok.as_str()) {
                    score += 20;
                } else {
                    return None;
                }
            }

            if e.is_dir {
                score += 8;
            }
            // Prefer shorter/shallower paths
            score -= (e.path.len() as i32 / 12).min(30);
            Some((score, e))
        })
        .collect();

    let total_matches = scored.len();
    scored.par_sort_unstable_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.len().cmp(&b.1.name.len()))
            .then_with(|| b.1.modified_ms.cmp(&a.1.modified_ms))
    });

    let hits: Vec<SearchHit> = scored
        .into_iter()
        .take(limit.max(1).min(200))
        .map(|(score, e)| SearchHit {
            name: e.name.clone(),
            path: e.path.clone(),
            parent_dir: e.parent_dir.clone(),
            drive: e.drive.clone(),
            extension: e.extension.clone(),
            is_dir: e.is_dir,
            size_bytes: e.size_bytes,
            modified_ms: e.modified_ms,
            score,
        })
        .collect();

    SearchResponse {
        hits,
        total_matches,
        indexed_count: entries.len(),
        elapsed_ms: (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    }
}
