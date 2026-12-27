//! Disk tools, laid out like Purge: a centred column of cards and a
//! hold-to-confirm bar for anything that removes files.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Vec2,
};

use super::style::{self, glyph, pal};
use super::widgets::{glyph_at, text_line, CLICK};
use crate::app::{App, Cmd};
use crate::models::{Tool, TrashMoveRequest};
use crate::theme::format_bytes;

mod cleanup;
mod duplicates;
mod history;
mod large;
mod map;
mod options;

pub const GREEN: Color32 = Color32::from_rgb(46, 160, 67);
pub const AMBER: Color32 = Color32::from_rgb(210, 153, 34);
pub const RED: Color32 = Color32::from_rgb(218, 54, 51);
const HOLD_SECONDS: f32 = 1.35;

pub fn show(app: &mut App, ui: &mut egui::Ui, tool: Tool) {
    // The removal bar sits under the scrolling page, always in reach.
    let selection = match tool {
        Tool::CleanUp => cleanup::selection(app),
        Tool::Duplicates => duplicates::selection(app),
        Tool::LargeFiles => large::selection(app),
        Tool::StorageMap => map::selection(app),
        _ => Vec::new(),
    };
    if !selection.is_empty() {
        egui::Panel::bottom("trash-bar")
            .exact_size(76.0)
            .show_separator_line(false)
            .frame(Frame::new())
            .show(ui, |ui| trash_bar(app, ui, tool, selection));
    }
    egui::ScrollArea::vertical()
        .id_salt(("tool", tool.label()))
        .auto_shrink(false)
        .show(ui, |ui| {
            let width = (ui.available_width() - 48.0).min(920.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            let area = Rect::from_min_size(
                ui.cursor().min + egui::vec2(side, 20.0),
                egui::vec2(width, f32::INFINITY),
            );
            let builder = egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Min));
            let used = ui
                .scope_builder(builder, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
                    match tool {
                        Tool::CleanUp => cleanup::show(app, ui),
                        Tool::Duplicates => duplicates::show(app, ui),
                        Tool::LargeFiles => large::show(app, ui),
                        Tool::StorageMap => map::show(app, ui),
                        Tool::History => history::show(app, ui),
                        Tool::Settings => options::show(app, ui),
                    }
                    ui.add_space(24.0);
                })
                .response
                .rect;
            ui.allocate_rect(used, Sense::HOVER);
        });
}

pub fn header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    let p = pal(ui);
    ui.add(egui::Label::new(
        egui::RichText::new(title)
            .font(style::semibold(26.0))
            .color(p.text),
    ));
    ui.add(egui::Label::new(egui::RichText::new(subtitle).color(p.dim)).wrap());
    ui.add_space(4.0);
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = pal(ui);
    Frame::new()
        .fill(p.bar)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A rounded button; `primary` uses the accent colour.
pub fn button(ui: &mut egui::Ui, label: &str, primary: bool, enabled: bool) -> bool {
    let p = pal(ui);
    let color = match (enabled, primary) {
        (false, _) => p.disabled,
        (true, true) => p.on_accent,
        (true, false) => p.text,
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), style::font(12.5), color);
    let size = egui::vec2(galley.size().x + 28.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, CLICK);
    let fill = match (primary && enabled, enabled && resp.hovered()) {
        (true, false) => p.accent,
        (true, true) => p.accent.gamma_multiply(0.85),
        (false, true) => p.selected,
        (false, false) => p.field,
    };
    ui.painter().rect(
        rect,
        16.0,
        fill,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    enabled && resp.clicked()
}

/// A selectable pill.
pub fn chip(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    button(ui, label, selected, true)
}

pub fn checkbox(ui: &egui::Ui, center: Pos2, on: bool, partial: bool) {
    let p = pal(ui);
    let rect = Rect::from_center_size(center, Vec2::splat(18.0));
    let fill = if on || partial { p.accent } else { p.field };
    ui.painter()
        .rect(rect, 5.0, fill, Stroke::new(1.0, p.dim), StrokeKind::Inside);
    if on {
        glyph_at(ui, center, glyph::CHECK, 11.0, p.on_accent);
    } else if partial {
        ui.painter().hline(
            center.x - 4.0..=center.x + 4.0,
            center.y,
            Stroke::new(2.0, p.on_accent),
        );
    }
}

/// What a click on a list row meant.
pub enum Hit {
    None,
    Toggle,
    Open,
    Reveal,
}

pub struct Row<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub glyph: &'a str,
    pub tint: Color32,
    /// Right-aligned text, usually a size.
    pub value: &'a str,
    /// `None` for rows that cannot be selected.
    pub checked: Option<bool>,
    pub partial: bool,
    /// Indentation of rows inside an expanded group.
    pub indent: f32,
    /// A folder button that shows the item in the file list.
    pub reveal: bool,
}

