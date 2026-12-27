//! Tab strip with caption buttons, address bar row and command bar.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, CornerRadius, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder,
    ViewportCommand,
};

use super::style::{self, glyph, pal};
use super::widgets::{self, *};
use crate::app::{App, Cmd};
use crate::models::{Location, SortColumn, SortDir, Tool, ViewMode};

fn location_icon(app: &mut App, ui: &egui::Ui, rect: Rect, location: &Location) {
    let p = pal(ui);
    match location {
        Location::Folder(path) => file_icon(app, ui, rect, path, "", true, false),
        Location::Home => glyph_at(ui, rect.center(), glyph::HOME, 14.0, p.accent),
        Location::Gallery => glyph_at(ui, rect.center(), glyph::GALLERY, 14.0, p.accent),
        Location::ThisPc => glyph_at(ui, rect.center(), glyph::PC, 14.0, p.accent),
        Location::Tool(tool) => {
            glyph_at(ui, rect.center(), style::tool_glyph(*tool), 14.0, p.accent)
        }
    }
}

// ---------------------------------------------------------------------------
// Tab strip
// ---------------------------------------------------------------------------

pub fn tab_strip(app: &mut App, ui: &mut egui::Ui) {
    let p = pal(ui);
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, p.mica);

    // Empty parts of the strip move the window, like a title bar.
    let drag = ui.interact(full, widgets::id("titlebar"), click_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    if drag.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    let caption = 46.0 * 3.0;
    let count = app.tabs.len() as f32;
    let avail = full.width() - caption - 56.0 - 8.0;
    let tab_w = (avail / count).min(240.0).max(48.0);
    let mut x = full.left() + 8.0;
    let top = full.top() + 8.0;
    let pointer = ui.input(|i| i.pointer.interact_pos());

    for i in 0..app.tabs.len() {
        let rect = Rect::from_min_size(Pos2::new(x, top), egui::vec2(tab_w, full.bottom() - top));
        x += tab_w;
        let active = i == app.active_tab;
        let resp = ui.interact(rect, widgets::id("tab").with(app.tabs[i].id), click_drag());
        let location = app.tabs[i].location.clone();
        if let Some(dir) = location.path() {
            drop_target(app, ui, rect, dir);
        }
        if active {
            ui.painter().rect_filled(
                rect,
                CornerRadius {
                    nw: 8,
                    ne: 8,
                    sw: 0,
                    se: 0,
                },
                p.bar,
            );
        } else {
            if resp.hovered() {
                fill(ui, rect.shrink2(egui::vec2(2.0, 3.0)), p.hover);
            }
            if i + 1 != app.active_tab {
                ui.painter().vline(
                    rect.right(),
                    rect.top() + 9.0..=rect.bottom() - 9.0,
                    Stroke::new(1.0, p.line),
                );
            }
        }
        let icon = Rect::from_center_size(
            Pos2::new(rect.left() + 20.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        );
        location_icon(app, ui, icon, &location);
        let close = Rect::from_center_size(
            Pos2::new(rect.right() - 18.0, rect.center().y),
            egui::vec2(24.0, 24.0),
        );
        let closable = active || tab_w > 90.0;
        let text_right = if closable {
            close.left()
        } else {
            rect.right() - 6.0
        };
        text_line(
            ui,
            rect.left() + 34.0,
            rect.center().y,
            &location.title(),
            12.0,
            p.text,
            text_right - rect.left() - 38.0,
        );
        if closable {
            let c = ui.interact(close, widgets::id("tabclose").with(app.tabs[i].id), CLICK);
            hover_fill(ui, close, &c);
            glyph_at(ui, close.center(), glyph::CLOSE, 9.0, p.text);
            if c.on_hover_text("Close tab (Ctrl+W)").clicked() {
                app.cmds.push(Cmd::CloseTab(i));
            }
        }
        if resp.clicked() || resp.drag_started() {
            app.cmds.push(Cmd::SelectTab(i));
        }
        if resp.middle_clicked() {
            app.cmds.push(Cmd::CloseTab(i));
        }
        // Drag a tab past its neighbour to reorder.
        if resp.dragged() {
            if let Some(pos) = pointer {
                if pos.x < rect.left() && i > 0 {
                    app.cmds.push(Cmd::MoveTab(i, i - 1));
                } else if pos.x > rect.right() && i + 1 < app.tabs.len() {
                    app.cmds.push(Cmd::MoveTab(i, i + 1));
                }
            }
        }
        resp.context_menu(|ui| {
            if menu_row(ui, glyph::CLOSE, "Close tab", "Ctrl+W", false, true) {
                app.cmds.push(Cmd::CloseTab(i));
            }
            if menu_row(ui, "", "Close other tabs", "", false, app.tabs.len() > 1) {
                app.cmds.push(Cmd::CloseOtherTabs(i));
            }
            if menu_row(ui, glyph::COPY, "Duplicate tab", "", false, true) {
                app.cmds.push(Cmd::NewTab(location.clone()));
            }
        });
    }

    let plus = Rect::from_min_size(Pos2::new(x + 4.0, top + 2.0), egui::vec2(32.0, 28.0));
    let resp = ui.interact(plus, widgets::id("newtab"), CLICK);
    hover_fill(ui, plus, &resp);
    glyph_at(ui, plus.center(), glyph::ADD, 12.0, p.text);
    if resp.on_hover_text("Add new tab (Ctrl+T)").clicked() {
        app.cmds.push(Cmd::NewTab(Location::Home));
    }

    caption_buttons(ui, full, maximized);
}

fn caption_buttons(ui: &mut egui::Ui, full: Rect, maximized: bool) {
    let p = pal(ui);
    let button = |i: f32| {
        Rect::from_min_size(
            Pos2::new(full.right() - 46.0 * (3.0 - i), full.top()),
            egui::vec2(46.0, 32.0),
        )
    };
    let glyphs = [
        glyph::MINIMIZE,
        if maximized {
            glyph::RESTORE
        } else {
            glyph::MAXIMIZE
        },
        glyph::CAPTION_CLOSE,
    ];
    for (i, g) in glyphs.into_iter().enumerate() {
        let rect = button(i as f32);
        let resp = ui.interact(rect, widgets::id("caption").with(i), CLICK);
        #[allow(unused_mut)]
        let mut hovered = resp.hovered();
        #[cfg(windows)]
        if i == 1 {
            // Windows owns the maximise button so snap layouts work.
            let s = ui.ctx().pixels_per_point();
            crate::shell::frame::set_max_button_rect([
                (rect.left() * s) as i32,
                (rect.top() * s) as i32,
                (rect.right() * s) as i32,
                (rect.bottom() * s) as i32,
            ]);
            hovered |= crate::shell::frame::max_button_hovered();
        }
        let mut color = p.text;
        if hovered {
            if i == 2 {
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_rgb(196, 43, 28));
                color = egui::Color32::WHITE;
            } else {
                ui.painter().rect_filled(rect, 0.0, p.hover);
            }
        }
        glyph_at(ui, rect.center(), g, 10.0, color);
        if resp.clicked() {
            let cmd = match i {
                0 => ViewportCommand::Minimized(true),
                1 => ViewportCommand::Maximized(!maximized),
                _ => ViewportCommand::Close,
            };
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
}

// ---------------------------------------------------------------------------
// Navigation row
// ---------------------------------------------------------------------------

pub fn nav_bar(app: &mut App, ui: &mut egui::Ui) {
    let p = pal(ui);
    let full = ui.max_rect();
    let tab = app.tab();
    let (can_back, can_fwd) = (
        !tab.history_back.is_empty(),
        !tab.history_forward.is_empty(),
    );
    let can_up = matches!(tab.location, Location::Folder(_));

    let search_w = (full.width() * 0.22).clamp(130.0, 340.0);
    let buttons = Rect::from_min_size(full.min + egui::vec2(8.0, 8.0), egui::vec2(160.0, 32.0));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(buttons)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icon_button(ui, glyph::BACK, "Back (Alt+Left Arrow)", can_back, 32.0).clicked() {
                app.cmds.push(Cmd::Back);
            }
            if icon_button(
                ui,
                glyph::FORWARD,
                "Forward (Alt+Right Arrow)",
                can_fwd,
                32.0,
            )
            .clicked()
            {
                app.cmds.push(Cmd::Forward);
            }
            if icon_button(ui, glyph::UP, "Up (Alt+Up Arrow)", can_up, 32.0).clicked() {
                app.cmds.push(Cmd::Up);
            }
            if icon_button(ui, glyph::REFRESH, "Refresh (F5)", true, 32.0).clicked() {
                app.cmds.push(Cmd::Refresh);
            }
        },
    );

    let search = Rect::from_min_size(
        Pos2::new(full.right() - search_w - 12.0, full.top() + 8.0),
        egui::vec2(search_w, 32.0),
    );
    let address = Rect::from_min_max(
        Pos2::new(buttons.right() + 12.0, search.top()),
        Pos2::new(search.left() - 8.0, search.bottom()),
    );
    ui.painter().rect_filled(address, 4.0, p.field);
    if app.address_edit.is_some() {
        address_editor(app, ui, address);
    } else {
        breadcrumbs(app, ui, address);
    }
    search_box(app, ui, search);
}

