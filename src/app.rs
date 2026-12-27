use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::explorer;
use crate::icons;
use crate::indexer;
use crate::launcher::{self, InstalledApp, LauncherEntryKind, LauncherItem};
use crate::models::{
    AppSettings, ClipboardOp, CompactIndex, DriveInfo, DuplicateGroup, ExplorerTab, FileClipboard,
    LargeFileEntry, RemovalSession, ScanResult, SearchResponse, StorageNode, TrashMoveRequest,
    TrashMoveResult, ViewMode,
};
use crate::purge::{disk, finders, history, safety, scanner};
use crate::theme::{self, ACCENT, ACCENT_SOFT, BG_CHROME, DANGER, SUCCESS, TEXT_MUTED, TEXT_PRIMARY, WARNING};
use crate::thumbnails::ThumbnailManager;
use crate::ui;
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveView {
    Explorer,
    GlobalSearch,
    CleanUp,
    Duplicates,
    LargeFiles,
    StorageMap,
    History,
    Settings,
}

#[derive(Debug, Clone)]
pub enum AppModal {
    NewFolder { parent: PathBuf, name: String },
    NewFile { parent: PathBuf, name: String },
    Rename { path: PathBuf, new_name: String },
    PermanentDelete { paths: Vec<PathBuf> },
}

pub enum BgMessage {
    IndexDone(CompactIndex),
    AppsLoaded(Vec<InstalledApp>),
    HotkeyPressed,
    ActionDone(Result<String, String>),
    CleanupDone(ScanResult),
    DuplicatesDone(Vec<DuplicateGroup>),
    LargeFilesDone(Vec<LargeFileEntry>),
    StorageMapDone(StorageNode),
    TrashDone(TrashMoveResult),
    PasteDone(Result<usize, String>),
}

pub struct FuckExplorerApp {
    pub active_view: ActiveView,
    pub tabs: Vec<ExplorerTab>,
    pub active_tab: usize,
    pub path_bar_text: String,
    pub editing_path: bool,
    pub focus_path_bar: bool,
    pub clipboard: Option<FileClipboard>,
    pub show_preview: bool,
    pub preview_cache: Option<(PathBuf, Option<String>)>,
    pub thumbnails: ThumbnailManager,

    pub index: Arc<RwLock<CompactIndex>>,
    pub indexing: bool,
    pub search_query: String,
    pub search_category: String,
    pub search_drive: String,
    pub search_results: SearchResponse,
    pub focus_global_search: bool,

    pub drives: Vec<DriveInfo>,
    pub settings: AppSettings,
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

    pub history: Vec<RemovalSession>,
    pub modal: Option<AppModal>,
    pub toast: Option<(String, bool, Instant)>,

    // Keypirinha-style Alt+Space Launcher
    pub launcher_open: bool,
    pub launcher_focus: bool,
    pub launcher_query: String,
    pub launcher_selected: usize,
    pub launcher_items: Vec<LauncherItem>,
    pub installed_apps: Vec<InstalledApp>,
    _hotkey_manager: Option<GlobalHotKeyManager>,

    pub process_ram_bytes: u64,
    last_ram_check: Instant,
    sys_for_ram: System,

    tx: Sender<BgMessage>,
    rx: Receiver<BgMessage>,
}