impl<'a> Row<'a> {
    pub fn new(title: &'a str, subtitle: &'a str) -> Self {
        Self {
            title,
            subtitle,
            glyph: glyph::DOCUMENT,
            tint: Color32::from_rgb(0, 120, 212),
            value: "",
            checked: None,
            partial: false,
            indent: 0.0,
            reveal: false,
        }
    }

    pub fn show(self, ui: &mut egui::Ui) -> (Hit, Response) {
        let p = pal(ui);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), CLICK);
        let mut hit = Hit::None;
        if !ui.is_rect_visible(rect) {
            return (hit, resp);
        }
        if resp.hovered() || resp.contains_pointer() {
            ui.painter().rect_filled(rect, 8.0, p.hover);
        }
        let mut x = rect.left() + 8.0 + self.indent;
        let mut box_rect = Rect::NOTHING;
        if let Some(on) = self.checked {
            box_rect =
                Rect::from_center_size(Pos2::new(x + 10.0, rect.center().y), Vec2::splat(30.0));
            checkbox(ui, box_rect.center(), on, self.partial);
            x += 30.0;
        }
        let tile = Rect::from_center_size(Pos2::new(x + 18.0, rect.center().y), Vec2::splat(34.0));
        ui.painter()
            .rect_filled(tile, 8.0, self.tint.gamma_multiply(0.18));
        glyph_at(ui, tile.center(), self.glyph, 16.0, self.tint);
        x = tile.right() + 12.0;

        let mut right = rect.right() - 10.0;
        if self.reveal {
            let r =
                Rect::from_center_size(Pos2::new(right - 12.0, rect.center().y), Vec2::splat(28.0));
            let button = ui.interact(r, resp.id.with("reveal"), CLICK);
            if button.hovered() {
                ui.painter().rect_filled(r, 6.0, p.selected);
            }
            glyph_at(ui, r.center(), glyph::OPEN, 13.0, p.dim);
            if button.on_hover_text("Show in folder").clicked() {
                hit = Hit::Reveal;
            }
            right = r.left() - 8.0;
        }
        if !self.value.is_empty() {
            let drawn = ui.painter().text(
                Pos2::new(right, rect.center().y),
                Align2::RIGHT_CENTER,
                self.value,
                style::semibold(12.5),
                p.text,
            );
            right = drawn.left() - 12.0;
        }
        let width = (right - x).max(40.0);
        if self.subtitle.is_empty() {
            text_line(ui, x, rect.center().y, self.title, 13.0, p.text, width);
        } else {
            text_line(ui, x, rect.top() + 18.0, self.title, 13.0, p.text, width);
            text_line(ui, x, rect.top() + 36.0, self.subtitle, 11.0, p.dim, width);
        }
        if resp.clicked() && matches!(hit, Hit::None) {
            let on_box = resp
                .interact_pointer_pos()
                .is_some_and(|at| box_rect.contains(at));
            hit = if on_box { Hit::Toggle } else { Hit::Open };
        }
        (hit, resp)
    }
}

pub fn section(ui: &mut egui::Ui, label: &str, total: u64, color: Color32) {
    let p = pal(ui);
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::HOVER);
    ui.painter()
        .circle_filled(Pos2::new(rect.left() + 8.0, rect.center().y), 4.0, color);
    ui.painter().text(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        style::semibold(14.0),
        p.text,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 4.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format_bytes(total),
        style::font(12.0),
        p.dim,
    );
}

/// Big friendly placeholder with one action. Returns true when it is pressed.
pub fn empty(ui: &mut egui::Ui, g: &str, title: &str, text: &str, action: &str) -> bool {
    card(ui, |ui| {
        let p = pal(ui);
        let mut pressed = false;
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::HOVER);
            ui.painter()
                .circle_filled(rect.center(), 28.0, p.accent.gamma_multiply(0.15));
            glyph_at(ui, rect.center(), g, 24.0, p.accent);
            ui.label(egui::RichText::new(title).font(style::semibold(16.0)));
            ui.label(egui::RichText::new(text).color(p.dim));
            ui.add_space(8.0);
            if !action.is_empty() {
                pressed = button(ui, action, true, true);
            }
            ui.add_space(24.0);
        });
        pressed
    })
}

pub fn busy(ui: &mut egui::Ui, text: &str) {
    card(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            ui.add(egui::Spinner::new().size(32.0));
            ui.label(egui::RichText::new(text).color(pal(ui).dim));
            ui.add_space(24.0);
        });
    });
}