fn address_editor(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let p = pal(ui);
    let Some(mut text) = app.address_edit.take() else {
        return;
    };
    let id = widgets::id("address");
    let out = ui
        .scope_builder(
            UiBuilder::new().max_rect(rect.shrink2(egui::vec2(8.0, 6.0))),
            |ui| {
                egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_width(f32::INFINITY)
                    .show(ui)
            },
        )
        .inner;
    ui.painter().hline(
        rect.x_range().shrink(2.0),
        rect.bottom() - 1.0,
        Stroke::new(2.0, p.accent),
    );
    if app.focus_address {
        app.focus_address = false;
        out.response.request_focus();
        let mut state = out.state;
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            )));
        state.store(ui.ctx(), id);
        app.address_edit = Some(text);
        return;
    }
    if out.response.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            app.submit_address(&text);
        }
        return;
    }
    app.address_edit = Some(text);
}

/// Sub-folders shown by a breadcrumb chevron.
fn crumb_children(app: &App, location: &Location) -> Vec<(String, Location)> {
    match location {
        Location::ThisPc => app
            .drives
            .iter()
            .map(|d| {
                (
                    d.name.clone(),
                    Location::Folder(PathBuf::from(&d.mount_point)),
                )
            })
            .collect(),
        Location::Folder(dir) => super::sidebar::subfolders(dir, app.show_hidden())
            .into_iter()
            .take(200)
            .map(|p| (crate::models::dir_display_title(&p), Location::Folder(p)))
            .collect(),
        _ => Vec::new(),
    }
}

