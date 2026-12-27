//! Details pane, preview pane and status bar.

use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Vec2};

use super::style::{self, glyph, pal};
use super::widgets::{self, *};
use crate::app::{item_for, App, Cmd};
use crate::models::{DirEntryItem, ViewMode};

/// The single selected item, or the current folder.
fn subject(app: &App) -> Option<DirEntryItem> {
    let tab = app.tab();
    if tab.selected.len() == 1 {
        let path = tab.selected.iter().next()?;
        return tab
            .items()
            .iter()
            .find(|e| &e.path == path)
            .cloned()
            .or_else(|| item_for(path));
    }
    None
}

fn property(ui: &mut egui::Ui, label: &str, value: &str) {
    let p = pal(ui);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(100.0, 18.0),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.set_min_width(100.0);
                ui.label(RichText::new(label).font(style::font(12.0)).color(p.dim));
            },
        );
        ui.add(egui::Label::new(RichText::new(value).font(style::font(12.0))).wrap());
    });
}

pub fn details(app: &mut App, ui: &mut egui::Ui) {
    let count = app.tab().selected.len();
    let item = subject(app);
    egui::ScrollArea::vertical()
        .id_salt("details_pane")
        .auto_shrink(false)
        .show(ui, |ui| {
            let width = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 180.0), egui::Sense::hover());
            let image = Rect::from_center_size(rect.center(), Vec2::splat(140.0f32.min(width)));
            let title;
            match (&item, app.current_dir().map(std::path::Path::to_path_buf)) {
                (Some(e), _) => {
                    preview_image(app, ui, image, &e.path, &e.extension, e.is_dir, false);
                    title = app.display_name(e);
                }
                (None, Some(dir)) if count == 0 => {
                    file_icon(app, ui, image, &dir, "", true, false);
                    title = format!(
                        "{} ({} items)",
                        app.tab().location.title(),
                        app.tab().items().len()
                    );
                }
                _ => {
                    glyph_at(ui, image.center(), glyph::DOCUMENT, 72.0, pal(ui).dim);
                    title = if count > 1 {
                        format!("{count} items selected")
                    } else {
                        app.tab().location.title()
                    };
                }
            }
            ui.add(egui::Label::new(RichText::new(title).font(style::semibold(15.0))).wrap());
            ui.add_space(10.0);
            match item {
                Some(e) => {
                    property(ui, "Type", &crate::shell::type_name(&e.extension, e.is_dir));
                    if !e.is_dir {
                        property(ui, "Size", &crate::theme::format_bytes(e.size_bytes));
                    }
                    if e.modified_secs > 0 {
                        property(
                            ui,
                            "Date modified",
                            &crate::shell::format_datetime(e.modified_secs),
                        );
                    }
                    property(
                        ui,
                        "File location",
                        &e.path
                            .parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                    );
                    ui.add_space(10.0);
                    if ui.button("Properties").clicked() {
                        app.cmds.push(Cmd::Properties(vec![e.path]));
                    }
                }
                None => {
                    ui.label(
                        RichText::new("Select a single file to get more information.")
                            .color(pal(ui).dim),
                    );
                }
            }
        });
}

pub fn preview(app: &mut App, ui: &mut egui::Ui) {
    let dim = pal(ui).dim;
    let Some(e) = subject(app).filter(|e| !e.is_dir) else {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("Select a file to preview.").color(dim));
        });
        return;
    };
    if crate::thumbnails::is_thumbnailable_ext(&e.extension) {
        let rect = ui.available_rect_before_wrap();
        if let Some((tex, size)) = app.thumbnails.thumbnail(&e.path, 1024, ui.ctx()) {
            let scale = (rect.width() / size.x.max(1.0))
                .min(rect.height() / size.y.max(1.0))
                .min(1.0);
            ui.painter().image(
                tex,
                Rect::from_center_size(rect.center(), size * scale),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        return;
    }
    if app.preview_cache.as_ref().is_none_or(|(p, _)| p != &e.path) {
        let text = crate::explorer::read_text_preview(&e.path, 16 * 1024);
        app.preview_cache = Some((e.path.clone(), text));
    }
    match &app.preview_cache {
        Some((_, Some(text))) => {
            egui::ScrollArea::both()
                .id_salt("preview_text")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace().size(12.0))
                            .selectable(true),
                    );
                });
        }
        _ => {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("No preview available.").color(dim));
            });
        }
    }
}

pub fn status_bar(app: &mut App, ui: &mut egui::Ui) {
    let p = pal(ui);
    let rect = ui.max_rect();
    let y = rect.center().y;
    let tab = app.tab();

    let mut x = rect.left() + 14.0;
    let mut segment = |ui: &egui::Ui, text: &str, color| {
        let g = ui
            .painter()
            .layout_no_wrap(text.to_owned(), style::font(11.5), color);
        let w = g.size().x;
        ui.painter()
            .galley(Pos2::new(x, y - g.size().y / 2.0), g, color);
        x += w + 10.0;
        ui.painter()
            .vline(x, y - 7.0..=y + 7.0, egui::Stroke::new(1.0, p.line));
        x += 11.0;
    };

    // The disk tools have their own totals on the page.
    if matches!(tab.location, crate::models::Location::Tool(_)) {
        if let Some((msg, _, _)) = &app.toast {
            segment(ui, msg, p.dim);
        }
        return;
    }
    let count = match tab.location {
        crate::models::Location::ThisPc => app.drives.len(),
        crate::models::Location::Gallery => app.gallery.len(),
        crate::models::Location::Home => app.quick_access().len() + app.recent.len(),
        _ => tab.items().len(),
    };
    segment(
        ui,
        &format!("{count} item{}", if count == 1 { "" } else { "s" }),
        p.dim,
    );
    let selected = tab.selected.len();
    if selected > 0 {
        let chosen: Vec<&DirEntryItem> = tab
            .items()
            .iter()
            .filter(|e| tab.selected.contains(&e.path))
            .collect();
        let mut text = format!(
            "{selected} item{} selected",
            if selected == 1 { "" } else { "s" }
        );
        // Like Explorer, a size is shown only when no folder is in the set.
        if !chosen.is_empty() && chosen.iter().all(|e| !e.is_dir) {
            let bytes = chosen.iter().map(|e| e.size_bytes).sum();
            text.push_str("  ");
            text.push_str(&crate::theme::format_bytes(bytes));
        }
        segment(ui, &text, p.dim);
    }
    if tab.loading.is_some() {
        segment(ui, "Working on it...", p.dim);
    } else if tab.searching() && app.indexing {
        segment(ui, "Indexing, results may be incomplete", p.dim);
    }
    if let Some((msg, is_error, _)) = &app.toast {
        let color = if *is_error {
            egui::Color32::from_rgb(196, 43, 28)
        } else {
            p.dim
        };
        segment(ui, msg, color);
    }

    let mode = tab.view_mode;
    for (i, (g, v, tip)) in [
        (glyph::TILES, ViewMode::LargeIcons, "Large thumbnails"),
        (glyph::DETAILS, ViewMode::Details, "Details"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_center_size(
            Pos2::new(rect.right() - 20.0 - 26.0 * i as f32, y),
            Vec2::splat(22.0),
        );
        let resp = ui.interact(r, widgets::id("status-view").with(i), CLICK);
        if mode == v {
            fill(ui, r, p.selected);
        }
        hover_fill(ui, r, &resp);
        glyph_at(ui, r.center(), g, 12.0, p.text);
        if resp.on_hover_text(tip).clicked() {
            app.cmds.push(Cmd::SetView(v));
        }
    }
}
