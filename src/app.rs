//! Application state, navigation, commands and the frame loop.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Pos2, Rect};
use notify::{RecursiveMode, Watcher};

use crate::explorer;
use crate::indexer;
use crate::launcher::{self, InstalledApp};
use crate::models::{
    AppSettings, CompactIndex, DirEntryItem, DriveInfo, DuplicateGroup, ExplorerTab, GroupBy,
    LargeFileEntry, Location, RemovalSession, Renaming, ScanResult, SortColumn, SortDir,
    StorageNode, Tool, TrashMoveRequest, TrashMoveResult, ViewMode,
};
use crate::purge::{disk, finders, history, safety, scanner};
use crate::shell::{self, ExplorerPrefs, FileOp, FileOpKind, SendTarget};
use crate::thumbnails::{is_image_ext, ThumbnailManager};
use crate::ui;
use crate::ui::launcher_view::{Launcher, Outcome};
use crate::views;

/// Everything the UI can ask for. Views only push these; `run` carries them
/// out after drawing, so no view mutates what it is iterating.
#[derive(Debug, Clone)]
pub enum Cmd {
    Go(Location),
    Back,
    Forward,
    Up,
    Refresh,
    NewTab(Location),
    CloseTab(usize),
    CloseOtherTabs(usize),
    SelectTab(usize),
    MoveTab(usize, usize),
    NewWindow(Option<PathBuf>),

    Open(PathBuf, bool),
    OpenSelection,
    OpenWith(PathBuf),
    OpenFileLocation(PathBuf),
    OpenTerminal(PathBuf),
    Properties(Vec<PathBuf>),
    MoreOptions(Vec<PathBuf>),

    Cut,
    Copy,
    Paste(Option<PathBuf>),
    CopyAsPath(Vec<PathBuf>),
    Rename,
    CommitRename,
    Delete(bool),
    NewFolder,
    NewFile(&'static str, &'static str),
    Transfer(Vec<PathBuf>, PathBuf, bool),
    Undo,

    SelectAll,
    SelectNone,
    InvertSelection,

    SetView(ViewMode),
    SortBy(SortColumn),
    SetSortDir(SortDir),
    SetGroup(GroupBy),
    ToggleHidden,
    ToggleExtensions,
    ToggleCheckboxes,
    ToggleCompact,
    ToggleNavPane,
    SetDefaultExplorer(bool),
    SetSearchHotkey(bool),
    ToggleDetailsPane,
    TogglePreviewPane,

    PinToggle(PathBuf),
    ExtractHere(PathBuf, bool),
    Compress(Vec<PathBuf>),
    SetWallpaper(PathBuf),
    SendTo(SendTarget, Vec<PathBuf>),

    FocusAddress,
    FocusSearch,
    Launcher,
}

enum Undo {
    Rename(PathBuf, PathBuf),
    Move(Vec<(PathBuf, PathBuf)>),
    /// Files we created (new item or paste-copy); undo recycles them.
    Created(Vec<PathBuf>),
    Recycled(Vec<PathBuf>),
}

pub enum BgMessage {
    IndexLoaded(CompactIndex),
    IndexDone(CompactIndex),
    AppsLoaded(Vec<InstalledApp>),
    DirLoaded(u64, u64, Result<Vec<DirEntryItem>, String>),
    SearchDone(u64, String, Vec<DirEntryItem>),
    Gallery(Vec<DirEntryItem>),
    Recent(Vec<DirEntryItem>),
    DirChanged(PathBuf),
    /// The items another program asked us to highlight.
    Reveal(Vec<PathBuf>),
    ActionDone(Result<String, String>),
    CleanupDone(ScanResult),
    DuplicatesDone(Vec<DuplicateGroup>),
    LargeFilesDone(Vec<LargeFileEntry>),
    StorageMapDone(StorageNode),
    TrashDone(TrashMoveResult),
}

pub struct ContextMenu {
    pub pos: Pos2,
    /// The clicked item, or `None` for the folder background.
    pub item: Option<PathBuf>,
}

#[derive(Default)]
pub struct DragState {
    pub paths: Vec<PathBuf>,
    /// (screen rect, folder) pairs registered during this frame.
    pub targets: Vec<(Rect, PathBuf)>,
}

pub struct App {
    pub tabs: Vec<ExplorerTab>,
    pub active_tab: usize,
    next_id: u64,
    next_seq: u64,

    pub cmds: Vec<Cmd>,
    pub prefs: ExplorerPrefs,
    pub settings: AppSettings,
    pub drives: Vec<DriveInfo>,
    pub thumbnails: ThumbnailManager,

    pub address_edit: Option<String>,
    pub focus_address: bool,
    pub focus_search: bool,
    pub context_menu: Option<ContextMenu>,
    pub drag: DragState,
    pub rubber_origin: Option<egui::Vec2>,
    pub tree_open: HashSet<PathBuf>,
    pub tree_children: HashMap<PathBuf, Vec<PathBuf>>,
    pub gallery: Vec<DirEntryItem>,
    pub recent: Vec<DirEntryItem>,
    pub preview_cache: Option<(PathBuf, Option<String>)>,
    pub toast: Option<(String, bool, Instant)>,
    /// Whether Win+E and folders currently open here.
    pub is_default: bool,
    /// "Send to" entries, cached while the context menu is open.
    pub send_targets: Option<Vec<SendTarget>>,
    /// Items cut to the clipboard are drawn faded.
    pub cut_paths: HashSet<PathBuf>,
    undo: Vec<Undo>,
    typeahead: (String, Instant),

    pub index: Arc<RwLock<CompactIndex>>,
    pub indexing: bool,

    watcher: Option<notify::RecommendedWatcher>,
    watched: Option<PathBuf>,
    dirty_since: Option<Instant>,

    // Purge tools
    pub never_touch_input: String,
    pub cleanup_drive: String,
    pub scanning_cleanup: bool,
    pub cleanup_result: Option<ScanResult>,
    pub cleanup_selected: HashSet<String>,
    pub dup_root: String,
    pub scanning_dups: bool,
    pub dup_results: Vec<DuplicateGroup>,
    pub dup_selected: HashSet<String>,
    pub large_root: String,
    pub scanning_large: bool,
    pub large_results: Vec<LargeFileEntry>,
    pub large_selected: HashSet<String>,
    pub map_root: String,
    pub scanning_map: bool,
    pub map_result: Option<StorageNode>,
    pub map_selected: HashSet<String>,
    pub history: Vec<RemovalSession>,

    /// The in-window search overlay.
    pub launcher_open: bool,
    pub launcher: Launcher,
    /// Whether the resident Alt+Space search is installed.
    pub search_hotkey: bool,

