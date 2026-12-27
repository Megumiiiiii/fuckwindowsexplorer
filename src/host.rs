//! The one process. Its root window is the Alt+Space search, kept out of sight
//! until asked for; every Explorer window is a child of it, so they share one
//! file index and Task Manager shows a single entry.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportId};
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};

use crate::app::{self, App, Request};
use crate::indexer;
use crate::launcher::{self, InstalledApp};
use crate::models::{CompactIndex, Location, Tool};
use crate::purge::history;
use crate::shell;
use crate::thumbnails::ThumbnailManager;
use crate::ui::launcher_view::{Event, Launcher, Outcome, WIDTH};

const STALE: Duration = Duration::from_secs(3600);

/// What a new Explorer window should show.
pub struct Start {
    pub location: Location,
    /// Items to highlight once listed.
    pub select: Vec<PathBuf>,
}

/// Win+E passes nothing; folder double-clicks pass a path; `view:` / `tool:`
/// name the other places.
pub fn start_location(arg: &str) -> Location {
    if let Some(name) = arg.strip_prefix("tool:") {
        if let Some(tool) = Tool::ALL.into_iter().find(|t| t.label() == name) {
            return Location::Tool(tool);
        }
    }
    if arg == "view:This PC" {
        return Location::ThisPc;
    }
    let path = PathBuf::from(shell::start_argument(arg));
    if !arg.is_empty() && path.is_dir() {
        Location::Folder(path)
    } else {
        Location::Home
    }
}

struct Window {
    key: u64,
    /// Taken when the window is created.
    start: Option<Start>,
    app: Option<App>,
    reveal: Option<Receiver<Vec<PathBuf>>>,
    #[cfg(windows)]
    native: Option<shell::frame::Handle>,
}

struct Host {
    launcher: Launcher,
    icons: ThumbnailManager,
    index: Arc<RwLock<CompactIndex>>,
    index_rx: Receiver<(CompactIndex, bool)>,
    apps_rx: Receiver<Vec<InstalledApp>>,
    apps: Vec<InstalledApp>,
    indexing: bool,
    refreshed: Instant,
    generation: u64,
    windows: Vec<Window>,
    next_key: u64,

    /// Whether the search box is on screen.
    searching: bool,
    shown_at: Instant,
    height: f32,
    /// "Keep in the tray": the process outlives its windows.
    resident: bool,
    hotkeys: Option<GlobalHotKeyManager>,
    registered: Option<HotKey>,
    pressed: Receiver<()>,
    #[cfg(windows)]
    native: Option<shell::search_window::Window>,
}

/// Load the cached index, then rebuild it unless the cache is recent.
fn index_job(ctx: egui::Context, use_cache: bool) -> Receiver<(CompactIndex, bool)> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if use_cache {
            let cached = indexer::load_cached_index();
            let fresh =
                !cached.entries.is_empty() && indexer::cache_age().is_some_and(|a| a < STALE);
            let _ = tx.send((cached, fresh));
            ctx.request_repaint();
            if fresh {
                return;
            }
        }
        let index = indexer::build_full_index();
        indexer::save_cached_index(&index);
        let _ = tx.send((index, true));
        ctx.request_repaint();
    });
    rx
}

