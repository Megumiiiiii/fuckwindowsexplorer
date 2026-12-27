use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use rayon::prelude::*;
use sysinfo::{ProcessesToUpdate, System};
use walkdir::WalkDir;

use crate::models::{AppSettings, CleanableItem, CleanupCategory, SafetyTier, ScanResult};
use crate::purge::disk::{build_storage_overview, dir_size};
use crate::purge::safety::is_protected_path;

fn running_process_names() -> HashSet<String> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    sys.processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_lowercase())
        .collect()
}

fn format_modified(path: &Path) -> Option<String> {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(|st| {
            let dt: DateTime<Utc> = st.into();
            dt.to_rfc3339()
        })
}

fn is_older_than_days(path: &Path, days: u64) -> bool {
    if days == 0 {
        return true;
    }
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(days * 86_400))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    match std::fs::metadata(path).and_then(|m| m.modified()) {
        Ok(mod_time) => mod_time <= cutoff,
        Err(_) => false,
    }
}

fn build_dir_item(
    name: String,
    path: PathBuf,
    detail: &str,
    selected_by_default: bool,
    never_touch: &[String],
) -> Option<CleanableItem> {
    if !path.exists() || is_protected_path(&path, never_touch) {
        return None;
    }
    let size = dir_size(&path);
    if size == 0 {
        return None;
    }
    Some(CleanableItem {
        id: path.to_string_lossy().to_string(),
        name,
        path: path.to_string_lossy().to_string(),
        size_bytes: size,
        is_dir: path.is_dir(),
        modified_at: format_modified(&path),
        detail: detail.to_string(),
        selected_by_default,
    })
}

