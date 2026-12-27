//! What the disk tools removed, with one-click restore.

use eframe::egui;

use super::*;
use crate::purge::{history, safety};
use crate::theme::format_iso_short;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    header(
        ui,
        "Recently removed",
        "Everything the disk tools moved to the Recycle Bin.",
    );
    if app.history.is_empty() {
        empty(
            ui,
            glyph::UNDO,
            "Nothing here yet",
            "Removed files will be listed here.",
            "",
        );
        return;
    }
    if button(ui, "Clear this list", false, true) {
        match history::save_history(&[]) {
            Ok(()) => app.history.clear(),
            Err(e) => app.set_toast(e, true),
        }
    }
    let mut restore: Option<(String, String)> = None;
    for session in &app.history {
        let when = format_iso_short(&Some(session.created_at.clone()));
        section(ui, &when, session.total_bytes, GREEN);
        card(ui, |ui| {
            for item in &session.items {
                let value = if item.restored {
                    "Restored".to_string()
                } else {
                    format_bytes(item.size_bytes)
                };
                let mut row = Row::new(&item.name, &item.original_path);
                row.glyph = file_glyph(&item.original_path);
                row.value = &value;
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 96.0;
                    ui.allocate_ui(egui::vec2(width, 52.0), |ui| row.show(ui));
                    if button(ui, "Restore", false, !item.restored) {
                        restore = Some((item.id.clone(), item.original_path.clone()));
                    }
                });
            }
        });
    }
    if let Some((id, path)) = restore {
        match safety::restore_from_recycle_bin(&path) {
            Ok(()) => {
                let _ = history::mark_item_restored(&id);
                app.history = history::load_history();
                app.set_toast(format!("Restored {path}"), false);
            }
            Err(e) => app.set_toast(e, true),
        }
    }
}
