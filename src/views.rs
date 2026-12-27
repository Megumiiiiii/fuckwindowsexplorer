//! Each folder keeps its own View / Sort / Group, like Explorer. Stored apart
//! from the settings and re-read on every write, so windows do not overwrite
//! each other's folders.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::models::{GroupBy, SortColumn, SortDir, ViewMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderView {
    pub view: ViewMode,
    pub sort: SortColumn,
    pub dir: SortDir,
    pub group: GroupBy,
}

pub fn file() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("fuckwindowsexplorer").join("views.json")
}

fn key(folder: &Path) -> String {
    folder.to_string_lossy().to_lowercase()
}

fn read(file: &Path) -> HashMap<String, FolderView> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn load(file: &Path, folder: &Path) -> Option<FolderView> {
    read(file).remove(&key(folder))
}

pub fn save(file: &Path, folder: &Path, view: FolderView) -> std::io::Result<()> {
    let mut all = read(file);
    all.insert(key(folder), view);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec(&all)?)?;
    std::fs::rename(tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_comes_back_the_way_it_was_left() {
        let file = std::env::temp_dir().join(format!("fwe-views-{}.json", std::process::id()));
        let view = FolderView {
            view: ViewMode::Tiles,
            sort: SortColumn::Size,
            dir: SortDir::Desc,
            group: GroupBy::Kind,
        };
        save(&file, Path::new("C:\\A"), view).unwrap();
        save(&file, Path::new("C:\\B"), view).unwrap();
        assert_eq!(load(&file, Path::new("c:\\a")), Some(view));
        assert_eq!(load(&file, Path::new("C:\\other")), None);
        std::fs::remove_file(file).unwrap();
    }
}
