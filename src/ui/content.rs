//! The file list: all eight Explorer layouts, grouping, selection, rubber
//! band, drag and drop, inline rename and keyboard navigation.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind,
    UiBuilder, Vec2,
};

use super::style::{self, glyph, pal};
use super::widgets::{self, *};
use crate::app::{App, Cmd, ContextMenu};
use crate::models::{DirEntryItem, SortColumn, SortDir, ViewMode};

const HEADER_H: f32 = 32.0;

#[derive(Clone, Copy)]
struct Columns {
    name: f32,
    date: f32,
    kind: f32,
    size: f32,
}

impl Columns {
    fn total(self) -> f32 {
        self.name + self.date + self.kind + self.size
    }

    /// Narrow the columns until they fit `width`, so nothing is cut off. The
    /// name gives way first, then the others, down to readable minimums.
    fn fit(mut self, width: f32) -> Self {
        for (column, floor) in [
            (0, 220.0),
            (2, 90.0),
            (1, 112.0),
            (3, 72.0),
            (0, 130.0),
            (2, 60.0),
        ] {
            let over = self.total() - width;
            if over <= 0.0 {
                break;
            }
            let w = match column {
                0 => &mut self.name,
                1 => &mut self.date,
                2 => &mut self.kind,
                _ => &mut self.size,
            };
            *w -= over.min((*w - floor).max(0.0));
        }
        self
    }
}

struct Layout {
    /// (item index, rect relative to the scroll content), in reading order.
    cells: Vec<(usize, Rect)>,
    /// (label, item count, rect)
    groups: Vec<(String, usize, Rect)>,
    size: Vec2,
    /// Items per visual line, for Up/Down.
    stride: usize,
    /// List view fills top-to-bottom first.
    column_major: bool,
}

struct View {
    mode: ViewMode,
    searching: bool,
    compact: bool,
    cols: Columns,
}

fn icon_side(mode: ViewMode) -> f32 {
    match mode {
        ViewMode::ExtraLargeIcons => 256.0,
        ViewMode::LargeIcons => 96.0,
        ViewMode::MediumIcons => 48.0,
        ViewMode::Tiles => 48.0,
        ViewMode::Content => 32.0,
        ViewMode::SmallIcons | ViewMode::List | ViewMode::Details => 16.0,
    }
}

fn cell_size(view: &View, width: f32) -> Vec2 {
    let line = if view.compact { 22.0 } else { 28.0 };
    match view.mode {
        ViewMode::ExtraLargeIcons => egui::vec2(276.0, 310.0),
        ViewMode::LargeIcons => egui::vec2(116.0, 146.0),
        ViewMode::MediumIcons => egui::vec2(82.0, 100.0),
        ViewMode::SmallIcons => egui::vec2(230.0, line),
        ViewMode::List => egui::vec2(250.0, line),
        ViewMode::Details => egui::vec2(view.cols.total().max(width - 16.0), line),
        ViewMode::Tiles => egui::vec2(268.0, 66.0),
        ViewMode::Content => egui::vec2(width - 16.0, 56.0),
    }
}

fn layout(
    view: &View,
    groups: &[(String, Vec<usize>)],
    collapsed: &std::collections::HashSet<String>,
    area: Vec2,
) -> Layout {
    let cell = cell_size(view, area.x);
    let full_width = matches!(view.mode, ViewMode::Details | ViewMode::Content);
    let column_major = view.mode == ViewMode::List;
    let (gap_x, gap_y, left) = match view.mode {
        ViewMode::Details | ViewMode::Content => (0.0, 1.0, 8.0),
        ViewMode::List => (8.0, 1.0, 12.0),
        _ => (4.0, 4.0, 12.0),
    };
    let cols = if full_width {
        1
    } else {
        (((area.x - left * 2.0 + gap_x) / (cell.x + gap_x)).floor() as usize).max(1)
    };
    let rows_per_column = (((area.y - 24.0) / (cell.y + gap_y)).floor() as usize).max(1);

    let mut out = Layout {
        cells: Vec::new(),
        groups: Vec::new(),
        size: Vec2::ZERO,
        stride: if column_major { rows_per_column } else { cols },
        column_major,
    };
    let mut y = 4.0;
    let mut x = left;
    let mut max_x: f32 = 0.0;
    for (label, items) in groups {
        if !label.is_empty() {
            let header = Rect::from_min_size(
                Pos2::new(left, y),
                egui::vec2((area.x - left * 2.0).max(cell.x), 30.0),
            );
            out.groups.push((label.clone(), items.len(), header));
            y += 34.0;
            if collapsed.contains(label) {
                continue;
            }
        }
        for (n, &index) in items.iter().enumerate() {
            let pos = if column_major && label.is_empty() {
                let (col, row) = (n / rows_per_column, n % rows_per_column);
                Pos2::new(
                    x + col as f32 * (cell.x + gap_x),
                    y + row as f32 * (cell.y + gap_y),
                )
            } else {
                Pos2::new(
                    left + (n % cols) as f32 * (cell.x + gap_x),
                    y + (n / cols) as f32 * (cell.y + gap_y),
                )
            };
            let rect = Rect::from_min_size(pos, cell);
            max_x = max_x.max(rect.right());
            out.size.y = out.size.y.max(rect.bottom());
            out.cells.push((index, rect));
        }
        y = out.size.y.max(y) + 6.0;
        x = left;
    }
    if column_major && !out.groups.is_empty() {
        out.column_major = false;
        out.stride = cols;
    }
    out.size = egui::vec2(max_x.max(1.0), out.size.y.max(y) + 24.0);
    out
}

