#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod explorer;
mod icons;
mod indexer;
mod launcher;
mod models;
mod purge;
mod shell;
mod spotlight;
mod theme;
mod thumbnails;
mod ui;
mod views;

use eframe::egui;
use models::{Location, Tool};

/// Win+E passes nothing; folder double-clicks pass a path; the search window
/// passes `view:` / `tool:` names.
fn start_location(arg: Option<std::ffi::OsString>) -> Location {
    let Some(arg) = arg else {
        return Location::Home;
    };
    if let Some(text) = arg.to_str() {
        if let Some(name) = text.strip_prefix("tool:") {
            if let Some(tool) = Tool::ALL.into_iter().find(|t| t.label() == name) {
                return Location::Tool(tool);
            }
        }
        if text == "view:This PC" {
            return Location::ThisPc;
        }
    }
    let path = match arg.to_str() {
        Some(text) => std::path::PathBuf::from(shell::start_argument(text)),
        None => std::path::PathBuf::from(arg),
    };
    if path.is_dir() {
        Location::Folder(path)
    } else {
        Location::Home
    }
}

fn main() -> eframe::Result<()> {
    // `fuckwindowsexplorer.exe <folder>` opens that folder.
    let arg = std::env::args_os().nth(1);
    match arg.as_ref().and_then(|a| a.to_str()) {
        // The resident Alt+Space search.
        Some("--search") => return spotlight::run(),
        // Recovery switches, usable even if the window will not open.
        Some(flag @ ("--set-default" | "--unset-default")) => {
            if let Err(e) = shell::set_default_explorer(flag == "--set-default") {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        // Run by the uninstaller so nothing keeps pointing at a removed file.
        Some("--uninstall") => {
            let search = shell::set_search_hotkey(false);
            let default = shell::set_default_explorer(false);
            if search.and(default).is_err() {
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {}
    }
    #[cfg(windows)]
    if let Some(text) = arg.as_ref().and_then(|a| a.to_str()) {
        // We are also the handler for Control Panel and friends now.
        if shell::is_shell_place(text) {
            shell::open_in_explorer(text);
            return Ok(());
        }
    }
    let start = start_location(arg);
    // "Show in folder": be findable for this folder while the window loads.
    #[allow(unused_mut)]
    let mut reveal = None;
    #[cfg(windows)]
    if let (Location::Folder(dir), true) = (&start, shell::is_default_explorer()) {
        let (tx, rx) = std::sync::mpsc::channel();
        let dir = dir.clone();
        std::thread::spawn(move || {
            let wait = std::time::Duration::from_secs(10);
            let _ = tx.send(shell::select::wait_for_select(&dir, wait));
        });
        reveal = Some(rx);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1150.0, 720.0])
            .with_min_inner_size([640.0, 420.0])
            // Windows keeps its frame (snap, shadow) and only loses the title
            // bar in `shell::frame`; elsewhere drop the decorations.
            .with_decorations(cfg!(windows))
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon32.png"))
                    .unwrap_or_default(),
            )
            .with_title("File Explorer"),
        ..Default::default()
    };

    eframe::run_native(
        "fuckwindowsexplorer",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, start, reveal)))),
    )
}