impl Host {
    fn new(cc: &eframe::CreationContext<'_>, open: Option<Start>, resident: bool) -> Self {
        crate::ui::style::apply(&cc.egui_ctx, shell::system_dark_mode());
        #[cfg(windows)]
        let native = shell::search_window::Window::install(cc);

        let (press_tx, pressed) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        #[cfg(windows)]
        let handle = native;
        std::thread::spawn(move || {
            while let Ok(event) = GlobalHotKeyEvent::receiver().recv() {
                if event.state == HotKeyState::Pressed {
                    #[cfg(windows)]
                    if let Some(w) = handle {
                        w.toggle();
                    }
                    let _ = press_tx.send(());
                    ctx.request_repaint();
                }
            }
        });

        let (apps_tx, apps_rx) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let _ = apps_tx.send(launcher::scan_installed_apps());
            ctx.request_repaint();
        });

        let mut launcher = Launcher::default();
        launcher.reset();
        let mut host = Self {
            launcher,
            icons: ThumbnailManager::new(),
            index: Arc::default(),
            index_rx: index_job(cc.egui_ctx.clone(), true),
            apps_rx,
            apps: Vec::new(),
            indexing: true,
            refreshed: Instant::now(),
            generation: 0,
            windows: Vec::new(),
            next_key: 1,
            // There is no tray elsewhere; show the box for previews.
            searching: !cfg!(windows) && open.is_none(),
            shown_at: Instant::now(),
            height: 0.0,
            resident: false,
            hotkeys: None,
            registered: None,
            pressed,
            #[cfg(windows)]
            native,
        };
        host.set_resident(resident);
        if let Some(start) = open {
            host.open(start);
        }
        host
    }

    /// Tray icon and global hotkey follow the "keep in the tray" switch.
    fn set_resident(&mut self, on: bool) {
        if on == self.resident {
            return;
        }
        self.resident = on;
        #[cfg(windows)]
        if let Some(w) = self.native {
            w.set_tray(on);
        }
        if on {
            if self.hotkeys.is_none() {
                self.hotkeys = GlobalHotKeyManager::new().ok();
            }
            if let Some(manager) = &self.hotkeys {
                let alt_space = HotKey::new(Some(Modifiers::ALT), Code::Space);
                // PowerToys and friends like Alt+Space too.
                let fallback =
                    HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space);
                self.registered = [alt_space, fallback]
                    .into_iter()
                    .find(|k| manager.register(*k).is_ok());
            }
        } else if let (Some(manager), Some(key)) = (&self.hotkeys, self.registered.take()) {
            let _ = manager.unregister(key);
        }
    }

    fn open(&mut self, start: Start) {
        #[allow(unused_mut)]
        let mut reveal = None;
        // "Show in folder": be findable for this folder while the window loads.
        #[cfg(windows)]
        if let (Location::Folder(dir), true) = (&start.location, shell::is_default_explorer()) {
            let (tx, rx) = mpsc::channel();
            let dir = dir.clone();
            std::thread::spawn(move || {
                let wait = Duration::from_secs(10);
                let _ = tx.send(shell::select::wait_for_select(&dir, wait));
            });
            reveal = Some(rx);
        }
        self.windows.push(Window {
            key: self.next_key,
            start: Some(start),
            app: None,
            reveal,
            #[cfg(windows)]
            native: None,
        });
        self.next_key += 1;
    }

    fn open_location(&mut self, location: Location) {
        self.open(Start {
            location,
            select: Vec::new(),
        });
    }

    fn start_reindex(&mut self, ctx: &egui::Context) {
        if !self.indexing {
            self.indexing = true;
            self.index_rx = index_job(ctx.clone(), false);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((index, done)) = self.index_rx.try_recv() {
            if let Ok(mut guard) = self.index.write() {
                *guard = index;
                self.launcher.refresh(&guard);
            }
            self.generation += 1;
            if done {
                self.indexing = false;
                self.refreshed = Instant::now();
            }
        }
        if !self.windows.is_empty() && self.refreshed.elapsed() > STALE {
            self.start_reindex(ctx);
        }
        if let Ok(apps) = self.apps_rx.try_recv() {
            self.launcher.apps = apps.clone();
            self.apps = apps;
            for w in &mut self.windows {
                if let Some(app) = &mut w.app {
                    app.launcher.apps = self.apps.clone();
                }
            }
        }

        // Another start of the program hands its argument to us.
        #[cfg(windows)]
        for arg in shell::search_window::take_requests() {
            self.open_location(start_location(&arg));
        }

        #[cfg(windows)]
        let summoned = shell::search_window::take_summoned();
        #[cfg(not(windows))]
        let summoned = self.pressed.try_recv().is_ok();
        while self.pressed.try_recv().is_ok() {}
        #[cfg(windows)]
        {
            self.searching = self.native.is_some_and(|w| w.is_shown());
        }
        if summoned {
            self.searching = true;
            self.shown_at = Instant::now();
            self.launcher.reset();
            if self.refreshed.elapsed() > STALE {
                self.start_reindex(ctx);
            }
        }
    }

    fn hide_search(&mut self) {
        self.searching = false;
        #[cfg(windows)]
        if let Some(w) = self.native {
            w.hide();
        }
    }

    fn run_outcome(&mut self, ctx: &egui::Context, outcome: Outcome) {
        match outcome {
            Outcome::Open(path) if path.is_dir() => self.open_location(Location::Folder(path)),
            Outcome::Open(path) => {
                let _ = shell::open(&path);
            }
            Outcome::Reveal(path) => {
                if let Some(parent) = path.parent() {
                    self.open(Start {
                        location: Location::Folder(parent.to_path_buf()),
                        select: vec![path.clone()],
                    });
                }
            }
            Outcome::Copy(text) => ctx.copy_text(text),
            Outcome::Show(location) => self.open_location(location),
            Outcome::Terminal => {
                let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"));
                let _ = crate::explorer::open_terminal_here(&home);
            }
            Outcome::Reindex => self.start_reindex(ctx),
        }
    }

    fn search_box(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.icons.poll(&ctx);
        // Clicking anywhere else dismisses it.
        let focused = ctx.input(|i| i.viewport().focused);
        if cfg!(windows)
            && focused == Some(false)
            && self.shown_at.elapsed() > Duration::from_millis(500)
        {
            self.hide_search();
            return;
        }
        let fill = ui.visuals().window_fill;
        let index = self.index.read().ok().filter(|i| !i.entries.is_empty());
        let event = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(fill))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                self.launcher.ui(ui, &mut self.icons, index.as_deref())
            })
            .inner;
        drop(index);

        let height = self.launcher.height();
        if (height - self.height).abs() > 0.5 {
            self.height = height;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(WIDTH, height)));
            ctx.request_repaint();
        }
        match event {
            Some(Event::Close) => self.hide_search(),
            Some(Event::Run(outcome)) => {
                self.hide_search();
                self.run_outcome(&ctx, outcome);
                ctx.request_repaint();
            }
            None => {}
        }
    }

    /// Draw every Explorer window and collect what they ask of the host.
    fn explorer_windows(&mut self, ctx: &egui::Context) {
        let mut requests = Vec::new();
        let mut closed = Vec::new();
        for w in &mut self.windows {
            let title = format!("fuckwindowsexplorer-{}-{}", std::process::id(), w.key);
            if let Some(start) = w.start.take() {
                let mut app = App::new(ctx, self.index.clone(), start.location);
                app.launcher.apps = self.apps.clone();
                app.select_when_listed(start.select);
                w.app = Some(app);
            }
            let Some(app) = w.app.as_mut() else {
                continue;
            };
            if let Some(items) = w.reveal.as_ref().and_then(|r| r.try_recv().ok()) {
                app.reveal(items);
                w.reveal = None;
            }
            app.sync(self.indexing, self.generation, self.resident);

            let builder = ViewportBuilder::default()
                .with_title(&title)
                .with_inner_size([1150.0, 720.0])
                .with_min_inner_size([640.0, 420.0])
                // Windows keeps its frame (snap, shadow) and only loses the
                // title bar in `shell::frame`; elsewhere drop the decorations.
                .with_decorations(cfg!(windows))
                .with_icon(Arc::new(
                    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon32.png"))
                        .unwrap_or_default(),
                ));
            let id = ViewportId::from_hash_of(("explorer", w.key));
            ctx.show_viewport_immediate(id, builder, |ui, _class| {
                let ctx = ui.ctx().clone();
                #[cfg(windows)]
                {
                    if w.native.is_none() {
                        w.native = shell::frame::install(&ctx, &title);
                        ctx.request_repaint();
                    }
                    // The native window is named by us until it is found.
                    let Some(native) = w.native else { return };
                    shell::frame::set_current(native);
                }
                app.frame(ui);
                if ctx.input(|i| i.viewport().close_requested()) {
                    closed.push(w.key);
                }
            });
            requests.extend(app.take_requests().into_iter().map(|r| (w.key, r)));
        }
        self.windows.retain(|w| !closed.contains(&w.key));
        if !closed.is_empty() {
            ctx.request_repaint();
        }

        for (from, request) in requests {
            match request {
                Request::NewWindow(path) => {
                    let location = path.map_or(Location::Home, Location::Folder);
                    self.open_location(location);
                }
                Request::Reindex => self.start_reindex(ctx),
                Request::Resident(on) => self.set_resident(on),
                Request::Settings(settings) => {
                    for w in self.windows.iter_mut().filter(|w| w.key != from) {
                        if let Some(app) = &mut w.app {
                            app.settings = settings.clone();
                        }
                    }
                }
            }
            ctx.request_repaint();
        }
    }
}