/// The part of a cell that selects/drags; blank space beside a Details row's
/// name still counts, as in Explorer.
fn name_rect(mode: ViewMode, cell: Rect, cols: Columns, checkbox: f32) -> Rect {
    let icon = icon_side(mode);
    match mode {
        ViewMode::Details => Rect::from_min_size(
            Pos2::new(cell.left() + checkbox + 28.0, cell.top() + 2.0),
            egui::vec2(cols.name - checkbox - 34.0, cell.height() - 4.0),
        ),
        ViewMode::SmallIcons | ViewMode::List => Rect::from_min_max(
            Pos2::new(cell.left() + checkbox + 28.0, cell.top() + 2.0),
            Pos2::new(cell.right() - 4.0, cell.bottom() - 2.0),
        ),
        ViewMode::Tiles | ViewMode::Content => Rect::from_min_size(
            Pos2::new(cell.left() + icon + 22.0, cell.top() + 8.0),
            egui::vec2((cell.width() - icon - 30.0).min(360.0), 22.0),
        ),
        _ => Rect::from_min_max(
            Pos2::new(cell.left() + 2.0, cell.top() + icon + 12.0),
            Pos2::new(cell.right() - 2.0, cell.bottom() - 2.0),
        ),
    }
}

fn columns_id() -> egui::Id {
    widgets::id("columns")
}

fn details_header(app: &mut App, ui: &mut egui::Ui, offset_x: f32, width: f32) -> Columns {
    let p = pal(ui);
    let mut cols = ui
        .ctx()
        .data_mut(|d| d.get_temp::<[f32; 4]>(columns_id()))
        .map(|w| Columns {
            name: w[0],
            date: w[1],
            kind: w[2],
            size: w[3],
        })
        .unwrap_or(Columns {
            name: (width - 160.0 - 160.0 - 110.0 - 24.0).clamp(220.0, 420.0),
            date: 160.0,
            kind: 160.0,
            size: 110.0,
        });
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), HEADER_H), Sense::HOVER);
    let painter = ui.painter_at(rect);
    let (sort, dir) = (app.tab().sort_col, app.tab().sort_dir);
    let mut x = rect.left() + 8.0 - offset_x;
    // Drawn fitted to the window; the chosen widths stay as they were.
    let shown = cols.fit(width - 16.0);
    let columns = [
        (SortColumn::Name, "Name", &mut cols.name, shown.name),
        (
            SortColumn::Modified,
            "Date modified",
            &mut cols.date,
            shown.date,
        ),
        (SortColumn::Kind, "Type", &mut cols.kind, shown.kind),
        (SortColumn::Size, "Size", &mut cols.size, shown.size),
    ];
    for (col, label, w, drawn) in columns {
        let head = Rect::from_min_size(Pos2::new(x, rect.top()), egui::vec2(drawn, HEADER_H));
        let resp = ui.interact(head.intersect(rect), widgets::id("head").with(label), CLICK);
        if resp.hovered() {
            painter.rect_filled(head.shrink2(egui::vec2(1.0, 2.0)), 4.0, p.hover);
        }
        painter.text(
            Pos2::new(head.left() + 10.0, head.center().y + 2.0),
            Align2::LEFT_CENTER,
            label,
            style::font(12.0),
            p.dim,
        );
        if sort == col {
            painter.text(
                Pos2::new(head.center().x, head.top() + 5.0),
                Align2::CENTER_CENTER,
                if dir == SortDir::Asc {
                    glyph::CHEVRON_UP
                } else {
                    glyph::CHEVRON_DOWN
                },
                style::icon_font(7.0),
                p.dim,
            );
        }
        if resp.clicked() {
            app.cmds.push(Cmd::SortBy(col));
        }
        x = head.right();
        painter.vline(
            x,
            rect.top() + 6.0..=rect.bottom() - 6.0,
            Stroke::new(1.0, p.line),
        );
        let grip = Rect::from_center_size(Pos2::new(x, rect.center().y), egui::vec2(8.0, HEADER_H));
        let g = ui.interact(
            grip.intersect(rect),
            widgets::id("grip").with(label),
            Sense::DRAG,
        );
        if g.hovered() || g.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
        }
        if g.dragged() {
            // Start from what is on screen, not a wider stored width.
            *w = (drawn + g.drag_delta().x).max(60.0);
        }
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(columns_id(), [cols.name, cols.date, cols.kind, cols.size]);
    });
    cols.fit(width - 16.0)
}

