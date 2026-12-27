use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Explorer Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DirEntryItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_secs: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Size,
    Kind,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Details,
    MediumIcons,
    LargeIcons,
}

#[derive(Debug, Clone)]
pub struct ExplorerTab {
    pub title: String,
    pub current_dir: PathBuf,
    pub is_this_pc: bool,
    pub history_back: Vec<PathBuf>,
    pub history_forward: Vec<PathBuf>,
    pub entries: Vec<DirEntryItem>,
    pub selected: HashSet<PathBuf>,
    pub sort_col: SortColumn,
    pub sort_dir: SortDir,
    pub view_mode: ViewMode,
    pub filter_text: String,
    pub error: Option<String>,
}

impl ExplorerTab {
    pub fn new(dir: PathBuf) -> Self {
        let title = dir_display_title(&dir);
        Self {
            title,
            current_dir: dir,
            is_this_pc: false,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            entries: Vec::new(),
            selected: HashSet::new(),
            sort_col: SortColumn::Name,
            sort_dir: SortDir::Asc,
            view_mode: ViewMode::Details,
            filter_text: String::new(),
            error: None,
        }
    }

    pub fn new_this_pc() -> Self {
        Self {
            title: "This PC".to_string(),
            current_dir: PathBuf::new(),
            is_this_pc: true,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            entries: Vec::new(),
            selected: HashSet::new(),
            sort_col: SortColumn::Name,
            sort_dir: SortDir::Asc,
            view_mode: ViewMode::Details,
            filter_text: String::new(),
            error: None,
        }
    }
}

pub fn dir_display_title(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        let s = path.to_string_lossy().to_string();
        if s.is_empty() {
            "This PC".to_string()
        } else {
            s
        }
    } else {
        name
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardOp {
    Copy,
    Cut,
}

#[derive(Debug, Clone)]
pub struct FileClipboard {
    pub op: ClipboardOp,
    pub paths: Vec<PathBuf>,
}

// ---------------------------------------------------------------------------
// Memory-Compact Search Index Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactEntry {
    pub name: Box<str>,
    pub parent_idx: u32,
    pub drive_idx: u8,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_secs: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CompactIndex {
    pub drives: Vec<String>,
    pub dirs: Vec<Box<str>>,
    pub entries: Vec<CompactEntry>,
}

impl CompactIndex {
    pub fn full_path(&self, entry: &CompactEntry) -> String {
        let parent = self
            .dirs
            .get(entry.parent_idx as usize)
            .map(|s| s.as_ref())
            .unwrap_or("");
        if parent.is_empty() {
            entry.name.to_string()
        } else if parent.ends_with('\\') || parent.ends_with('/') {
            format!("{}{}", parent, entry.name)
        } else {
            format!("{}\\{}", parent, entry.name)
        }
    }

    pub fn parent_dir(&self, entry: &CompactEntry) -> &str {
        self.dirs
            .get(entry.parent_idx as usize)
            .map(|s| s.as_ref())
            .unwrap_or("")
    }
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub name: String,
    pub path: String,
    pub parent_dir: String,
    pub extension: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_secs: i64,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub total_matches: usize,
    pub indexed_count: usize,
    pub elapsed_ms: f64,
}

// ---------------------------------------------------------------------------
// Purge & Unified Settings Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub id: String,
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCategorySlice {
    pub id: String,
    pub label: String,
    pub bytes: u64,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageOverview {
    pub drive: DriveInfo,
    pub slices: Vec<StorageCategorySlice>,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SafetyTier {
    Safe,
    Review,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanableItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub modified_at: Option<String>,
    pub detail: String,
    pub selected_by_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupCategory {
    pub id: String,
    pub title: String,
    pub description: String,
    pub icon: String,
    pub tier: SafetyTier,
    pub group: String,
    pub total_bytes: u64,
    pub items: Vec<CleanableItem>,
    pub skipped_running: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub overview: StorageOverview,
    pub categories: Vec<CleanupCategory>,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub parent_dir: String,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_at: Option<String>,
    pub accessed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFileCopy {
    pub id: String,
    pub name: String,
    pub path: String,
    pub parent_dir: String,
    pub modified_at: Option<String>,
    pub is_oldest: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub hash: String,
    pub size_bytes: u64,
    pub reclaimable_bytes: u64,
    pub copies: Vec<DuplicateFileCopy>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageNode {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub item_count: u64,
    pub children: Vec<StorageNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedItemRecord {
    pub id: String,
    pub name: String,
    pub original_path: String,
    pub size_bytes: u64,
    pub category: String,
    pub removed_at: String,
    pub restored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovalSession {
    pub id: String,
    pub created_at: String,
    pub total_bytes: u64,
    pub items: Vec<RemovedItemRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashMoveRequest {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashMoveResult {
    pub moved_count: usize,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
    pub session: Option<RemovalSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub never_touch: Vec<String>,
    pub large_file_min_mb: u64,
    pub dev_stale_days: u64,
    pub duplicate_min_mb: u64,
    pub skip_running_apps: bool,
    pub show_hidden: bool,
    pub hotkey: String,
    #[serde(default)]
    pub pinned_folders: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            never_touch: vec![],
            large_file_min_mb: 100,
            dev_stale_days: 30,
            duplicate_min_mb: 1,
            skip_running_apps: true,
            show_hidden: false,
            hotkey: "Alt+Space".to_string(),
            pinned_folders: vec![],
        }
    }
}
