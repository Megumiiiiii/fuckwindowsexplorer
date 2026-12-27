//! The resident Alt+Space search window (`--search`). It owns the only global
//! hotkey, so it never competes with Win+E or with Explorer windows.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};

use crate::indexer;
use crate::launcher;
use crate::models::{CompactIndex, Location};
use crate::shell;
use crate::thumbnails::ThumbnailManager;
use crate::ui::launcher_view::{Event, Launcher, Outcome, WIDTH};

const STALE: Duration = Duration::from_secs(3600);

struct Spotlight {
    launcher: Launcher,
    icons: ThumbnailManager,
    index: Arc<RwLock<CompactIndex>>,
    index_ready: Receiver<CompactIndex>,
    refreshing: bool,
    refreshed: Instant,
    visible: bool,
    shown_at: Instant,
    height: f32,
    /// Keeps the hotkey registered for the life of the process.
    _hotkey: Option<GlobalHotKeyManager>,
    pressed: Receiver<()>,
    #[cfg(windows)]
    window: Option<shell::search_window::Window>,
}

fn rebuild(tx: mpsc::Sender<CompactIndex>, ctx: egui::Context, use_cache: bool) {
    std::thread::spawn(move || {
        if use_cache {
            let cached = indexer::load_cached_index();
            let fresh =
                !cached.entries.is_empty() && indexer::cache_age().is_some_and(|a| a < STALE);
            let _ = tx.send(cached);
            ctx.request_repaint();
            if fresh {
                return;
            }
        }
        let index = indexer::build_full_index();
        indexer::save_cached_index(&index);
        let _ = tx.send(index);
        ctx.request_repaint();
    });
}

/// Start an Explorer window at `target`.
fn explorer(target: impl AsRef<std::ffi::OsStr>) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg(target).spawn();
    }
}

impl Spotlight {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::ui::style::apply(&cc.egui_ctx, shell::system_dark_mode());

        let hotkey = GlobalHotKeyManager::new().ok().and_then(|manager| {
            let alt_space = HotKey::new(Some(Modifiers::ALT), Code::Space);
            // PowerToys and friends like Alt+Space too.
            let fallback = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space);
            (manager.register(alt_space).is_ok() || manager.register(fallback).is_ok())
                .then_some(manager)
        });

        #[cfg(windows)]
        let window = shell::search_window::Window::install(cc);

        let (press_tx, pressed) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        #[cfg(windows)]
        let handle = window;
        std::thread::spawn(move || {
            while let Ok(event) = GlobalHotKeyEvent::receiver().recv() {
                if event.state == HotKeyState::Pressed {
                    let _ = press_tx.send(());
                    // A hidden window gets no frames, so wake it natively.
                    #[cfg(windows)]
                    if let Some(w) = handle {
                        w.toggle();
                    }
                    ctx.request_repaint();
                }
            }
        });

        let (index_tx, index_ready) = mpsc::channel();
        rebuild(index_tx, cc.egui_ctx.clone(), true);

        let mut launcher = Launcher::default();
        launcher.apps = launcher::scan_installed_apps();
        launcher.reset();
        Self {
            launcher,
            icons: ThumbnailManager::new(),
            index: Arc::default(),
            index_ready,
            refreshing: true,
            refreshed: Instant::now(),
            // Elsewhere there is no tray to hide in; show at once for preview.
            visible: !cfg!(windows),
            shown_at: Instant::now(),
            height: 0.0,
            _hotkey: hotkey,
            pressed,
            #[cfg(windows)]
            window,
        }
    }

    fn hide(&mut self) {
        self.visible = false;
        #[cfg(windows)]
        if let Some(w) = self.window {
            w.hide();
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(index) = self.index_ready.try_recv() {
            if let Ok(mut guard) = self.index.write() {
                *guard = index;
                self.launcher.refresh(&guard);
            }
            self.refreshing = false;
            self.refreshed = Instant::now();
        }
        #[cfg(windows)]
        let summoned = shell::search_window::take_summoned();
        #[cfg(not(windows))]
        let summoned = self.pressed.try_recv().is_ok();
        #[cfg(windows)]
        while self.pressed.try_recv().is_ok() {}
        #[cfg(windows)]
        {
            self.visible = self.window.is_some_and(|w| w.is_shown());
        }
        #[cfg(not(windows))]
        {
            self.visible |= summoned;
        }
        if summoned {
            self.shown_at = Instant::now();
            self.launcher.reset();
            if !self.refreshing && self.refreshed.elapsed() > STALE {
                self.refreshing = true;
                let (tx, rx) = mpsc::channel();
                self.index_ready = rx;
                rebuild(tx, ctx.clone(), false);
            }
        }
    }

    fn run(&mut self, ctx: &egui::Context, outcome: Outcome) {
        match outcome {
            Outcome::Open(path) if path.is_dir() => explorer(path),
            Outcome::Open(path) => {
                let _ = shell::open(&path);
            }
            Outcome::Reveal(path) => {
                if let Some(parent) = path.parent() {
                    explorer(parent);
                }
            }
            Outcome::Copy(text) => ctx.copy_text(text),
            Outcome::Show(location) => explorer(match location {
                Location::Tool(tool) => format!("tool:{}", tool.label()),
                other => format!("view:{}", other.title()),
            }),
            Outcome::Terminal => {
                let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"));
                let _ = crate::explorer::open_terminal_here(&home);
            }
            Outcome::Reindex => {
                self.refreshing = true;
                let (tx, rx) = mpsc::channel();
                self.index_ready = rx;
                rebuild(tx, ctx.clone(), false);
            }
        }
    }
}

impl eframe::App for Spotlight {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        self.icons.poll(&ctx);

        if !self.visible {
            // eframe shows the window after its first frame; put it away again.
            self.hide();
            if ctx.cumulative_frame_nr() < 3 {
                ctx.request_repaint();
            }
            return;
        }
        // Clicking anywhere else dismisses it.
        let focused = ctx.input(|i| i.viewport().focused);
        if cfg!(windows)
            && focused == Some(false)
            && self.shown_at.elapsed() > Duration::from_millis(500)
        {
            self.hide();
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
            Some(Event::Close) => self.hide(),
            Some(Event::Run(outcome)) => {
                self.run(&ctx, outcome);
                self.hide();
            }
            None => {}
        }
    }
}

pub fn run() -> eframe::Result<()> {
    #[cfg(windows)]
    if !shell::search_window::claim_single_instance() {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::shell::SEARCH_TITLE)
            .with_inner_size([WIDTH, 64.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            // Never steal focus when it starts at sign-in.
            .with_active(!cfg!(windows))
            // Off screen until the first hotkey press places it.
            .with_position(if cfg!(windows) {
                [-4000.0, -4000.0]
            } else {
                [235.0, 120.0]
            }),
        ..Default::default()
    };
    eframe::run_native(
        "fuckwindowsexplorer-search",
        options,
        Box::new(|cc| Ok(Box::new(Spotlight::new(cc)))),
    )
}
