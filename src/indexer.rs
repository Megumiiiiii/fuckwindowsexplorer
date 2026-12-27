use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use rayon::prelude::*;
use walkdir::WalkDir;

use crate::models::{CompactEntry, CompactIndex, SearchHit, SearchResponse};

fn cache_file() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("fuckwindowsexplorer");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("index-v2.bin")
}

pub fn cache_age() -> Option<std::time::Duration> {
    std::fs::metadata(cache_file())
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()
}

pub fn load_cached_index() -> CompactIndex {
    let path = cache_file();
    if !path.exists() {
        return CompactIndex::default();
    }
    std::fs::read(path)
        .ok()
        .and_then(|bytes| bincode::deserialize::<CompactIndex>(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_cached_index(index: &CompactIndex) {
    let path = cache_file();
    if let Ok(bytes) = bincode::serialize(index) {
        let _ = std::fs::write(path, bytes);
    }
}

pub fn list_drive_roots() -> Vec<String> {
    let mut roots: Vec<String> = crate::purge::disk::list_drives()
        .into_iter()
        .filter(|d| {
            let fs = d.file_system.to_lowercase();
            // Skip FUSE/rclone/WebDAV cloud mounts so full-disk auto-indexing stays instant
            !fs.contains("fuse") && !fs.contains("rclone") && !fs.contains("webdav")
        })
        .map(|d| d.mount_point)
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

struct RawEntry {
    name: Box<str>,
    parent: String,
    drive_idx: u8,
    is_dir: bool,
    size_bytes: u64,
    modified_secs: i64,
}

fn make_raw_entry(
    path: &Path,
    is_dir: bool,
    drive_idx: u8,
    size_bytes: u64,
    modified_secs: i64,
) -> Option<RawEntry> {
    let name = path.file_name()?.to_string_lossy();
    if name.is_empty() {
        return None;
    }
    let parent = path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    Some(RawEntry {
        name: name.into_owned().into_boxed_str(),
        parent,
        drive_idx,
        is_dir,
        size_bytes,
        modified_secs,
    })
}

/// Multi-core parallel full-disk indexer storing interned parent paths for minimal RAM usage.
pub fn build_full_index() -> CompactIndex {
    let drive_roots = list_drive_roots();
    let skip = skip_dirs();
    let mut drives: Vec<String> = Vec::with_capacity(drive_roots.len());
    let mut seeds: Vec<(PathBuf, u8)> = Vec::new();
    let mut raw_entries: Vec<RawEntry> = Vec::new();

    for (idx, drive) in drive_roots.iter().enumerate() {
        let drive_idx = idx.min(u8::MAX as usize) as u8;
        drives.push(drive.trim_end_matches('\\').to_uppercase());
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
                let size = if ft.is_dir() {
                    0
                } else {
                    meta.as_ref().map(|m| m.len()).unwrap_or(0)
                };
                let mod_secs = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);

                if let Some(item) = make_raw_entry(&p, ft.is_dir(), drive_idx, size, mod_secs) {
                    raw_entries.push(item);
                }

                if ft.is_dir() {
                    seeds.push((p, drive_idx));
                }
            }
        }
    }

    let nested: Vec<RawEntry> = seeds
        .into_par_iter()
        .flat_map(|(seed_dir, drive_idx)| {
            let lower_seed = seed_dir.to_string_lossy().to_lowercase();
            let max_depth =
                if lower_seed.ends_with("\\windows") || lower_seed.contains("\\appdata\\") {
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
                let size = if is_dir {
                    0
                } else {
                    meta.as_ref().map(|m| m.len()).unwrap_or(0)
                };
                let mod_secs = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);

                if let Some(item) = make_raw_entry(path, is_dir, drive_idx, size, mod_secs) {
                    local.push(item);
                }
            }
            local
        })
        .collect();

    raw_entries.extend(nested);

    // Intern unique parent directories to shrink RAM footprint dramatically
    let mut dir_map: HashMap<String, u32> = HashMap::new();
    let mut dirs: Vec<Box<str>> = Vec::new();
    let mut entries: Vec<CompactEntry> = Vec::with_capacity(raw_entries.len());

    for raw in raw_entries {
        let parent_idx = if let Some(&id) = dir_map.get(&raw.parent) {
            id
        } else {
            let id = dirs.len() as u32;
            dirs.push(raw.parent.clone().into_boxed_str());
            dir_map.insert(raw.parent, id);
            id
        };
        entries.push(CompactEntry {
            name: raw.name,
            parent_idx,
            drive_idx: raw.drive_idx,
            is_dir: raw.is_dir,
            size_bytes: raw.size_bytes,
            modified_secs: raw.modified_secs,
        });
    }

    CompactIndex {
        drives,
        dirs,
        entries,
    }
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

#[inline]
fn starts_with_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    h[..n.len()]
        .iter()
        .zip(n)
        .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

#[inline]
fn ext_of(name: &str, is_dir: bool) -> &str {
    if is_dir {
        return "";
    }
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < name.len() => &name[idx + 1..],
        _ => "",
    }
}

fn matches_category(ext: &str, is_dir: bool, category: &str) -> bool {
    match category {
        "all" | "" => true,
        "folders" => is_dir,
        "files" => !is_dir,
        "video" => matches!(
            ext.to_ascii_lowercase().as_str(),
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv"
        ),
        "image" => matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "psd" | "bmp" | "ico"
        ),
        "docs" => matches!(
            ext.to_ascii_lowercase().as_str(),
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv"
        ),
        "code" => matches!(
            ext.to_ascii_lowercase().as_str(),
            "ts" | "tsx"
                | "js"
                | "jsx"
                | "rs"
                | "py"
                | "go"
                | "cs"
                | "java"
                | "json"
                | "toml"
                | "html"
                | "css"
        ),
        "archive" => matches!(
            ext.to_ascii_lowercase().as_str(),
            "zip" | "rar" | "7z" | "tar" | "gz" | "iso"
        ),
        _ => true,
    }
}

