//! Home, Gallery and This PC.

use std::path::PathBuf;

use eframe::egui::{self, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::style::{self, glyph, pal};
use super::widgets::*;
use crate::app::{App, Cmd, ContextMenu};
use crate::models::{dir_display_title, DirEntryItem, Location};

/// Single click selects, double click opens, right click shows the menu.
fn select_open(app: &mut App, resp: &egui::Response, path: &std::path::Path) {
    if resp.clicked() || resp.secondary_clicked() {
        app.tab_mut().select_only(path.to_path_buf());
        app.preview_cache = None;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        app.drag.paths = vec![path.to_path_buf()];
    }
    if resp.double_clicked() {
        app.cmds.push(Cmd::Open(path.to_path_buf(), false));
    }
    if resp.secondary_clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            app.context_menu = Some(ContextMenu {
                pos,
                item: Some(path.to_path_buf()),
            });
        }
    }
}

fn item_background(ui: &egui::Ui, rect: Rect, resp: &egui::Response, selected: bool) {
    let p = pal(ui);
    if selected {
        fill(ui, rect, p.selected);
    } else if resp.hovered() {
        fill(ui, rect, p.hover);
    }
}

/// Collapsible section heading; returns whether the section is open.
fn section(app: &mut App, ui: &mut egui::Ui, label: &str) -> bool {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), CLICK);
    let open = !app.tab().collapsed.contains(label);
    glyph_at(
        ui,
        Pos2::new(rect.left() + 14.0, rect.center().y),
        if open {
            glyph::CHEVRON_DOWN
        } else {
            glyph::CHEVRON_RIGHT
        },
        9.0,
        p.dim,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        style::semibold(13.0),
        p.text,
    );
    if resp.clicked() {
        let tab = app.tab_mut();
        if !tab.collapsed.remove(label) {
            tab.collapsed.insert(label.to_string());
        }
    }
    open
}

/// A wrapping row of tiles with the same left margin on every line.
fn indented(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 24,
            right: 8,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| ui.horizontal_wrapped(add));
}

pub fn home(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("home")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.add_space(6.0);
            if section(app, ui, "Quick access") {
                indented(ui, |ui| {
                    for path in app.quick_access() {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(220.0, 62.0), CLICK);
                        let selected = app.tab().selected.contains(&path);
                        item_background(ui, rect, &resp, selected);
                        let p = pal(ui);
                        let icon = Rect::from_center_size(
                            Pos2::new(rect.left() + 34.0, rect.center().y),
                            Vec2::splat(44.0),
                        );
                        file_icon(app, ui, icon, &path, "", true, false);
                        let width = rect.width() - 70.0;
                        let x = rect.left() + 66.0;
                        text_line(ui, x, rect.top() + 22.0, &dir_display_title(&path), 12.0, p.text, width);
                        let parent = path.parent().map(dir_display_title).unwrap_or_default();
                        text_line(ui, x, rect.top() + 39.0, &parent, 11.0, p.dim, width - 16.0);
                        glyph_at(
                            ui,
                            Pos2::new(rect.right() - 12.0, rect.top() + 40.0),
                            glyph::PINNED,
                            9.0,
                            p.dim,
                        );
                        drop_target(app, ui, rect, &path);
                        select_open(app, &resp, &path);
                    }
                });
            }
            ui.add_space(8.0);
            if section(app, ui, "Recent") {
                if app.recent.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(30.0);
                        ui.label(
                            egui::RichText::new("After you've opened some files, we'll show the most recent ones here.")
                                .color(pal(ui).dim),
                        );
                    });
                }
                for e in app.recent.clone() {
                    recent_row(app, ui, &e);
                }
            }
            ui.add_space(20.0);
        });
}

