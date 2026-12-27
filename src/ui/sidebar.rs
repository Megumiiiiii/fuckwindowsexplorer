//! Navigation pane: Home, Gallery, pinned folders, This PC tree.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Pos2, Rect, Sense, Stroke};

use super::style::{glyph, pal};
use super::widgets::{self, *};
use crate::app::{App, Cmd};
use crate::models::{dir_display_title, Location, Tool};

pub fn subfolders(dir: &Path, show_hidden: bool) -> Vec<PathBuf> {
    let Ok(mut list) = crate::explorer::read_directory(dir, show_hidden) else {
        return Vec::new();
    };
    list.retain(|e| e.is_dir);
    list.sort_by(|a, b| crate::shell::natural_cmp(&a.name, &b.name));
    list.into_iter().map(|e| e.path).collect()
}

struct Entry<'a> {
    label: &'a str,
    location: Location,
    depth: usize,
    /// Glyph to draw instead of the folder/drive icon.
    glyph: Option<&'static str>,
    expandable: Option<PathBuf>,
    pinned: bool,
}

/// The key under which "This PC" remembers whether it is expanded.
fn this_pc_key() -> PathBuf {
    PathBuf::from("::this-pc")
}

fn row(app: &mut App, ui: &mut egui::Ui, e: Entry, pane_hovered: bool) {
    let p = pal(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), CLICK);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let body = rect.shrink2(egui::vec2(4.0, 1.0));
    let active = app.tab().location == e.location;
    if active {
        // Explorer marks the current place with a soft fill only.
        fill(ui, body, p.hover);
        fill(ui, body, p.hover);
    } else {
        hover_fill(ui, body, &resp);
    }

    let indent = rect.left() + 8.0 + e.depth as f32 * 14.0;
    let chevron = Rect::from_center_size(
        Pos2::new(indent + 8.0, rect.center().y),
        egui::vec2(18.0, 24.0),
    );
    if let Some(key) = &e.expandable {
        let open = app.tree_open.contains(key);
        let c = ui.interact(chevron, widgets::id("tree").with(key), CLICK);
        if pane_hovered || open {
            let g = if open {
                glyph::CHEVRON_DOWN
            } else {
                glyph::CHEVRON_RIGHT
            };
            glyph_at(ui, chevron.center(), g, 8.0, p.dim);
        }
        if c.clicked() {
            if open {
                app.tree_open.remove(key);
            } else {
                app.tree_open.insert(key.clone());
                app.tree_children.remove(key);
            }
        }
    }

    let icon = Rect::from_center_size(
        Pos2::new(indent + 28.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    match (e.glyph, e.location.path()) {
        (Some(g), _) => glyph_at(ui, icon.center(), g, 15.0, p.accent),
        (None, Some(path)) => file_icon(app, ui, icon, path, "", true, false),
        (None, None) => {}
    }
    let text_right = if e.pinned { 28.0 } else { 8.0 };
    text_line(
        ui,
        indent + 42.0,
        rect.center().y,
        e.label,
        12.0,
        p.text,
        rect.right() - indent - 42.0 - text_right,
    );
    if e.pinned {
        glyph_at(
            ui,
            Pos2::new(rect.right() - 16.0, rect.center().y),
            glyph::PINNED,
            10.0,
            p.dim,
        );
    }

    if let Some(path) = e.location.path() {
        drop_target(app, ui, rect, path);
    }
    let on_chevron = e.expandable.is_some()
        && resp
            .interact_pointer_pos()
            .is_some_and(|pos| chevron.contains(pos));
    if resp.clicked() && !on_chevron {
        app.cmds.push(Cmd::Go(e.location.clone()));
    }
    if resp.middle_clicked() {
        app.cmds.push(Cmd::NewTab(e.location.clone()));
    }
    resp.context_menu(|ui| {
        if menu_row(ui, glyph::NEW_TAB, "Open in new tab", "", false, true) {
            app.cmds.push(Cmd::NewTab(e.location.clone()));
        }
        if let Some(path) = e.location.path() {
            if menu_row(ui, glyph::NEW_WINDOW, "Open in new window", "", false, true) {
                app.cmds.push(Cmd::NewWindow(Some(path.to_path_buf())));
            }
            let (g, label) = if app.is_pinned(path) {
                (glyph::UNPIN, "Unpin from Quick access")
            } else {
                (glyph::PIN, "Pin to Quick access")
            };
            if menu_row(ui, g, label, "", false, true) {
                app.cmds.push(Cmd::PinToggle(path.to_path_buf()));
            }
            if menu_row(ui, glyph::INFO, "Properties", "", false, true) {
                app.cmds.push(Cmd::Properties(vec![path.to_path_buf()]));
            }
        }
    });
}

fn tree(app: &mut App, ui: &mut egui::Ui, dir: &Path, depth: usize, hovered: bool) {
    if !app.tree_children.contains_key(dir) {
        let children = subfolders(dir, app.show_hidden());
        app.tree_children.insert(dir.to_path_buf(), children);
    }
    let children = app.tree_children[dir].clone();
    for child in children {
        let label = dir_display_title(&child);
        row(
            app,
            ui,
            Entry {
                label: &label,
                location: Location::Folder(child.clone()),
                depth,
                glyph: None,
                expandable: Some(child.clone()),
                pinned: false,
            },
            hovered,
        );
        if app.tree_open.contains(&child) {
            tree(app, ui, &child, depth + 1, hovered);
        }
    }
}

fn section_break(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 13.0), Sense::HOVER);
    ui.painter().hline(
        rect.x_range().shrink(14.0),
        rect.center().y,
        Stroke::new(1.0, pal(ui).line),
    );
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let hovered = ui.rect_contains_pointer(ui.max_rect());
    egui::ScrollArea::vertical()
        .id_salt("nav_pane")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(8.0);
            let fixed = |label, location, g| Entry {
                label,
                location,
                depth: 0,
                glyph: Some(g),
                expandable: None,
                pinned: false,
            };
            row(app, ui, fixed("Home", Location::Home, glyph::HOME), hovered);
            row(
                app,
                ui,
                fixed("Gallery", Location::Gallery, glyph::GALLERY),
                hovered,
            );
            if let Some(cloud) = std::env::var_os("OneDrive").map(PathBuf::from) {
                if cloud.is_dir() {
                    let label = dir_display_title(&cloud);
                    row(
                        app,
                        ui,
                        Entry {
                            label: &label,
                            location: Location::Folder(cloud.clone()),
                            depth: 0,
                            glyph: Some(glyph::CLOUD),
                            expandable: Some(cloud),
                            pinned: false,
                        },
                        hovered,
                    );
                }
            }
            section_break(ui);

            for path in app.quick_access() {
                let label = dir_display_title(&path);
                row(
                    app,
                    ui,
                    Entry {
                        label: &label,
                        location: Location::Folder(path),
                        depth: 0,
                        glyph: None,
                        expandable: None,
                        pinned: true,
                    },
                    hovered,
                );
            }
            section_break(ui);

            let key = this_pc_key();
            row(
                app,
                ui,
                Entry {
                    label: "This PC",
                    location: Location::ThisPc,
                    depth: 0,
                    glyph: Some(glyph::PC),
                    expandable: Some(key.clone()),
                    pinned: false,
                },
                hovered,
            );
            if app.tree_open.contains(&key) {
                for d in app.drives.clone() {
                    let path = PathBuf::from(&d.mount_point);
                    row(
                        app,
                        ui,
                        Entry {
                            label: &d.name,
                            location: Location::Folder(path.clone()),
                            depth: 1,
                            glyph: None,
                            expandable: Some(path.clone()),
                            pinned: false,
                        },
                        hovered,
                    );
                    if app.tree_open.contains(&path) {
                        tree(app, ui, &path, 2, hovered);
                    }
                }
            }
            // Browsing the network is left to Windows' own namespace.
            let width = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), CLICK);
            hover_fill(ui, rect.shrink2(egui::vec2(4.0, 1.0)), &resp);
            let p = pal(ui);
            glyph_at(
                ui,
                Pos2::new(rect.left() + 36.0, rect.center().y),
                glyph::NETWORK,
                15.0,
                p.accent,
            );
            text_line(
                ui,
                rect.left() + 50.0,
                rect.center().y,
                "Network",
                12.0,
                p.text,
                width - 56.0,
            );
            if resp.clicked() {
                if let Err(e) = std::process::Command::new("explorer")
                    .arg("shell:NetworkPlacesFolder")
                    .spawn()
                {
                    app.set_toast(e.to_string(), true);
                }
            }
            section_break(ui);
            for tool in Tool::ALL {
                let g = crate::ui::style::tool_glyph(tool);
                let entry = Entry {
                    label: tool.label(),
                    location: Location::Tool(tool),
                    depth: 0,
                    glyph: Some(g),
                    expandable: None,
                    pinned: false,
                };
                row(app, ui, entry, hovered);
            }
            ui.add_space(8.0);
        });
}
