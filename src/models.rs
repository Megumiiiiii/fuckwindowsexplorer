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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortColumn {
    Name,
    Size,
    Kind,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortDir {
    Asc,
    Desc,
}

/// Explorer's eight layouts, in the order of its View menu (Ctrl+Shift+1..8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    ExtraLargeIcons,
    LargeIcons,
    MediumIcons,
    SmallIcons,
    List,
    Details,
    Tiles,
    Content,
}

impl ViewMode {
    pub const ALL: [ViewMode; 8] = [
        ViewMode::ExtraLargeIcons,
        ViewMode::LargeIcons,
        ViewMode::MediumIcons,
        ViewMode::SmallIcons,
        ViewMode::List,
        ViewMode::Details,
        ViewMode::Tiles,
        ViewMode::Content,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ExtraLargeIcons => "Extra large icons",
            Self::LargeIcons => "Large icons",
            Self::MediumIcons => "Medium icons",
            Self::SmallIcons => "Small icons",
            Self::List => "List",
            Self::Details => "Details",
            Self::Tiles => "Tiles",
            Self::Content => "Content",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupBy {
    None,
    Name,
    Modified,
    Kind,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    CleanUp,
    Duplicates,
    LargeFiles,
    StorageMap,
    History,
    Settings,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::CleanUp,
        Tool::Duplicates,
        Tool::LargeFiles,
        Tool::StorageMap,
        Tool::History,
        Tool::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CleanUp => "Clean up",
            Self::Duplicates => "Duplicate finder",
            Self::LargeFiles => "Large files",
            Self::StorageMap => "Storage map",
            Self::History => "Recently removed",
            Self::Settings => "Options",
        }
    }
}

/// What a tab is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Home,
    Gallery,
    ThisPc,
    Folder(PathBuf),
    Tool(Tool),
}

impl Location {
    pub fn path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Folder(p) => Some(p),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Self::Home => "Home".into(),
            Self::Gallery => "Gallery".into(),
            Self::ThisPc => "This PC".into(),
            Self::Folder(p) => dir_display_title(p),
            Self::Tool(t) => t.label().into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Renaming {
    pub path: PathBuf,
    pub text: String,
    pub focus: bool,
}

#[derive(Debug)]
pub struct ExplorerTab {
    pub id: u64,
    pub location: Location,
    pub history_back: Vec<Location>,
    pub history_forward: Vec<Location>,
    pub entries: Vec<DirEntryItem>,
    pub selected: HashSet<PathBuf>,
    /// Keyboard cursor and the other end of a Shift selection.
    pub focus: Option<PathBuf>,
    pub anchor: Option<PathBuf>,
    pub sort_col: SortColumn,
    pub sort_dir: SortDir,
    pub group_by: GroupBy,
    pub view_mode: ViewMode,
    pub search_text: String,
    pub search_hits: Vec<DirEntryItem>,
    pub collapsed: HashSet<String>,
    /// Sequence number of the directory read we are waiting for.
    pub loading: Option<u64>,
    pub error: Option<String>,
    pub renaming: Option<Renaming>,
    pub scroll_to: Option<PathBuf>,
    /// Select (and optionally rename) these once the listing arrives.
    pub pending_select: Vec<PathBuf>,
    pub pending_rename: bool,
}

impl ExplorerTab {
    pub fn new(id: u64, location: Location) -> Self {
        Self {
            id,
            location,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            entries: Vec::new(),
            selected: HashSet::new(),
            focus: None,
            anchor: None,
            sort_col: SortColumn::Name,
            sort_dir: SortDir::Asc,
            group_by: GroupBy::None,
            view_mode: ViewMode::Details,
            search_text: String::new(),
            search_hits: Vec::new(),
            collapsed: HashSet::new(),
            loading: None,
            error: None,
            renaming: None,
            scroll_to: None,
            pending_select: Vec::new(),
            pending_rename: false,
        }
    }

    pub fn searching(&self) -> bool {
        !self.search_text.trim().is_empty()
    }

    /// The items on screen: the folder listing, or search results.
    pub fn items(&self) -> &[DirEntryItem] {
        if self.searching() {
            &self.search_hits
        } else {
            &self.entries
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.focus = None;
        self.anchor = None;
    }

    pub fn select_only(&mut self, path: PathBuf) {
        self.selected.clear();
        self.selected.insert(path.clone());
        self.focus = Some(path.clone());
        self.anchor = Some(path);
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

/// Timing and totals are not shown in the Explorer chrome.
#[allow(dead_code)]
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
    /// Pinned folders in the navigation pane; `None` means the Windows set.
    pub quick_access: Option<Vec<String>>,
    pub show_extensions: Option<bool>,
    pub hidden_items: Option<bool>,
    pub compact_view: Option<bool>,
    pub item_checkboxes: Option<bool>,
    pub nav_pane: bool,
    /// X closes to the tray, where Alt+Space keeps working.
    pub keep_in_tray: bool,
    pub details_pane: bool,
    pub preview_pane: bool,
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
            quick_access: None,
            show_extensions: None,
            hidden_items: None,
            compact_view: None,
            item_checkboxes: None,
            nav_pane: true,
            keep_in_tray: false,
            details_pane: false,
            preview_pane: false,
        }
    }
}
