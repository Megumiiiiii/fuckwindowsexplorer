use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::models::{DirEntryItem, GroupBy, SortColumn, SortDir};
use crate::shell::natural_cmp;

#[cfg(target_os = "windows")]
use std::os::windows::fs::MetadataExt;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn read_directory(path: &Path, show_hidden: bool) -> Result<Vec<DirEntryItem>, String> {
    let rd =
        std::fs::read_dir(path).map_err(|e| format!("Cannot open {}: {}", path.display(), e))?;
    let mut items = Vec::new();

    for entry in rd.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        let item_path = entry.path();
        let mut meta = entry.metadata().ok();
        // Links and junctions to folders must behave like folders.
        if meta.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
            meta = std::fs::metadata(&item_path).ok().or(meta);
        }
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);

        #[cfg(target_os = "windows")]
        let is_hidden = meta
            .as_ref()
            .map(|m| (m.file_attributes() & 0x2) != 0)
            .unwrap_or(false)
            || name.starts_with('.');

        #[cfg(not(target_os = "windows"))]
        let is_hidden = name.starts_with('.');

        if is_hidden && !show_hidden {
            continue;
        }

        let size_bytes = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };

        let modified_secs = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        let extension = if is_dir {
            String::new()
        } else {
            item_path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };

        items.push(DirEntryItem {
            name,
            path: item_path,
            is_dir,
            is_hidden,
            extension,
            size_bytes,
            modified_secs,
        });
    }

    Ok(items)
}

pub fn open_terminal_here(dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let dir_str = dir.to_string_lossy().to_string();
        if std::process::Command::new("wt")
            .args(["-d", &dir_str])
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        std::process::Command::new("powershell")
            .args([
                "-NoExit",
                "-Command",
                &format!(
                    "Set-Location -LiteralPath '{}'",
                    dir_str.replace('\'', "''")
                ),
            ])
            .spawn()
            .map_err(|e| format!("Failed to open terminal: {}", e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dir;
        Ok(())
    }
}

pub fn read_text_preview(path: &Path, max_bytes: usize) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let is_text = matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "rs"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "go"
            | "cs"
            | "java"
            | "html"
            | "css"
            | "csv"
            | "log"
            | "ini"
            | "cfg"
            | "xml"
            | "bat"
            | "ps1"
            | "sh"
    );
    if !is_text {
        return None;
    }
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn is_archive_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz"
    )
}

/// Folder name an archive unpacks into: "a.tar.gz" and "a.zip" give "a".
pub fn archive_stem(archive: &Path) -> String {
    let stem = archive
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Extracted".into());
    match stem.to_ascii_lowercase().ends_with(".tar") {
        true => stem[..stem.len() - 4].to_string(),
        false => stem,
    }
}

pub fn extract_archive(archive_path: &Path, into_subfolder: bool) -> Result<PathBuf, String> {
    let parent = archive_path
        .parent()
        .ok_or_else(|| "Archive has no parent directory.".to_string())?;
    let dest = if into_subfolder {
        // Never merge into something that is already there.
        parent.join(crate::shell::unused_name(
            parent,
            &archive_stem(archive_path),
            "",
        ))
    } else {
        parent.to_path_buf()
    };
    std::fs::create_dir_all(&dest).map_err(|e| format!("Failed to create folder: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        let seven_zip = Path::new(r"C:\Program Files\7-Zip\7z.exe");
        if seven_zip.exists() {
            let status = std::process::Command::new(seven_zip)
                .args([
                    "x",
                    &archive_path.to_string_lossy(),
                    &format!("-o{}", dest.to_string_lossy()),
                    "-y",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                return Ok(dest);
            }
        }

        let winrar = Path::new(r"C:\Program Files\WinRAR\WinRAR.exe");
        if winrar.exists() {
            let mut target = dest.clone().into_os_string();
            target.push("\\");
            let status = std::process::Command::new(winrar)
                .args(["x", "-y"])
                .arg(archive_path)
                .arg(target)
                .status();
            if matches!(status, Ok(s) if s.success()) {
                return Ok(dest);
            }
        }

        // Windows 11 built-in tar.exe supports zip, rar, 7z, tar, gz
        let tar_status = std::process::Command::new("tar.exe")
            .args([
                "-xf",
                &archive_path.to_string_lossy(),
                "-C",
                &dest.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if matches!(tar_status, Ok(s) if s.success()) {
            return Ok(dest);
        }

        // Fallback for .zip via PowerShell Expand-Archive
        let ext = archive_path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "zip" {
            let ps_cmd = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                archive_path.to_string_lossy().replace('\'', "''"),
                dest.to_string_lossy().replace('\'', "''")
            );
            let ps_status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &ps_cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| e.to_string())?;
            if ps_status.success() {
                return Ok(dest);
            }
        }
        if into_subfolder {
            let _ = std::fs::remove_dir(&dest);
        }
        Err(format!(
            "Could not extract {}. Install 7-Zip for full archive support.",
            archive_path.display()
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(dest)
    }
}

pub fn compress_to_zip(paths: &[PathBuf]) -> Result<PathBuf, String> {
    let first = paths
        .first()
        .ok_or_else(|| "No files selected.".to_string())?;
    let parent = first
        .parent()
        .ok_or_else(|| "Item has no parent directory.".to_string())?;
    let stem = first
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".to_string());
    let zip_path = parent.join(crate::shell::unused_name(parent, &stem, ".zip"));

    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("tar.exe");
        cmd.args([
            "-a",
            "-cf",
            &zip_path.to_string_lossy(),
            "-C",
            &parent.to_string_lossy(),
        ]);
        for p in paths {
            if let Some(name) = p.file_name() {
                cmd.arg(name);
            }
        }
        cmd.creation_flags(CREATE_NO_WINDOW);
        let status = cmd.status().map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(zip_path);
        }
        Err("Failed to create ZIP archive.".to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(zip_path)
    }
}

pub fn set_desktop_wallpaper(image_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
        };
        let wide: Vec<u16> = image_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_ptr() as *mut _),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
            .map_err(|e| format!("Failed to set wallpaper: {}", e))?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = image_path;
        Ok(())
    }
}