fn drive_label(app: &App, path: &Path) -> Option<String> {
    app.drives
        .iter()
        .find(|d| Path::new(&d.mount_point) == path)
        .map(|d| d.name.clone())
}

fn breadcrumbs(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let p = pal(ui);
    let location = app.tab().location.clone();

    let background = ui.interact(rect, widgets::id("address-bg"), CLICK);

    // (label, target) from the root to the current folder.
    let mut crumbs: Vec<(String, Location)> = Vec::new();
    match &location {
        Location::Folder(dir) => {
            crumbs.push(("This PC".into(), Location::ThisPc));
            let mut parts: Vec<&Path> = dir
                .ancestors()
                .filter(|a| !a.as_os_str().is_empty())
                .collect();
            parts.reverse();
            for part in parts {
                let label = drive_label(app, part)
                    .unwrap_or_else(|| crate::models::dir_display_title(part));
                crumbs.push((label, Location::Folder(part.to_path_buf())));
            }
        }
        other => crumbs.push((other.title(), other.clone())),
    }

    let icon = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    location_icon(app, ui, icon, &location);

    let widths: Vec<f32> = crumbs
        .iter()
        .map(|(label, _)| {
            ui.painter()
                .layout_no_wrap(label.clone(), style::font(12.0), p.text)
                .size()
                .x
                + 16.0
                + 22.0
        })
        .collect();
    // Drop leading crumbs behind an overflow button until the rest fit.
    let room = rect.width() - 36.0 - 30.0;
    let mut first = 0;
    while first + 1 < crumbs.len() && widths[first..].iter().sum::<f32>() > room {
        first += 1;
    }

    let mut x = rect.left() + 34.0;
    if first > 0 {
        let more = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), egui::vec2(28.0, 26.0));
        x = more.right();
        let resp = ui.interact(more, widgets::id("crumb-more"), CLICK);
        hover_fill(ui, more, &resp);
        glyph_at(ui, more.center(), glyph::MORE, 12.0, p.text);
        egui::Popup::menu(&resp).show(|ui| {
            for (label, target) in crumbs[..first].iter().rev() {
                if menu_row(ui, glyph::FOLDER, label, "", false, true) {
                    app.cmds.push(Cmd::Go(target.clone()));
                }
            }
        });
    }

    for (i, (label, target)) in crumbs.iter().enumerate().skip(first) {
        let w = (widths[i] - 22.0).min((rect.right() - x - 30.0).max(20.0));
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), egui::vec2(w, 26.0));
        let resp = ui.interact(r, widgets::id("crumb").with(i), CLICK);
        hover_fill(ui, r, &resp);
        text_line(
            ui,
            r.left() + 8.0,
            r.center().y,
            label,
            12.0,
            p.text,
            w - 16.0,
        );
        if let Some(dir) = target.path() {
            drop_target(app, ui, r, dir);
        }
        if resp.clicked() {
            app.cmds.push(Cmd::Go(target.clone()));
        }
        x = r.right();

        let chev = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), egui::vec2(22.0, 26.0));
        if chev.right() > rect.right() {
            break;
        }
        let resp = ui.interact(chev, widgets::id("chev").with(i), CLICK);
        hover_fill(ui, chev, &resp);
        glyph_at(ui, chev.center(), glyph::CHEVRON_RIGHT, 9.0, p.dim);
        x = chev.right();
        egui::Popup::menu(&resp).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| {
                    ui.set_min_width(220.0);
                    let children = crumb_children(app, target);
                    if children.is_empty() {
                        ui.label("No folders");
                    }
                    for (name, child) in children {
                        if menu_row(ui, glyph::FOLDER, &name, "", false, true) {
                            app.cmds.push(Cmd::Go(child));
                        }
                    }
                });
        });
    }

    if background.clicked() {
        app.cmds.push(Cmd::FocusAddress);
    }
}

