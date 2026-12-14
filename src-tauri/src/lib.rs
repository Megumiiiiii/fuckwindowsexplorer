mod indexer;
mod models;

use std::sync::{Arc, RwLock};
use chrono::Utc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use models::{IndexStatus, IndexedEntry, SearchResponse};

struct AppState {
    entries: Arc<RwLock<Vec<IndexedEntry>>>,
    drives: Arc<RwLock<Vec<String>>>,
    indexing: Arc<RwLock<bool>>,
    last_indexed_at: Arc<RwLock<Option<String>>>,
    active_hotkey: Arc<RwLock<String>>,
    hotkey_note: Arc<RwLock<Option<String>>>,
}

fn toggle_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let visible = win.is_visible().unwrap_or(false);
        let focused = win.is_focused().unwrap_or(false);
        if visible && focused {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
            let _ = win.emit("focus-search", ());
        }
    }
}

fn register_hotkey_internal(app: &tauri::AppHandle, shortcut: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    gs.on_shortcut(shortcut, move |app_handle, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            toggle_main_window(app_handle);
        }
    })
    .map_err(|e| format!("Failed to register '{}': {}", shortcut, e))
}

fn spawn_reindex(state: &AppState, app_handle: tauri::AppHandle) {
    {
        let mut flag = state.indexing.write().unwrap();
        if *flag {
            return;
        }
        *flag = true;
    }

    let entries_arc = Arc::clone(&state.entries);
    let drives_arc = Arc::clone(&state.drives);
    let indexing_arc = Arc::clone(&state.indexing);
    let last_arc = Arc::clone(&state.last_indexed_at);

    std::thread::spawn(move || {
        let (built, drives) = indexer::build_full_index();
        indexer::save_cached_index(&built);
        if let Ok(mut e) = entries_arc.write() {
            *e = built;
        }
        if let Ok(mut d) = drives_arc.write() {
            *d = drives;
        }
        if let Ok(mut ts) = last_arc.write() {
            *ts = Some(Utc::now().to_rfc3339());
        }
        if let Ok(mut flag) = indexing_arc.write() {
            *flag = false;
        }
        let _ = app_handle.emit("index-updated", ());
    });
}

#[tauri::command]
fn search_files(
    query: String,
    category: String,
    drive: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<SearchResponse, String> {
    let guard = state.entries.read().map_err(|e| e.to_string())?;
    Ok(indexer::search_index(
        &guard,
        &query,
        &category,
        &drive,
        limit.unwrap_or(80),
    ))
}

#[tauri::command]
fn get_index_status(state: State<'_, AppState>) -> Result<IndexStatus, String> {
    let count = state.entries.read().map_err(|e| e.to_string())?.len();
    let drives = state.drives.read().map_err(|e| e.to_string())?.clone();
    let indexing = *state.indexing.read().map_err(|e| e.to_string())?;
    let last_indexed_at = state.last_indexed_at.read().map_err(|e| e.to_string())?.clone();
    let active_hotkey = state.active_hotkey.read().map_err(|e| e.to_string())?.clone();
    let hotkey_note = state.hotkey_note.read().map_err(|e| e.to_string())?.clone();

    Ok(IndexStatus {
        indexed_count: count,
        drives,
        indexing,
        last_indexed_at,
        active_hotkey,
        hotkey_note,
    })
}

#[tauri::command]
fn rebuild_index(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    spawn_reindex(&state, app);
    Ok(())
}

#[tauri::command]
fn set_hotkey(
    shortcut: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    register_hotkey_internal(&app, &shortcut)?;
    if let Ok(mut hk) = state.active_hotkey.write() {
        *hk = shortcut.clone();
    }
    if let Ok(mut note) = state.hotkey_note.write() {
        *note = None;
    }
    Ok(shortcut)
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path))
            .spawn()
            .map_err(|e| format!("Failed to open Windows Explorer: {}", e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &path])
            .spawn()
            .map_err(|e| format!("Failed to open path: {}", e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

#[tauri::command]
fn hide_window(app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cached = indexer::load_cached_index();
    let drives = indexer::list_drive_roots();

    let state = AppState {
        entries: Arc::new(RwLock::new(cached)),
        drives: Arc::new(RwLock::new(drives)),
        indexing: Arc::new(RwLock::new(false)),
        last_indexed_at: Arc::new(RwLock::new(None)),
        active_hotkey: Arc::new(RwLock::new("Super+F".into())),
        hotkey_note: Arc::new(RwLock::new(None)),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();

            // Try Win+F first; if Windows reserves Win+F for Feedback Hub, fall back cleanly to Alt+Space -> Ctrl+Shift+F
            let candidates = [
                ("Super+F", None),
                (
                    "Alt+Space",
                    Some("Windows reserved Win+F (Feedback Hub), so Alt+Space was activated automatically. You can change it in Settings.".to_string()),
                ),
                (
                    "Control+Shift+F",
                    Some("Windows reserved Win+F & Alt+Space, so Ctrl+Shift+F was activated automatically.".to_string()),
                ),
            ];

            let st = app.state::<AppState>();
            for (shortcut, note) in candidates {
                if register_hotkey_internal(&handle, shortcut).is_ok() {
                    if let Ok(mut hk) = st.active_hotkey.write() {
                        *hk = shortcut.to_string();
                    }
                    if let Ok(mut n) = st.hotkey_note.write() {
                        *n = note;
                    }
                    break;
                }
            }

            // System tray so the index stays hot in RAM for 0ms popup
            let show_item = MenuItem::with_id(app, "toggle", "Show / Hide Finder", true, None::<&str>)?;
            let reindex_item = MenuItem::with_id(app, "reindex", "Rebuild File Index", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit fuckwindowsexplorer", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &reindex_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("fuckwindowsexplorer — Instant File Finder")
                .on_menu_event(|app_handle, event| match event.id.as_ref() {
                    "toggle" => toggle_main_window(app_handle),
                    "reindex" => {
                        let st = app_handle.state::<AppState>();
                        spawn_reindex(&st, app_handle.clone());
                    }
                    "quit" => app_handle.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app);

            // Start fresh background index immediately on boot
            spawn_reindex(&st, handle);

            Ok(())
        })
        .on_window_event(|window, event| {
            // Hide to tray on close so hotkey wakes up instantaneously
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            search_files,
            get_index_status,
            rebuild_index,
            set_hotkey,
            reveal_in_explorer,
            open_path,
            hide_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running fuckwindowsexplorer");
}