/// Explorer's Size column: whole KB, locale grouping.
pub fn size_kb(bytes: u64) -> String {
    let kb = bytes.div_ceil(1024).to_string();
    let sep = crate::shell::thousands_separator();
    let mut out = String::new();
    for (i, c) in kb.chars().enumerate() {
        if i > 0 && (kb.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out + " KB"
}

struct Paint {
    selected: bool,
    hovered: bool,
    focused: bool,
    faded: bool,
    renaming: bool,
}

fn paint_cell(
    app: &mut App,
    ui: &mut egui::Ui,
    view: &View,
    e: &DirEntryItem,
    cell: Rect,
    s: Paint,
) {
    let p = pal(ui);
    let bg = match (s.selected, s.hovered) {
        (true, true) => Some(p.selected_hover),
        (true, false) => Some(p.selected),
        (false, true) => Some(p.hover),
        _ => None,
    };
    if let Some(bg) = bg {
        fill(ui, cell, bg);
    }
    if s.focused && !s.selected {
        ui.painter().rect_stroke(
            cell,
            CornerRadius::same(4),
            Stroke::new(1.0, p.dim),
            StrokeKind::Inside,
        );
    }

    let show_check = app.checkboxes() && (s.selected || s.hovered);
    let checkbox = if app.checkboxes() { 22.0 } else { 0.0 };
    let icon = icon_side(view.mode);
    let name = app.display_name(e);
    let text = if s.faded || e.is_hidden {
        p.dim
    } else {
        p.text
    };
    let faded = s.faded || e.is_hidden;
    let date = if e.modified_secs > 0 {
        crate::shell::format_datetime(e.modified_secs)
    } else {
        String::new()
    };
    let size = if e.is_dir {
        String::new()
    } else {
        size_kb(e.size_bytes)
    };
    let name_box = name_rect(view.mode, cell, view.cols, checkbox);

    match view.mode {
        ViewMode::Details | ViewMode::SmallIcons | ViewMode::List => {
            let r = Rect::from_center_size(
                Pos2::new(cell.left() + checkbox + 16.0, cell.center().y),
                Vec2::splat(16.0),
            );
            file_icon(app, ui, r, &e.path, &e.extension, e.is_dir, faded);
            if !s.renaming {
                text_line(
                    ui,
                    name_box.left(),
                    cell.center().y,
                    &name,
                    12.0,
                    text,
                    name_box.width(),
                );
            }
            if view.mode == ViewMode::Details {
                let c = view.cols;
                let mut x = cell.left() + c.name;
                let y = cell.center().y;
                text_line(ui, x + 10.0, y, &date, 12.0, p.dim, c.date - 14.0);
                x += c.date;
                let kind = crate::shell::type_name(&e.extension, e.is_dir);
                text_line(ui, x + 10.0, y, &kind, 12.0, p.dim, c.kind - 14.0);
                x += c.kind;
                ui.painter()
                    .with_clip_rect(cell.intersect(ui.clip_rect()))
                    .text(
                        Pos2::new(x + c.size - 10.0, y),
                        Align2::RIGHT_CENTER,
                        size,
                        style::font(12.0),
                        p.dim,
                    );
            }
        }
        ViewMode::Tiles | ViewMode::Content => {
            let r = Rect::from_center_size(
                Pos2::new(cell.left() + 10.0 + icon / 2.0, cell.center().y),
                Vec2::splat(icon),
            );
            preview_image(app, ui, r, &e.path, &e.extension, e.is_dir, faded);
            let x = name_box.left();
            let width = cell.right() - x - 8.0;
            if view.mode == ViewMode::Tiles {
                if !s.renaming {
                    text_line(ui, x, cell.top() + 17.0, &name, 12.0, text, width);
                }
                let kind = crate::shell::type_name(&e.extension, e.is_dir);
                text_line(ui, x, cell.top() + 34.0, &kind, 11.5, p.dim, width);
                text_line(ui, x, cell.top() + 50.0, &size, 11.5, p.dim, width);
            } else {
                let split = (width * 0.62).max(120.0);
                if !s.renaming {
                    text_line(ui, x, cell.top() + 19.0, &name, 13.0, text, split - 8.0);
                }
                let sub = if view.searching {
                    e.path
                        .parent()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                } else {
                    crate::shell::type_name(&e.extension, e.is_dir)
                };
                text_line(ui, x, cell.top() + 38.0, &sub, 11.5, p.dim, split - 8.0);
                let right = x + split;
                if !date.is_empty() {
                    let line = format!("Date modified: {date}");
                    text_line(
                        ui,
                        right,
                        cell.top() + 19.0,
                        &line,
                        11.5,
                        p.dim,
                        width - split,
                    );
                }
                if !size.is_empty() {
                    let line = format!("Size: {size}");
                    text_line(
                        ui,
                        right,
                        cell.top() + 38.0,
                        &line,
                        11.5,
                        p.dim,
                        width - split,
                    );
                }
            }
        }
        _ => {
            let r = Rect::from_center_size(
                Pos2::new(cell.center().x, cell.top() + 6.0 + icon / 2.0),
                Vec2::splat(icon),
            );
            preview_image(app, ui, r, &e.path, &e.extension, e.is_dir, faded);
            if !s.renaming {
                text_in(
                    ui,
                    Pos2::new(cell.center().x, r.bottom() + 5.0),
                    &name,
                    style::font(12.0),
                    text,
                    cell.width() - 6.0,
                    2,
                    true,
                );
            }
        }
    }

    if show_check {
        let b = Rect::from_center_size(
            Pos2::new(
                cell.left() + 11.0,
                cell.top() + 14.0_f32.min(cell.height() / 2.0),
            ),
            Vec2::splat(14.0),
        );
        ui.painter()
            .rect_filled(b, 3.0, if s.selected { p.accent } else { p.field });
        ui.painter()
            .rect_stroke(b, 3.0, Stroke::new(1.0, p.dim), StrokeKind::Inside);
        if s.selected {
            glyph_at(ui, b.center(), glyph::CHECK, 10.0, p.on_accent);
        }
    }
}

fn rename_box(app: &mut App, ui: &mut egui::Ui, mode: ViewMode, rect: Rect) {
    let p = pal(ui);
    let Some(mut r) = app.tab_mut().renaming.take() else {
        return;
    };
    let id = widgets::id("rename");
    let centered = !matches!(
        mode,
        ViewMode::Details
            | ViewMode::SmallIcons
            | ViewMode::List
            | ViewMode::Tiles
            | ViewMode::Content
    );
    let box_rect = Rect::from_min_size(rect.min, egui::vec2(rect.width().max(120.0), 22.0));
    let box_rect = if centered {
        Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 11.0),
            box_rect.size(),
        )
    } else {
        box_rect
    };
    ui.painter().rect_filled(box_rect, 3.0, p.field);
    ui.painter().rect_stroke(
        box_rect,
        3.0,
        Stroke::new(1.0, p.accent),
        StrokeKind::Outside,
    );
    let out = ui
        .scope_builder(
            UiBuilder::new().max_rect(box_rect.shrink2(egui::vec2(4.0, 2.0))),
            |ui| {
                egui::TextEdit::singleline(&mut r.text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(style::font(12.0))
                    .desired_width(f32::INFINITY)
                    .show(ui)
            },
        )
        .inner;
    if r.focus {
        r.focus = false;
        out.response.request_focus();
        // Select the name but not the extension.
        let stem = match r.text.rfind('.') {
            Some(i) if i > 0 && !r.path.is_dir() => r.text[..i].chars().count(),
            _ => r.text.chars().count(),
        };
        let mut state = out.state;
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(stem),
            )));
        state.store(ui.ctx(), id);
        app.tab_mut().renaming = Some(r);
        return;
    }
    if out.response.lost_focus() {
        let cancel = ui.input(|i| i.key_pressed(Key::Escape));
        if !cancel {
            app.tab_mut().renaming = Some(r);
            app.cmds.push(Cmd::CommitRename);
        }
        return;
    }
    app.tab_mut().renaming = Some(r);
}