fn search_box(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let p = pal(ui);
    ui.painter().rect_filled(rect, 4.0, p.field);
    let id = widgets::id("search");
    let title = app.tab().location.title();
    let mut text = app.tab().search_text.clone();
    let inner = Rect::from_min_max(
        rect.min + egui::vec2(10.0, 6.0),
        rect.max - egui::vec2(32.0, 6.0),
    );
    let resp = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            egui::TextEdit::singleline(&mut text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .hint_text(egui::RichText::new(format!("Search {title}")).color(p.dim))
                .desired_width(inner.width())
                .show(ui)
                .response
        })
        .inner;
    if app.focus_search {
        app.focus_search = false;
        resp.request_focus();
    }
    let mut changed = resp.changed();
    let icon = Rect::from_center_size(
        Pos2::new(rect.right() - 17.0, rect.center().y),
        egui::vec2(24.0, 24.0),
    );
    if text.is_empty() {
        glyph_at(ui, icon.center(), glyph::SEARCH, 12.0, p.dim);
    } else {
        let c = ui.interact(icon, widgets::id("search-clear"), CLICK);
        hover_fill(ui, icon, &c);
        glyph_at(ui, icon.center(), glyph::CLOSE, 9.0, p.text);
        if c.clicked() {
            text.clear();
            changed = true;
        }
    }
    if resp.has_focus() {
        ui.painter().hline(
            rect.x_range().shrink(2.0),
            rect.bottom() - 1.0,
            Stroke::new(2.0, p.accent),
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            text.clear();
            changed = true;
        }
    }
    if changed {
        let tab = app.tab_mut();
        // Searching only makes sense over files; jump to This PC from others.
        tab.search_text = text;
        tab.clear_selection();
        if tab.search_text.is_empty() {
            tab.search_hits.clear();
        } else {
            app.run_search();
        }
    }
}

// ---------------------------------------------------------------------------
// Command bar
// ---------------------------------------------------------------------------

fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 32.0), Sense::HOVER);
    ui.painter().vline(
        rect.center().x,
        rect.top() + 6.0..=rect.bottom() - 6.0,
        Stroke::new(1.0, pal(ui).line),
    );
}

pub fn view_menu_items(app: &mut App, ui: &mut egui::Ui) {
    let current = app.tab().view_mode;
    for (i, v) in ViewMode::ALL.into_iter().enumerate() {
        let shortcut = format!("Ctrl+Shift+{}", i + 1);
        if menu_row(ui, "", v.label(), &shortcut, current == v, true) {
            app.cmds.push(Cmd::SetView(v));
        }
    }
}

