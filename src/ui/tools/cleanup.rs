//! Clean Up: what takes the space, and which of it is safe to remove.

use eframe::egui::{self, Color32, Rect, Sense, Vec2};

use super::*;
use crate::models::{CleanupCategory, SafetyTier, ScanResult};
use crate::theme::parse_hex_color;

pub fn selection(app: &App) -> Vec<TrashMoveRequest> {
    let Some(scan) = &app.cleanup_result else {
        return Vec::new();
    };
    scan.categories
        .iter()
        .flat_map(|c| c.items.iter().map(move |i| (c, i)))
        .filter(|(_, i)| app.cleanup_selected.contains(&i.path))
        .map(|(c, i)| request(&i.path, &i.name, i.size_bytes, &c.title))
        .collect()
}

fn category_glyph(icon: &str) -> &'static str {
    match icon {
        "globe" => "\u{E774}",
        "package" => glyph::ZIP,
        "cpu" => "\u{E950}",
        "folder-code" => glyph::FOLDER,
        "download" => "\u{E896}",
        "terminal" => glyph::TERMINAL,
        "wrench" => "\u{E90F}",
        _ => glyph::CLEAN,
    }
}

/// Rows of dots, coloured in proportion to what uses the drive.
fn dot_bar(ui: &mut egui::Ui, scan: &ScanResult) {
    const ROWS: usize = 6;
    const STEP: f32 = 8.0;
    let p = pal(ui);
    let width = ui.available_width();
    let cols = (width / STEP).floor().max(1.0) as usize;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, ROWS as f32 * STEP), Sense::HOVER);
    let total = scan.overview.drive.total_bytes.max(1) as f64;
    let cells = cols * ROWS;
    let mut colors: Vec<Color32> = Vec::with_capacity(cells);
    for slice in scan.overview.slices.iter().filter(|s| s.bytes > 0) {
        let share = slice.bytes as f64 / total * cells as f64;
        let n = (share.round() as usize).max(ROWS).min(cells - colors.len());
        colors.extend(std::iter::repeat_n(parse_hex_color(&slice.color), n));
    }
    colors.resize(cells, p.line);
    for (n, color) in colors.into_iter().enumerate() {
        let (col, row) = (n / ROWS, n % ROWS);
        let min = rect.min + egui::vec2(col as f32 * STEP, row as f32 * STEP);
        ui.painter()
            .rect_filled(Rect::from_min_size(min, Vec2::splat(6.0)), 2.0, color);
    }
}

fn overview(app: &mut App, ui: &mut egui::Ui, scan: &ScanResult) {
    let drive = &scan.overview.drive;
    card(ui, |ui| {
        let p = pal(ui);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format_bytes(drive.used_bytes)).font(style::semibold(28.0)),
            );
            ui.label(
                egui::RichText::new(format!("of {} used", format_bytes(drive.total_bytes)))
                    .color(p.dim),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Rescan", false, !app.scanning_cleanup) {
                    app.start_cleanup_scan();
                }
            });
        });
        dot_bar(ui, scan);
        ui.horizontal_wrapped(|ui| {
            for slice in scan.overview.slices.iter().filter(|s| s.bytes > 0) {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::HOVER);
                ui.painter()
                    .circle_filled(dot.center(), 4.0, parse_hex_color(&slice.color));
                ui.label(
                    egui::RichText::new(format!("{} {}", slice.label, format_bytes(slice.bytes)))
                        .size(11.5)
                        .color(p.dim),
                );
                ui.add_space(8.0);
            }
        });
    });
}

fn category(app: &mut App, ui: &mut egui::Ui, cat: &CleanupCategory, tint: Color32) {
    let chosen = cat
        .items
        .iter()
        .filter(|i| app.cleanup_selected.contains(&i.path))
        .count();
    let all = chosen == cat.items.len() && chosen > 0;
    let open_id = egui::Id::unique(("cleanup-open", &cat.id));
    let mut open = ui.ctx().data_mut(|d| d.get_temp(open_id)).unwrap_or(false);

    let title = format!("{}  ({})", cat.title, cat.items.len());
    let size = format_bytes(cat.total_bytes);
    let subtitle = if cat.skipped_running.is_empty() {
        cat.description.clone()
    } else {
        format!("Close first to include: {}", cat.skipped_running.join(", "))
    };
    let mut row = Row::new(&title, &subtitle);
    row.glyph = category_glyph(&cat.icon);
    row.tint = tint;
    row.value = &size;
    row.checked = Some(all);
    row.partial = chosen > 0 && !all;
    match row.show(ui).0 {
        Hit::Toggle => {
            for item in &cat.items {
                if all {
                    app.cleanup_selected.remove(&item.path);
                } else {
                    app.cleanup_selected.insert(item.path.clone());
                }
            }
        }
        Hit::Open => open = !open,
        _ => {}
    }
    ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
    if !open {
        return;
    }
    for item in &cat.items {
        let size = format_bytes(item.size_bytes);
        let on = app.cleanup_selected.contains(&item.path);
        let mut row = Row::new(&item.name, &item.path);
        row.glyph = file_glyph(&item.path);
        row.tint = tint;
        row.value = &size;
        row.checked = Some(on);
        row.indent = 30.0;
        row.reveal = true;
        match row.show(ui).0 {
            Hit::Toggle | Hit::Open => {
                if on {
                    app.cleanup_selected.remove(&item.path);
                } else {
                    app.cleanup_selected.insert(item.path.clone());
                }
            }
            Hit::Reveal => reveal(app, &item.path),
            Hit::None => {}
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    header(
        ui,
        "Clean up",
        "Free up space. Green is safe to remove; check the orange list first.",
    );
    if let Some(drive) = location_picker(app, ui, &app.cleanup_drive) {
        app.cleanup_drive = drive;
        app.cleanup_result = None;
        app.cleanup_selected.clear();
    }
    if app.scanning_cleanup {
        busy(ui, "Looking for caches and leftovers...");
        return;
    }
    let Some(scan) = app.cleanup_result.clone() else {
        if empty(
            ui,
            glyph::CLEAN,
            "See what you can clean",
            "Nothing is removed until you choose it.",
            "Scan now",
        ) {
            app.start_cleanup_scan();
        }
        return;
    };
    overview(app, ui, &scan);
    for (tier, label, color) in [
        (SafetyTier::Safe, "Safe to remove", GREEN),
        (SafetyTier::Review, "Review before removing", AMBER),
    ] {
        let list: Vec<&CleanupCategory> =
            scan.categories.iter().filter(|c| c.tier == tier).collect();
        section(ui, label, list.iter().map(|c| c.total_bytes).sum(), color);
        card(ui, |ui| {
            if list.is_empty() {
                ui.label(egui::RichText::new("Nothing found here. All clean.").color(pal(ui).dim));
            }
            for cat in list {
                category(app, ui, cat, color);
            }
        });
    }
}