impl FuckExplorerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply_theme(&cc.egui_ctx);

        let (tx, rx) = mpsc::channel();
        let settings = history::load_settings();
        let drives = disk::list_drives();
        let default_drive = drives
            .first()
            .map(|d| d.mount_point.clone())
            .unwrap_or_else(|| "C:\\".to_string());
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from(&default_drive));
        let home_str = home.to_string_lossy().to_string();

        let cached_index = indexer::load_cached_index();
        let index_arc = Arc::new(RwLock::new(cached_index));

        let tab = ExplorerTab::new_this_pc();

        // Register global hotkey Alt+Space (fallback Ctrl+Shift+Space)
        let hotkey_manager = GlobalHotKeyManager::new().ok().and_then(|mgr| {
            let alt_space = HotKey::new(Some(Modifiers::ALT), Code::Space);
            let ctrl_shift_space = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space);
            if mgr.register(alt_space).is_ok() || mgr.register(ctrl_shift_space).is_ok() {
                Some(mgr)
            } else {
                None
            }
        });
        if hotkey_manager.is_some() {
            let hk_tx = tx.clone();
            let hk_ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let receiver = GlobalHotKeyEvent::receiver();
                while let Ok(ev) = receiver.recv() {
                    if ev.state == HotKeyState::Pressed {
                        let _ = hk_tx.send(BgMessage::HotkeyPressed);
                        hk_ctx.request_repaint();
                    }
                }
            });
        }

        // Scan Start Menu / Desktop apps in background for Keypirinha-style launcher
        {
            let apps_tx = tx.clone();
            let apps_ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let apps = launcher::scan_installed_apps();
                let _ = apps_tx.send(BgMessage::AppsLoaded(apps));
                apps_ctx.request_repaint();
            });
        }

        let mut app = Self {
            active_view: ActiveView::Explorer,
            tabs: vec![tab],
            active_tab: 0,
            path_bar_text: "This PC".to_string(),
            editing_path: false,
            focus_path_bar: false,
            clipboard: None,
            show_preview: true,
            preview_cache: None,
            thumbnails: ThumbnailManager::new(),

            index: index_arc,
            indexing: false,
            search_query: String::new(),
            search_category: "all".to_string(),
            search_drive: "ALL".to_string(),
            search_results: SearchResponse::default(),
            focus_global_search: false,

            drives,
            settings,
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

            history: history::load_history(),
            modal: None,
            toast: None,

            launcher_open: false,
            launcher_focus: false,
            launcher_query: String::new(),
            launcher_selected: 0,
            launcher_items: Vec::new(),
            installed_apps: Vec::new(),
            _hotkey_manager: hotkey_manager,

            process_ram_bytes: 0,
            last_ram_check: Instant::now() - Duration::from_secs(10),
            sys_for_ram: System::new(),

            tx,
            rx,
        };

        app.run_search();
        app.refresh_launcher_results();
        app.start_reindex(&cc.egui_ctx);
        app
    }

    pub fn current_dir(&self) -> &PathBuf {
        &self.tabs[self.active_tab].current_dir
    }

    pub fn set_toast(&mut self, msg: String, is_error: bool) {
        self.toast = Some((msg, is_error, Instant::now()));
    }

    pub fn refresh_launcher_results(&mut self) {
        if let Ok(idx) = self.index.read() {
            self.launcher_items =
                launcher::search_launcher(&self.launcher_query, &self.installed_apps, &idx, 12);
        }
        if self.launcher_selected >= self.launcher_items.len() {
            self.launcher_selected = 0;
        }
    }

    pub fn toggle_pin_folder(&mut self, path: &std::path::Path) {
        let s = path.to_string_lossy().to_string();
        if let Some(pos) = self
            .settings
            .pinned_folders
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&s))
        {
            self.settings.pinned_folders.remove(pos);
            self.set_toast("Unpinned from Quick Access".into(), false);
        } else {
            self.settings.pinned_folders.push(s);
            self.set_toast("Pinned to Quick Access".into(), false);
        }
        let _ = history::save_settings(&self.settings);
    }

    pub fn is_pinned_folder(&self, path: &std::path::Path) -> bool {
        let s = path.to_string_lossy();
        self.settings
            .pinned_folders
            .iter()
            .any(|p| p.eq_ignore_ascii_case(s.as_ref()))
    }

    pub fn spawn_bg_action<F>(&self, ctx: &egui::Context, f: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = f();
            let _ = tx.send(BgMessage::ActionDone(res));
            ctx.request_repaint();
        });
    }

    pub fn new_tab(&mut self, dir: PathBuf) {
        let mut tab = ExplorerTab::new(dir.clone());
        match explorer::read_directory(&dir, self.settings.show_hidden) {
            Ok(mut entries) => {
                explorer::sort_entries(&mut entries, tab.sort_col, tab.sort_dir);
                tab.entries = entries;
            }
            Err(e) => tab.error = Some(e),
        }
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.path_bar_text = dir.to_string_lossy().to_string();
        self.active_view = ActiveView::Explorer;
    }

    pub fn new_this_pc_tab(&mut self) {
        self.tabs.push(ExplorerTab::new_this_pc());
        self.active_tab = self.tabs.len() - 1;
        self.path_bar_text = "This PC".to_string();
        self.active_view = ActiveView::Explorer;
    }

    pub fn navigate_to_this_pc(&mut self) {
        let tab = &mut self.tabs[self.active_tab];
        if !tab.is_this_pc {
            let prev = tab.current_dir.clone();
            tab.history_back.push(prev);
            tab.history_forward.clear();
        }
        tab.is_this_pc = true;
        tab.title = "This PC".to_string();
        tab.current_dir = PathBuf::new();
        tab.entries.clear();
        tab.selected.clear();
        tab.error = None;
        self.path_bar_text = "This PC".to_string();
        self.preview_cache = None;
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.path_bar_text = self.tabs[self.active_tab]
            .current_dir
            .to_string_lossy()
            .to_string();
    }

    pub fn load_dir_into_active(&mut self, dir: PathBuf, push_history: bool) {
        let show_hidden = self.settings.show_hidden;
        let tab = &mut self.tabs[self.active_tab];
        if push_history && (tab.is_this_pc || tab.current_dir != dir) {
            if !tab.is_this_pc {
                let prev = tab.current_dir.clone();
                tab.history_back.push(prev);
            }
            tab.history_forward.clear();
        }
        tab.is_this_pc = false;
        tab.current_dir = dir.clone();
        tab.title = crate::models::dir_display_title(&dir);
        tab.selected.clear();
        tab.error = None;
        match explorer::read_directory(&dir, show_hidden) {
            Ok(mut entries) => {
                explorer::sort_entries(&mut entries, tab.sort_col, tab.sort_dir);
                tab.entries = entries;
            }
            Err(e) => {
                tab.entries.clear();
                tab.error = Some(e);
            }
        }
        self.path_bar_text = dir.to_string_lossy().to_string();
        self.preview_cache = None;
    }

    pub fn navigate_to(&mut self, dir: PathBuf) {
        self.load_dir_into_active(dir, true);
    }

    pub fn go_back(&mut self) {
        let prev = self.tabs[self.active_tab].history_back.pop();
        if let Some(p) = prev {
            let cur = self.tabs[self.active_tab].current_dir.clone();
            self.tabs[self.active_tab].history_forward.push(cur);
            self.load_dir_into_active(p, false);
        }
    }

    pub fn go_forward(&mut self) {
        let next = self.tabs[self.active_tab].history_forward.pop();
        if let Some(p) = next {
            let cur = self.tabs[self.active_tab].current_dir.clone();
            self.tabs[self.active_tab].history_back.push(cur);
            self.load_dir_into_active(p, false);
        }
    }

    pub fn go_up(&mut self) {
        if let Some(parent) = self.tabs[self.active_tab].current_dir.parent().map(|p| p.to_path_buf()) {
            self.navigate_to(parent);
        }
    }

    pub fn refresh_active_tab(&mut self) {
        let dir = self.tabs[self.active_tab].current_dir.clone();
        self.load_dir_into_active(dir, false);
    }

    pub fn run_search(&mut self) {
        if let Ok(idx) = self.index.read() {
            self.search_results = indexer::search_index(
                &idx,
                &self.search_query,
                &self.search_category,
                &self.search_drive,
                120,
            );
        }
    }

    pub fn start_reindex(&mut self, ctx: &egui::Context) {
        if self.indexing {
            return;
        }
        self.indexing = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let idx = indexer::build_full_index();
            indexer::save_cached_index(&idx);
            let _ = tx.send(BgMessage::IndexDone(idx));
            ctx.request_repaint();
        });
    }

    pub fn start_cleanup_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_cleanup {
            return;
        }
        self.scanning_cleanup = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let drive = self.cleanup_drive.clone();
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            let res = scanner::run_full_scan(Some(&drive), &settings);
            let _ = tx.send(BgMessage::CleanupDone(res));
            ctx.request_repaint();
        });
    }

    pub fn start_duplicates_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_dups {
            return;
        }
        self.scanning_dups = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let root = PathBuf::from(&self.dup_root);
        let min_mb = self.settings.duplicate_min_mb;
        let never_touch = self.settings.never_touch.clone();
        std::thread::spawn(move || {
            let res = finders::find_duplicates(&root, min_mb, &never_touch);
            let _ = tx.send(BgMessage::DuplicatesDone(res));
            ctx.request_repaint();
        });
    }

    pub fn start_large_files_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_large {
            return;
        }
        self.scanning_large = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let root = PathBuf::from(&self.large_root);
        let min_mb = self.settings.large_file_min_mb;
        let never_touch = self.settings.never_touch.clone();
        std::thread::spawn(move || {
            let res = finders::find_large_files(&root, min_mb, &never_touch);
            let _ = tx.send(BgMessage::LargeFilesDone(res));
            ctx.request_repaint();
        });
    }

    pub fn start_storage_map_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_map {
            return;
        }
        self.scanning_map = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let root = PathBuf::from(&self.map_root);
        std::thread::spawn(move || {
            let res = disk::scan_storage_map(&root);
            let _ = tx.send(BgMessage::StorageMapDone(res));
            ctx.request_repaint();
        });
    }

    pub fn start_move_to_trash(&mut self, reqs: Vec<TrashMoveRequest>, ctx: &egui::Context) {
        if reqs.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            let res = crate::purge::move_items_to_trash(reqs, &settings);
            let _ = tx.send(BgMessage::TrashDone(res));
            ctx.request_repaint();
        });
    }

    pub fn paste_into_current_tab(&mut self, ctx: &egui::Context) {
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        let dest = self.current_dir().clone();
        let clear_after = clip.op == ClipboardOp::Cut;
        if clear_after {
            self.clipboard = None;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = explorer::paste_items(&clip, &dest);
            let _ = tx.send(BgMessage::PasteDone(res));
            ctx.request_repaint();
        });
    }

    fn poll_bg_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMessage::IndexDone(idx) => {
                    let count = idx.entries.len();
                    if let Ok(mut guard) = self.index.write() {
                        *guard = idx;
                    }
                    self.indexing = false;
                    self.run_search();
                    self.refresh_launcher_results();
                    self.set_toast(format!("Indexed {} files & folders", count), false);
                }
                BgMessage::AppsLoaded(apps) => {
                    self.installed_apps = apps;
                    self.refresh_launcher_results();
                }
                BgMessage::HotkeyPressed => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.launcher_open = true;
                    self.launcher_focus = true;
                    self.launcher_selected = 0;
                    self.refresh_launcher_results();
                }
                BgMessage::ActionDone(res) => match res {
                    Ok(m) => {
                        self.set_toast(m, false);
                        self.refresh_active_tab();
                    }
                    Err(e) => self.set_toast(e, true),
                },
                BgMessage::CleanupDone(res) => {
                    self.cleanup_selected.clear();
                    for cat in &res.categories {
                        for item in &cat.items {
                            if item.selected_by_default {
                                self.cleanup_selected.insert(item.path.clone());
                            }
                        }
                    }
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
                    if res.moved_count > 0 {
                        self.set_toast(
                            format!(
                                "Moved {} items to Recycle Bin ({})",
                                res.moved_count,
                                theme::format_bytes(res.freed_bytes)
                            ),
                            false,
                        );
                        self.cleanup_selected.clear();
                        self.dup_selected.clear();
                        self.large_selected.clear();
                        self.refresh_active_tab();
                    } else if let Some(first_err) = res.failed.first() {
                        self.set_toast(first_err.clone(), true);
                    }
                }
                BgMessage::PasteDone(res) => match res {
                    Ok(n) => {
                        self.set_toast(format!("Pasted {} items", n), false);
                        self.refresh_active_tab();
                    }
                    Err(e) => self.set_toast(e, true),
                },
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.modal.is_some() {
            return;
        }
        let wants_text = ctx.wants_keyboard_input();

        ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;

            if ctrl && i.key_pressed(egui::Key::T) {
                let dir = self.current_dir().clone();
                self.new_tab(dir);
            } else if ctrl && i.key_pressed(egui::Key::W) && self.active_view == ActiveView::Explorer {
                let idx = self.active_tab;
                self.close_tab(idx);
            } else if ctrl && i.key_pressed(egui::Key::L) {
                self.active_view = ActiveView::Explorer;
                self.editing_path = true;
                self.focus_path_bar = true;
                self.path_bar_text = self.current_dir().to_string_lossy().to_string();
            } else if ctrl && i.key_pressed(egui::Key::F) {
                self.active_view = ActiveView::GlobalSearch;
                self.focus_global_search = true;
            } else if ctrl && shift && i.key_pressed(egui::Key::N) && self.active_view == ActiveView::Explorer {
                self.modal = Some(AppModal::NewFolder {
                    parent: self.current_dir().clone(),
                    name: String::new(),
                });
            } else if ctrl && i.key_pressed(egui::Key::H) {
                self.settings.show_hidden = !self.settings.show_hidden;
                let _ = history::save_settings(&self.settings);
                self.refresh_active_tab();
            } else if i.key_pressed(egui::Key::F5) && self.active_view == ActiveView::Explorer {
                self.refresh_active_tab();
            } else if alt && i.key_pressed(egui::Key::ArrowLeft) && self.active_view == ActiveView::Explorer {
                self.go_back();
            } else if alt && i.key_pressed(egui::Key::ArrowRight) && self.active_view == ActiveView::Explorer {
                self.go_forward();
            } else if alt && i.key_pressed(egui::Key::ArrowUp) && self.active_view == ActiveView::Explorer {
                self.go_up();
            } else if !wants_text && i.key_pressed(egui::Key::F2) && self.active_view == ActiveView::Explorer {
                if let Some(p) = self.tabs[self.active_tab].selected.iter().next().cloned() {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.modal = Some(AppModal::Rename { path: p, new_name: name });
                }
            } else if !wants_text && ctrl && i.key_pressed(egui::Key::C) && self.active_view == ActiveView::Explorer {
                let paths: Vec<_> = self.tabs[self.active_tab].selected.iter().cloned().collect();
                if !paths.is_empty() {
                    self.clipboard = Some(FileClipboard { op: ClipboardOp::Copy, paths });
                    self.set_toast("Copied to clipboard".into(), false);
                }
            } else if !wants_text && ctrl && i.key_pressed(egui::Key::X) && self.active_view == ActiveView::Explorer {
                let paths: Vec<_> = self.tabs[self.active_tab].selected.iter().cloned().collect();
                if !paths.is_empty() {
                    self.clipboard = Some(FileClipboard { op: ClipboardOp::Cut, paths });
                    self.set_toast("Cut to clipboard".into(), false);
                }
            } else if !wants_text && ctrl && i.key_pressed(egui::Key::V) && self.active_view == ActiveView::Explorer {
                self.paste_into_current_tab(ctx);
            } else if !wants_text && i.key_pressed(egui::Key::Delete) && self.active_view == ActiveView::Explorer {
                let paths: Vec<_> = self.tabs[self.active_tab].selected.iter().cloned().collect();
                if !paths.is_empty() {
                    if shift {
                        self.modal = Some(AppModal::PermanentDelete { paths });
                    } else {
                        let reqs: Vec<TrashMoveRequest> = paths
                            .into_iter()
                            .map(|p| {
                                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                let sz = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                                TrashMoveRequest {
                                    path: p.to_string_lossy().to_string(),
                                    name,
                                    size_bytes: sz,
                                    category: "Explorer".into(),
                                }
                            })
                            .collect();
                        self.start_move_to_trash(reqs, ctx);
                    }
                }
            }
        });
    }

    fn draw_modals(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.clone() else {
            return;
        };
        let mut close = false;
        match modal {
            AppModal::NewFolder { parent, mut name } => {
                egui::Window::new("New Folder")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label("Folder name:");
                        let resp = ui.text_edit_singleline(&mut name);
                        resp.request_focus();
                        ui.horizontal(|ui| {
                            if ui.button("Create").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                match explorer::create_folder(&parent, &name) {
                                    Ok(_) => {
                                        self.refresh_active_tab();
                                        self.set_toast(format!("Created '{}'", name.trim()), false);
                                    }
                                    Err(e) => self.set_toast(e, true),
                                }
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    self.modal = Some(AppModal::NewFolder { parent, name });
                }
            }
            AppModal::NewFile { parent, mut name } => {
                egui::Window::new("New Text Document")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label("File name:");
                        let resp = ui.text_edit_singleline(&mut name);
                        resp.request_focus();
                        ui.horizontal(|ui| {
                            if ui.button("Create").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                match explorer::create_file(&parent, &name) {
                                    Ok(_) => {
                                        self.refresh_active_tab();
                                        self.set_toast(format!("Created '{}'", name.trim()), false);
                                    }
                                    Err(e) => self.set_toast(e, true),
                                }
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    self.modal = Some(AppModal::NewFile { parent, name });
                }
            }
            AppModal::Rename { path, mut new_name } => {
                egui::Window::new("Rename")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label("New name:");
                        let resp = ui.text_edit_singleline(&mut new_name);
                        resp.request_focus();
                        ui.horizontal(|ui| {
                            if ui.button("Rename").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                match explorer::rename_item(&path, &new_name) {
                                    Ok(_) => {
                                        self.refresh_active_tab();
                                        self.set_toast("Renamed".into(), false);
                                    }
                                    Err(e) => self.set_toast(e, true),
                                }
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    self.modal = Some(AppModal::Rename { path, new_name });
                }
            }
            AppModal::PermanentDelete { paths } => {
                egui::Window::new("Permanent Delete")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.colored_label(
                            DANGER,
                            format!(
                                "Permanently delete {} item(s)? This CANNOT be undone.",
                                paths.len()
                            ),
                        );
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Delete Permanently").color(DANGER)).clicked() {
                                let mut err_opt = None;
                                for p in &paths {
                                    if let Err(e) = safety::permanent_delete_guarded(p, &self.settings.never_touch) {
                                        err_opt = Some(e);
                                    }
                                }
                                if let Some(e) = err_opt {
                                    self.set_toast(e, true);
                                } else {
                                    self.set_toast(format!("Deleted {} item(s)", paths.len()), false);
                                }
                                self.refresh_active_tab();
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
            }
        }
        if close {
            self.modal = None;
        }
    }

    fn execute_launcher_item(&mut self, item: LauncherItem, open_parent_in_tab: bool, ctx: &egui::Context) {
        self.launcher_open = false;
        match item.kind {
            LauncherEntryKind::Math(val) => {
                ctx.copy_text(val.clone());
                self.set_toast(format!("Copied {}", val), false);
            }
            LauncherEntryKind::Command(cmd) => match cmd {
                "cmd:cleanup" => self.active_view = ActiveView::CleanUp,
                "cmd:duplicates" => self.active_view = ActiveView::Duplicates,
                "cmd:large" => self.active_view = ActiveView::LargeFiles,
                "cmd:map" => self.active_view = ActiveView::StorageMap,
                "cmd:history" => self.active_view = ActiveView::History,
                "cmd:thispc" => {
                    self.active_view = ActiveView::Explorer;
                    self.navigate_to_this_pc();
                }
                "cmd:settings" => self.active_view = ActiveView::Settings,
                "cmd:reindex" => self.start_reindex(ctx),
                "cmd:terminal" => {
                    let dir = if self.tabs[self.active_tab].is_this_pc {
                        dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"))
                    } else {
                        self.current_dir().clone()
                    };
                    let _ = explorer::open_terminal_here(&dir);
                }
                "cmd:taskmgr" => { let _ = explorer::open_path(std::path::Path::new("taskmgr.exe")); }
                "cmd:control" => { let _ = explorer::open_path(std::path::Path::new("control.exe")); }
                _ => {}
            },
            LauncherEntryKind::App => {
                if let Err(e) = explorer::open_path(std::path::Path::new(&item.target)) {
                    self.set_toast(e, true);
                } else {
                    self.set_toast(format!("Launched {}", item.title), false);
                }
            }
            LauncherEntryKind::File { is_dir, parent_dir, .. } => {
                let p = PathBuf::from(&item.target);
                if open_parent_in_tab || is_dir {
                    let nav = if is_dir { p.clone() } else { PathBuf::from(&parent_dir) };
                    self.active_view = ActiveView::Explorer;
                    self.navigate_to(nav);
                    if !is_dir {
                        self.tabs[self.active_tab].selected.clear();
                        self.tabs[self.active_tab].selected.insert(p);
                    }
                } else if let Err(e) = explorer::open_path(&p) {
                    self.set_toast(e, true);
                }
            }
        }
    }

    fn draw_launcher_overlay(&mut self, ctx: &egui::Context) {
        if !self.launcher_open {
            return;
        }
        let mut chosen: Option<(LauncherItem, bool)> = None;
        let mut close = false;

        egui::Window::new("launcher_overlay")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_size(egui::vec2(620.0, 380.0))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 72.0))
            .frame(
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .stroke(egui::Stroke::new(1.0_f32, ACCENT))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut self.launcher_query)
                        .hint_text("Launch app, run command, search files, or type = 2+2 ...")
                        .font(egui::FontId::proportional(16.0))
                        .desired_width(ui.available_width()),
                );
                if self.launcher_focus {
                    input.request_focus();
                    self.launcher_focus = false;
                }
                if input.changed() {
                    self.launcher_selected = 0;
                    self.refresh_launcher_results();
                }

                ui.input(|i| {
                    if i.key_pressed(egui::Key::Escape) {
                        close = true;
                    }
                    if i.key_pressed(egui::Key::ArrowDown) && !self.launcher_items.is_empty() {
                        self.launcher_selected = (self.launcher_selected + 1) % self.launcher_items.len();
                    }
                    if i.key_pressed(egui::Key::ArrowUp) && !self.launcher_items.is_empty() {
                        if self.launcher_selected == 0 {
                            self.launcher_selected = self.launcher_items.len() - 1;
                        } else {
                            self.launcher_selected -= 1;
                        }
                    }
                    if i.key_pressed(egui::Key::Enter) && !self.launcher_items.is_empty() {
                        let open_parent = i.modifiers.ctrl || i.modifiers.command;
                        if let Some(item) = self.launcher_items.get(self.launcher_selected).cloned() {
                            chosen = Some((item, open_parent));
                        }
                    }
                });

                ui.add_space(6.0);
                ui.separator();

                egui::ScrollArea::vertical()
                    .id_salt("launcher_results")
                    .max_height(290.0)
                    .show(ui, |ui| {
                        for (idx, item) in self.launcher_items.iter().enumerate() {
                            let selected = idx == self.launcher_selected;
                            let bg = if selected { ACCENT_SOFT } else { BG_CHROME };
                            let resp = egui::Frame::new()
                                .fill(bg)
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                                        match &item.kind {
                                            LauncherEntryKind::App => {
                                                icons::draw_file_icon(ui.painter(), ir, "exe");
                                            }
                                            LauncherEntryKind::Command(_) => {
                                                icons::draw_quick_access_icon(ui.painter(), ir, "This PC");
                                            }
                                            LauncherEntryKind::Math(_) => {
                                                ui.painter().text(ir.center(), egui::Align2::CENTER_CENTER, "=", egui::FontId::monospace(14.0), ACCENT);
                                            }
                                            LauncherEntryKind::File { is_dir, extension, .. } => {
                                                if *is_dir {
                                                    icons::draw_folder_icon(ui.painter(), ir);
                                                } else {
                                                    icons::draw_file_icon(ui.painter(), ir, extension);
                                                }
                                            }
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&item.title).size(13.0).color(TEXT_PRIMARY).strong());
                                            ui.label(RichText::new(&item.subtitle).size(10.5).color(TEXT_MUTED));
                                        });
                                    });
                                })
                                .response;
                            let click = ui.interact(resp.rect, ui.id().with(("lnch", idx)), egui::Sense::click());
                            if click.hovered() {
                                self.launcher_selected = idx;
                            }
                            if click.clicked() {
                                chosen = Some((item.clone(), false));
                            }
                        }
                    });

                ui.add_space(4.0);
                ui.label(
                    RichText::new("Enter: Launch / Open   •   Ctrl+Enter: Open folder in tab   •   Esc: Close")
                        .small()
                        .color(TEXT_MUTED),
                );
            });

        if close {
            self.launcher_open = false;
        }
        if let Some((item, open_parent)) = chosen {
            self.execute_launcher_item(item, open_parent, ctx);
        }
    }

    fn update_ram_metric(&mut self) {
        if self.last_ram_check.elapsed() >= Duration::from_secs(2) {
            let pid = Pid::from_u32(std::process::id());
            self.sys_for_ram
                .refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            if let Some(proc) = self.sys_for_ram.process(pid) {
                self.process_ram_bytes = proc.memory();
            }
            self.last_ram_check = Instant::now();
        }
    }
}