/// Arrow / Home / End / Page keys over the current layout.
fn keyboard(app: &mut App, ui: &mut egui::Ui, lay: &Layout, page: usize) {
    if app.tab().renaming.is_some()
        || app.launcher_open
        || ui.ctx().egui_wants_keyboard_input()
        || egui::Popup::is_any_open(ui.ctx())
        || lay.cells.is_empty()
    {
        return;
    }
    let (across, down) = if lay.column_major {
        (lay.stride as isize, 1)
    } else {
        (1, lay.stride as isize)
    };
    let keys = [
        (Key::ArrowLeft, -across),
        (Key::ArrowRight, across),
        (Key::ArrowUp, -down),
        (Key::ArrowDown, down),
        (Key::PageUp, -(page as isize)),
        (Key::PageDown, page as isize),
        (Key::Home, isize::MIN),
        (Key::End, isize::MAX),
    ];
    let mut step = None;
    let mut shift = false;
    let mut ctrl = false;
    ui.input_mut(|i| {
        // Alt+arrows navigate, handled elsewhere.
        if i.modifiers.alt {
            return;
        }
        shift = i.modifiers.shift;
        ctrl = i.modifiers.command;
        for (key, delta) in keys {
            let mods: Modifiers = i.modifiers;
            if i.consume_key(mods, key) {
                step = Some(delta);
            }
        }
    });
    let space = ctrl && ui.input(|i| i.key_pressed(Key::Space));

    let tab = app.tab();
    let items = tab.items();
    let last = lay.cells.len() as isize - 1;
    let current = lay
        .cells
        .iter()
        .position(|(i, _)| Some(&items[*i].path) == tab.focus.as_ref());
    if space {
        if let Some(c) = current {
            let path = items[lay.cells[c].0].path.clone();
            let tab = app.tab_mut();
            if !tab.selected.remove(&path) {
                tab.selected.insert(path);
            }
        }
        return;
    }
    let Some(step) = step else { return };
    let next = match current {
        None => 0,
        Some(c) => (c as isize).saturating_add(step).clamp(0, last),
    } as usize;
    let path = items[lay.cells[next].0].path.clone();
    let range: Option<Vec<PathBuf>> = shift.then(|| {
        let anchor = lay
            .cells
            .iter()
            .position(|(i, _)| Some(&items[*i].path) == tab.anchor.as_ref())
            .unwrap_or(next);
        lay.cells[anchor.min(next)..=anchor.max(next)]
            .iter()
            .map(|(i, _)| items[*i].path.clone())
            .collect()
    });
    let tab = app.tab_mut();
    match range {
        Some(r) => {
            tab.selected = r.into_iter().collect();
            tab.focus = Some(path.clone());
        }
        None if ctrl => tab.focus = Some(path.clone()),
        None => tab.select_only(path.clone()),
    }
    tab.scroll_to = Some(path);
    app.preview_cache = None;
}