fn scan_app_caches(running: &HashSet<String>, settings: &AppSettings) -> CleanupCategory {
    let mut targets: Vec<(String, PathBuf, &'static str)> = Vec::new();
    let mut skipped_running = Vec::new();

    if let Some(roaming) = dirs::config_dir() {
        let app_targets: &[(&str, &str, &[&str])] = &[
            ("Discord Cache", "discord\\Cache\\Cache_Data", &["discord.exe"]),
            ("Discord Code Cache", "discord\\Code Cache", &["discord.exe"]),
            ("Slack Cache", "Slack\\Cache\\Cache_Data", &["slack.exe"]),
            ("VS Code Cache", "Code\\Cache\\Cache_Data", &["code.exe"]),
            ("VS Code CachedData", "Code\\CachedData", &["code.exe"]),
            ("Spotify Storage Cache", "Spotify\\Storage", &["spotify.exe"]),
        ];

        for (label, rel, procs) in app_targets {
            let is_running = settings.skip_running_apps && procs.iter().any(|p| running.contains(*p));
            if is_running {
                skipped_running.push(label.to_string());
                continue;
            }
            targets.push((
                label.to_string(),
                roaming.join(rel),
                "Application cache that rebuilds automatically on next launch.",
            ));
        }
    }

    if let Some(local) = dirs::data_local_dir() {
        targets.push((
            "Windows Crash Dumps".into(),
            local.join("CrashDumps"),
            "Crash dump diagnostics left behind after app crashes.",
        ));
        targets.push((
            "DirectX Shader Cache (D3DSCache)".into(),
            local.join("D3DSCache"),
            "DirectX shader cache; Windows regenerates shaders as needed.",
        ));
    }

    let mut items: Vec<CleanableItem> = targets
        .into_par_iter()
        .filter_map(|(name, path, detail)| {
            build_dir_item(name, path, detail, true, &settings.never_touch)
        })
        .collect();

    let temp_dir = std::env::temp_dir();
    if temp_dir.exists() {
        if let Ok(rd) = std::fs::read_dir(&temp_dir) {
            let entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
            let (temp_size, temp_count): (u64, usize) = entries
                .into_par_iter()
                .map(|entry| {
                    let p = entry.path();
                    if is_protected_path(&p, &settings.never_touch) {
                        return (0u64, 0usize);
                    }
                    let s = if p.is_dir() {
                        dir_size(&p)
                    } else {
                        entry.metadata().map(|m| m.len()).unwrap_or(0)
                    };
                    if s > 0 {
                        (s, 1)
                    } else {
                        (0, 0)
                    }
                })
                .reduce(|| (0, 0), |a, b| (a.0.saturating_add(b.0), a.1 + b.1));

            if temp_size > 0 {
                items.push(CleanableItem {
                    id: temp_dir.to_string_lossy().to_string(),
                    name: format!("Windows User Temp ({} items)", temp_count),
                    path: temp_dir.to_string_lossy().to_string(),
                    size_bytes: temp_size,
                    is_dir: true,
                    modified_at: format_modified(&temp_dir),
                    detail: "Temporary scratch files created by Windows apps.".into(),
                    selected_by_default: true,
                });
            }
        }
    }

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    CleanupCategory {
        id: "app-caches".into(),
        title: "App caches & temp files".into(),
        description: "Temporary files and caches from closed apps. Running apps are skipped."
            .into(),
        icon: "layers".into(),
        tier: SafetyTier::Safe,
        group: "system".into(),
        total_bytes,
        items,
        skipped_running,
    }
}

fn scan_browser_caches(running: &HashSet<String>, settings: &AppSettings) -> CleanupCategory {
    let mut targets: Vec<(String, PathBuf, &'static str)> = Vec::new();
    let mut skipped_running = Vec::new();

    if let Some(local) = dirs::data_local_dir() {
        let browsers: &[(&str, &str, &str)] = &[
            (
                "Google Chrome Cache",
                "Google\\Chrome\\User Data\\Default\\Cache\\Cache_Data",
                "chrome.exe",
            ),
            (
                "Google Chrome Code Cache",
                "Google\\Chrome\\User Data\\Default\\Code Cache",
                "chrome.exe",
            ),
            (
                "Microsoft Edge Cache",
                "Microsoft\\Edge\\User Data\\Default\\Cache\\Cache_Data",
                "msedge.exe",
            ),
            (
                "Brave Browser Cache",
                "BraveSoftware\\Brave-Browser\\User Data\\Default\\Cache\\Cache_Data",
                "brave.exe",
            ),
            (
                "Vivaldi Cache",
                "Vivaldi\\User Data\\Default\\Cache\\Cache_Data",
                "vivaldi.exe",
            ),
            (
                "Opera GX / Opera Cache",
                "Opera Software\\Opera GX Stable\\Cache\\Cache_Data",
                "opera.exe",
            ),
        ];

        for (label, rel, proc_name) in browsers {
            if settings.skip_running_apps && running.contains(*proc_name) {
                skipped_running.push(label.to_string());
                continue;
            }
            targets.push((
                label.to_string(),
                local.join(rel),
                "Cached web assets only. Bookmarks, passwords, cookies, and history stay untouched.",
            ));
        }

        let ff_profiles = local.join("Mozilla\\Firefox\\Profiles");
        if ff_profiles.exists() {
            if settings.skip_running_apps && running.contains("firefox.exe") {
                skipped_running.push("Firefox Cache".into());
            } else if let Ok(entries) = std::fs::read_dir(ff_profiles) {
                for entry in entries.filter_map(|e| e.ok()) {
                    targets.push((
                        format!("Firefox Cache ({})", entry.file_name().to_string_lossy()),
                        entry.path().join("cache2"),
                        "Firefox HTTP cache. Bookmarks, logins, and tabs stay untouched.",
                    ));
                }
            }
        }
    }

    let mut items: Vec<CleanableItem> = targets
        .into_par_iter()
        .filter_map(|(name, path, detail)| {
            build_dir_item(name, path, detail, true, &settings.never_touch)
        })
        .collect();

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    CleanupCategory {
        id: "browser-caches".into(),
        title: "Browser caches".into(),
        description: "Cached web images and scripts. Passwords, cookies, and sessions are never touched.".into(),
        icon: "globe".into(),
        tier: SafetyTier::Safe,
        group: "system".into(),
        total_bytes,
        items,
        skipped_running,
    }
}

fn scan_gpu_shader_caches(settings: &AppSettings) -> CleanupCategory {
    let mut targets: Vec<(String, PathBuf, &'static str)> = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        targets.extend([
            ("NVIDIA DXCache".into(), local.join("NVIDIA\\DXCache"), "Compiled GPU shader cache. Games recompile shaders automatically."),
            ("NVIDIA GLCache".into(), local.join("NVIDIA\\GLCache"), "Compiled GPU shader cache. Games recompile shaders automatically."),
            ("AMD DxCache".into(), local.join("AMD\\DxCache"), "Compiled GPU shader cache. Games recompile shaders automatically."),
            ("AMD GLcache".into(), local.join("AMD\\GLCache"), "Compiled GPU shader cache. Games recompile shaders automatically."),
        ]);
    }
    if let Some(home) = dirs::home_dir() {
        targets.push((
            "NVIDIA LocalLow DXCache".into(),
            home.join("AppData\\LocalLow\\NVIDIA\\PerDriverVersion\\DXCache"),
            "Compiled NVIDIA DirectX shaders.",
        ));
    }

    let mut items: Vec<CleanableItem> = targets
        .into_par_iter()
        .filter_map(|(name, path, detail)| {
            build_dir_item(name, path, detail, true, &settings.never_touch)
        })
        .collect();

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    CleanupCategory {
        id: "gpu-shaders".into(),
        title: "GPU shader caches".into(),
        description: "Compiled DirectX and OpenGL shaders from NVIDIA and AMD drivers.".into(),
        icon: "cpu".into(),
        tier: SafetyTier::Safe,
        group: "system".into(),
        total_bytes,
        items,
        skipped_running: vec![],
    }
}