impl eframe::App for FuckExplorerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_bg_messages(ctx);
        self.thumbnails.poll(ctx);
        self.update_ram_metric();
        self.handle_shortcuts(ctx);

        // Auto-clear toast after 4 seconds
        if let Some((_, _, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            }
        }

        // Bottom Status Bar (Windows 11 style with quick view toggles)
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(26.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                    .inner_margin(egui::Margin::symmetric(10, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let tab = &self.tabs[self.active_tab];
                    let count_txt = if tab.is_this_pc {
                        format!("{} drives", self.drives.len())
                    } else {
                        format!("{} items", tab.entries.len())
                    };
                    ui.label(RichText::new(count_txt).size(11.5).color(TEXT_MUTED));
                    if !tab.selected.is_empty() {
                        ui.separator();
                        ui.label(RichText::new(format!("{} selected", tab.selected.len())).size(11.5).color(ACCENT));
                    }
                    if let Some((msg, is_err, _)) = &self.toast {
                        ui.separator();
                        ui.colored_label(
                            if *is_err { DANGER } else { SUCCESS },
                            RichText::new(msg).size(11.5),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("RAM: {}", theme::format_bytes(self.process_ram_bytes)))
                                .size(11.5)
                                .color(SUCCESS),
                        );
                        ui.separator();
                        if self.indexing {
                            ui.label(RichText::new("Indexing...").size(11.5).color(WARNING));
                        } else {
                            let cnt = self.index.read().map(|i| i.entries.len()).unwrap_or(0);
                            ui.label(RichText::new(format!("{} indexed", cnt)).size(11.5).color(TEXT_MUTED));
                        }
                        if self.active_view == ActiveView::Explorer && !self.tabs[self.active_tab].is_this_pc {
                            ui.separator();
                            let vm = self.tabs[self.active_tab].view_mode;
                            if ui.selectable_label(vm == ViewMode::LargeIcons, "Icons").clicked() {
                                self.tabs[self.active_tab].view_mode = ViewMode::LargeIcons;
                            }
                            if ui.selectable_label(vm == ViewMode::Details, "Details").clicked() {
                                self.tabs[self.active_tab].view_mode = ViewMode::Details;
                            }
                        }
                    });
                });
            });

        // Left Navigation Pane (Windows 11 File Explorer style)
        egui::SidePanel::left("sidebar")
            .default_width(215.0)
            .min_width(175.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ctx, |ui| {
                let is_pc_active = self.active_view == ActiveView::Explorer && self.tabs[self.active_tab].is_this_pc;
                let cur_dir = self.current_dir().clone();

                // Quick Access (default + user-pinned folders)
                for (label, path) in explorer::quick_access_paths() {
                    let is_active = self.active_view == ActiveView::Explorer && !is_pc_active && cur_dir == path;
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                        icons::draw_quick_access_icon(ui.painter(), ir, label);
                        if ui.selectable_label(is_active, RichText::new(label).size(12.5)).clicked() {
                            self.active_view = ActiveView::Explorer;
                            self.navigate_to(path);
                        }
                    });
                }

                let mut unpin_path: Option<PathBuf> = None;
                for pinned in self.settings.pinned_folders.clone() {
                    let p = PathBuf::from(&pinned);
                    let title = crate::models::dir_display_title(&p);
                    let is_active = self.active_view == ActiveView::Explorer && !is_pc_active && cur_dir == p;
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                        icons::draw_folder_icon(ui.painter(), ir);
                        let resp = ui.selectable_label(is_active, RichText::new(title).size(12.0));
                        if resp.clicked() {
                            self.active_view = ActiveView::Explorer;
                            self.navigate_to(p.clone());
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Open in New Tab").clicked() {
                                self.new_tab(p.clone());
                                ui.close_menu();
                            }
                            if ui.button("Unpin from Quick Access").clicked() {
                                unpin_path = Some(p.clone());
                                ui.close_menu();
                            }
                        });
                    });
                }
                if let Some(p) = unpin_path {
                    self.toggle_pin_folder(&p);
                }

                ui.add_space(6.0);
                ui.separator();

                // This PC + Drives
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                    icons::draw_quick_access_icon(ui.painter(), ir, "This PC");
                    if ui.selectable_label(is_pc_active, RichText::new("This PC").strong().size(12.5)).clicked() {
                        self.active_view = ActiveView::Explorer;
                        self.navigate_to_this_pc();
                    }
                });

                for d in self.drives.clone() {
                    let p = PathBuf::from(&d.mount_point);
                    let is_active = self.active_view == ActiveView::Explorer && !is_pc_active && cur_dir == p;
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        let (ir, _) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                        icons::draw_drive_icon(ui.painter(), ir);
                        if ui.selectable_label(is_active, RichText::new(&d.name).size(12.0)).clicked() {
                            self.active_view = ActiveView::Explorer;
                            self.navigate_to(p);
                        }
                    });
                }

                ui.add_space(8.0);
                ui.separator();
                if ui
                    .button(RichText::new("Launcher (Alt+Space)").size(11.5).color(ACCENT))
                    .clicked()
                {
                    self.launcher_open = true;
                    self.launcher_focus = true;
                    self.launcher_selected = 0;
                    self.refresh_launcher_results();
                }
                ui.add_space(4.0);
                ui.label(RichText::new("TOOLS & PURGE").small().strong().color(TEXT_MUTED));
                for (view, label) in [
                    (ActiveView::GlobalSearch, "Instant Search"),
                    (ActiveView::CleanUp, "Clean Up (Junk)"),
                    (ActiveView::Duplicates, "Duplicate Finder"),
                    (ActiveView::LargeFiles, "Large Files"),
                    (ActiveView::StorageMap, "Storage Map"),
                    (ActiveView::History, "Recently Removed"),
                    (ActiveView::Settings, "Settings"),
                ] {
                    if ui
                        .selectable_label(self.active_view == view, RichText::new(label).size(12.5))
                        .clicked()
                    {
                        self.active_view = view;
                        if view == ActiveView::GlobalSearch {
                            self.focus_global_search = true;
                        }
                    }
                }
            });

        // Main Content Area
        egui::CentralPanel::default().show(ctx, |ui| match self.active_view {
            ActiveView::Explorer => ui::explorer_view::show_explorer(self, ui, ctx),
            ActiveView::GlobalSearch => ui::explorer_view::show_global_search(self, ui, ctx),
            ActiveView::CleanUp => ui::cleanup_view::show_cleanup(self, ui, ctx),
            ActiveView::Duplicates => ui::duplicates_view::show_duplicates(self, ui, ctx),
            ActiveView::LargeFiles => ui::large_files_view::show_large_files(self, ui, ctx),
            ActiveView::StorageMap => ui::storage_map_view::show_storage_map(self, ui, ctx),
            ActiveView::History => ui::history_view::show_history(self, ui, ctx),
            ActiveView::Settings => ui::settings_view::show_settings(self, ui, ctx),
        });

        self.draw_modals(ctx);
        self.draw_launcher_overlay(ctx);
    }
}