/// The folders Windows pins to Quick access out of the box.
pub fn default_quick_access() -> Vec<PathBuf> {
    [
        dirs::desktop_dir(),
        dirs::download_dir(),
        dirs::document_dir(),
        dirs::picture_dir(),
        dirs::audio_dir(),
        dirs::video_dir(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Explorer order: folders lead when ascending and trail when descending.
pub fn sort_entries(entries: &mut [DirEntryItem], col: SortColumn, dir: SortDir) {
    entries.sort_by(|a, b| {
        let ord = b
            .is_dir
            .cmp(&a.is_dir)
            .then_with(|| match col {
                SortColumn::Name => std::cmp::Ordering::Equal,
                SortColumn::Size => a.size_bytes.cmp(&b.size_bytes),
                SortColumn::Kind => a.extension.cmp(&b.extension),
                SortColumn::Modified => a.modified_secs.cmp(&b.modified_secs),
            })
            .then_with(|| natural_cmp(&a.name, &b.name));
        match dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        }
    });
}

/// The heading an item falls under when grouped. `now` is a Unix time.
pub fn group_label(e: &DirEntryItem, by: GroupBy, now: i64) -> String {
    match by {
        GroupBy::None => String::new(),
        GroupBy::Name => {
            let c = e.name.chars().next().unwrap_or(' ').to_ascii_uppercase();
            match c {
                '0'..='9' => "0 - 9".into(),
                'A'..='H' => "A - H".into(),
                'I'..='P' => "I - P".into(),
                'Q'..='Z' => "Q - Z".into(),
                _ => "Other".into(),
            }
        }
        GroupBy::Modified => {
            let days = (now - e.modified_secs) / 86_400;
            match days {
                i64::MIN..=0 => "Today",
                1 => "Yesterday",
                2..=6 => "Earlier this week",
                7..=13 => "Last week",
                14..=30 => "Earlier this month",
                31..=364 => "Earlier this year",
                _ => "A long time ago",
            }
            .into()
        }
        GroupBy::Kind => crate::shell::type_name(&e.extension, e.is_dir),
        GroupBy::Size => {
            const MB: u64 = 1024 * 1024;
            if e.is_dir {
                "Unspecified"
            } else if e.size_bytes == 0 {
                "Empty (0 KB)"
            } else if e.size_bytes <= 16 * 1024 {
                "Tiny (0 - 16 KB)"
            } else if e.size_bytes <= MB {
                "Small (16 KB - 1 MB)"
            } else if e.size_bytes <= 128 * MB {
                "Medium (1 - 128 MB)"
            } else if e.size_bytes <= 1024 * MB {
                "Large (128 MB - 1 GB)"
            } else {
                "Huge (>1 GB)"
            }
            .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_folder_drops_both_tar_extensions() {
        assert_eq!(archive_stem(Path::new("/x/pack.tar.gz")), "pack");
        assert_eq!(archive_stem(Path::new("/x/My Files.rar")), "My Files");
    }

    fn entry(name: &str, is_dir: bool, size: u64) -> DirEntryItem {
        DirEntryItem {
            name: name.into(),
            path: PathBuf::from(name),
            is_dir,
            is_hidden: false,
            extension: String::new(),
            size_bytes: size,
            modified_secs: 0,
        }
    }

    #[test]
    fn folders_lead_ascending_and_trail_descending() {
        let mut v = vec![
            entry("b10", false, 1),
            entry("z", true, 0),
            entry("b2", false, 9),
        ];
        sort_entries(&mut v, SortColumn::Name, SortDir::Asc);
        assert_eq!(
            v.iter().map(|e| &e.name[..]).collect::<Vec<_>>(),
            ["z", "b2", "b10"]
        );
        sort_entries(&mut v, SortColumn::Name, SortDir::Desc);
        assert_eq!(
            v.iter().map(|e| &e.name[..]).collect::<Vec<_>>(),
            ["b10", "b2", "z"]
        );
    }
}