fn scan_package_manager_caches(settings: &AppSettings) -> CleanupCategory {
    let mut targets: Vec<(String, PathBuf, &'static str)> = Vec::new();
    let home = dirs::home_dir();
    let local = dirs::data_local_dir();
    let roaming = dirs::config_dir();

    if let Some(ref l) = local {
        targets.extend([
            ("npm cache".into(), l.join("npm-cache"), "Downloaded npm tarballs; npm re-fetches packages automatically."),
            ("pnpm store".into(), l.join("pnpm\\store"), "Content-addressable pnpm package cache."),
            ("Yarn cache".into(), l.join("Yarn\\Cache"), "Downloaded Yarn package archives."),
            ("pip cache".into(), l.join("pip\\Cache"), "Downloaded Python wheels and HTTP cache."),
            ("uv cache".into(), l.join("uv\\cache"), "Downloaded Python packages cached by uv."),
            ("NuGet HTTP cache".into(), l.join("NuGet\\v3-cache"), ".NET NuGet download cache."),
            ("Go build cache".into(), l.join("go-build"), "Go compiler object cache."),
        ]);
    }
    if let Some(ref r) = roaming {
        targets.push((
            "npm cache (Roaming)".into(),
            r.join("npm-cache"),
            "Downloaded npm packages in AppData\\Roaming.",
        ));
    }
    if let Some(ref h) = home {
        targets.extend([
            ("Cargo registry cache".into(), h.join(".cargo\\registry\\cache"), "Downloaded Rust crate archives (.crate files)."),
            ("Gradle caches".into(), h.join(".gradle\\caches"), "Downloaded Gradle artifacts and wrapper distributions."),
            ("Bun install cache".into(), h.join(".bun\\install\\cache"), "Downloaded Bun package cache."),
        ]);
    }

    let mut items: Vec<CleanableItem> = targets
        .into_par_iter()
        .filter_map(|(name, path, detail)| {
            build_dir_item(name, path, detail, true, &settings.never_touch)
        })
        .collect();

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    CleanupCategory {
        id: "package-caches".into(),
        title: "Package manager caches".into(),
        description: "Downloaded packages that npm, pnpm, pip, uv, Cargo, Gradle, and NuGet can fetch again.".into(),
        icon: "package".into(),
        tier: SafetyTier::Safe,
        group: "dev".into(),
        total_bytes,
        items,
        skipped_running: vec![],
    }
}

fn scan_ai_ml_caches(settings: &AppSettings) -> CleanupCategory {
    let mut targets: Vec<(String, PathBuf, &'static str)> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        targets.extend([
            ("Hugging Face Hub Cache".into(), home.join(".cache\\huggingface\\hub"), "Cached Hugging Face models & tokenizers. Re-downloading large models takes time."),
            ("Ollama Models".into(), home.join(".ollama\\models"), "Local LLM weights managed by Ollama. Review before removing."),
            ("LM Studio Models".into(), home.join(".cache\\lm-studio\\models"), "Local GGUF models downloaded via LM Studio."),
            ("PyTorch Hub Cache".into(), home.join(".cache\\torch"), "Pretrained PyTorch weights and TorchInductor caches."),
            ("Whisper / FastEmbed Cache".into(), home.join(".cache\\whisper"), "Downloaded local speech/embedding model weights."),
        ]);
    }

    let mut items: Vec<CleanableItem> = targets
        .into_par_iter()
        .filter_map(|(name, path, detail)| {
            build_dir_item(name, path, detail, false, &settings.never_touch)
        })
        .collect();

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    CleanupCategory {
        id: "ai-ml-caches".into(),
        title: "Local AI & ML model caches".into(),
        description: "Hugging Face, Ollama, LM Studio, and PyTorch model weights. Check before removing.".into(),
        icon: "sparkles".into(),
        tier: SafetyTier::Review,
        group: "ai".into(),
        total_bytes,
        items,
        skipped_running: vec![],
    }
}

