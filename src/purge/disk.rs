use std::collections::HashSet;
use std::path::{Path, PathBuf};
use chrono::Utc;
use rayon::prelude::*;
#[cfg(not(target_os = "windows"))]
use sysinfo::Disks;
use walkdir::WalkDir;

use crate::models::{DriveInfo, StorageCategorySlice, StorageNode, StorageOverview};

#[cfg(target_os = "windows")]
pub fn list_drives() -> Vec<DriveInfo> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW,
    };

    let mut result = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u8 {
        if (mask & (1u32 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let mount = format!("{}:\\", letter);
        let wide: Vec<u16> = mount.encode_utf16().chain(std::iter::once(0)).collect();

        let mut free_avail = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        let ok_space = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
            .is_ok()
        };
        if !ok_space {
            continue;
        }

        let mut vol_name = [0u16; 261];
        let mut fs_name = [0u16; 261];
        let _ = unsafe {
            GetVolumeInformationW(
                PCWSTR(wide.as_ptr()),
                Some(&mut vol_name),
                None,
                None,
                None,
                Some(&mut fs_name),
            )
        };
        let label_len = vol_name.iter().position(|&c| c == 0).unwrap_or(0);
        let label = String::from_utf16_lossy(&vol_name[..label_len]).trim().to_string();
        let fs_len = fs_name.iter().position(|&c| c == 0).unwrap_or(0);
        let file_system = String::from_utf16_lossy(&fs_name[..fs_len]).trim().to_string();

        let display_name = if label.is_empty() {
            format!("Local Disk ({}:)", letter)
        } else {
            format!("{} ({}:)", label, letter)
        };
        let used = total_bytes.saturating_sub(total_free);

        result.push(DriveInfo {
            id: mount.clone(),
            name: display_name,
            mount_point: mount,
            file_system,
            total_bytes,
            used_bytes: used,
            free_bytes: total_free,
        });
    }

    result.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    result
}

#[cfg(not(target_os = "windows"))]
pub fn list_drives() -> Vec<DriveInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut result = Vec::new();

    for disk in disks.list() {
        let mount = disk.mount_point().to_string_lossy().to_string();
        let raw_name = disk.name().to_string_lossy().trim().to_string();
        let display_name = if raw_name.is_empty() {
            format!("Local Disk ({})", mount.trim_end_matches('\\'))
        } else {
            format!("{} ({})", raw_name, mount.trim_end_matches('\\'))
        };
        let total = disk.total_space();
        let free = disk.available_space();
        let used = total.saturating_sub(free);

        result.push(DriveInfo {
            id: mount.clone(),
            name: display_name,
            mount_point: mount,
            file_system: disk.file_system().to_string_lossy().to_string(),
            total_bytes: total,
            used_bytes: used,
            free_bytes: free,
        });
    }

    result.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    result
}

fn walk_size_sequential(path: &Path, max_depth: Option<usize>) -> u64 {
    let mut wd = WalkDir::new(path).follow_links(false);
    if let Some(d) = max_depth {
        wd = wd.max_depth(d);
    }
    let mut total: u64 = 0;
    for entry in wd.into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

pub fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let entries: Vec<_> = match std::fs::read_dir(path) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return 0,
    };
    entries
        .into_par_iter()
        .map(|entry| {
            let ft = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => return 0,
            };
            if ft.is_symlink() {
                return 0;
            }
            if ft.is_file() {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            } else if ft.is_dir() {
                walk_size_sequential(&entry.path(), None)
            } else {
                0
            }
        })
        .sum()
}

pub fn dir_size_bounded(path: &Path, max_depth: usize) -> u64 {
    if !path.exists() || max_depth == 0 {
        return 0;
    }
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let entries: Vec<_> = match std::fs::read_dir(path) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return 0,
    };
    let sub_depth = max_depth.saturating_sub(1);
    entries
        .into_par_iter()
        .map(|entry| {
            let ft = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => return 0,
            };
            if ft.is_symlink() {
                return 0;
            }
            if ft.is_file() {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            } else if ft.is_dir() && sub_depth > 0 {
                walk_size_sequential(&entry.path(), Some(sub_depth))
            } else {
                0
            }
        })
        .sum()
}

