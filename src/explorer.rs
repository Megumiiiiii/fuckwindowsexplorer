use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::models::{ClipboardOp, DirEntryItem, FileClipboard, SortColumn, SortDir};

#[cfg(target_os = "windows")]
use std::os::windows::fs::MetadataExt;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn read_directory(path: &Path, show_hidden: bool) -> Result<Vec<DirEntryItem>, String> {
    let rd = std::fs::read_dir(path)
        .map_err(|e| format!("Cannot open {}: {}", path.display(), e))?;
    let mut items = Vec::new();

    for entry in rd.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        let item_path = entry.path();
        let meta = entry.metadata().ok();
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

pub fn sort_entries(entries: &mut [DirEntryItem], col: SortColumn, dir: SortDir) {
    entries.sort_by(|a, b| {
        // Always group folders before files
        let dir_ord = b.is_dir.cmp(&a.is_dir);
        if dir_ord != std::cmp::Ordering::Equal {
            return dir_ord;
        }
        let ord = match col {
            SortColumn::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortColumn::Size => a.size_bytes.cmp(&b.size_bytes),
            SortColumn::Kind => a.extension.cmp(&b.extension),
            SortColumn::Modified => a.modified_secs.cmp(&b.modified_secs),
        };
        match dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        }
    });
}

pub fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/C", "start", "", &path.to_string_lossy()]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.spawn()
            .map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

pub fn reveal_in_windows_explorer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.to_string_lossy()))
            .spawn()
            .map_err(|e| format!("Failed to open Windows Explorer: {}", e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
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
            .args(["-NoExit", "-Command", &format!("Set-Location -LiteralPath '{}'", dir_str.replace('\'', "''"))])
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

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Folder name cannot be empty.".to_string());
    }
    let target = parent.join(trimmed);
    std::fs::create_dir(&target)
        .map_err(|e| format!("Could not create folder {}: {}", target.display(), e))?;
    Ok(target)
}

pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("File name cannot be empty.".to_string());
    }
    let target = parent.join(trimmed);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| format!("Could not create file {}: {}", target.display(), e))?;
    Ok(target)
}

pub fn rename_item(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Cannot rename root path.".to_string())?;
    let target = parent.join(trimmed);
    std::fs::rename(path, &target)
        .map_err(|e| format!("Could not rename to {}: {}", target.display(), e))?;
    Ok(target)
}

fn unique_dest_path(dest_dir: &Path, file_name: &str) -> PathBuf {
    let initial = dest_dir.join(file_name);
    if !initial.exists() {
        return initial;
    }
    let p = Path::new(file_name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| file_name.to_string());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 1..1000 {
        let candidate = if i == 1 {
            dest_dir.join(format!("{} (Copy){}", stem, ext))
        } else {
            dest_dir.join(format!("{} (Copy {}){}", stem, i, ext))
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    initial
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let rd = std::fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in rd.filter_map(|e| e.ok()) {
        let s = entry.path();
        let d = dst.join(entry.file_name());
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        if ft.is_dir() {
            copy_dir_recursive(&s, &d)?;
        } else if ft.is_file() {
            std::fs::copy(&s, &d).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn paste_items(clipboard: &FileClipboard, dest_dir: &Path) -> Result<usize, String> {
    let mut count = 0usize;
    for src in &clipboard.paths {
        if !src.exists() {
            continue;
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let dst = match clipboard.op {
            ClipboardOp::Copy => unique_dest_path(dest_dir, &name),
            ClipboardOp::Cut => {
                if src.parent() == Some(dest_dir) {
                    continue;
                }
                dest_dir.join(&name)
            }
        };

        match clipboard.op {
            ClipboardOp::Copy => {
                if src.is_dir() {
                    copy_dir_recursive(src, &dst)?;
                } else {
                    std::fs::copy(src, &dst)
                        .map_err(|e| format!("Failed to copy {}: {}", src.display(), e))?;
                }
            }
            ClipboardOp::Cut => {
                if std::fs::rename(src, &dst).is_err() {
                    if src.is_dir() {
                        copy_dir_recursive(src, &dst)?;
                        std::fs::remove_dir_all(src).map_err(|e| e.to_string())?;
                    } else {
                        std::fs::copy(src, &dst).map_err(|e| e.to_string())?;
                        std::fs::remove_file(src).map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        count += 1;
    }
    Ok(count)
}

pub fn quick_access_paths() -> Vec<(&'static str, PathBuf)> {
    let mut list = Vec::new();
    if let Some(p) = dirs::home_dir() {
        list.push(("Home", p));
    }
    if let Some(p) = dirs::desktop_dir() {
        list.push(("Desktop", p));
    }
    if let Some(p) = dirs::download_dir() {
        list.push(("Downloads", p));
    }
    if let Some(p) = dirs::document_dir() {
        list.push(("Documents", p));
    }
    if let Some(p) = dirs::picture_dir() {
        list.push(("Pictures", p));
    }
    if let Some(p) = dirs::video_dir() {
        list.push(("Videos", p));
    }
    if let Some(p) = dirs::audio_dir() {
        list.push(("Music", p));
    }
    list
}

pub fn read_text_preview(path: &Path, max_bytes: usize) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let is_text = matches!(
        ext.as_str(),
        "txt" | "md"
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

pub fn extract_archive(archive_path: &Path, into_subfolder: bool) -> Result<PathBuf, String> {
    let parent = archive_path
        .parent()
        .ok_or_else(|| "Archive has no parent directory.".to_string())?;
    let dest = if into_subfolder {
        let stem = archive_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Extracted".to_string());
        parent.join(stem)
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
    let first = paths.first().ok_or_else(|| "No files selected.".to_string())?;
    let parent = first
        .parent()
        .ok_or_else(|| "Item has no parent directory.".to_string())?;
    let stem = first
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".to_string());
    let zip_path = unique_dest_path(parent, &format!("{}.zip", stem));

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

pub fn show_properties_dialog(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

        let verb: Vec<u16> = "properties\0".encode_utf16().collect();
        let file: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOW.0,
            ..Default::default()
        };

        unsafe {
            ShellExecuteExW(&mut info)
                .map_err(|e| format!("Failed to open Properties: {}", e))?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

pub fn create_desktop_shortcut(target: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let desktop = dirs::desktop_dir().ok_or_else(|| "Desktop folder not found.".to_string())?;
        let name = target
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Shortcut".to_string());
        let lnk = desktop.join(format!("{} - Shortcut.lnk", name));
        let ps = format!(
            "$ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut('{}'); $s.TargetPath = '{}'; $s.Save()",
            lnk.to_string_lossy().replace('\'', "''"),
            target.to_string_lossy().replace('\'', "''")
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("Failed to create Desktop shortcut.".to_string())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        Ok(())
    }
}

pub fn send_to_folder(paths: &[PathBuf], dest_dir: &Path) -> Result<usize, String> {
    paste_items(
        &FileClipboard {
            op: ClipboardOp::Copy,
            paths: paths.to_vec(),
        },
        dest_dir,
    )
}
