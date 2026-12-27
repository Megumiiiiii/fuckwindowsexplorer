//! OS shell integration. On Windows everything goes through the same shell
//! APIs Explorer uses (icons, type names, IFileOperation, CF_HDROP, context
//! menu). Other platforms get small std-only fallbacks so the UI can be built
//! and previewed there.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg_attr(not(windows), allow(dead_code))]
pub mod default_app;
#[cfg_attr(not(windows), allow(dead_code))]
mod send;
pub use send::*;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod placement;

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
pub mod context_menu;
#[cfg(windows)]
pub mod drag_out;
#[cfg(windows)]
pub mod frame;
#[cfg(windows)]
pub mod search_window;
#[cfg(windows)]
pub mod select;

/// Title of the resident search window, also how we find it again.
pub const SEARCH_TITLE: &str = "fuckwindowsexplorer search";

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOpKind {
    Copy,
    Move,
    Recycle,
    Delete,
}

/// One item of a file operation. `dest` is the full target path (unused for
/// recycle / delete).
#[derive(Debug, Clone)]
pub struct FileOp {
    pub src: PathBuf,
    pub dest: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy)]
pub struct ExplorerPrefs {
    pub show_hidden: bool,
    pub show_extensions: bool,
    pub compact: bool,
    pub checkboxes: bool,
}

impl Default for ExplorerPrefs {
    fn default() -> Self {
        Self {
            show_hidden: false,
            show_extensions: true,
            compact: false,
            checkboxes: false,
        }
    }
}

/// Turn the folder argument we were launched with into a path. A quoted drive
/// root (`"C:\"`) reaches us as `C:"` because `\"` escapes the quote.
pub fn start_argument(arg: &str) -> String {
    match arg.strip_suffix('"') {
        Some(rest) => format!("{}\\", rest.trim_end_matches('\\')),
        None if arg.len() == 2 && arg.ends_with(':') => format!("{arg}\\"),
        None => arg.to_string(),
    }
}

/// A shell namespace (Control Panel, Recycle Bin, libraries) rather than a
/// folder we can list: Explorer has to show it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_shell_place(arg: &str) -> bool {
    let arg = arg.trim_matches('"');
    arg.starts_with("::") || arg.to_ascii_lowercase().starts_with("shell:")
}

/// Explorer-style "logical" compare: case-insensitive, digit runs by value
/// ("file2" < "file10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut x = a.chars().peekable();
    let mut y = b.chars().peekable();
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (nt, mt) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let ord = nt.len().cmp(&mt.len()).then_with(|| nt.cmp(mt));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(c), Some(d)) => {
                let ord = c.to_lowercase().cmp(d.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Name for a pasted copy that lands next to its source, as Explorer does it:
/// "a - Copy.txt", then "a - Copy (2).txt".
pub fn copy_name(dir: &Path, file_name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) if i > 0 && !is_dir => file_name.split_at(i),
        _ => (file_name, ""),
    };
    let mut candidate = dir.join(format!("{stem} - Copy{ext}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} - Copy ({n}){ext}"));
        n += 1;
    }
    candidate
}

/// First free "base", "base (2)", … in `dir` (used by New > …).
pub fn unused_name(dir: &Path, stem: &str, ext: &str) -> String {
    let mut name = format!("{stem}{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{stem} ({n}){ext}");
        n += 1;
    }
    name
}

/// The "Type" column text, cached per extension.
pub fn type_name(ext: &str, is_dir: bool) -> String {
    static CACHE: Mutex<Option<HashMap<(String, bool), String>>> = Mutex::new(None);
    let key = (ext.to_ascii_lowercase(), is_dir);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get_or_insert_with(HashMap::new)
        .entry(key)
        .or_insert_with(|| query_type_name(ext, is_dir))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_arguments_become_paths() {
        assert_eq!(start_argument("C:\""), "C:\\");
        assert_eq!(start_argument("D:"), "D:\\");
        assert_eq!(start_argument("C:\\Users"), "C:\\Users");
    }

    #[test]
    fn control_panel_and_friends_are_not_folders() {
        assert!(is_shell_place("::{26EE0668-A00A-44D7-9371-BEB064C98683}"));
        assert!(is_shell_place("shell:RecycleBinFolder"));
        assert!(!is_shell_place("C:\\Users"));
    }

    #[test]
    fn natural_order_matches_explorer() {
        let mut v = vec!["file10", "File2", "file1", "a", "file02b"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a", "file1", "File2", "file02b", "file10"]);
    }

    #[test]
    fn copy_names_follow_explorer_pattern() {
        let dir = std::env::temp_dir().join(format!("fwe-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(copy_name(&dir, "a.txt", false), dir.join("a - Copy.txt"));
        std::fs::write(dir.join("a - Copy.txt"), "").unwrap();
        assert_eq!(
            copy_name(&dir, "a.txt", false),
            dir.join("a - Copy (2).txt")
        );
        assert_eq!(copy_name(&dir, "v1.0", true), dir.join("v1.0 - Copy"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