fn click_select(app: &mut App, lay: &Layout, hit: usize, ctrl: bool, shift: bool) {
    let tab = app.tab_mut();
    let items = tab.items();
    let path = items[lay.cells[hit].0].path.clone();
    if shift {
        let anchor = lay
            .cells
            .iter()
            .position(|(i, _)| Some(&items[*i].path) == tab.anchor.as_ref())
            .unwrap_or(hit);
        let range: Vec<PathBuf> = lay.cells[anchor.min(hit)..=anchor.max(hit)]
            .iter()
            .map(|(i, _)| items[*i].path.clone())
            .collect();
        if !ctrl {
            tab.selected.clear();
        }
        tab.selected.extend(range);
        tab.focus = Some(path);
    } else if ctrl {
        if !tab.selected.remove(&path) {
            tab.selected.insert(path.clone());
        }
        tab.focus = Some(path.clone());
        tab.anchor = Some(path);
    } else {
        tab.select_only(path);
    }
    app.preview_cache = None;
}

fn pointer(
    app: &mut App,
    ui: &mut egui::Ui,
    view: &View,
    lay: &Layout,
    bg: &egui::Response,
    origin: Vec2,
) {
    let (pressed, secondary, down, mods, pos) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.secondary_pressed(),
            i.pointer.primary_down(),
            i.modifiers,
            i.pointer.interact_pos(),
        )
    });
    let Some(pos) = pos else { return };
    let at = |p: Pos2| {
        lay.cells
            .iter()
            .position(|(_, r)| r.translate(origin).contains(p))
    };
    let hit = at(pos);
    let ctrl = mods.command;

    for (label, _, rect) in &lay.groups {
        if bg.clicked() && rect.translate(origin).contains(pos) {
            let tab = app.tab_mut();
            if !tab.collapsed.remove(label) {
                tab.collapsed.insert(label.clone());
            }
        }
    }

    if (pressed || secondary) && bg.hovered() {
        match hit {
            Some(h) => {
                let tab = app.tab();
                let selected = tab.selected.contains(&tab.items()[lay.cells[h].0].path);
                // A selected item keeps the selection so it can be dragged.
                if !selected || (pressed && (ctrl || mods.shift)) {
                    click_select(app, lay, h, ctrl, mods.shift);
                }
            }
            None => {
                if !ctrl {
                    app.tab_mut().clear_selection();
                    app.preview_cache = None;
                }
                if pressed {
                    app.rubber_origin = Some((pos - origin).to_vec2());
                }
            }
        }
    }

    // Releasing on one of several selected items narrows to it.
    if bg.clicked() && !ctrl && !mods.shift {
        if let Some(h) = hit {
            click_select(app, lay, h, false, false);
        }
    }

    if bg.double_clicked() {
        if let Some(h) = hit {
            let path = app.tab().items()[lay.cells[h].0].path.clone();
            app.cmds.push(if mods.alt {
                Cmd::Properties(vec![path])
            } else {
                Cmd::Open(path, false)
            });
        }
    }
    if bg.middle_clicked() {
        if let Some(h) = hit {
            let e = &app.tab().items()[lay.cells[h].0];
            if e.is_dir {
                let path = e.path.clone();
                app.cmds
                    .push(Cmd::NewTab(crate::models::Location::Folder(path)));
            }
        }
    }
    if bg.secondary_clicked() {
        let item = hit.map(|h| app.tab().items()[lay.cells[h].0].path.clone());
        app.context_menu = Some(ContextMenu { pos, item });
    }

    // Start a drag once the pointer has moved off the pressed item.
    if bg.drag_started_by(egui::PointerButton::Primary) && app.rubber_origin.is_none() {
        let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
        if at(start).is_some() {
            app.drag.paths = app.selection();
        }
    }

    // Rubber band.
    if let Some(from) = app.rubber_origin {
        if !down {
            app.rubber_origin = None;
            return;
        }
        let a = Pos2::ZERO + from + origin;
        let band = Rect::from_two_pos(a, pos);
        if band.width() + band.height() > 4.0 {
            let p = pal(ui);
            ui.painter().rect(
                band,
                0.0,
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 40),
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
            let inside: Vec<PathBuf> = {
                let tab = app.tab();
                lay.cells
                    .iter()
                    .filter(|(_, r)| r.translate(origin).intersects(band))
                    .map(|(i, _)| tab.items()[*i].path.clone())
                    .collect()
            };
            let tab = app.tab_mut();
            if !ctrl {
                tab.selected.clear();
            }
            tab.focus = inside.last().cloned().or(tab.focus.take());
            tab.selected.extend(inside);
            // Scroll when the pointer leaves the list.
            let clip = ui.clip_rect();
            let dy = if pos.y > clip.bottom() - 16.0 {
                -14.0
            } else if pos.y < clip.top() + 16.0 {
                14.0
            } else {
                0.0
            };
            if dy != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, dy));
                ui.ctx().request_repaint();
            }
        }
        let _ = view;
    }
}

