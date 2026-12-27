//! Small custom-painted controls shared by the views.

use std::path::Path;

use eframe::egui::{
    self, text::LayoutJob, Align, Align2, Color32, CornerRadius, Id, Pos2, Rect, Response, Sense,
    Stroke, TextFormat,
};

use super::style::{self, glyph, pal};
use crate::app::App;
use crate::icons;

/// Click sense that never takes keyboard focus, so Enter and the arrows stay
/// with the file list.
pub const CLICK: Sense = Sense::CLICK;

pub fn click_drag() -> Sense {
    Sense::CLICK | Sense::DRAG
}

pub fn fill(ui: &egui::Ui, rect: Rect, color: Color32) {
    ui.painter().rect_filled(rect, CornerRadius::same(4), color);
}

pub fn hover_fill(ui: &egui::Ui, rect: Rect, resp: &Response) {
    let p = pal(ui);
    if resp.is_pointer_button_down_on() {
        fill(ui, rect, p.pressed);
    } else if resp.hovered() {
        fill(ui, rect, p.hover);
    }
}

pub fn glyph_at(ui: &egui::Ui, center: Pos2, g: &str, size: f32, color: Color32) {
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        g,
        style::icon_font(size),
        color,
    );
}

/// A square glyph button.
pub fn icon_button(ui: &mut egui::Ui, g: &str, tip: &str, enabled: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), CLICK);
    let p = pal(ui);
    if enabled {
        hover_fill(ui, rect, &resp);
    }
    let color = if enabled { p.text } else { p.disabled };
    glyph_at(ui, rect.center(), g, 14.0, color);
    let resp = resp.on_hover_text(tip);
    if enabled {
        resp
    } else {
        // Swallow clicks on disabled buttons.
        ui.interact(rect, resp.id.with("disabled"), Sense::HOVER)
    }
}

/// Command bar button: glyph, optional label and drop-down chevron.
pub fn command_button(
    ui: &mut egui::Ui,
    g: &str,
    label: &str,
    tip: &str,
    enabled: bool,
    menu: bool,
) -> Response {
    let p = pal(ui);
    let color = if enabled { p.text } else { p.disabled };
    let galley = (!label.is_empty()).then(|| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), style::font(12.5), color)
    });
    let mut width = 36.0;
    if let Some(g) = &galley {
        width += g.size().x + 8.0;
    }
    if menu && !label.is_empty() {
        width += 14.0;
    }
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 32.0), CLICK);
    if enabled {
        hover_fill(ui, rect, &resp);
    }
    let icon = if label.is_empty() {
        rect.center()
    } else {
        Pos2::new(rect.left() + 17.0, rect.center().y)
    };
    glyph_at(ui, icon, g, 15.0, color);
    if let Some(galley) = galley {
        let pos = Pos2::new(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0);
        let end = pos.x + galley.size().x;
        ui.painter().galley(pos, galley, color);
        if menu {
            glyph_at(
                ui,
                Pos2::new(end + 10.0, rect.center().y + 1.0),
                glyph::CHEVRON_DOWN,
                8.0,
                p.dim,
            );
        }
    }
    let resp = if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    };
    if enabled {
        resp
    } else {
        ui.interact(rect, resp.id.with("disabled"), Sense::HOVER)
    }
}

pub fn menu_frame(ui_dark: bool) -> egui::Frame {
    let line = if ui_dark {
        Color32::from_rgb(64, 64, 64)
    } else {
        Color32::from_rgb(218, 218, 218)
    };
    egui::Frame::new()
        .fill(if ui_dark {
            Color32::from_rgb(44, 44, 44)
        } else {
            Color32::from_rgb(249, 249, 249)
        })
        .stroke(Stroke::new(1.0, line))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(4))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(if ui_dark { 90 } else { 40 }),
        })
}

/// A flyout menu row: glyph, label, right-aligned shortcut, optional check.
pub fn menu_row(
    ui: &mut egui::Ui,
    g: &str,
    label: &str,
    shortcut: &str,
    checked: bool,
    enabled: bool,
) -> bool {
    let p = pal(ui);
    let width = ui
        .available_width()
        .max(if shortcut.is_empty() { 200.0 } else { 260.0 });
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), CLICK);
    let color = if enabled { p.text } else { p.disabled };
    if enabled {
        hover_fill(ui, rect, &resp);
    }
    let icon = Pos2::new(rect.left() + 17.0, rect.center().y);
    if checked {
        glyph_at(ui, icon, glyph::CHECK, 12.0, color);
    } else if !g.is_empty() {
        glyph_at(ui, icon, g, 14.0, color);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        style::font(12.5),
        color,
    );
    if !shortcut.is_empty() {
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            style::font(11.5),
            p.dim,
        );
    }
    let clicked = enabled && resp.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

pub fn menu_separator(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 7.0), Sense::HOVER);
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, pal(ui).line),
    );
}