fn has_sibling_with_ext(parent: &Path, ext: &str) -> bool {
    if let Ok(entries) = std::fs::read_dir(parent) {
        for e in entries.filter_map(|e| e.ok()) {
            if let Some(file_ext) = e.path().extension() {
                if file_ext.to_string_lossy().eq_ignore_ascii_case(ext) {
                    return true;
                }
            }
        }
    }
    false
}

fn scan_dev_project_folders_in(root_dir: &Path, settings: &AppSettings) -> Vec<CleanupCategory> {
    if !root_dir.exists() {
        return vec![];
    }

    let skip_top: HashSet<&str> = [
        "appdata", "pictures", "videos", "music", "contacts", "favorites", "links", "searches",
        "saved games", "windows", "program files", "program files (x86)", "$recycle.bin",
        "system volume information", ".git", ".cargo", ".rustup", ".gradle", ".nuget",
    ]
    .into_iter()
    .collect();

    let generated_ancestors: HashSet<&str> = [
        "node_modules", ".venv", "venv", "target", ".next", ".nuxt", "vendor", ".git",
        "__pycache__",
    ]
    .into_iter()
    .collect();

    let top_dirs: Vec<PathBuf> = match std::fs::read_dir(root_dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_type()
                    .map(|ft| ft.is_dir() && !ft.is_symlink())
                    .unwrap_or(false)
            })
            .map(|e| e.path())
            .filter(|p| {
                let lower = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                !skip_top.contains(lower.as_str()) && !is_protected_path(p, &settings.never_touch)
            })
            .collect(),
        Err(_) => return vec![],
    };

    let matches: Vec<(usize, CleanableItem)> = top_dirs
        .into_par_iter()
        .flat_map(|top_dir| {
            let mut local_candidates: Vec<(usize, PathBuf, String, &'static str)> = Vec::new();
            let mut it = WalkDir::new(&top_dir)
                .max_depth(5)
                .follow_links(false)
                .into_iter();

            while let Some(Ok(entry)) = it.next() {
                if !entry.file_type().is_dir() {
                    continue;
                }
                let path = entry.path();
                let name = entry.file_name().to_string_lossy();
                let lower = name.to_lowercase();

                if lower == ".git" || is_protected_path(path, &settings.never_touch) {
                    it.skip_current_dir();
                    continue;
                }

                let Some(parent) = path.parent() else {
                    continue;
                };

                let matched: Option<(usize, &'static str)> = match lower.as_str() {
                    "node_modules" if parent.join("package.json").is_file() => Some((
                        0,
                        "Node.js dependencies beside package.json. Run npm/pnpm install to restore.",
                    )),
                    ".next" | ".nuxt" | ".svelte-kit" | ".angular" | ".turbo" | ".parcel-cache"
                        if parent.join("package.json").is_file() =>
                    {
                        Some((
                            1,
                            "Web framework build cache beside package.json. Rebuilt on next dev/build.",
                        ))
                    }
                    "target" if parent.join("Cargo.toml").is_file() => Some((
                        2,
                        "Rust Cargo build artifacts beside Cargo.toml. Rebuilt with cargo build.",
                    )),
                    ".venv" | "venv" | "env" if path.join("pyvenv.cfg").is_file() => {
                        Some((3, "Python virtual environment (verified via pyvenv.cfg)."))
                    }
                    "obj" | "bin"
                        if has_sibling_with_ext(parent, "csproj")
                            || has_sibling_with_ext(parent, "fsproj") =>
                    {
                        Some((
                            4,
                            ".NET build output beside .csproj/.fsproj. Rebuilt with dotnet build.",
                        ))
                    }
                    "build" | ".gradle"
                        if parent.join("build.gradle").is_file()
                            || parent.join("build.gradle.kts").is_file() =>
                    {
                        Some((4, "Gradle build output beside build.gradle."))
                    }
                    "library"
                        if parent
                            .join("ProjectSettings")
                            .join("ProjectVersion.txt")
                            .is_file() =>
                    {
                        Some((
                            4,
                            "Unity Library cache beside ProjectSettings/ProjectVersion.txt.",
                        ))
                    }
                    _ => None,
                };

                if let Some((bucket_idx, detail)) = matched {
                    if is_older_than_days(parent, settings.dev_stale_days) {
                        let project_name = parent
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "Project".into());
                        local_candidates.push((
                            bucket_idx,
                            path.to_path_buf(),
                            format!("{}/{}", project_name, name),
                            detail,
                        ));
                    }
                    it.skip_current_dir();
                    continue;
                }

                if generated_ancestors.contains(lower.as_str()) {
                    it.skip_current_dir();
                }
            }

            local_candidates
                .into_par_iter()
                .filter_map(|(bucket_idx, path, label, detail)| {
                    let size = dir_size(&path);
                    if size == 0 {
                        return None;
                    }
                    Some((
                        bucket_idx,
                        CleanableItem {
                            id: path.to_string_lossy().to_string(),
                            name: label,
                            path: path.to_string_lossy().to_string(),
                            size_bytes: size,
                            is_dir: true,
                            modified_at: format_modified(&path),
                            detail: detail.to_string(),
                            selected_by_default: false,
                        },
                    ))
                })
                .collect::<Vec<_>>()
        })
        .collect();

    let mut buckets: [Vec<CleanableItem>; 5] = Default::default();
    for (idx, item) in matches {
        buckets[idx].push(item);
    }

    let [node_items, web_items, rust_items, py_items, other_items] = buckets;
    let mut categories = Vec::new();
    let specs = [
        (
            "node-modules",
            "Old node_modules folders",
            format!(
                "Dependency folders in projects untouched for {}+ days. Run npm install to bring them back.",
                settings.dev_stale_days
            ),
            "folder-code",
            node_items,
        ),
        (
            "web-build-caches",
            "Old web framework caches",
            "Next.js, Nuxt, SvelteKit, Angular, Turbo, and Parcel build caches.".into(),
            "zap",
            web_items,
        ),
        (
            "rust-target",
            "Old Rust build folders",
            "Cargo target/ directories verified beside Cargo.toml.".into(),
            "wrench",
            rust_items,
        ),
        (
            "python-envs",
            "Old Python virtual environments",
            "Verified virtual environments containing pyvenv.cfg.".into(),
            "terminal",
            py_items,
        ),
        (
            "other-builds",
            "Other build artifacts (.NET, Gradle, Unity)",
            "Marker-verified build folders from .NET, JVM, and game engines.".into(),
            "boxes",
            other_items,
        ),
    ];

    for (id, title, description, icon, mut items) in specs {
        if items.is_empty() {
            continue;
        }
        items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
        let total_bytes = items.iter().map(|i| i.size_bytes).sum();
        categories.push(CleanupCategory {
            id: id.into(),
            title: title.into(),
            description,
            icon: icon.into(),
            tier: SafetyTier::Review,
            group: "dev".into(),
            total_bytes,
            items,
            skipped_running: vec![],
        });
    }

    categories
}

