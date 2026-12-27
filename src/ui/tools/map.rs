//! Storage map: click a folder to look inside it.

use std::path::Path;

use eframe::egui::{self, Color32, Rect, Sense};

use super::*;

pub fn selection(app: &App) -> Vec<TrashMoveRequest> {
    let Some(node) = &app.map_result else {
        return Vec::new();
    };
    node.children
        .iter()
        .filter(|c| app.map_selected.contains(&c.path))
        .map(|c| request(&c.path, &c.name, c.size_bytes, "Storage Map"))
        .collect()
}

fn open(app: &mut App, root: String) {
    app.map_root = root;
    app.map_result = None;
    app.map_selected.clear();
    app.start_storage_map_scan();
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    header(
        ui,
        "Storage map",
        "Which folders are heavy. Click one to go inside.",
    );
    if let Some(root) = location_picker(app, ui, &app.map_root) {
        open(app, root);
    }
    if app.scanning_map {
        busy(ui, "Measuring folders...");
        return;
    }
    let Some(node) = app.map_result.clone() else {
        if empty(
            ui,
            glyph::DRIVE,
            "Map your storage",
            "Shows the size of everything in a folder.",
            "Scan now",
        ) {
            app.start_storage_map_scan();
        }
        return;
    };
    ui.horizontal(|ui| {
        let parent = Path::new(&node.path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned());
        if button(ui, "Up one level", false, parent.is_some()) {
            if let Some(parent) = parent {
                open(app, parent);
            }
        }
        ui.label(
            egui::RichText::new(format!(
                "{}  \u{00B7}  {}",
                format_bytes(node.size_bytes),
                node.path
            ))
            .font(style::semibold(13.0)),
        );
    });
    let total = node.size_bytes.max(1) as f32;
    let palette = [
        Color32::from_rgb(0, 120, 212),
        Color32::from_rgb(134, 90, 214),
        Color32::from_rgb(0, 150, 165),
        GREEN,
        AMBER,
        Color32::from_rgb(196, 72, 140),
    ];
    card(ui, |ui| {
        for (n, child) in node.children.iter().enumerate() {
            let tint = palette[n % palette.len()];
            let share = (child.size_bytes as f32 / total).clamp(0.0, 1.0);
            let value = format!("{}   {:.1}%", format_bytes(child.size_bytes), share * 100.0);
            let on = app.map_selected.contains(&child.path);
            let kind = if child.is_dir { "Folder" } else { "File" };
            let mut row = Row::new(&child.name, kind);
            row.glyph = if child.is_dir {
                glyph::FOLDER
            } else {
                file_glyph(&child.path)
            };
            row.tint = tint;
            row.value = &value;
            row.checked = Some(on);
            row.reveal = true;
            match row.show(ui).0 {
                Hit::Open if child.is_dir => open(app, child.path.clone()),
                Hit::Toggle | Hit::Open => {
                    if on {
                        app.map_selected.remove(&child.path);
                    } else {
                        app.map_selected.insert(child.path.clone());
                    }
                }
                Hit::Reveal => reveal(app, &child.path),
                Hit::None => {}
            }
            let (bar, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), Sense::HOVER);
            let bar = bar.shrink2(egui::vec2(8.0, 0.0));
            ui.painter().rect_filled(bar, 2.0, pal(ui).line);
            let used = Rect::from_min_size(bar.min, egui::vec2(bar.width() * share, bar.height()));
            ui.painter().rect_filled(used, 2.0, tint);
        }
    });
}
