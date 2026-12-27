//! Large files, biggest first.

use eframe::egui;

use super::*;
use crate::theme::format_iso_short;

pub fn selection(app: &App) -> Vec<TrashMoveRequest> {
    app.large_results
        .iter()
        .filter(|f| app.large_selected.contains(&f.path))
        .map(|f| request(&f.path, &f.name, f.size_bytes, "Large Files"))
        .collect()
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    header(
        ui,
        "Large files",
        "The biggest files, so you can decide what goes.",
    );
    if let Some(root) = location_picker(app, ui, &app.large_root) {
        app.large_root = root;
        app.large_results.clear();
        app.large_selected.clear();
    }
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Bigger than").color(pal(ui).dim));
        for mb in [50, 100, 500, 1024] {
            let label = if mb >= 1024 {
                "1 GB".to_string()
            } else {
                format!("{mb} MB")
            };
            if chip(ui, &label, app.settings.large_file_min_mb == mb) {
                app.settings.large_file_min_mb = mb;
                app.start_large_files_scan();
            }
        }
    });
    if app.scanning_large {
        busy(ui, "Measuring files...");
        return;
    }
    let items = app.large_results.clone();
    if items.is_empty() {
        if empty(
            ui,
            glyph::DOCUMENT,
            "Find what is taking the space",
            "Nothing is removed until you choose it.",
            "Scan now",
        ) {
            app.start_large_files_scan();
        }
        return;
    }
    let total: u64 = items.iter().map(|f| f.size_bytes).sum();
    section(ui, &format!("{} files", items.len()), total, AMBER);
    card(ui, |ui| {
        for f in &items {
            let on = app.large_selected.contains(&f.path);
            let size = format_bytes(f.size_bytes);
            let detail = format!(
                "{}  \u{00B7}  {}",
                format_iso_short(&f.modified_at),
                f.parent_dir
            );
            let mut row = Row::new(&f.name, &detail);
            row.glyph = file_glyph(&f.path);
            row.value = &size;
            row.checked = Some(on);
            row.reveal = true;
            match row.show(ui).0 {
                Hit::Toggle | Hit::Open => {
                    if on {
                        app.large_selected.remove(&f.path);
                    } else {
                        app.large_selected.insert(f.path.clone());
                    }
                }
                Hit::Reveal => reveal(app, &f.path),
                Hit::None => {}
            }
        }
    });
}