fn scan_downloads_installers(settings: &AppSettings) -> Option<CleanupCategory> {
    let downloads = dirs::download_dir()?;
    if !downloads.exists() {
        return None;
    }
    let installer_exts: HashSet<&str> = ["exe", "msi", "msix", "iso", "cab"].into_iter().collect();
    let mut items = Vec::new();

    if let Ok(entries) = std::fs::read_dir(&downloads) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if !path.is_file() || is_protected_path(&path, &settings.never_touch) {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !installer_exts.contains(ext.to_lowercase().as_str()) {
                continue;
            }
            if !is_older_than_days(&path, 14) {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if size == 0 {
                continue;
            }
            items.push(CleanableItem {
                id: path.to_string_lossy().to_string(),
                name: entry.file_name().to_string_lossy().to_string(),
                path: path.to_string_lossy().to_string(),
                size_bytes: size,
                is_dir: false,
                modified_at: format_modified(&path),
                detail: "Older installer in Downloads (14+ days). Safe if app is already installed.".into(),
                selected_by_default: false,
            });
        }
    }

    if items.is_empty() {
        return None;
    }

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    Some(CleanupCategory {
        id: "downloads-installers".into(),
        title: "Old installers in Downloads".into(),
        description: "Setup .exe, .msi, and .iso files older than 14 days.".into(),
        icon: "download".into(),
        tier: SafetyTier::Review,
        group: "system".into(),
        total_bytes,
        items,
        skipped_running: vec![],
    })
}