    tx: Sender<BgMessage>,
    rx: Receiver<BgMessage>,
    ctx: egui::Context,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Stat a single path into a list item.
pub fn item_for(path: &Path) -> Option<DirEntryItem> {
    let meta = std::fs::metadata(path).ok()?;
    let is_dir = meta.is_dir();
    Some(DirEntryItem {
        name: path.file_name()?.to_string_lossy().into_owned(),
        path: path.to_path_buf(),
        is_dir,
        is_hidden: false,
        extension: if is_dir {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        },
        size_bytes: if is_dir { 0 } else { meta.len() },
        modified_secs: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64),
    })
}

fn collect_pictures(root: &Path, limit: usize) -> Vec<DirEntryItem> {
    let mut out: Vec<DirEntryItem> = walkdir::WalkDir::new(root)
        .max_depth(5)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(is_image_ext)
        })
        .take(5000)
        .filter_map(|e| item_for(e.path()))
        .collect();
    out.sort_by(|a, b| b.modified_secs.cmp(&a.modified_secs));
    out.truncate(limit);
    out
}

/// Recursive name search under `root` using the disk index.
fn search_under(index: &CompactIndex, root: Option<&Path>, query: &str) -> Vec<DirEntryItem> {
    let prefix = root.map(|r| {
        r.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    });
    // With a folder scope the best global hits may all lie elsewhere, so ask
    // for everything and cut after filtering.
    let limit = if prefix.is_some() { usize::MAX } else { 500 };
    indexer::search_index(index, query, "all", "ALL", limit)
        .hits
        .into_iter()
        .filter(|h| {
            prefix.as_ref().is_none_or(|p| {
                let parent = h.parent_dir.to_lowercase();
                parent
                    .strip_prefix(p.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
            })
        })
        .take(500)
        .map(|h| DirEntryItem {
            name: h.name,
            path: PathBuf::from(h.path),
            is_dir: h.is_dir,
            is_hidden: false,
            extension: h.extension,
            size_bytes: h.size_bytes,
            modified_secs: h.modified_secs,
        })
        .collect()
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        start: Location,
        reveal: Option<Receiver<Vec<PathBuf>>>,
    ) -> Self {
        let dark = shell::system_dark_mode();
        ui::style::apply(&cc.egui_ctx, dark);
        #[cfg(windows)]
        shell::frame::install(cc);

        let (tx, rx) = mpsc::channel();
        let settings = history::load_settings();
        let prefs = shell::explorer_prefs();
        let drives = disk::list_drives();
        let default_drive = drives
            .first()
            .map(|d| d.mount_point.clone())
            .unwrap_or_else(|| "C:\\".to_string());
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from(&default_drive));
        let home_str = home.to_string_lossy().to_string();

        let watcher = {
            let tx = tx.clone();
            let ctx = cc.egui_ctx.clone();
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                let Ok(ev) = res else { return };
                // Reading a file is not a change.
                if matches!(ev.kind, notify::EventKind::Access(_)) {
                    return;
                }
                if let Some(dir) = ev.paths.first().and_then(|p| p.parent()) {
                    let _ = tx.send(BgMessage::DirChanged(dir.to_path_buf()));
                    ctx.request_repaint();
                }
            })
            .ok()
        };

        let mut app = Self {
            tabs: Vec::new(),
            active_tab: 0,
            next_id: 1,
            next_seq: 1,
            cmds: Vec::new(),
            prefs,
            settings,
            drives,
            thumbnails: ThumbnailManager::new(),
            address_edit: None,
            focus_address: false,
            focus_search: false,
            context_menu: None,
            drag: DragState::default(),
            rubber_origin: None,
            tree_open: HashSet::new(),
            tree_children: HashMap::new(),
            gallery: Vec::new(),
            recent: Vec::new(),
            preview_cache: None,
            toast: None,
            is_default: shell::is_default_explorer(),
            send_targets: None,
            cut_paths: HashSet::new(),
            undo: Vec::new(),
            typeahead: (String::new(), Instant::now()),
            index: Arc::default(),
            indexing: true,
            watcher,
            watched: None,
            dirty_since: None,
            never_touch_input: String::new(),
            cleanup_drive: default_drive,
            scanning_cleanup: false,
            cleanup_result: None,
            cleanup_selected: HashSet::new(),
            dup_root: home_str.clone(),
            scanning_dups: false,
            dup_results: Vec::new(),
            dup_selected: HashSet::new(),
            large_root: home_str.clone(),
            scanning_large: false,
            large_results: Vec::new(),
            large_selected: HashSet::new(),
            map_root: home_str,
            scanning_map: false,
            map_result: None,
            map_selected: HashSet::new(),
            history: history::load_history(),
            launcher_open: false,
            launcher: Launcher::default(),
            search_hotkey: shell::search_hotkey_enabled(),
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
        };

        app.open_tab(start);
        if let Some(reveal) = reveal {
            app.spawn(move |tx| {
                if let Ok(items) = reveal.recv() {
                    let _ = tx.send(BgMessage::Reveal(items));
                }
            });
        }
        #[cfg(windows)]
        shell::upgrade_default_explorer();
        // An update or a crash may have left the tray process stopped; a second
        // one exits at once.
        #[cfg(windows)]
        if app.search_hotkey {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--search").spawn();
            }
        }

        // Everything slow happens off the UI thread so the window is instant.
        app.spawn(|tx| {
            let cached = indexer::load_cached_index();
            let fresh = !cached.entries.is_empty()
                && indexer::cache_age().is_some_and(|a| a < Duration::from_secs(3600));
            if fresh {
                let _ = tx.send(BgMessage::IndexDone(cached));
                return;
            }
            let _ = tx.send(BgMessage::IndexLoaded(cached));
            let idx = indexer::build_full_index();
            indexer::save_cached_index(&idx);
            let _ = tx.send(BgMessage::IndexDone(idx));
        });
        app.spawn(|tx| {
            let _ = tx.send(BgMessage::AppsLoaded(launcher::scan_installed_apps()));
        });
        app
    }

    fn spawn(&self, f: impl FnOnce(&Sender<BgMessage>) + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            f(&tx);
            ctx.request_repaint();
        });
    }

    pub fn tab(&self) -> &ExplorerTab {
        &self.tabs[self.active_tab]
    }

    pub fn tab_mut(&mut self) -> &mut ExplorerTab {
        &mut self.tabs[self.active_tab]
    }

    pub fn current_dir(&self) -> Option<&Path> {
        self.tab().location.path()
    }

    pub fn set_toast(&mut self, msg: String, is_error: bool) {
        self.toast = Some((msg, is_error, Instant::now()));
    }

    // ---- view preferences -------------------------------------------------

    pub fn show_hidden(&self) -> bool {
        self.settings.hidden_items.unwrap_or(self.prefs.show_hidden)
    }

    pub fn show_extensions(&self) -> bool {
        self.settings
            .show_extensions
            .unwrap_or(self.prefs.show_extensions)
    }

    pub fn compact(&self) -> bool {
        self.settings.compact_view.unwrap_or(self.prefs.compact)
    }

    pub fn checkboxes(&self) -> bool {
        self.settings
            .item_checkboxes
            .unwrap_or(self.prefs.checkboxes)
    }

    pub fn display_name(&self, e: &DirEntryItem) -> String {
        if !e.is_dir
            && (e.extension == "lnk" || (!self.show_extensions() && !e.extension.is_empty()))
        {
            if let Some(stem) = e.path.file_stem() {
                return stem.to_string_lossy().into_owned();
            }
        }
        e.name.clone()
    }

    pub fn quick_access(&self) -> Vec<PathBuf> {
        match &self.settings.quick_access {
            Some(list) => list.iter().map(PathBuf::from).collect(),
            None => {
                let mut list = explorer::default_quick_access();
                list.extend(self.settings.pinned_folders.iter().map(PathBuf::from));
                list
            }
        }
    }

    pub fn is_pinned(&self, path: &Path) -> bool {
        self.quick_access().iter().any(|p| p == path)
    }

    fn save_settings(&mut self) {
        if let Err(e) = history::save_settings(&self.settings) {
            self.set_toast(e, true);
        }
    }

    // ---- navigation -------------------------------------------------------

    fn open_tab(&mut self, location: Location) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(ExplorerTab::new(id, location));
        self.active_tab = self.tabs.len() - 1;
        self.enter_location();
    }

    pub fn go(&mut self, location: Location) {
        let tab = self.tab_mut();
        if tab.location == location {
            self.enter_location();
            return;
        }
        let prev = std::mem::replace(&mut tab.location, location);
        tab.history_back.push(prev);
        tab.history_forward.clear();
        self.enter_location();
    }

    /// Reset per-folder state and start loading the active tab's location.
    fn enter_location(&mut self) {
        self.address_edit = None;
        self.context_menu = None;
        self.preview_cache = None;
        let location = self.tab().location.clone();

        // Windows defaults: Downloads groups by date, Pictures shows thumbnails.
        let downloads = dirs::download_dir();
        let pictures = dirs::picture_dir();
        let tab = self.tab_mut();
        tab.clear_selection();
        tab.entries.clear();
        tab.search_text.clear();
        tab.search_hits.clear();
        tab.collapsed.clear();
        tab.renaming = None;
        tab.error = None;
        tab.loading = None;
        tab.group_by = GroupBy::None;
        tab.sort_col = SortColumn::Name;
        tab.sort_dir = SortDir::Asc;
        tab.view_mode = ViewMode::Details;
        if let Some(p) = location.path() {
            if Some(p) == downloads.as_deref() {
                tab.group_by = GroupBy::Modified;
                tab.sort_col = SortColumn::Modified;
                tab.sort_dir = SortDir::Desc;
            } else if pictures.as_deref().is_some_and(|x| p.starts_with(x)) {
                tab.view_mode = ViewMode::LargeIcons;
            }
        }

        if let Some(v) = location.path().and_then(|p| views::load(&views::file(), p)) {
            let tab = self.tab_mut();
            tab.view_mode = v.view;
            tab.sort_col = v.sort;
            tab.sort_dir = v.dir;
            tab.group_by = v.group;
        }

        match location {
            Location::Folder(_) => self.load_active(),
            Location::ThisPc => self.drives = disk::list_drives(),
            Location::Gallery => {
                if let Some(dir) = pictures {
                    self.spawn(move |tx| {
                        let _ = tx.send(BgMessage::Gallery(collect_pictures(&dir, 600)));
                    });
                }
            }
            Location::Home => self.spawn(|tx| {
                let items = shell::recent_files(30)
                    .iter()
                    .filter_map(|p| item_for(p))
                    .collect();
                let _ = tx.send(BgMessage::Recent(items));
            }),
            Location::Tool(Tool::History) => self.history = history::load_history(),
            Location::Tool(_) => {}
        }
    }

    /// (Re)read the active folder in the background.
    fn load_active(&mut self) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let show_hidden = self.show_hidden();
        let tab = self.tab_mut();
        let Some(dir) = tab.location.path().map(Path::to_path_buf) else {
            return;
        };
        tab.loading = Some(seq);
        let id = tab.id;
        self.spawn(move |tx| {
            let res = explorer::read_directory(&dir, show_hidden);
            let _ = tx.send(BgMessage::DirLoaded(id, seq, res));
        });
    }

    pub fn refresh(&mut self) {
        self.drives = disk::list_drives();
        self.tree_children.clear();
        self.thumbnails.invalidate_failed();
        match self.tab().location {
            Location::Folder(_) => {
                self.load_active();
                self.run_search();
            }
            _ => self.enter_location(),
        }
    }

    pub fn run_search(&mut self) {
        let tab = self.tab();
        if !tab.searching() {
            return;
        }
        let (id, query) = (tab.id, tab.search_text.clone());
        let root = tab.location.path().map(Path::to_path_buf);
        // The folder itself is filtered live, even when the index is stale.
        let needle = query.trim().to_lowercase();
        let local: Vec<DirEntryItem> = tab
            .entries
            .iter()
            .filter(|e| e.name.to_lowercase().contains(&needle))
            .cloned()
            .collect();
        let index = Arc::clone(&self.index);
        self.spawn(move |tx| {
            let mut hits = local;
            let seen: HashSet<PathBuf> = hits.iter().map(|e| e.path.clone()).collect();
            if let Ok(idx) = index.read() {
                hits.extend(
                    search_under(&idx, root.as_deref(), &query)
                        .into_iter()
                        .filter(|e| !seen.contains(&e.path)),
                );
            }
            let _ = tx.send(BgMessage::SearchDone(id, query, hits));
        });
    }

    fn remember_view(&mut self) {
        let tab = self.tab();
        let Some(dir) = tab.location.path() else {
            return;
        };
        let view = views::FolderView {
            view: tab.view_mode,
            sort: tab.sort_col,
            dir: tab.sort_dir,
            group: tab.group_by,
        };
        if let Err(e) = views::save(&views::file(), dir, view) {
            self.set_toast(format!("Could not remember this view: {e}"), true);
        }
    }

    fn sort_active(&mut self) {
        let tab = self.tab_mut();
        explorer::sort_entries(&mut tab.entries, tab.sort_col, tab.sort_dir);
        explorer::sort_entries(&mut tab.search_hits, tab.sort_col, tab.sort_dir);
    }

    /// The listing in on-screen order, split under group headings.
    pub fn grouped_items(&self) -> Vec<(String, Vec<usize>)> {
        let tab = self.tab();
        let items = tab.items();
        if tab.group_by == GroupBy::None {
            return vec![(String::new(), (0..items.len()).collect())];
        }
        let now = now_secs();
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        let mut slots: HashMap<String, usize> = HashMap::new();
        for (i, e) in items.iter().enumerate() {
            let label = explorer::group_label(e, tab.group_by, now);
            let slot = *slots.entry(label.clone()).or_insert_with(|| {
                groups.push((label, Vec::new()));
                groups.len() - 1
            });
            groups[slot].1.push(i);
        }
        groups
    }

    /// Selected items in on-screen order.
    pub fn selection(&self) -> Vec<PathBuf> {
        let tab = self.tab();
        match tab.location {
            Location::Folder(_) => tab
                .items()
                .iter()
                .filter(|e| tab.selected.contains(&e.path))
                .map(|e| e.path.clone())
                .collect(),
            _ => tab.selected.iter().cloned().collect(),
        }
    }

    // ---- file operations --------------------------------------------------

    fn guard(&mut self, paths: &[PathBuf]) -> bool {
        let blocked = paths
            .iter()
            .find(|p| safety::is_protected_path(p, &self.settings.never_touch));
        if let Some(p) = blocked {
            let msg = format!("{} is protected and was not touched", p.display());
            self.set_toast(msg, true);
            return false;
        }
        true
    }

    fn file_op(&self, kind: FileOpKind, ops: Vec<FileOp>, done: String) {
        self.spawn(move |tx| {
            let res = shell::file_operation(kind, &ops).map(|()| done);
            let _ = tx.send(BgMessage::ActionDone(res));
        });
    }

    /// Copy or move `sources` into `dest`, Explorer's naming rules included.
    pub fn transfer(&mut self, sources: Vec<PathBuf>, dest: PathBuf, moving: bool) {
        if sources.iter().any(|s| dest.starts_with(s)) {
            self.set_toast(
                "The destination folder is a subfolder of the source folder.".into(),
                true,
            );
            return;
        }
        if moving && !self.guard(&sources) {
            return;
        }
        let mut ops = Vec::new();
        for src in sources {
            let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let same_folder = src.parent() == Some(dest.as_path());
            if moving && same_folder {
                continue;
            }
            let target = if same_folder {
                shell::copy_name(&dest, &name, src.is_dir())
            } else {
                dest.join(&name)
            };
            ops.push(FileOp {
                src,
                dest: Some(target),
            });
        }
        if ops.is_empty() {
            return;
        }
        // Only items that did not exist before can be undone safely.
        let fresh: Vec<(PathBuf, PathBuf)> = ops
            .iter()
            .filter_map(|o| Some((o.src.clone(), o.dest.clone()?)))
            .filter(|(_, d)| !d.exists())
            .collect();
        let n = ops.len();
        let (kind, verb) = if moving {
            self.undo.push(Undo::Move(fresh));
            (FileOpKind::Move, "Moved")
        } else {
            self.undo
                .push(Undo::Created(fresh.into_iter().map(|(_, d)| d).collect()));
            (FileOpKind::Copy, "Copied")
        };
        let targets: Vec<PathBuf> = ops.iter().filter_map(|o| o.dest.clone()).collect();
        if self.current_dir() == Some(dest.as_path()) {
            self.tab_mut().pending_select = targets;
        }
        self.file_op(kind, ops, format!("{verb} {n} item(s)"));
    }

    fn delete(&mut self, permanent: bool) {
        let paths = self.selection();
        if paths.is_empty() || !self.guard(&paths) {
            return;
        }
        let ops = paths
            .iter()
            .map(|p| FileOp {
                src: p.clone(),
                dest: None,
            })
            .collect();
        let n = paths.len();
        if permanent {
            self.file_op(FileOpKind::Delete, ops, format!("Deleted {n} item(s)"));
        } else {
            self.undo.push(Undo::Recycled(paths));
            self.file_op(
                FileOpKind::Recycle,
                ops,
                format!("Moved {n} item(s) to Recycle Bin"),
            );
        }
        self.tab_mut().clear_selection();
    }

    fn create_new(&mut self, stem: &str, ext: &str) {
        let Some(dir) = self.current_dir().map(Path::to_path_buf) else {
            return;
        };
        let target = dir.join(shell::unused_name(&dir, stem, ext));
        let res = if ext.is_empty() {
            std::fs::create_dir(&target)
        } else {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map(drop)
        };
        match res {
            Ok(()) => {
                self.undo.push(Undo::Created(vec![target.clone()]));
                let tab = self.tab_mut();
                tab.search_text.clear();
                tab.pending_select = vec![target];
                tab.pending_rename = true;
                self.load_active();
            }
            Err(e) => self.set_toast(format!("Could not create item: {e}"), true),
        }
    }

    pub fn start_rename(&mut self, path: PathBuf) {
        let Some(e) = self.tab().items().iter().find(|e| e.path == path) else {
            return;
        };
        let text = self.display_name(e);
        let tab = self.tab_mut();
        tab.select_only(path.clone());
        tab.scroll_to = Some(path.clone());
        tab.renaming = Some(Renaming {
            path,
            text,
            focus: true,
        });
    }

    fn commit_rename(&mut self) {
        let Some(r) = self.tab_mut().renaming.take() else {
            return;
        };
        let new = r.text.trim();
        let Some(old_name) = r.path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        let is_dir = r.path.is_dir();
        // With extensions hidden the box holds the stem only.
        let hidden_ext = match r.path.extension() {
            Some(x) if !is_dir && (!self.show_extensions() || x.eq_ignore_ascii_case("lnk")) => {
                format!(".{}", x.to_string_lossy())
            }
            _ => String::new(),
        };
        let new_name = format!("{new}{hidden_ext}");
        if new.is_empty() || new_name == old_name {
            return;
        }
        if new.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
            self.set_toast(
                "A file name can't contain any of the following characters: \\ / : * ? \" < > |"
                    .into(),
                true,
            );
            return;
        }
        let Some(target) = r.path.parent().map(|p| p.join(&new_name)) else {
            return;
        };
        // A case-only rename targets the same file and is fine.
        if target.exists() && new_name.to_lowercase() != old_name.to_lowercase() {
            self.set_toast(format!("There is already an item named {new_name}."), true);
            return;
        }
        if !self.guard(std::slice::from_ref(&r.path)) {
            return;
        }
        match std::fs::rename(&r.path, &target) {
            Ok(()) => {
                self.undo.push(Undo::Rename(r.path, target.clone()));
                self.tab_mut().pending_select = vec![target];
                self.load_active();
            }
            Err(e) => self.set_toast(format!("Could not rename: {e}"), true),
        }
    }

    fn undo(&mut self) {
        let Some(action) = self.undo.pop() else {
            return;
        };
        match action {
            Undo::Rename(from, to) => {
                if from.exists()
                    && from != to
                    && !from
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&to.to_string_lossy())
                {
                    self.set_toast("Cannot undo: the old name is taken".into(), true);
                } else if let Err(e) = std::fs::rename(&to, &from) {
                    self.set_toast(format!("Cannot undo: {e}"), true);
                } else {
                    self.refresh();
                }
            }
            Undo::Move(pairs) => {
                let ops: Vec<FileOp> = pairs
                    .into_iter()
                    .filter(|(src, dst)| dst.exists() && !src.exists())
                    .map(|(src, dst)| FileOp {
                        src: dst,
                        dest: Some(src),
                    })
                    .collect();
                self.file_op(FileOpKind::Move, ops, "Undid move".into());
            }
            Undo::Created(paths) => {
                let ops: Vec<FileOp> = paths
                    .into_iter()
                    .filter(|p| p.exists())
                    .map(|src| FileOp { src, dest: None })
                    .collect();
                self.file_op(FileOpKind::Recycle, ops, "Undone".into());
            }
            Undo::Recycled(paths) => self.spawn(move |tx| {
                let res = paths
                    .iter()
                    .try_for_each(|p| safety::restore_from_recycle_bin(&p.to_string_lossy()))
                    .map(|()| "Restored from Recycle Bin".to_string());
                let _ = tx.send(BgMessage::ActionDone(res));
            }),
        }
    }

    pub fn undo_label(&self) -> Option<&'static str> {
        self.undo.last().map(|u| match u {
            Undo::Rename(..) => "Undo Rename",
            Undo::Move(..) => "Undo Move",
            Undo::Created(..) => "Undo New",
            Undo::Recycled(..) => "Undo Delete",
        })
    }

    fn open(&mut self, path: PathBuf, new_tab: bool) {
        // Shortcuts and special items are left to the shell.
        if path.is_dir() {
            if new_tab {
                self.open_tab(Location::Folder(path));
            } else {
                self.go(Location::Folder(path));
            }
        } else if let Err(e) = shell::open(&path) {
            self.set_toast(e, true);
        }
    }

    // ---- command dispatch -------------------------------------------------

    pub fn run(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Go(l) => self.go(l),
            Cmd::Back => {
                let tab = self.tab_mut();
                if let Some(prev) = tab.history_back.pop() {
                    let cur = std::mem::replace(&mut tab.location, prev);
                    tab.history_forward.push(cur);
                    self.enter_location();
                }
            }
            Cmd::Forward => {
                let tab = self.tab_mut();
                if let Some(next) = tab.history_forward.pop() {
                    let cur = std::mem::replace(&mut tab.location, next);
                    tab.history_back.push(cur);
                    self.enter_location();
                }
            }
            Cmd::Up => {
                if let Some(cur) = self.current_dir().map(Path::to_path_buf) {
                    let target = match cur.parent() {
                        Some(p) if !p.as_os_str().is_empty() => Location::Folder(p.to_path_buf()),
                        _ => Location::ThisPc,
                    };
                    self.go(target);
                    self.tab_mut().pending_select = vec![cur];
                }
            }
            Cmd::Refresh => self.refresh(),
            Cmd::NewTab(l) => self.open_tab(l),
            Cmd::CloseTab(i) => {
                if self.tabs.len() == 1 {
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else if i < self.tabs.len() {
                    self.tabs.remove(i);
                    if i < self.active_tab || self.active_tab >= self.tabs.len() {
                        self.active_tab = self.active_tab.saturating_sub(1);
                    }
                    self.address_edit = None;
                }
            }
            Cmd::CloseOtherTabs(i) => {
                if i < self.tabs.len() {
                    let keep = self.tabs.swap_remove(i);
                    self.tabs = vec![keep];
                    self.active_tab = 0;
                }
            }
            Cmd::SelectTab(i) => {
                if i < self.tabs.len() && i != self.active_tab {
                    self.active_tab = i;
                    self.address_edit = None;
                    self.context_menu = None;
                    self.preview_cache = None;
                    // It may have changed while in the background.
                    self.load_active();
                }
            }
            Cmd::MoveTab(from, to) => {
                if from < self.tabs.len() && to < self.tabs.len() && from != to {
                    let active = self.tabs[self.active_tab].id;
                    let t = self.tabs.remove(from);
                    self.tabs.insert(to, t);
                    self.active_tab = self.tabs.iter().position(|t| t.id == active).unwrap_or(0);
                }
            }
            Cmd::NewWindow(path) => {
                let res = std::env::current_exe()
                    .and_then(|exe| std::process::Command::new(exe).args(path).spawn());
                if let Err(e) = res {
                    self.set_toast(e.to_string(), true);
                }
            }

            Cmd::Open(p, new_tab) => self.open(p, new_tab),
            Cmd::OpenSelection => {
                let sel = self.selection();
                // Explorer opens the first folder here and further ones in tabs.
                let many = sel.len() > 1;
                for p in sel.into_iter().take(15) {
                    let new_tab = many && p.is_dir();
                    self.open(p, new_tab);
                }
            }
            Cmd::OpenWith(p) => {
                if let Err(e) = shell::open_with(&p) {
                    self.set_toast(e, true);
                }
            }
            Cmd::OpenFileLocation(p) => {
                if let Some(parent) = p.parent() {
                    self.go(Location::Folder(parent.to_path_buf()));
                    self.tab_mut().pending_select = vec![p];
                }
            }
            Cmd::OpenTerminal(p) => {
                if let Err(e) = explorer::open_terminal_here(&p) {
                    self.set_toast(e, true);
                }
            }
            Cmd::Properties(paths) => {
                if let Some(Err(e)) = paths.first().map(|p| shell::open_properties(p)) {
                    self.set_toast(e, true);
                }
            }
            Cmd::MoreOptions(paths) => {
                #[cfg(windows)]
                {
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    shell::context_menu::show(paths, move || {
                        let _ = tx.send(BgMessage::ActionDone(Ok(String::new())));
                        ctx.request_repaint();
                    });
                }
                #[cfg(not(windows))]
                let _ = paths;
            }

            Cmd::Cut | Cmd::Copy => {
                let paths = self.selection();
                if !paths.is_empty() {
                    let cut = matches!(cmd, Cmd::Cut);
                    match shell::clipboard_set_files(&paths, cut) {
                        Ok(()) if cut => self.cut_paths = paths.into_iter().collect(),
                        Ok(()) => self.cut_paths.clear(),
                        Err(e) => self.set_toast(e, true),
                    }
                }
            }
            Cmd::Paste(dest) => {
                let dest = dest.or_else(|| self.current_dir().map(Path::to_path_buf));
                if let (Some(dest), Some((paths, cut))) = (dest, shell::clipboard_files()) {
                    self.transfer(paths, dest, cut);
                    if cut {
                        shell::clipboard_clear();
                        self.cut_paths.clear();
                    }
                }
            }
            Cmd::CopyAsPath(paths) => {
                let text: Vec<String> = paths
                    .iter()
                    .map(|p| format!("\"{}\"", p.display()))
                    .collect();
                self.ctx.copy_text(text.join("\r\n"));
            }
            Cmd::Rename => {
                let tab = self.tab();
                let target = tab
                    .focus
                    .clone()
                    .filter(|p| tab.selected.contains(p))
                    .or_else(|| self.selection().into_iter().next());
                if let Some(p) = target {
                    self.start_rename(p);
                }
            }
            Cmd::CommitRename => self.commit_rename(),
            Cmd::Delete(permanent) => self.delete(permanent),
            Cmd::NewFolder => self.create_new("New folder", ""),
            Cmd::NewFile(stem, ext) => self.create_new(stem, ext),
            Cmd::Transfer(src, dest, moving) => self.transfer(src, dest, moving),
            Cmd::Undo => self.undo(),

            Cmd::SelectAll => {
                let tab = self.tab_mut();
                tab.selected = tab.items().iter().map(|e| e.path.clone()).collect();
            }
            Cmd::SelectNone => self.tab_mut().clear_selection(),
            Cmd::InvertSelection => {
                let tab = self.tab_mut();
                tab.selected = tab
                    .items()
                    .iter()
                    .map(|e| e.path.clone())
                    .filter(|p| !tab.selected.contains(p))
                    .collect();
            }

            Cmd::SetView(v) => {
                self.tab_mut().view_mode = v;
                self.remember_view();
            }
            Cmd::SortBy(col) => {
                let tab = self.tab_mut();
                if tab.sort_col == col {
                    tab.sort_dir = match tab.sort_dir {
                        SortDir::Asc => SortDir::Desc,
                        SortDir::Desc => SortDir::Asc,
                    };
                } else {
                    tab.sort_col = col;
                    tab.sort_dir = SortDir::Asc;
                }
                self.sort_active();
                self.remember_view();
            }
            Cmd::SetSortDir(d) => {
                self.tab_mut().sort_dir = d;
                self.sort_active();
                self.remember_view();
            }
            Cmd::SetGroup(g) => {
                let tab = self.tab_mut();
                tab.group_by = g;
                tab.collapsed.clear();
                self.remember_view();
            }
            Cmd::ToggleHidden => {
                self.settings.hidden_items = Some(!self.show_hidden());
                self.save_settings();
                self.tree_children.clear();
                self.load_active();
            }
            Cmd::ToggleExtensions => {
                self.settings.show_extensions = Some(!self.show_extensions());
                self.save_settings();
            }
            Cmd::ToggleCheckboxes => {
                self.settings.item_checkboxes = Some(!self.checkboxes());
                self.save_settings();
            }
            Cmd::ToggleCompact => {
                self.settings.compact_view = Some(!self.compact());
                self.save_settings();
            }
            Cmd::ToggleNavPane => {
                self.settings.nav_pane = !self.settings.nav_pane;
                self.save_settings();
            }
            Cmd::SetDefaultExplorer(on) => {
                match shell::set_default_explorer(on) {
                    Ok(()) if on => self.set_toast(
                        "Win+E and folders now open here. Turn it off in Options.".into(),
                        false,
                    ),
                    Ok(()) => self.set_toast("Windows File Explorer restored".into(), false),
                    Err(e) => self.set_toast(e, true),
                }
                self.is_default = shell::is_default_explorer();
            }
            Cmd::SetSearchHotkey(on) => {
                match shell::set_search_hotkey(on) {
                    Ok(()) if on => self.set_toast("Alt+Space search is on".into(), false),
                    Ok(()) => self.set_toast("Alt+Space search is off".into(), false),
                    Err(e) => self.set_toast(e, true),
                }
                self.search_hotkey = shell::search_hotkey_enabled();
            }
            Cmd::ToggleDetailsPane => {
                self.settings.details_pane = !self.settings.details_pane;
                self.settings.preview_pane = false;
                self.save_settings();
            }
            Cmd::TogglePreviewPane => {
                self.settings.preview_pane = !self.settings.preview_pane;
                self.settings.details_pane = false;
                self.save_settings();
            }

            Cmd::PinToggle(p) => {
                let mut list = self.quick_access();
                match list.iter().position(|x| *x == p) {
                    Some(i) => {
                        list.remove(i);
                    }
                    None => list.push(p),
                }
                self.settings.quick_access = Some(
                    list.iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect(),
                );
                self.save_settings();
            }
            Cmd::ExtractHere(archive, into_sub) => self.spawn(move |tx| {
                let res = explorer::extract_archive(&archive, into_sub)
                    .map(|d| format!("Extracted to {}", d.display()));
                let _ = tx.send(BgMessage::ActionDone(res));
            }),
            Cmd::Compress(paths) => self.spawn(move |tx| {
                let res = explorer::compress_to_zip(&paths).map(|z| {
                    format!(
                        "Created {}",
                        z.file_name().unwrap_or_default().to_string_lossy()
                    )
                });
                let _ = tx.send(BgMessage::ActionDone(res));
            }),
            Cmd::SendTo(target, paths) => {
                if let Err(e) = shell::send_to(&target, &paths) {
                    self.set_toast(e, true);
                }
            }
            Cmd::SetWallpaper(p) => {
                if let Err(e) = explorer::set_desktop_wallpaper(&p) {
                    self.set_toast(e, true);
                }
            }

            Cmd::FocusAddress => {
                self.address_edit = Some(match &self.tab().location {
                    Location::Folder(p) => p.to_string_lossy().into_owned(),
                    other => other.title(),
                });
                self.focus_address = true;
            }
            Cmd::FocusSearch => self.focus_search = true,
            Cmd::Launcher => {
                self.launcher_open = true;
                self.launcher.reset();
            }
        }
    }

    /// What Enter in the address bar does.
    pub fn submit_address(&mut self, text: &str) {
        let text = text.trim().trim_matches('"');
        let lower = text.to_lowercase();
        match lower.as_str() {
            "" => {}
            "home" => self.go(Location::Home),
            "gallery" => self.go(Location::Gallery),
            "this pc" => self.go(Location::ThisPc),
            // Typing a shell name opens it in the current folder, like Explorer.
            "cmd" | "powershell" | "pwsh" | "wt" => {
                let dir = self
                    .current_dir()
                    .map(Path::to_path_buf)
                    .or_else(dirs::home_dir);
                if let Some(dir) = dir {
                    let program = lower.clone();
                    let res = std::process::Command::new(&program)
                        .current_dir(dir)
                        .spawn();
                    if let Err(e) = res {
                        self.set_toast(e.to_string(), true);
                    }
                }
            }
            _ => {
                let path = PathBuf::from(expand_env(text));
                if path.is_dir() {
                    self.go(Location::Folder(path));
                } else if path.is_file() {
                    self.run(Cmd::Open(path, false));
                } else {
                    self.set_toast(format!("Windows can't find '{text}'."), true);
                }
            }
        }
    }

    // ---- purge tools ------------------------------------------------------

    pub fn start_reindex(&mut self) {
        if self.indexing {
            return;
        }
        self.indexing = true;
        self.spawn(|tx| {
            let idx = indexer::build_full_index();
            indexer::save_cached_index(&idx);
            let _ = tx.send(BgMessage::IndexDone(idx));
        });
    }

    pub fn start_cleanup_scan(&mut self) {
        if self.scanning_cleanup {
            return;
        }
        self.scanning_cleanup = true;
        let drive = self.cleanup_drive.clone();
        let settings = self.settings.clone();
        self.spawn(move |tx| {
            let _ = tx.send(BgMessage::CleanupDone(scanner::run_full_scan(
                Some(&drive),
                &settings,
            )));
        });
    }

    pub fn start_duplicates_scan(&mut self) {
        if self.scanning_dups {
            return;
        }
        self.scanning_dups = true;
        let root = PathBuf::from(&self.dup_root);
        let min_mb = self.settings.duplicate_min_mb;
        let never_touch = self.settings.never_touch.clone();
        self.spawn(move |tx| {
            let res = finders::find_duplicates(&root, min_mb, &never_touch);
            let _ = tx.send(BgMessage::DuplicatesDone(res));
        });
    }

    pub fn start_large_files_scan(&mut self) {
        if self.scanning_large {
            return;
        }
        self.scanning_large = true;
        let root = PathBuf::from(&self.large_root);
        let min_mb = self.settings.large_file_min_mb;
        let never_touch = self.settings.never_touch.clone();
        self.spawn(move |tx| {
            let res = finders::find_large_files(&root, min_mb, &never_touch);
            let _ = tx.send(BgMessage::LargeFilesDone(res));
        });
    }

    pub fn start_storage_map_scan(&mut self) {
        if self.scanning_map {
            return;
        }
        self.scanning_map = true;
        let root = PathBuf::from(&self.map_root);
        self.spawn(move |tx| {
            let _ = tx.send(BgMessage::StorageMapDone(disk::scan_storage_map(&root)));
        });
    }

    pub fn start_move_to_trash(&mut self, reqs: Vec<TrashMoveRequest>) {
        if reqs.is_empty() {
            return;
        }
        let settings = self.settings.clone();
        self.spawn(move |tx| {
            let res = crate::purge::move_items_to_trash(reqs, &settings);
            let _ = tx.send(BgMessage::TrashDone(res));
        });
    }

    // ---- launcher ---------------------------------------------------------

    pub fn refresh_launcher_results(&mut self) {
        if let Ok(idx) = self.index.read() {
            self.launcher.refresh(&idx);
        }
    }

    pub fn launch(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Open(path) => self.run(Cmd::Open(path, false)),
            Outcome::Reveal(path) => self.run(Cmd::OpenFileLocation(path)),
            Outcome::Copy(text) => {
                self.ctx.copy_text(text.clone());
                self.set_toast(format!("Copied {text}"), false);
            }
            Outcome::Show(location) => self.go(location),
            Outcome::Terminal => {
                let dir = self
                    .current_dir()
                    .map(Path::to_path_buf)
                    .or_else(dirs::home_dir);
                if let Some(dir) = dir {
                    self.run(Cmd::OpenTerminal(dir));
                }
            }
            Outcome::Reindex => self.start_reindex(),
        }
    }

    // ---- frame loop -------------------------------------------------------

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMessage::IndexLoaded(idx) => {
                    if let Ok(mut guard) = self.index.write() {
                        *guard = idx;
                    }
                    self.run_search();
                }
                BgMessage::IndexDone(idx) => {
                    if let Ok(mut guard) = self.index.write() {
                        *guard = idx;
                    }
                    self.indexing = false;
                    self.run_search();
                    self.refresh_launcher_results();
                }
                BgMessage::AppsLoaded(apps) => {
                    self.launcher.apps = apps;
                    self.refresh_launcher_results();
                }
                BgMessage::DirLoaded(id, seq, res) => self.dir_loaded(id, seq, res),
                BgMessage::SearchDone(id, query, hits) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        if tab.search_text == query {
                            tab.search_hits = hits;
                        }
                    }
                }
                BgMessage::Gallery(items) => self.gallery = items,
                BgMessage::Recent(items) => self.recent = items,
                BgMessage::Reveal(items) => self.reveal(items),
                BgMessage::DirChanged(dir) => {
                    if self.current_dir() == Some(dir.as_path()) {
                        self.dirty_since.get_or_insert_with(Instant::now);
                    }
                }
                BgMessage::ActionDone(res) => {
                    match res {
                        Ok(m) if m.is_empty() => {}
                        Ok(m) => self.set_toast(m, false),
                        Err(e) => self.set_toast(e, true),
                    }
                    self.drives = disk::list_drives();
                    self.load_active();
                }
                BgMessage::CleanupDone(res) => {
                    self.cleanup_selected = res
                        .categories
                        .iter()
                        .flat_map(|c| &c.items)
                        .filter(|i| i.selected_by_default)
                        .map(|i| i.path.clone())
                        .collect();
                    self.cleanup_result = Some(res);
                    self.scanning_cleanup = false;
                }
                BgMessage::DuplicatesDone(groups) => {
                    self.dup_selected.clear();
                    self.dup_results = groups;
                    self.scanning_dups = false;
                }
                BgMessage::LargeFilesDone(items) => {
                    self.large_selected.clear();
                    self.large_results = items;
                    self.scanning_large = false;
                }
                BgMessage::StorageMapDone(node) => {
                    self.map_result = Some(node);
                    self.scanning_map = false;
                }
                BgMessage::TrashDone(res) => {
                    self.history = history::load_history();
                    self.forget_removed();
                    if res.moved_count > 0 {
                        let msg = format!(
                            "Moved {} items to Recycle Bin ({})",
                            res.moved_count,
                            crate::theme::format_bytes(res.freed_bytes)
                        );
                        self.set_toast(msg, false);
                        self.cleanup_selected.clear();
                        self.dup_selected.clear();
                        self.large_selected.clear();
                    } else if let Some(err) = res.failed.first() {
                        self.set_toast(err.clone(), true);
                    }
                }
            }
        }
    }

    fn reveal(&mut self, items: Vec<PathBuf>) {
        let Some(first) = items.first().cloned() else {
            return;
        };
        if self.current_dir() != first.parent() {
            return;
        }
        let tab = self.tab_mut();
        // Still listing: apply when it arrives. Otherwise select right away.
        if tab.loading.is_some() {
            tab.pending_select = items;
        } else {
            tab.selected = items.into_iter().collect();
            tab.focus = Some(first.clone());
            tab.anchor = Some(first.clone());
            tab.scroll_to = Some(first);
        }
    }

    /// Drop whatever no longer exists from the disk tool results.
    fn forget_removed(&mut self) {
        let exists = |p: &str| Path::new(p).exists();
        if let Some(scan) = &mut self.cleanup_result {
            for c in &mut scan.categories {
                c.items.retain(|i| exists(&i.path));
                c.total_bytes = c.items.iter().map(|i| i.size_bytes).sum();
            }
            scan.categories
                .retain(|c| !c.items.is_empty() || !c.skipped_running.is_empty());
        }
        self.large_results.retain(|f| exists(&f.path));
        for g in &mut self.dup_results {
            g.copies.retain(|c| exists(&c.path));
            g.reclaimable_bytes = g.size_bytes * g.copies.len().saturating_sub(1) as u64;
        }
        self.dup_results.retain(|g| g.copies.len() > 1);
        if let Some(node) = &mut self.map_result {
            node.children.retain(|c| exists(&c.path));
        }
    }

    fn dir_loaded(&mut self, id: u64, seq: u64, res: Result<Vec<DirEntryItem>, String>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if tab.loading != Some(seq) {
            return;
        }
        tab.loading = None;
        match res {
            Ok(mut entries) => {
                explorer::sort_entries(&mut entries, tab.sort_col, tab.sort_dir);
                tab.entries = entries;
                tab.error = None;
                let present: HashSet<PathBuf> =
                    tab.entries.iter().map(|e| e.path.clone()).collect();
                if !tab.searching() {
                    tab.selected.retain(|p| present.contains(p));
                }
                let wanted: Vec<PathBuf> = std::mem::take(&mut tab.pending_select)
                    .into_iter()
                    .filter(|p| present.contains(p))
                    .collect();
                if let Some(first) = wanted.first().cloned() {
                    tab.selected = wanted.into_iter().collect();
                    tab.focus = Some(first.clone());
                    tab.anchor = Some(first.clone());
                    tab.scroll_to = Some(first.clone());
                    let rename = std::mem::take(&mut tab.pending_rename);
                    if rename && self.tabs[self.active_tab].id == id {
                        self.start_rename(first);
                    }
                }
            }
            Err(e) => {
                tab.entries.clear();
                tab.error = Some(e);
            }
        }
    }

    /// Keep the watcher on the visible folder and apply debounced changes.
    fn sync_watcher(&mut self) {
        let wanted = self.current_dir().map(Path::to_path_buf);
        if wanted != self.watched {
            if let Some(w) = self.watcher.as_mut() {
                if let Some(old) = &self.watched {
                    let _ = w.unwatch(old);
                }
                if let Some(new) = &wanted {
                    let _ = w.watch(new, RecursiveMode::NonRecursive);
                }
            }
            self.watched = wanted;
            self.dirty_since = None;
        }
        if let Some(since) = self.dirty_since {
            let quiet = Duration::from_millis(300);
            if since.elapsed() >= quiet && self.tab().renaming.is_none() {
                self.dirty_since = None;
                self.load_active();
            } else {
                self.ctx.request_repaint_after(quiet);
            }
        }
    }

    pub fn type_ahead(&mut self, text: &str) {
        if self.typeahead.1.elapsed() > Duration::from_secs(1) {
            self.typeahead.0.clear();
        }
        self.typeahead.1 = Instant::now();
        self.typeahead.0.push_str(&text.to_lowercase());

        // Repeating one letter cycles through the names starting with it.
        let first = self.typeahead.0.chars().next();
        let cycling = self.typeahead.0.chars().all(|c| Some(c) == first);
        let needle = if cycling {
            first.map(String::from).unwrap_or_default()
        } else {
            self.typeahead.0.clone()
        };
        let order: Vec<usize> = self.grouped_items().into_iter().flat_map(|g| g.1).collect();
        let tab = self.tab();
        let items = tab.items();
        let start = order
            .iter()
            .position(|&i| Some(&items[i].path) == tab.focus.as_ref())
            .map_or(0, |p| if cycling { p + 1 } else { p });
        let hit = (0..order.len())
            .map(|k| &items[order[(start + k) % order.len()]])
            .find(|e| e.name.to_lowercase().starts_with(&needle))
            .map(|e| e.path.clone());
        if let Some(path) = hit {
            let tab = self.tab_mut();
            tab.select_only(path.clone());
            tab.scroll_to = Some(path);
        }
    }
}

