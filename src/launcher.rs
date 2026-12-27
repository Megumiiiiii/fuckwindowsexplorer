use std::collections::HashSet;
use std::path::PathBuf;
use walkdir::WalkDir;

use crate::indexer;
use crate::models::CompactIndex;

#[derive(Debug, Clone)]
pub enum LauncherEntryKind {
    App,
    Command(&'static str),
    Math(String),
    File { is_dir: bool, extension: String },
}

#[derive(Debug, Clone)]
pub struct LauncherItem {
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub kind: LauncherEntryKind,
    pub score: i32,
}

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub name_lower: String,
    pub path: String,
}

pub fn scan_installed_apps() -> Vec<InstalledApp> {
    let mut roots: Vec<PathBuf> = Vec::new();
    roots.push(PathBuf::from(
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
    ));
    if let Some(roaming) = dirs::config_dir() {
        roots.push(roaming.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(desktop) = dirs::desktop_dir() {
        roots.push(desktop);
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut apps: Vec<InstalledApp> = Vec::new();

    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(&root)
            .max_depth(4)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "lnk" | "url" | "exe") {
                continue;
            }
            let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            let lower = stem.to_ascii_lowercase();
            if lower.contains("uninstall") || lower.is_empty() {
                continue;
            }
            if seen.insert(lower.clone()) {
                apps.push(InstalledApp {
                    name: stem,
                    name_lower: lower,
                    path: path.to_string_lossy().to_string(),
                });
            }
        }
    }

    apps.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    apps
}

// Small recursive-descent math evaluator for Keypirinha-style `= 12 * (3 + 4)`
struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut val = self.parse_term()?;
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                break;
            }
            match self.bytes[self.pos] {
                b'+' => {
                    self.pos += 1;
                    val += self.parse_term()?;
                }
                b'-' => {
                    self.pos += 1;
                    val -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(val)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut val = self.parse_factor()?;
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                break;
            }
            match self.bytes[self.pos] {
                b'*' => {
                    self.pos += 1;
                    val *= self.parse_factor()?;
                }
                b'/' => {
                    self.pos += 1;
                    let d = self.parse_factor()?;
                    if d == 0.0 {
                        return None;
                    }
                    val /= d;
                }
                _ => break,
            }
        }
        Some(val)
    }

    fn parse_factor(&mut self) -> Option<f64> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return None;
        }
        match self.bytes[self.pos] {
            b'(' => {
                self.pos += 1;
                let v = self.parse_expr()?;
                self.skip_ws();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b')' {
                    self.pos += 1;
                    Some(v)
                } else {
                    None
                }
            }
            b'-' => {
                self.pos += 1;
                Some(-self.parse_factor()?)
            }
            b'+' => {
                self.pos += 1;
                self.parse_factor()
            }
            _ => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'.')
                {
                    self.pos += 1;
                }
                if self.pos == start {
                    return None;
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                s.parse::<f64>().ok()
            }
        }
    }
}