fn scan_secondary_drive_temp_files(root: &Path, settings: &AppSettings) -> Option<CleanupCategory> {
    let temp_exts: HashSet<&str> = ["tmp", "temp", "crdownload", "part", "partial", "dmp"]
        .into_iter()
        .collect();
    let skip_dirs: HashSet<&str> = ["$recycle.bin", "system volume information", ".git", "node_modules"]
        .into_iter()
        .collect();

    let top_entries: Vec<PathBuf> = match std::fs::read_dir(root) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| !e.file_type().map(|ft| ft.is_symlink()).unwrap_or(true))
            .map(|e| e.path())
            .collect(),
        Err(_) => return None,
    };

    let mut items: Vec<CleanableItem> = top_entries
        .into_par_iter()
        .flat_map(|seed| {
            let mut local = Vec::new();
            let mut it = WalkDir::new(&seed)
                .max_depth(5)
                .follow_links(false)
                .into_iter();
            while let Some(Ok(entry)) = it.next() {
                let p = entry.path();
                if entry.file_type().is_dir() {
                    let lower = entry.file_name().to_string_lossy().to_lowercase();
                    if skip_dirs.contains(lower.as_str()) {
                        it.skip_current_dir();
                    }
                    continue;
                }
                if !entry.file_type().is_file() || is_protected_path(p, &settings.never_touch) {
                    continue;
                }
                let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !temp_exts.contains(ext.to_lowercase().as_str()) {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if size == 0 {
                    continue;
                }
                local.push(CleanableItem {
                    id: p.to_string_lossy().to_string(),
                    name: entry.file_name().to_string_lossy().to_string(),
                    path: p.to_string_lossy().to_string(),
                    size_bytes: size,
                    is_dir: false,
                    modified_at: format_modified(p),
                    detail: "Temporary file, crash dump, or unfinished download on this drive.".into(),
                    selected_by_default: true,
                });
            }
            local
        })
        .collect();

    if items.is_empty() {
        return None;
    }

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    items.truncate(120);
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    Some(CleanupCategory {
        id: "drive-temp-files".into(),
        title: format!("Temp & partial files on {}", root.display()),
        description: "Temporary .tmp, .dmp, and unfinished download files on this drive.".into(),
        icon: "layers".into(),
        tier: SafetyTier::Safe,
        group: "system".into(),
        total_bytes,
        items,
        skipped_running: vec![],
    })
}