impl eframe::App for Host {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        if self.searching {
            self.search_box(ui);
        } else {
            // Starting up, or dismissed by the system.
            self.hide_search();
        }
        self.explorer_windows(&ctx);

        if self.windows.is_empty() && !self.resident && !self.searching && cfg!(windows) {
            // Let running copies and extractions finish first.
            if app::busy() {
                ctx.request_repaint_after(Duration::from_millis(500));
            } else {
                std::process::exit(0);
            }
        }
    }
}

/// Run until the last window closes, or forever when kept in the tray.
/// `arg` is `None` for a background start at sign-in.
pub fn run(arg: Option<OsString>) -> eframe::Result<()> {
    // A background start is the sign-in shortcut Setup made: stay around.
    let resident = arg.is_none() || history::load_settings().keep_in_tray || cfg!(not(windows));
    let open = arg.map(|a| Start {
        location: start_location(&a.to_string_lossy()),
        select: Vec::new(),
    });
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(shell::SEARCH_TITLE)
            .with_inner_size([WIDTH, 64.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_active(!cfg!(windows))
            // Off screen until the hotkey places it.
            .with_position(if cfg!(windows) || open.is_some() {
                [-4000.0, -4000.0]
            } else {
                [235.0, 120.0]
            }),
        ..Default::default()
    };
    eframe::run_native(
        "fuckwindowsexplorer",
        options,
        Box::new(move |cc| Ok(Box::new(Host::new(cc, open, resident)))),
    )
}