fn classify_drive_by_extension(root: &Path) -> (u64, u64, u64, u64, u64) {
    let skip: HashSet<&str> = [
        "$recycle.bin",
        "system volume information",
        ".git",
        "node_modules",
    ]
    .into_iter()
    .collect();

    let entries: Vec<PathBuf> = match std::fs::read_dir(root) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| !e.file_type().map(|ft| ft.is_symlink()).unwrap_or(true))
            .map(|e| e.path())
            .filter(|p| {
                let lower = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                !skip.contains(lower.as_str())
            })
            .collect(),
        Err(_) => return (0, 0, 0, 0, 0),
    };

    entries
        .into_par_iter()
        .map(|seed| {
            let mut apps = 0u64;
            let mut docs = 0u64;
            let mut photos = 0u64;
            let mut videos = 0u64;
            let mut music = 0u64;

            let mut it = WalkDir::new(&seed)
                .max_depth(6)
                .follow_links(false)
                .into_iter();

            while let Some(Ok(entry)) = it.next() {
                if entry.file_type().is_dir() {
                    let lower = entry.file_name().to_string_lossy().to_lowercase();
                    if skip.contains(lower.as_str()) {
                        it.skip_current_dir();
                    }
                    continue;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if size == 0 {
                    continue;
                }
                let ext = entry
                    .path()
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();

                match ext.as_str() {
                    "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" => {
                        videos = videos.saturating_add(size);
                    }
                    "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "heic" | "raw" | "cr2"
                    | "nef" | "psd" | "svg" | "tif" | "tiff" => {
                        photos = photos.saturating_add(size);
                    }
                    "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "aiff" | "opus" => {
                        music = music.saturating_add(size);
                    }
                    "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md"
                    | "csv" | "epub" | "rtf" | "odt" => {
                        docs = docs.saturating_add(size);
                    }
                    "exe" | "dll" | "msi" | "pak" | "pck" | "vpk" | "ucas" | "utoc" | "wad"
                    | "unity3d" | "assets" | "ress" | "bin" | "so" => {
                        apps = apps.saturating_add(size);
                    }
                    _ => {}
                }
            }

            (apps, docs, photos, videos, music)
        })
        .reduce(
            || (0, 0, 0, 0, 0),
            |a, b| {
                (
                    a.0.saturating_add(b.0),
                    a.1.saturating_add(b.1),
                    a.2.saturating_add(b.2),
                    a.3.saturating_add(b.3),
                    a.4.saturating_add(b.4),
                )
            },
        )
}