pub fn eval_simple_math(expr: &str) -> Option<f64> {
    let mut p = MathParser::new(expr.trim());
    let val = p.parse_expr()?;
    p.skip_ws();
    if p.pos == p.bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

const BUILTIN_COMMANDS: &[(&str, &str, &str)] = &[
    (
        "Clean Up Junk",
        "Open Purge junk & cache cleaner",
        "cmd:cleanup",
    ),
    (
        "Duplicate Finder",
        "Scan exact duplicate files (SHA-256)",
        "cmd:duplicates",
    ),
    ("Large Files", "Find biggest files on disk", "cmd:large"),
    ("Storage Map", "Visualize folder & drive space", "cmd:map"),
    (
        "Recently Removed",
        "Restore items from Recycle Bin history",
        "cmd:history",
    ),
    ("This PC", "View all drives and devices", "cmd:thispc"),
    (
        "Settings",
        "Configure exclusions and preferences",
        "cmd:settings",
    ),
    (
        "Rebuild Disk Index",
        "Re-scan all local drives for search",
        "cmd:reindex",
    ),
    ("Windows Terminal", "Launch wt.exe", "cmd:terminal"),
    ("Task Manager", "Launch taskmgr.exe", "cmd:taskmgr"),
    ("Control Panel", "Launch control.exe", "cmd:control"),
];

pub fn search_launcher(
    raw_query: &str,
    apps: &[InstalledApp],
    index: &CompactIndex,
    limit: usize,
) -> Vec<LauncherItem> {
    let trimmed = raw_query.trim();
    let q = trimmed.to_ascii_lowercase();
    let mut out: Vec<LauncherItem> = Vec::new();

    if let Some(expr) = trimmed.strip_prefix('=') {
        if let Some(val) = eval_simple_math(expr) {
            let formatted = if val.fract() == 0.0 && val.abs() < 1e15 {
                format!("{}", val as i64)
            } else {
                format!("{:.6}", val)
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            };
            out.push(LauncherItem {
                title: formatted.clone(),
                subtitle: format!("Copy result of '{}'", expr.trim()),
                target: formatted.clone(),
                kind: LauncherEntryKind::Math(formatted),
                score: 1000,
            });
            return out;
        }
    }

    // Built-in commands
    for (title, sub, id) in BUILTIN_COMMANDS {
        let tl = title.to_ascii_lowercase();
        let score = if q.is_empty() {
            90
        } else if tl == q {
            240
        } else if tl.starts_with(&q) {
            190
        } else if tl.contains(&q) {
            140
        } else {
            continue;
        };
        out.push(LauncherItem {
            title: (*title).to_string(),
            subtitle: (*sub).to_string(),
            target: (*id).to_string(),
            kind: LauncherEntryKind::Command(*id),
            score,
        });
    }

    // Installed Apps (ranked above plain files so Keypirinha-style launching feels instant)
    if !q.is_empty() {
        for app in apps {
            let score = if app.name_lower == q {
                260
            } else if app.name_lower.starts_with(&q) {
                210
            } else if app.name_lower.contains(&q) {
                160
            } else {
                continue;
            };
            out.push(LauncherItem {
                title: app.name.clone(),
                subtitle: "Application — Enter to launch".to_string(),
                target: app.path.clone(),
                kind: LauncherEntryKind::App,
                score,
            });
        }

        // Indexed files & folders
        let file_res = indexer::search_index(index, trimmed, "all", "ALL", 25);
        for hit in file_res.hits {
            let score = if hit.name.to_ascii_lowercase() == q {
                180
            } else if hit.name.to_ascii_lowercase().starts_with(&q) {
                130
            } else {
                95
            };
            out.push(LauncherItem {
                title: hit.name,
                subtitle: hit.parent_dir.clone(),
                target: hit.path,
                kind: LauncherEntryKind::File {
                    is_dir: hit.is_dir,
                    extension: hit.extension,
                },
                score,
            });
        }
    } else {
        // Show top apps when empty
        for app in apps.iter().take(6) {
            out.push(LauncherItem {
                title: app.name.clone(),
                subtitle: "Application — Enter to launch".to_string(),
                target: app.path.clone(),
                kind: LauncherEntryKind::App,
                score: 80,
            });
        }
    }

    out.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.len().cmp(&b.title.len()))
    });
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_simple_math() {
        assert_eq!(eval_simple_math("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval_simple_math("(10 - 2) / 4"), Some(2.0));
        assert_eq!(eval_simple_math("10 / 0"), None);
    }

    #[test]
    fn launcher_ranks_apps_above_files() {
        let apps = vec![InstalledApp {
            name: "Discord".into(),
            name_lower: "discord".into(),
            path: "C:\\Discord.lnk".into(),
        }];
        let idx = CompactIndex::default();
        let res = search_launcher("disc", &apps, &idx, 10);
        assert!(!res.is_empty());
        assert_eq!(res[0].title, "Discord");
    }
}
