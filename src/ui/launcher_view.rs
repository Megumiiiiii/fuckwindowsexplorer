//! The Spotlight-style search box: used by the resident Alt+Space window and,
//! when that is off, as an overlay inside an Explorer window.

use std::path::PathBuf;

use eframe::egui::{self, Align2, Key, Modifiers, Pos2, Rect, Sense, Stroke, Vec2};

use super::style::{self, glyph, pal};
use super::widgets::{glyph_at, text_line};
use crate::icons;
use crate::launcher::{self, InstalledApp, LauncherEntryKind, LauncherItem};
use crate::models::{CompactIndex, Location, Tool};
use crate::thumbnails::ThumbnailManager;

pub const WIDTH: f32 = 680.0;
const INPUT_H: f32 = 64.0;
const ROW_H: f32 = 48.0;
const FOOTER_H: f32 = 28.0;
const MAX_ROWS: usize = 8;

#[derive(Default)]
pub struct Launcher {
    pub query: String,
    selected: usize,
    pub items: Vec<LauncherItem>,
    pub apps: Vec<InstalledApp>,
    focus: bool,
}

/// What choosing a result asks the host to do.
pub enum Outcome {
    Open(PathBuf),
    /// Open the containing folder with the file selected.
    Reveal(PathBuf),
    Copy(String),
    Show(Location),
    Terminal,
    Reindex,
}

pub enum Event {
    Close,
    Run(Outcome),
}

fn outcome(item: &LauncherItem, reveal: bool) -> Option<Outcome> {
    Some(match &item.kind {
        LauncherEntryKind::Math(value) => Outcome::Copy(value.clone()),
        LauncherEntryKind::App => Outcome::Open((&item.target).into()),
        LauncherEntryKind::File { is_dir, .. } if reveal && !is_dir => {
            Outcome::Reveal((&item.target).into())
        }
        LauncherEntryKind::File { .. } => Outcome::Open((&item.target).into()),
        LauncherEntryKind::Command(cmd) => match *cmd {
            "cmd:cleanup" => Outcome::Show(Location::Tool(Tool::CleanUp)),
            "cmd:duplicates" => Outcome::Show(Location::Tool(Tool::Duplicates)),
            "cmd:large" => Outcome::Show(Location::Tool(Tool::LargeFiles)),
            "cmd:map" => Outcome::Show(Location::Tool(Tool::StorageMap)),
            "cmd:history" => Outcome::Show(Location::Tool(Tool::History)),
            "cmd:settings" => Outcome::Show(Location::Tool(Tool::Settings)),
            "cmd:thispc" => Outcome::Show(Location::ThisPc),
            "cmd:reindex" => Outcome::Reindex,
            "cmd:terminal" => Outcome::Terminal,
            "cmd:taskmgr" => Outcome::Open("taskmgr.exe".into()),
            "cmd:control" => Outcome::Open("control.exe".into()),
            _ => return None,
        },
    })
}

impl Launcher {
    /// Start a fresh search.
    pub fn reset(&mut self) {
        self.query.clear();
        self.items.clear();
        self.selected = 0;
        self.focus = true;
    }

    pub fn refresh(&mut self, index: &CompactIndex) {
        // Like Spotlight, nothing is listed until something is typed.
        self.items = if self.query.trim().is_empty() {
            Vec::new()
        } else {
            launcher::search_launcher(&self.query, &self.apps, index, MAX_ROWS)
        };
        if self.selected >= self.items.len() {
            self.selected = 0;
        }
    }

    pub fn height(&self) -> f32 {
        if self.query.trim().is_empty() {
            INPUT_H
        } else {
            INPUT_H + self.items.len().max(1) as f32 * ROW_H + FOOTER_H
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut ThumbnailManager,
        index: Option<&CompactIndex>,
    ) -> Option<Event> {
        let p = pal(ui);

        // Take the keys before the text box sees them.
        let (mut down, mut up, mut enter, mut reveal, mut escape) =
            (false, false, false, false, false);
        ui.input_mut(|i| {
            down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
            up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
            reveal = i.consume_key(Modifiers::COMMAND, Key::Enter);
            enter = reveal || i.consume_key(Modifiers::NONE, Key::Enter);
            escape = i.consume_key(Modifiers::NONE, Key::Escape);
        });

        let (top, _) = ui.allocate_exact_size(egui::vec2(WIDTH, INPUT_H), Sense::HOVER);
        glyph_at(
            ui,
            Pos2::new(top.left() + 32.0, top.center().y),
            glyph::SEARCH,
            22.0,
            p.dim,
        );
        let field = Rect::from_min_max(
            Pos2::new(top.left() + 60.0, top.center().y - 15.0),
            Pos2::new(top.right() - 20.0, top.center().y + 15.0),
        );
        let resp = ui
            .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
                egui::TextEdit::singleline(&mut self.query)
                    .id(egui::Id::unique("fwe-spotlight"))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(style::font(22.0))
                    .hint_text(egui::RichText::new("Search apps, files, or = 2+2").color(p.dim))
                    .desired_width(field.width())
                    .show(ui)
                    .response
            })
            .inner;
        if self.focus || !resp.has_focus() {
            resp.request_focus();
            self.focus = false;
        }
        if resp.changed() {
            self.selected = 0;
            if let Some(index) = index {
                self.refresh(index);
            }
        }