pub fn build_storage_overview(
    drive_mount: Option<&str>,
    measured_caches: u64,
    measured_dev: u64,
) -> StorageOverview {
    let drives = list_drives();
    let drive = drive_mount
        .and_then(|m| {
            let norm = m.to_lowercase();
            drives
                .iter()
                .find(|d| d.mount_point.to_lowercase() == norm)
                .cloned()
        })
        .or_else(|| drives.first().cloned())
        .unwrap_or(DriveInfo {
            id: "C:\\".to_string(),
            name: "Local Disk (C:)".to_string(),
            mount_point: "C:\\".to_string(),
            file_system: "NTFS".to_string(),
            total_bytes: 0,
            used_bytes: 0,
            free_bytes: 0,
        });

    let is_system_drive = drive.mount_point.to_lowercase().starts_with("c:");

    let (apps, dev, docs, photos, videos, music, caches) = if is_system_drive {
        let targets: Vec<(usize, Option<PathBuf>, usize)> = vec![
            (0, dirs::document_dir(), 6),
            (1, dirs::picture_dir(), 6),
            (2, dirs::video_dir(), 6),
            (3, dirs::audio_dir(), 6),
            (4, dirs::data_local_dir().map(|p| p.join("Programs")), 4),
        ];

        let sizes: Vec<(usize, u64)> = targets
            .into_par_iter()
            .map(|(idx, path_opt, depth)| {
                let sz = path_opt
                    .map(|p| dir_size_bounded(&p, depth))
                    .unwrap_or(0);
                (idx, sz)
            })
            .collect();

        let mut by_idx = [0u64; 5];
        for (idx, sz) in sizes {
            by_idx[idx] = sz;
        }
        (
            by_idx[4],
            measured_dev,
            by_idx[0],
            by_idx[1],
            by_idx[2],
            by_idx[3],
            measured_caches,
        )
    } else {
        let (apps, docs, photos, videos, music) =
            classify_drive_by_extension(Path::new(&drive.mount_point));
        (
            apps,
            measured_dev,
            docs,
            photos,
            videos,
            music,
            measured_caches,
        )
    };

    let accounted = apps
        .saturating_add(dev)
        .saturating_add(docs)
        .saturating_add(photos)
        .saturating_add(videos)
        .saturating_add(music)
        .saturating_add(caches);

    let system_other = drive.used_bytes.saturating_sub(accounted);

    let slices = vec![
        StorageCategorySlice {
            id: "apps".into(),
            label: "Apps".into(),
            bytes: apps,
            color: "#388bfd".into(),
        },
        StorageCategorySlice {
            id: "developer".into(),
            label: "Developer".into(),
            bytes: dev,
            color: "#3fb950".into(),
        },
        StorageCategorySlice {
            id: "documents".into(),
            label: "Documents".into(),
            bytes: docs,
            color: "#39c5cf".into(),
        },
        StorageCategorySlice {
            id: "photos".into(),
            label: "Photos".into(),
            bytes: photos,
            color: "#db61a2".into(),
        },
        StorageCategorySlice {
            id: "videos".into(),
            label: "Videos".into(),
            bytes: videos,
            color: "#a371f7".into(),
        },
        StorageCategorySlice {
            id: "music".into(),
            label: "Music".into(),
            bytes: music,
            color: "#e3b341".into(),
        },
        StorageCategorySlice {
            id: "caches".into(),
            label: "Caches".into(),
            bytes: caches,
            color: "#f0883e".into(),
        },
        StorageCategorySlice {
            id: "system".into(),
            label: "System & other".into(),
            bytes: system_other,
            color: "#6e7681".into(),
        },
    ];

    StorageOverview {
        drive,
        slices,
        scanned_at: Utc::now().to_rfc3339(),
    }
}

pub fn scan_storage_map(root: &Path) -> StorageNode {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| root.to_string_lossy().to_string());

    let raw_entries: Vec<_> = match std::fs::read_dir(root) {
        Ok(rd) => rd.filter_map(|e| e.ok()).take(160).collect(),
        Err(_) => Vec::new(),
    };

    let mut children: Vec<StorageNode> = raw_entries
        .into_par_iter()
        .filter_map(|entry| {
            let path = entry.path();
            let ft = entry.file_type().ok()?;
            if ft.is_symlink() {
                return None;
            }
            let child_name = entry.file_name().to_string_lossy().to_string();
            let lower = child_name.to_lowercase();
            if lower == "$recycle.bin" || lower == "system volume information" {
                return None;
            }

            let (size, is_dir, count) = if ft.is_dir() {
                let s = dir_size_bounded(&path, 5);
                let c = std::fs::read_dir(&path)
                    .map(|r| r.count() as u64)
                    .unwrap_or(0);
                (s, true, c)
            } else {
                let s = entry.metadata().map(|m| m.len()).unwrap_or(0);
                (s, false, 1)
            };

            if size == 0 {
                return None;
            }

            Some(StorageNode {
                name: child_name,
                path: path.to_string_lossy().to_string(),
                size_bytes: size,
                is_dir,
                item_count: count,
                children: vec![],
            })
        })
        .collect();

    let total_size: u64 = children.iter().map(|c| c.size_bytes).sum();
    let item_count = children.len() as u64;

    children.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    children.truncate(40);

    StorageNode {
        name,
        path: root.to_string_lossy().to_string(),
        size_bytes: total_size,
        is_dir: true,
        item_count,
        children,
    }
}
