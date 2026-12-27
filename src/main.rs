#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod explorer;
mod host;
mod icons;
mod indexer;
mod launcher;
mod models;
mod purge;
mod shell;
mod theme;
mod thumbnails;
mod ui;
mod views;

fn main() -> eframe::Result<()> {
    // `fuckwindowsexplorer.exe <folder>` opens that folder.
    let arg = std::env::args_os().nth(1);
    let mut background = false;
    match arg.as_ref().and_then(|a| a.to_str()) {
        // Started at sign-in: only the tray and Alt+Space.
        Some("--search") => background = true,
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
            #[cfg(windows)]
            shell::search_window::quit_running();
            let search = shell::set_search_hotkey(false);
            let default = shell::set_default_explorer(false);
            if search.and(default).is_err() {
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {}
    }
    // Relative paths are resolved here: a running copy has another directory.
    let arg = match arg {
        _ if background => None,
        None => Some(Default::default()),
        Some(a) => Some(match a.to_str() {
            Some(t) if !t.starts_with("tool:") && !t.starts_with("view:") => {
                let path = shell::start_argument(t);
                match std::path::absolute(&path) {
                    Ok(full) if !shell::is_shell_place(t) => full.into_os_string(),
                    _ => a,
                }
            }
            _ => a,
        }),
    };
    #[cfg(windows)]
    {
        let text = arg.as_ref().map(|a| a.to_string_lossy().into_owned());
        // We are also the handler for Control Panel and friends now.
        if let Some(place) = text.as_deref().filter(|t| shell::is_shell_place(t)) {
            shell::open_in_explorer(place);
            return Ok(());
        }
        // One process: a running one opens the window for us.
        if shell::search_window::hand_over(text.as_deref()) {
            return Ok(());
        }
    }
    host::run(arg)
}