pub fn submenu(ui: &mut egui::Ui, g: &str, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let p = pal(ui);
    // The label is painted below so it lines up with the other menu rows.
    let button = egui::Button::new("")
        .frame_when_inactive(false)
        .right_text(
            egui::RichText::new(glyph::CHEVRON_RIGHT)
                .font(style::icon_font(9.0))
                .color(p.dim),
        )
        .min_size(egui::vec2(ui.available_width().max(200.0), 30.0));
    let dark = ui.visuals().dark_mode;
    let (resp, _) = egui::containers::menu::SubMenuButton::from_button(button)
        .config(
            egui::containers::menu::MenuConfig::default()
                .style(egui::style::StyleModifier::default()),
        )
        .ui(ui, |ui| {
            ui.visuals_mut().window_fill = menu_frame(dark).fill;
            add(ui);
        });
    glyph_at(
        ui,
        Pos2::new(resp.rect.left() + 17.0, resp.rect.center().y),
        g,
        14.0,
        p.text,
    );
    ui.painter().text(
        Pos2::new(resp.rect.left() + 36.0, resp.rect.center().y),
        Align2::LEFT_CENTER,
        label,
        style::font(12.5),
        p.text,
    );
}

/// Single- or multi-line text with a trailing ellipsis, painted at `pos`
/// (top-left, or top-centre when `centered`). Returns its height.
pub fn text_in(
    ui: &egui::Ui,
    pos: Pos2,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    rows: usize,
    centered: bool,
) -> f32 {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = width.max(8.0);
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    job.halign = if centered { Align::Center } else { Align::LEFT };
    let galley = ui.painter().layout_job(job);
    let h = galley.size().y;
    ui.painter().galley(pos, galley, color);
    h
}

/// Text vertically centred on `y`, cut off at `width`.
pub fn text_line(ui: &egui::Ui, x: f32, y: f32, text: &str, size: f32, color: Color32, width: f32) {
    text_in(
        ui,
        Pos2::new(x, y - size * 0.68),
        text,
        style::font(size),
        color,
        width,
        1,
        false,
    );
}

fn image(ui: &egui::Ui, rect: Rect, tex: egui::TextureId, tint: Color32) {
    ui.painter().image(
        tex,
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        tint,
    );
}

/// The system icon for a path, with a drawn stand-in until it loads.
pub fn file_icon(
    app: &mut App,
    ui: &egui::Ui,
    rect: Rect,
    path: &Path,
    ext: &str,
    is_dir: bool,
    faded: bool,
) {
    let px = icon_pixels(ui, rect.width());
    let tint = if faded {
        Color32::from_white_alpha(120)
    } else {
        Color32::WHITE
    };
    if let Some(tex) = app.thumbnails.icon(path, ext, is_dir, px, ui.ctx()) {
        image(ui, rect, tex, tint);
    } else if is_dir {
        icons::draw_folder_icon(ui.painter(), rect);
    } else {
        icons::draw_file_icon(ui.painter(), rect, ext);
    }
}

fn icon_pixels(ui: &egui::Ui, points: f32) -> u32 {
    let px = (points * ui.ctx().pixels_per_point()).round() as u32;
    // The sizes Windows actually ships, so icons stay crisp.
    [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
        .into_iter()
        .find(|&s| s >= px)
        .unwrap_or(256)
}

/// Thumbnail if the file has one, otherwise its icon.
pub fn preview_image(
    app: &mut App,
    ui: &egui::Ui,
    rect: Rect,
    path: &Path,
    ext: &str,
    is_dir: bool,
    faded: bool,
) {
    if !is_dir && rect.width() >= 32.0 && crate::thumbnails::is_thumbnailable_ext(ext) {
        let px = if rect.width() > 120.0 { 256 } else { 128 };
        if let Some((tex, size)) = app.thumbnails.thumbnail(path, px, ui.ctx()) {
            let scale = (rect.width() / size.x.max(1.0)).min(rect.height() / size.y.max(1.0));
            let draw = Rect::from_center_size(rect.center(), size * scale);
            image(ui, draw, tex, Color32::WHITE);
            if crate::thumbnails::is_video_ext(ext) {
                ui.painter()
                    .circle_filled(draw.center(), 12.0, Color32::from_black_alpha(140));
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![
                        draw.center() + egui::vec2(-3.0, -5.0),
                        draw.center() + egui::vec2(5.0, 0.0),
                        draw.center() + egui::vec2(-3.0, 5.0),
                    ],
                    Color32::WHITE,
                    Stroke::NONE,
                ));
            }
            return;
        }
    }
    file_icon(app, ui, rect, path, ext, is_dir, faded);
}

/// Accept the current drag when released over `rect`.
pub fn drop_target(app: &mut App, ui: &egui::Ui, rect: Rect, folder: &Path) {
    if app.drag.paths.is_empty() || app.drag.paths.iter().any(|p| p == folder) {
        return;
    }
    let visible = rect.intersect(ui.clip_rect());
    if !visible.is_positive() {
        return;
    }
    app.drag.targets.push((visible, folder.to_path_buf()));
    if ui.rect_contains_pointer(visible) {
        let p = pal(ui);
        ui.painter().rect_stroke(
            visible,
            CornerRadius::same(4),
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
    }
}

pub fn id(name: &str) -> Id {
    Id::unique(("fwe", name))
}