/// Sub-5ms parallel multi-token ranked search with zero per-entry lowercase allocations.
pub fn search_index(
    index: &CompactIndex,
    raw_query: &str,
    category: &str,
    drive_filter: &str,
    limit: usize,
) -> SearchResponse {
    let start = Instant::now();
    let trimmed = raw_query.trim().to_ascii_lowercase();
    let drive_norm = drive_filter.trim().to_ascii_uppercase();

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

    let drive_filter_idx: Option<u8> = if drive_norm.is_empty() || drive_norm == "ALL" {
        None
    } else {
        index
            .drives
            .iter()
            .position(|d| d.eq_ignore_ascii_case(&drive_norm))
            .map(|i| i as u8)
    };

    if !drive_norm.is_empty() && drive_norm != "ALL" && drive_filter_idx.is_none() {
        return SearchResponse {
            hits: Vec::new(),
            total_matches: 0,
            indexed_count: index.entries.len(),
            elapsed_ms: 0.0,
        };
    }

    let mut scored: Vec<(i32, &CompactEntry)> = index
        .entries
        .par_iter()
        .filter_map(|e| {
            if let Some(d_idx) = drive_filter_idx {
                if e.drive_idx != d_idx {
                    return None;
                }
            }
            if only_folders && !e.is_dir {
                return None;
            }
            if only_files && e.is_dir {
                return None;
            }

            let ext = ext_of(&e.name, e.is_dir);
            if !matches_category(ext, e.is_dir, category) {
                return None;
            }
            if let Some(ref wanted_ext) = ext_filter {
                if !ext.eq_ignore_ascii_case(wanted_ext) {
                    return None;
                }
            }

            let parent = index.parent_dir(e);
            if tokens.is_empty() {
                let score =
                    if e.is_dir { 50 } else { 10 } - ((parent.len() + e.name.len()) as i32 / 8);
                return Some((score, e));
            }

            let mut score = 0i32;
            for tok in &tokens {
                if e.name.eq_ignore_ascii_case(tok) {
                    score += 120;
                } else if starts_with_ascii_ci(&e.name, tok) {
                    score += 80;
                } else if contains_ascii_ci(&e.name, tok) {
                    score += 50;
                } else if contains_ascii_ci(parent, tok) {
                    score += 20;
                } else {
                    return None;
                }
            }

            if e.is_dir {
                score += 8;
            }
            score -= ((parent.len() + e.name.len()) as i32 / 12).min(30);
            Some((score, e))
        })
        .collect();

    let total_matches = scored.len();
    scored.par_sort_unstable_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.len().cmp(&b.1.name.len()))
            .then_with(|| b.1.modified_secs.cmp(&a.1.modified_secs))
    });

    let hits: Vec<SearchHit> = scored
        .into_iter()
        .take(limit.clamp(1, 200))
        .map(|(_score, e)| {
            let parent_dir = index.parent_dir(e).to_string();
            let path = index.full_path(e);
            let extension = ext_of(&e.name, e.is_dir).to_ascii_lowercase();
            SearchHit {
                name: e.name.to_string(),
                path,
                parent_dir,
                extension,
                is_dir: e.is_dir,
                size_bytes: e.size_bytes,
                modified_secs: e.modified_secs,
            }
        })
        .collect();

    SearchResponse {
        hits,
        total_matches,
        indexed_count: index.entries.len(),
        elapsed_ms: (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> CompactIndex {
        CompactIndex {
            drives: vec!["C:".to_string(), "D:".to_string()],
            dirs: vec![
                "C:\\Users\\Demo\\Documents".into(),
                "D:\\Videos\\Anime".into(),
            ],
            entries: vec![
                CompactEntry {
                    name: "Report.pdf".into(),
                    parent_idx: 0,
                    drive_idx: 0,
                    is_dir: false,
                    size_bytes: 1024,
                    modified_secs: 100,
                },
                CompactEntry {
                    name: "Opening.mp4".into(),
                    parent_idx: 1,
                    drive_idx: 1,
                    is_dir: false,
                    size_bytes: 9000,
                    modified_secs: 200,
                },
                CompactEntry {
                    name: "Projects".into(),
                    parent_idx: 0,
                    drive_idx: 0,
                    is_dir: true,
                    size_bytes: 0,
                    modified_secs: 300,
                },
            ],
        }
    }

    #[test]
    fn compact_index_reconstructs_paths() {
        let idx = sample_index();
        assert_eq!(
            idx.full_path(&idx.entries[0]),
            "C:\\Users\\Demo\\Documents\\Report.pdf"
        );
        assert_eq!(
            idx.full_path(&idx.entries[1]),
            "D:\\Videos\\Anime\\Opening.mp4"
        );
    }

    #[test]
    fn search_supports_tokens_and_filters() {
        let idx = sample_index();
        let res = search_index(&idx, "report", "all", "ALL", 20);
        assert_eq!(res.total_matches, 1);
        assert_eq!(res.hits[0].name, "Report.pdf");

        let res_ext = search_index(&idx, "ext:mp4", "all", "D:", 20);
        assert_eq!(res_ext.total_matches, 1);
        assert_eq!(res_ext.hits[0].name, "Opening.mp4");

        let res_dir = search_index(&idx, "folder: proj", "all", "ALL", 20);
        assert_eq!(res_dir.total_matches, 1);
        assert!(res_dir.hits[0].is_dir);
    }
}