/// `%VAR%` expansion for the address bar.
fn expand_env(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else {
            break;
        };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) => out.push_str(&v),
            Err(_) => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll();
        self.thumbnails.poll(&ctx);
        // Another program may have replaced a pending cut.
        #[cfg(windows)]
        if shell::frame::take_clipboard_changed() {
            self.cut_paths = match shell::clipboard_files() {
                Some((paths, true)) => paths.into_iter().collect(),
                _ => HashSet::new(),
            };
        }
        self.sync_watcher();

        if let Some((_, _, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }

        #[cfg(windows)]
        if shell::drag_out::take_handed_over() {
            self.drag.paths.clear();
            self.rubber_origin = None;
        }

        // External drag-and-drop from other programs copies into this folder.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // A file dragged out and back into its own folder stays as it is.
        let here = self.current_dir().map(Path::to_path_buf);
        let dropped: Vec<PathBuf> = dropped
            .into_iter()
            .filter(|p| p.parent() != here.as_deref())
            .collect();
        if let (false, Some(dir)) = (dropped.is_empty(), self.current_dir()) {
            let dir = dir.to_path_buf();
            self.cmds.push(Cmd::Transfer(dropped, dir, false));
        }

        ui::keys::handle(self, &ctx);
        ui::show(self, ui);

        for cmd in std::mem::take(&mut self.cmds) {
            self.run(cmd);
            ctx.request_repaint();
        }

        let title = format!("{} - File Explorer", self.tab().location.title());
        if ctx.input(|i| i.viewport().title.as_deref() != Some(title.as_str())) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_variables_and_keeps_unknown_ones() {
        std::env::set_var("FWE_T", "x");
        assert_eq!(expand_env("%FWE_T%\\a"), "x\\a");
        assert_eq!(expand_env("%FWE_NOPE%"), "%FWE_NOPE%");
        assert_eq!(expand_env("100%"), "100%");
    }

    #[test]
    fn search_is_scoped_to_the_folder() {
        use crate::models::CompactEntry;
        let entry = |name: &str, parent_idx| CompactEntry {
            name: name.into(),
            parent_idx,
            drive_idx: 0,
            is_dir: false,
            size_bytes: 1,
            modified_secs: 1,
        };
        let index = CompactIndex {
            drives: vec!["C:".into()],
            dirs: vec!["C:\\a".into(), "C:\\a\\sub".into(), "C:\\ab".into()],
            entries: vec![entry("x1", 0), entry("x2", 1), entry("x3", 2)],
        };
        let mut names: Vec<String> = search_under(&index, Some(Path::new("C:\\a")), "x")
            .into_iter()
            .map(|e| e.name)
            .collect();
        names.sort();
        assert_eq!(names, ["x1", "x2"]);
    }
}