pub fn run_full_scan(drive_mount: Option<&str>, settings: &AppSettings) -> ScanResult {
    let is_system_drive = drive_mount
        .map(|m| m.to_lowercase().starts_with("c:"))
        .unwrap_or(true);

    if !is_system_drive {
        let mount = drive_mount.unwrap_or("D:\\");
        let root = Path::new(mount);
        let (temp_cat, dev_cats) = rayon::join(
            || scan_secondary_drive_temp_files(root, settings),
            || scan_dev_project_folders_in(root, settings),
        );

        let measured_caches = temp_cat.as_ref().map(|c| c.total_bytes).unwrap_or(0);
        let measured_dev: u64 = dev_cats.iter().map(|c| c.total_bytes).sum();

        let mut categories = Vec::new();
        if let Some(t) = temp_cat {
            categories.push(t);
        }
        categories.extend(dev_cats);

        let overview = build_storage_overview(drive_mount, measured_caches, measured_dev);
        return ScanResult {
            overview,
            categories,
            scanned_at: Utc::now().to_rfc3339(),
        };
    }

    let running = running_process_names();
    let home = dirs::home_dir();

    let (((app_caches, browser_caches), (pkg_caches, gpu_caches)), ((dev_cats, ai_cat), dl_cat)) =
        rayon::join(
            || {
                rayon::join(
                    || {
                        rayon::join(
                            || scan_app_caches(&running, settings),
                            || scan_browser_caches(&running, settings),
                        )
                    },
                    || {
                        rayon::join(
                            || scan_package_manager_caches(settings),
                            || scan_gpu_shader_caches(settings),
                        )
                    },
                )
            },
            || {
                rayon::join(
                    || {
                        rayon::join(
                            || {
                                home.as_deref()
                                    .map(|h| scan_dev_project_folders_in(h, settings))
                                    .unwrap_or_default()
                            },
                            || scan_ai_ml_caches(settings),
                        )
                    },
                    || scan_downloads_installers(settings),
                )
            },
        );

    let measured_caches =
        app_caches.total_bytes + browser_caches.total_bytes + gpu_caches.total_bytes;

    let mut categories = Vec::new();
    for cat in [app_caches, browser_caches, pkg_caches, gpu_caches] {
        if cat.total_bytes > 0 || !cat.skipped_running.is_empty() {
            categories.push(cat);
        }
    }

    let measured_dev: u64 =
        dev_cats.iter().map(|c| c.total_bytes).sum::<u64>() + ai_cat.total_bytes;

    categories.extend(dev_cats);
    if ai_cat.total_bytes > 0 {
        categories.push(ai_cat);
    }
    if let Some(dl) = dl_cat {
        categories.push(dl);
    }

    let overview = build_storage_overview(drive_mount, measured_caches, measured_dev);

    ScanResult {
        overview,
        categories,
        scanned_at: Utc::now().to_rfc3339(),
    }
}