fn message(ui: &mut egui::Ui, text: &str) {
    ui.add_space(28.0);
    ui.vertical_centered(|ui| {
        ui.label(
            egui::RichText::new(text)
                .font(style::font(12.5))
                .color(pal(ui).dim),
        );
    });
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let tab = app.tab();
    let searching = tab.searching();
    let mode = if searching {
        ViewMode::Content
    } else {
        tab.view_mode
    };
    let empty = tab.items().is_empty();
    let loading = tab.loading.is_some();
    let error = tab.error.clone();

    let width = ui.available_width();
    let mut view = View {
        mode,
        searching,
        compact: app.compact(),
        cols: Columns {
            name: 300.0,
            date: 160.0,
            kind: 160.0,
            size: 110.0,
        },
    };
    let id = app.tab().id;
    let offset_id = widgets::id("list-offset").with(id);
    if mode == ViewMode::Details {
        let offset = ui
            .ctx()
            .data_mut(|d| d.get_temp::<f32>(offset_id))
            .unwrap_or(0.0);
        view.cols = details_header(app, ui, offset, width);
    }

    let area = ui.available_size();
    // Ctrl + wheel walks through the view sizes.
    let zoom = ui.input(|i| i.zoom_delta());
    if ui.rect_contains_pointer(ui.available_rect_before_wrap()) && (zoom - 1.0).abs() > 0.01 {
        let now = ui.input(|i| i.time);
        let last = ui
            .ctx()
            .data_mut(|d| d.get_temp::<f64>(widgets::id("zoom-at")))
            .unwrap_or(0.0);
        if now - last > 0.12 {
            let index = ViewMode::ALL.iter().position(|&v| v == mode).unwrap_or(5);
            let next = if zoom > 1.0 {
                index.saturating_sub(1)
            } else {
                (index + 1).min(ViewMode::ALL.len() - 1)
            };
            app.cmds.push(Cmd::SetView(ViewMode::ALL[next]));
            ui.ctx()
                .data_mut(|d| d.insert_temp(widgets::id("zoom-at"), now));
        }
    }

    let groups = app.grouped_items();
    let lay = layout(&view, &groups, &app.tab().collapsed, area);
    let line = cell_size(&view, width).y + 1.0;
    let page =
        ((area.y / line).floor() as usize).max(1) * if lay.column_major { 1 } else { lay.stride };
    keyboard(app, ui, &lay, page);

    let scroll = if mode == ViewMode::List {
        egui::ScrollArea::horizontal()
    } else {
        egui::ScrollArea::both()
    };
    let out = scroll
        .id_salt(("list", id, app.tab().location.title(), searching))
        .auto_shrink(false)
        .scroll_source(egui::scroll_area::ScrollSource {
            drag: egui::scroll_area::DragScroll::Never,
            ..Default::default()
        })
        .show_viewport(ui, |ui, viewport| {
            let size = lay.size.max(viewport.size());
            let (area_rect, _) = ui.allocate_exact_size(size, Sense::HOVER);
            let origin = area_rect.min.to_vec2();
            let bg = ui.interact(
                ui.clip_rect(),
                widgets::id("list-bg").with(id),
                click_drag(),
            );
            if let Some(dir) = app.current_dir().map(std::path::Path::to_path_buf) {
                if !app.drag.paths.is_empty() && bg.contains_pointer() {
                    // Dropping on empty space targets the folder being viewed.
                    app.drag.targets.push((ui.clip_rect(), dir));
                }
            }

            if let Some(err) = &error {
                message(ui, err);
                return;
            }
            if empty {
                if !loading {
                    message(
                        ui,
                        if searching {
                            "No items match your search."
                        } else {
                            "This folder is empty."
                        },
                    );
                }
            }

            for (label, count, rect) in &lay.groups {
                let r = rect.translate(origin);
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = pal(ui);
                let open = !app.tab().collapsed.contains(label);
                glyph_at(
                    ui,
                    Pos2::new(r.left() + 10.0, r.center().y),
                    if open {
                        glyph::CHEVRON_DOWN
                    } else {
                        glyph::CHEVRON_RIGHT
                    },
                    9.0,
                    p.dim,
                );
                let text = format!("{label} ({count})");
                let g = ui
                    .painter()
                    .layout_no_wrap(text, style::semibold(12.0), p.text);
                let end = r.left() + 24.0 + g.size().x;
                ui.painter().galley(
                    Pos2::new(r.left() + 24.0, r.center().y - g.size().y / 2.0),
                    g,
                    p.text,
                );
                ui.painter().hline(
                    end + 10.0..=r.right(),
                    r.center().y,
                    Stroke::new(1.0, p.line),
                );
            }

            if let Some(target) = app.tab_mut().scroll_to.take() {
                let found = lay
                    .cells
                    .iter()
                    .find(|(i, _)| app.tab().items()[*i].path == target);
                if let Some((_, r)) = found {
                    ui.scroll_to_rect(r.translate(origin), None);
                }
            }

            let hover = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|_| bg.contains_pointer());
            let visible = viewport.expand(40.0);
            let mut rename_at = None;
            for &(index, rect) in &lay.cells {
                if !rect.intersects(visible) {
                    continue;
                }
                // Borrow dance: the painter needs the app for icon loading.
                let e = app.tab().items()[index].clone();
                let cell = rect.translate(origin);
                let tab = app.tab();
                let paint = Paint {
                    selected: tab.selected.contains(&e.path),
                    hovered: hover.is_some_and(|p| cell.contains(p)),
                    focused: tab.focus.as_ref() == Some(&e.path),
                    faded: app.cut_paths.contains(&e.path),
                    renaming: tab.renaming.as_ref().is_some_and(|r| r.path == e.path),
                };
                if paint.renaming {
                    let checkbox = if app.checkboxes() { 22.0 } else { 0.0 };
                    let mut r = name_rect(view.mode, cell, view.cols, checkbox);
                    if matches!(
                        view.mode,
                        ViewMode::Details | ViewMode::SmallIcons | ViewMode::List
                    ) {
                        r = r.translate(egui::vec2(-4.0, (cell.height() - 4.0 - 22.0) / 2.0));
                    }
                    rename_at = Some(r);
                }
                paint_cell(app, ui, &view, &e, cell, paint);
                if e.is_dir {
                    drop_target(app, ui, cell, &e.path);
                }
            }

            pointer(app, ui, &view, &lay, &bg, origin);

            match rename_at {
                Some(r) => rename_box(app, ui, view.mode, r),
                None => {
                    // Scrolled out of sight or gone: finish the edit.
                    if app.tab().renaming.as_ref().is_some_and(|r| !r.focus) {
                        app.cmds.push(Cmd::CommitRename);
                    }
                }
            }
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(offset_id, out.state.unclamped_offset().x));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(mode: ViewMode) -> View {
        View {
            mode,
            searching: false,
            compact: false,
            cols: Columns {
                name: 300.0,
                date: 160.0,
                kind: 160.0,
                size: 110.0,
            },
        }
    }

    #[test]
    fn columns_shrink_to_the_window() {
        let cols = view(ViewMode::Details).cols;
        assert_eq!(cols.fit(2000.0).total(), cols.total());
        for width in [640.0, 500.0, 420.0] {
            assert!(cols.fit(width).total() <= width, "{width}");
        }
    }

    #[test]
    fn size_column_rounds_up_to_kb() {
        assert_eq!(size_kb(0), "0 KB");
        assert_eq!(size_kb(1), "1 KB");
        assert_eq!(size_kb(1025), "2 KB");
        assert_eq!(size_kb(1024 * 1_234_567), "1,234,567 KB");
    }

    #[test]
    fn grid_wraps_rows_and_list_wraps_columns() {
        let groups = vec![(String::new(), (0..10).collect())];
        let none = Default::default();
        let grid = layout(
            &view(ViewMode::LargeIcons),
            &groups,
            &none,
            egui::vec2(500.0, 400.0),
        );
        assert_eq!(grid.stride, 4);
        assert_eq!(grid.cells[4].1.left(), grid.cells[0].1.left());
        let list = layout(
            &view(ViewMode::List),
            &groups,
            &none,
            egui::vec2(500.0, 140.0),
        );
        assert!(list.column_major);
        assert_eq!(list.cells[list.stride].1.top(), list.cells[0].1.top());
    }

    #[test]
    fn collapsed_groups_hide_their_items() {
        let groups = vec![("A".to_string(), vec![0, 1]), ("B".to_string(), vec![2])];
        let collapsed = ["A".to_string()].into_iter().collect();
        let l = layout(
            &view(ViewMode::Details),
            &groups,
            &collapsed,
            egui::vec2(800.0, 600.0),
        );
        assert_eq!(l.groups.len(), 2);
        assert_eq!(l.cells.len(), 1);
        assert_eq!(l.cells[0].0, 2);
    }
}
