use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::models::{DuplicateFileCopy, DuplicateGroup, LargeFileEntry};
use crate::purge::safety::is_protected_path;

fn skip_dir_names() -> HashSet<&'static str> {
    [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "$recycle.bin",
        "system volume information",
        "appdata",
        "node_modules",
        ".git",
        ".hg",
        ".svn",
        "target",
        ".venv",
        "venv",
    ]
    .into_iter()
    .collect()
}

fn to_iso(st: std::io::Result<std::time::SystemTime>) -> Option<String> {
    st.ok().map(|t| {
        let dt: DateTime<Utc> = t.into();
        dt.to_rfc3339()
    })
}

fn split_top_entries(root: &Path, skip: &HashSet<&'static str>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut top_files = Vec::new();
    let mut top_dirs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        for entry in rd.filter_map(|e| e.ok()) {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_file() {
                top_files.push(path);
            } else if ft.is_dir() {
                let lower = entry.file_name().to_string_lossy().to_lowercase();
                if !skip.contains(lower.as_str()) {
                    top_dirs.push(path);
                }
            }
        }
    }
    (top_files, top_dirs)
}

fn make_large_entry(path: &Path, min_bytes: u64, never_touch: &[String]) -> Option<LargeFileEntry> {
    if is_protected_path(path, never_touch) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    if size < min_bytes {
        return None;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let parent_dir = path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    Some(LargeFileEntry {
        id: path.to_string_lossy().to_string(),
        name,
        path: path.to_string_lossy().to_string(),
        parent_dir,
        extension,
        size_bytes: size,
        modified_at: to_iso(meta.modified()),
        accessed_at: to_iso(meta.accessed()),
    })
}

pub fn find_large_files(root: &Path, min_mb: u64, never_touch: &[String]) -> Vec<LargeFileEntry> {
    let min_bytes = min_mb.saturating_mul(1024 * 1024);
    let skip = skip_dir_names();
    let (top_files, top_dirs) = split_top_entries(root, &skip);

    let mut results: Vec<LargeFileEntry> = top_files
        .iter()
        .filter_map(|p| make_large_entry(p, min_bytes, never_touch))
        .collect();

    let nested: Vec<LargeFileEntry> = top_dirs
        .into_par_iter()
        .flat_map(|dir| {
            let mut local = Vec::new();
            let mut it = WalkDir::new(&dir)
                .max_depth(7)
                .follow_links(false)
                .into_iter();
            while let Some(Ok(entry)) = it.next() {
                let path = entry.path();
                if entry.file_type().is_dir() {
                    let lower = entry.file_name().to_string_lossy().to_lowercase();
                    if entry.depth() > 0 && skip.contains(lower.as_str()) {
                        it.skip_current_dir();
                    }
                    continue;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                if let Some(item) = make_large_entry(path, min_bytes, never_touch) {
                    local.push(item);
                }
            }
            local
        })
        .collect();

    results.extend(nested);
    results.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    results.truncate(250);
    results
}

fn partial_hash(path: &Path, size: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];

    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);

    if size > 128 * 1024 {
        file.seek(SeekFrom::End(-(64 * 1024))).ok()?;
        let n2 = file.read(&mut buf).ok()?;
        hasher.update(&buf[..n2]);
    }

    Some(format!("{:x}", hasher.finalize()))
}

fn full_hash(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(format!("{:x}", hasher.finalize()))
}

pub fn find_duplicates(root: &Path, min_mb: u64, never_touch: &[String]) -> Vec<DuplicateGroup> {
    let min_bytes = min_mb.max(1).saturating_mul(1024 * 1024);
    let skip = skip_dir_names();
    let (top_files, top_dirs) = split_top_entries(root, &skip);

    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for p in top_files {
        if is_protected_path(&p, never_touch) {
            continue;
        }
        if let Ok(meta) = std::fs::metadata(&p) {
            let size = meta.len();
            if size >= min_bytes {
                by_size.entry(size).or_default().push(p);
            }
        }
    }

    let partial_maps: Vec<HashMap<u64, Vec<PathBuf>>> = top_dirs
        .into_par_iter()
        .map(|dir| {
            let mut local: HashMap<u64, Vec<PathBuf>> = HashMap::new();
            let mut it = WalkDir::new(&dir)
                .max_depth(6)
                .follow_links(false)
                .into_iter();
            while let Some(Ok(entry)) = it.next() {
                let path = entry.path();
                if entry.file_type().is_dir() {
                    let lower = entry.file_name().to_string_lossy().to_lowercase();
                    if entry.depth() > 0 && skip.contains(lower.as_str()) {
                        it.skip_current_dir();
                    }
                    continue;
                }
                if !entry.file_type().is_file() || is_protected_path(path, never_touch) {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    let size = meta.len();
                    if size >= min_bytes {
                        local.entry(size).or_default().push(path.to_path_buf());
                    }
                }
            }
            local
        })
        .collect();

    for map in partial_maps {
        for (size, mut paths) in map {
            by_size.entry(size).or_default().append(&mut paths);
        }
    }

    let size_candidates: Vec<(u64, Vec<PathBuf>)> = by_size
        .into_iter()
        .filter(|(_, paths)| paths.len() >= 2)
        .collect();

    let partial_groups: Vec<(u64, Vec<PathBuf>)> = size_candidates
        .into_par_iter()
        .flat_map(|(size, paths)| {
            let mut by_partial: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in paths {
                if let Some(h) = partial_hash(&p, size) {
                    by_partial.entry(h).or_default().push(p);
                }
            }
            by_partial
                .into_values()
                .filter(|g| g.len() >= 2)
                .map(|g| (size, g))
                .collect::<Vec<_>>()
        })
        .collect();

    let mut groups: Vec<DuplicateGroup> = partial_groups
        .into_par_iter()
        .flat_map(|(size, paths)| {
            let mut by_full: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in paths {
                if let Some(h) = full_hash(&p) {
                    by_full.entry(h).or_default().push(p);
                }
            }
            by_full
                .into_iter()
                .filter(|(_, g)| g.len() >= 2)
                .map(|(hash, mut g)| {
                    g.sort_by_key(|p| {
                        std::fs::metadata(p)
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                    });
                    let copies: Vec<DuplicateFileCopy> = g
                        .into_iter()
                        .enumerate()
                        .map(|(idx, p)| {
                            let meta = std::fs::metadata(&p).ok();
                            DuplicateFileCopy {
                                id: p.to_string_lossy().to_string(),
                                name: p
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default(),
                                path: p.to_string_lossy().to_string(),
                                parent_dir: p
                                    .parent()
                                    .map(|d| d.to_string_lossy().to_string())
                                    .unwrap_or_default(),
                                modified_at: meta.and_then(|m| to_iso(m.modified())),
                                is_oldest: idx == 0,
                            }
                        })
                        .collect();
                    let reclaimable = size.saturating_mul((copies.len() as u64).saturating_sub(1));
                    DuplicateGroup {
                        hash,
                        size_bytes: size,
                        reclaimable_bytes: reclaimable,
                        copies,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();

    groups.sort_by(|a, b| b.reclaimable_bytes.cmp(&a.reclaimable_bytes));
    groups.truncate(150);
    groups
}