/// Where to scan: the home folder, any drive, or a chosen folder.
pub fn location_picker(app: &App, ui: &mut egui::Ui, current: &str) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        let mut places: Vec<(String, PathBuf)> = Vec::new();
        if let Some(home) = dirs::home_dir() {
            places.push(("My files".into(), home));
        }
        places.extend(
            app.drives
                .iter()
                .map(|d| (d.name.clone(), PathBuf::from(&d.mount_point))),
        );
        let mut listed = false;
        for (name, path) in places {
            let on = Path::new(current) == path;
            listed |= on;
            if chip(ui, &name, on) {
                picked = Some(path.to_string_lossy().into_owned());
            }
        }
        if !listed && !current.is_empty() {
            chip(ui, current, true);
        }
        if button(ui, "Choose folder...", false, true) {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                picked = Some(dir.to_string_lossy().into_owned());
            }
        }
    });
    picked
}

fn clear_selection(app: &mut App, tool: Tool) {
    match tool {
        Tool::CleanUp => app.cleanup_selected.clear(),
        Tool::Duplicates => app.dup_selected.clear(),
        Tool::LargeFiles => app.large_selected.clear(),
        Tool::StorageMap => app.map_selected.clear(),
        _ => {}
    }
}

/// Press and hold to move the selection to the Recycle Bin.
fn trash_bar(app: &mut App, ui: &mut egui::Ui, tool: Tool, selection: Vec<TrashMoveRequest>) {
    let p = pal(ui);
    let full = ui.max_rect();
    let width = (full.width() - 48.0).min(720.0);
    let bar = Rect::from_center_size(
        full.center() - egui::vec2(0.0, 4.0),
        egui::vec2(width, 60.0),
    );
    ui.painter().rect(
        bar,
        30.0,
        p.flyout,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );

    let bytes: u64 = selection.iter().map(|r| r.size_bytes).sum();
    let count = selection.len();
    let x = bar.left() + 24.0;
    let title = format!(
        "{}  \u{00B7}  {count} item{} selected",
        format_bytes(bytes),
        if count == 1 { "" } else { "s" }
    );
    text_line(ui, x, bar.top() + 22.0, &title, 14.0, p.text, width - 320.0);
    text_line(
        ui,
        x,
        bar.top() + 41.0,
        "Goes to the Recycle Bin, so you can restore it",
        11.0,
        p.dim,
        width - 320.0,
    );

    let hold = Rect::from_min_size(
        Pos2::new(bar.right() - 226.0, bar.top() + 9.0),
        egui::vec2(216.0, 42.0),
    );
    let resp = ui.interact(hold, super::widgets::id("hold"), Sense::DRAG | Sense::CLICK);
    let id = super::widgets::id("held");
    let mut held: f32 = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or(0.0);
    let pressing = resp.is_pointer_button_down_on() && resp.contains_pointer();
    if pressing {
        held += ui.input(|i| i.stable_dt).min(0.1);
        ui.ctx().request_repaint();
    } else {
        held = 0.0;
    }
    let progress = (held / HOLD_SECONDS).min(1.0);
    ui.painter().rect(
        hold,
        21.0,
        p.field,
        Stroke::new(1.0, RED),
        StrokeKind::Inside,
    );
    if progress > 0.0 {
        let filled =
            Rect::from_min_size(hold.min, egui::vec2(hold.width() * progress, hold.height()));
        ui.painter()
            .with_clip_rect(filled)
            .rect_filled(hold, 21.0, RED);
    }
    let label = if progress > 0.0 {
        "Keep holding..."
    } else {
        "Hold to move to Recycle Bin"
    };
    let color = if progress > 0.5 {
        Color32::WHITE
    } else {
        p.text
    };
    ui.painter().text(
        hold.center(),
        Align2::CENTER_CENTER,
        label,
        style::semibold(12.5),
        color,
    );

    let cancel = Rect::from_center_size(
        Pos2::new(hold.left() - 26.0, bar.center().y),
        Vec2::splat(32.0),
    );
    let c = ui.interact(cancel, super::widgets::id("hold-cancel"), CLICK);
    super::widgets::hover_fill(ui, cancel, &c);
    glyph_at(ui, cancel.center(), glyph::CLOSE, 11.0, p.dim);
    if c.on_hover_text("Clear selection").clicked() {
        clear_selection(app, tool);
    }

    if progress >= 1.0 {
        held = 0.0;
        ui.ctx().stop_dragging();
        clear_selection(app, tool);
        app.start_move_to_trash(selection);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, held));
}

pub fn request(path: &str, name: &str, size_bytes: u64, category: &str) -> TrashMoveRequest {
    TrashMoveRequest {
        path: path.into(),
        name: name.into(),
        size_bytes,
        category: category.into(),
    }
}

pub fn reveal(app: &mut App, path: &str) {
    app.cmds.push(Cmd::OpenFileLocation(PathBuf::from(path)));
}

pub fn file_glyph(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if crate::thumbnails::is_image_ext(&ext) {
        glyph::PICTURE
    } else if crate::thumbnails::is_video_ext(&ext) {
        "\u{E714}"
    } else if crate::explorer::is_archive_ext(&ext) {
        glyph::ZIP
    } else {
        glyph::DOCUMENT
    }
}
