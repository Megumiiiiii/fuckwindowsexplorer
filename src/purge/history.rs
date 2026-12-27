use std::path::PathBuf;

use crate::models::{AppSettings, RemovalSession};

fn app_data_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("fuckwindowsexplorer");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn history_file() -> PathBuf {
    app_data_dir().join("history.json")
}

fn settings_file() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn load_history() -> Vec<RemovalSession> {
    let path = history_file();
    if !path.exists() {
        return vec![];
    }
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_history(sessions: &[RemovalSession]) -> Result<(), String> {
    let path = history_file();
    let json = serde_json::to_string_pretty(sessions).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

pub fn append_session(session: RemovalSession) -> Result<(), String> {
    let mut sessions = load_history();
    sessions.insert(0, session);
    sessions.truncate(100);
    save_history(&sessions)
}

pub fn mark_item_restored(item_id: &str) -> Result<(), String> {
    let mut sessions = load_history();
    for session in &mut sessions {
        for item in &mut session.items {
            if item.id == item_id {
                item.restored = true;
            }
        }
    }
    save_history(&sessions)
}

pub fn load_settings() -> AppSettings {
    let path = settings_file();
    if !path.exists() {
        return AppSettings::default();
    }
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_file();
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