pub fn sort_menu_items(app: &mut App, ui: &mut egui::Ui) {
    let tab = app.tab();
    let (col, dir) = (tab.sort_col, tab.sort_dir);
    for (c, label) in [
        (SortColumn::Name, "Name"),
        (SortColumn::Modified, "Date modified"),
        (SortColumn::Kind, "Type"),
        (SortColumn::Size, "Size"),
    ] {
        if menu_row(ui, "", label, "", col == c, true) && col != c {
            app.cmds.push(Cmd::SortBy(c));
        }
    }
    menu_separator(ui);
    if menu_row(ui, "", "Ascending", "", dir == SortDir::Asc, true) {
        app.cmds.push(Cmd::SetSortDir(SortDir::Asc));
    }
    if menu_row(ui, "", "Descending", "", dir == SortDir::Desc, true) {
        app.cmds.push(Cmd::SetSortDir(SortDir::Desc));
    }
}

pub fn group_menu_items(app: &mut App, ui: &mut egui::Ui) {
    use crate::models::GroupBy;
    let current = app.tab().group_by;
    for (g, label) in [
        (GroupBy::None, "(None)"),
        (GroupBy::Name, "Name"),
        (GroupBy::Modified, "Date modified"),
        (GroupBy::Kind, "Type"),
        (GroupBy::Size, "Size"),
    ] {
        if menu_row(ui, "", label, "", current == g, true) {
            app.cmds.push(Cmd::SetGroup(g));
        }
    }
}

pub fn new_menu_items(app: &mut App, ui: &mut egui::Ui) {
    if menu_row(ui, glyph::FOLDER, "Folder", "Ctrl+Shift+N", false, true) {
        app.cmds.push(Cmd::NewFolder);
    }
    menu_separator(ui);
    for (stem, ext, label) in [
        ("New Text Document", ".txt", "Text Document"),
        ("New Markdown Document", ".md", "Markdown Document"),
    ] {
        if menu_row(ui, glyph::DOCUMENT, label, "", false, true) {
            app.cmds.push(Cmd::NewFile(stem, ext));
        }
    }
}