fn recent_row(app: &mut App, ui: &mut egui::Ui, e: &DirEntryItem) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 32.0), click_drag());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let body = rect.shrink2(egui::vec2(8.0, 1.0));
    let selected = app.tab().selected.contains(&e.path);
    item_background(ui, body, &resp, selected);
    let p = pal(ui);
    let icon = Rect::from_center_size(
        Pos2::new(body.left() + 30.0, body.center().y),
        Vec2::splat(16.0),
    );
    file_icon(app, ui, icon, &e.path, &e.extension, false, false);
    let y = body.center().y;
    let name_w = body.width() * 0.4;
    let name = app.display_name(e);
    text_line(
        ui,
        body.left() + 46.0,
        y,
        &name,
        12.0,
        p.text,
        name_w - 52.0,
    );
    let date = crate::shell::format_datetime(e.modified_secs);
    text_line(ui, body.left() + name_w, y, &date, 12.0, p.dim, 150.0);
    let folder = e
        .path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let x = body.left() + name_w + 160.0;
    text_line(ui, x, y, &folder, 12.0, p.dim, body.right() - x - 8.0);
    select_open(app, &resp, &e.path);
}

pub fn gallery(app: &mut App, ui: &mut egui::Ui) {
    let side = 168.0;
    let gap = 4.0;
    let cols = (((ui.available_width() - 24.0) / (side + gap)).floor() as usize).max(1);
    let rows = app.gallery.len().div_ceil(cols);
    if rows == 0 {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| ui.label("No photos in your Pictures folder."));
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("gallery")
        .auto_shrink(false)
        .show_rows(ui, side, rows, |ui, range| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for row in range {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let start = row * cols;
                    let end = (start + cols).min(app.gallery.len());
                    for i in start..end {
                        let e = app.gallery[i].clone();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), click_drag());
                        let selected = app.tab().selected.contains(&e.path);
                        item_background(ui, rect, &resp, selected);
                        preview_image(
                            app,
                            ui,
                            rect.shrink(4.0),
                            &e.path,
                            &e.extension,
                            false,
                            false,
                        );
                        if selected {
                            ui.painter().rect_stroke(
                                rect,
                                4.0,
                                Stroke::new(2.0, pal(ui).accent),
                                StrokeKind::Inside,
                            );
                        }
                        select_open(app, &resp, &e.path);
                        resp.on_hover_text(&e.name);
                    }
                });
            }
        });
}

/// Explorer shows drive sizes with three significant digits.
fn drive_size(bytes: u64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < units.len() {
        value /= 1024.0;
        unit += 1;
    }
    let decimals = match value {
        v if v >= 100.0 || unit == 0 => 0,
        v if v >= 10.0 => 1,
        _ => 2,
    };
    format!("{value:.decimals$} {}", units[unit])
}

pub fn this_pc(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("this_pc")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.add_space(6.0);
            let label = "Devices and drives";
            if !section(app, ui, label) {
                return;
            }
            indented(ui, |ui| {
                for d in app.drives.clone() {
                    let path = PathBuf::from(&d.mount_point);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(268.0, 68.0), CLICK);
                    let selected = app.tab().selected.contains(&path);
                    item_background(ui, rect, &resp, selected);
                    let p = pal(ui);
                    let icon = Rect::from_center_size(
                        Pos2::new(rect.left() + 32.0, rect.center().y),
                        Vec2::splat(48.0),
                    );
                    file_icon(app, ui, icon, &path, "", true, false);
                    let x = rect.left() + 64.0;
                    let width = rect.right() - x - 8.0;
                    text_line(ui, x, rect.top() + 14.0, &d.name, 12.0, p.text, width);
                    let bar = Rect::from_min_size(
                        Pos2::new(x, rect.top() + 26.0),
                        egui::vec2(width, 15.0),
                    );
                    ui.painter().rect_filled(bar, 0.0, p.line);
                    let used = if d.total_bytes > 0 {
                        (d.used_bytes as f32 / d.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let color = if used >= 0.9 {
                        egui::Color32::from_rgb(218, 38, 38)
                    } else {
                        egui::Color32::from_rgb(38, 160, 218)
                    };
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar.min, egui::vec2(width * used, 15.0)),
                        0.0,
                        color,
                    );
                    let free = format!(
                        "{} free of {}",
                        drive_size(d.free_bytes),
                        drive_size(d.total_bytes)
                    );
                    text_line(ui, x, rect.top() + 54.0, &free, 12.0, p.dim, width);
                    drop_target(app, ui, rect, &path);
                    select_open(app, &resp, &path);
                    if resp.middle_clicked() {
                        app.cmds.push(Cmd::NewTab(Location::Folder(path)));
                    }
                }
            });
            ui.add_space(20.0);
        });
}