        let count = self.items.len();
        if count > 0 {
            if down {
                self.selected = (self.selected + 1) % count;
            }
            if up {
                self.selected = (self.selected + count - 1) % count;
            }
        }
        let mut chosen = None;
        if !self.query.trim().is_empty() {
            ui.painter()
                .hline(top.x_range(), top.bottom() - 1.0, Stroke::new(1.0, p.line));
            if count == 0 {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(WIDTH, ROW_H), Sense::HOVER);
                let text = if index.is_some() {
                    "No results"
                } else {
                    "Loading..."
                };
                text_line(
                    ui,
                    rect.left() + 24.0,
                    rect.center().y,
                    text,
                    13.0,
                    p.dim,
                    rect.width() - 48.0,
                );
            }
            let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
            for (n, item) in self.items.iter().enumerate() {
                let (rect, row) = ui.allocate_exact_size(egui::vec2(WIDTH, ROW_H), Sense::CLICK);
                // Only a moving mouse takes the selection from the keyboard.
                if row.hovered() && moved {
                    self.selected = n;
                }
                let body = rect.shrink2(egui::vec2(8.0, 2.0));
                if n == self.selected {
                    ui.painter().rect_filled(body, 8.0, p.selected);
                }
                let icon = Rect::from_center_size(
                    Pos2::new(body.left() + 24.0, body.center().y),
                    Vec2::splat(28.0),
                );
                draw_icon(ui, cache, icon, item);
                let x = body.left() + 50.0;
                let width = body.right() - x - 12.0;
                text_line(ui, x, body.top() + 14.0, &item.title, 14.0, p.text, width);
                text_line(ui, x, body.top() + 32.0, &item.subtitle, 11.0, p.dim, width);
                if row.clicked() {
                    chosen = Some((n, false));
                }
            }
            let (foot, _) = ui.allocate_exact_size(egui::vec2(WIDTH, FOOTER_H), Sense::HOVER);
            ui.painter().text(
                foot.center(),
                Align2::CENTER_CENTER,
                "Enter  open      Ctrl+Enter  show in folder      Esc  close",
                style::font(11.0),
                p.dim,
            );
        }

        if enter && count > 0 {
            chosen = Some((self.selected, reveal));
        }
        if escape {
            return Some(Event::Close);
        }
        let (n, reveal) = chosen?;
        self.items
            .get(n)
            .and_then(|item| outcome(item, reveal))
            .map(Event::Run)
    }
}

fn draw_icon(ui: &egui::Ui, cache: &mut ThumbnailManager, rect: Rect, item: &LauncherItem) {
    let p = pal(ui);
    let (path, ext, is_dir) = match &item.kind {
        LauncherEntryKind::App => (&item.target, "lnk", false),
        LauncherEntryKind::File {
            is_dir, extension, ..
        } => (&item.target, extension.as_str(), *is_dir),
        LauncherEntryKind::Math(_) => {
            return glyph_at(ui, rect.center(), "\u{E8EF}", 20.0, p.accent);
        }
        LauncherEntryKind::Command(_) => {
            return glyph_at(ui, rect.center(), glyph::PC, 20.0, p.accent);
        }
    };
    let px = (rect.width() * ui.ctx().pixels_per_point()).round() as u32;
    let px = if px <= 32 { 32 } else { 64 };
    if let Some(tex) = cache.icon(std::path::Path::new(path), ext, is_dir, px, ui.ctx()) {
        ui.painter().image(
            tex,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else if is_dir {
        icons::draw_folder_icon(ui.painter(), rect);
    } else {
        icons::draw_file_icon(ui.painter(), rect, ext);
    }
}