pub fn command_bar(app: &mut App, ui: &mut egui::Ui) {
    let in_folder = app.current_dir().is_some();
    let selection = if in_folder {
        app.selection()
    } else {
        Vec::new()
    };
    let has = !selection.is_empty();
    let can_paste = in_folder && crate::shell::clipboard_has_files();

    // Labels go first when the window is narrow, as in Explorer.
    let narrow = ui.available_width() < 760.0;
    let label = |text: &'static str| if narrow { "" } else { text };

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = if narrow { 0.0 } else { 2.0 };
        ui.add_space(8.0);

        let new = command_button(ui, glyph::NEW, label("New"), "", in_folder, true);
        if in_folder {
            egui::Popup::menu(&new).show(|ui| new_menu_items(app, ui));
        }
        divider(ui);
        if command_button(ui, glyph::CUT, "", "Cut (Ctrl+X)", has, false).clicked() {
            app.cmds.push(Cmd::Cut);
        }
        if command_button(ui, glyph::COPY, "", "Copy (Ctrl+C)", has, false).clicked() {
            app.cmds.push(Cmd::Copy);
        }
        if command_button(ui, glyph::PASTE, "", "Paste (Ctrl+V)", can_paste, false).clicked() {
            app.cmds.push(Cmd::Paste(None));
        }
        if command_button(ui, glyph::RENAME, "", "Rename (F2)", has, false).clicked() {
            app.cmds.push(Cmd::Rename);
        }
        let one_file = selection.len() == 1 && !selection[0].is_dir();
        if command_button(ui, glyph::SHARE, "", "Share", one_file, false).clicked() {
            app.cmds.push(Cmd::OpenWith(selection[0].clone()));
        }
        if command_button(ui, glyph::DELETE, "", "Delete (Del)", has, false).clicked() {
            app.cmds.push(Cmd::Delete(false));
        }
        divider(ui);

        let sort = command_button(ui, glyph::SORT, label("Sort"), "", in_folder, true);
        if in_folder {
            egui::Popup::menu(&sort).show(|ui| {
                sort_menu_items(app, ui);
                menu_separator(ui);
                submenu(ui, glyph::TILES, "Group by", |ui| group_menu_items(app, ui));
            });
        }
        let view = command_button(ui, glyph::VIEW, label("View"), "", in_folder, true);
        if in_folder {
            egui::Popup::menu(&view).show(|ui| {
                view_menu_items(app, ui);
                menu_separator(ui);
                if menu_row(ui, "", "Compact view", "", app.compact(), true) {
                    app.cmds.push(Cmd::ToggleCompact);
                }
                submenu(ui, glyph::VIEW, "Show", |ui| {
                    let toggles = [
                        ("Navigation pane", app.settings.nav_pane, Cmd::ToggleNavPane),
                        (
                            "Details pane",
                            app.settings.details_pane,
                            Cmd::ToggleDetailsPane,
                        ),
                        (
                            "Preview pane",
                            app.settings.preview_pane,
                            Cmd::TogglePreviewPane,
                        ),
                        ("Item check boxes", app.checkboxes(), Cmd::ToggleCheckboxes),
                        (
                            "File name extensions",
                            app.show_extensions(),
                            Cmd::ToggleExtensions,
                        ),
                        ("Hidden items", app.show_hidden(), Cmd::ToggleHidden),
                    ];
                    for (label, on, cmd) in toggles {
                        if menu_row(ui, "", label, "", on, true) {
                            app.cmds.push(cmd);
                        }
                    }
                });
            });
        }
        divider(ui);

        if app.current_dir().is_some_and(|d| {
            selection.len() == 1
                && crate::explorer::is_archive_ext(
                    d.join(&selection[0])
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or(""),
                )
        }) && command_button(ui, glyph::ZIP, "Extract all", "", true, false).clicked()
        {
            app.cmds.push(Cmd::ExtractHere(selection[0].clone(), true));
        }

        let more = command_button(ui, glyph::MORE, "", "See more", true, false);
        egui::Popup::menu(&more).show(|ui| {
            if menu_row(
                ui,
                glyph::UNDO,
                app.undo_label().unwrap_or("Undo"),
                "Ctrl+Z",
                false,
                app.undo_label().is_some(),
            ) {
                app.cmds.push(Cmd::Undo);
            }
            menu_separator(ui);
            if menu_row(ui, "", "Select all", "Ctrl+A", false, in_folder) {
                app.cmds.push(Cmd::SelectAll);
            }
            if menu_row(ui, "", "Select none", "", false, has) {
                app.cmds.push(Cmd::SelectNone);
            }
            if menu_row(ui, "", "Invert selection", "", false, in_folder) {
                app.cmds.push(Cmd::InvertSelection);
            }
            menu_separator(ui);
            if menu_row(ui, glyph::LINK, "Copy as path", "Ctrl+Shift+C", false, has) {
                app.cmds.push(Cmd::CopyAsPath(selection.clone()));
            }
            if menu_row(
                ui,
                glyph::INFO,
                "Properties",
                "Alt+Enter",
                false,
                has || in_folder,
            ) {
                let target = if has {
                    selection.clone()
                } else {
                    app.current_dir()
                        .map(Path::to_path_buf)
                        .into_iter()
                        .collect()
                };
                app.cmds.push(Cmd::Properties(target));
            }
            menu_separator(ui);
            if menu_row(
                ui,
                glyph::OPEN,
                "Use for Win+E",
                "",
                app.is_default,
                cfg!(windows),
            ) {
                app.cmds.push(Cmd::SetDefaultExplorer(!app.is_default));
            }
            if menu_row(
                ui,
                glyph::SEARCH,
                "X keeps it in the tray",
                "Alt+Space",
                app.search_hotkey,
                cfg!(windows),
            ) {
                app.cmds.push(Cmd::SetSearchHotkey(!app.search_hotkey));
            }
            if menu_row(ui, glyph::SEARCH, "Quick search", "Alt+Space", false, true) {
                app.cmds.push(Cmd::Launcher);
            }
            if menu_row(ui, glyph::SETTINGS, "Options", "", false, true) {
                app.cmds.push(Cmd::Go(Location::Tool(Tool::Settings)));
            }
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            let on = app.settings.details_pane;
            let resp = command_button(
                ui,
                glyph::PANE,
                label("Details"),
                "Details pane (Alt+Shift+P)",
                true,
                false,
            );
            if on {
                ui.painter().rect_stroke(
                    resp.rect,
                    4.0,
                    Stroke::new(1.0, pal(ui).line),
                    StrokeKind::Inside,
                );
                ui.painter().rect_filled(resp.rect, 4.0, pal(ui).hover);
            }
            if resp.clicked() {
                app.cmds.push(Cmd::ToggleDetailsPane);
            }
        });
    });
}
