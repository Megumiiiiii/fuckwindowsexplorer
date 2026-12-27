//! Right-click menu in the Windows 11 style.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Pos2, Rect};

use super::chrome::{group_menu_items, new_menu_items, sort_menu_items, view_menu_items};
use super::style::{self, glyph, pal};
use super::widgets::{self, *};
use crate::app::{App, Cmd};
use crate::explorer;
use crate::models::Location;
use crate::shell::{self, SendTarget};
use crate::thumbnails::is_image_ext;

/// The Cut / Copy / … strip at the top of an item menu.
fn icon_strip(app: &mut App, ui: &mut egui::Ui, buttons: &[(&str, &str, bool, Cmd)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (g, label, enabled, cmd) in buttons {
            let p = pal(ui);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(52.0, 46.0), CLICK);
            let color = if *enabled { p.text } else { p.disabled };
            if *enabled {
                hover_fill(ui, rect, &resp);
            }
            glyph_at(
                ui,
                Pos2::new(rect.center().x, rect.top() + 16.0),
                g,
                16.0,
                color,
            );
            ui.painter().text(
                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                egui::Align2::CENTER_CENTER,
                label,
                style::font(11.0),
                color,
            );
            if *enabled && resp.clicked() {
                app.cmds.push(cmd.clone());
                ui.close();
            }
        }
    });
    menu_separator(ui);
}

fn entry(app: &mut App, ui: &mut egui::Ui, g: &str, label: &str, key: &str, cmd: Cmd) {
    if menu_row(ui, g, label, key, false, true) {
        app.cmds.push(cmd);
    }
}

fn shorten(name: &str, max: usize) -> String {
    match name.chars().count() > max {
        true => name.chars().take(max - 1).chain(['\u{2026}']).collect(),
        false => name.to_string(),
    }
}

/// "Send to Icyteru", Telegram and friends, without "Show more options".
fn send_items(app: &mut App, ui: &mut egui::Ui, selection: &[PathBuf]) {
    let targets = app
        .send_targets
        .get_or_insert_with(shell::send_targets)
        .clone();
    let has_dir = selection.iter().any(|p| p.is_dir());
    let has_file = selection.iter().any(|p| p.is_file());
    let fits = |t: &SendTarget| (!has_dir || t.folders) && (!has_file || t.files);
    for t in targets.iter().filter(|t| t.pinned && fits(t)) {
        let cmd = Cmd::SendTo(t.clone(), selection.to_vec());
        entry(app, ui, glyph::SHARE, &t.label, "", cmd);
    }
    let others: Vec<&SendTarget> = targets.iter().filter(|t| !t.pinned && fits(t)).collect();
    if !others.is_empty() {
        submenu(ui, glyph::SHARE, "Send to", |ui| {
            for t in others {
                let cmd = Cmd::SendTo(t.clone(), selection.to_vec());
                entry(app, ui, "", &t.label, "", cmd);
            }
        });
    }
}

fn item_menu(app: &mut App, ui: &mut egui::Ui, path: &Path) {
    let in_folder = app.current_dir().is_some();
    let mut selection: Vec<PathBuf> = app.selection();
    if !selection.iter().any(|p| p == path) {
        selection = vec![path.to_path_buf()];
    }
    let single = selection.len() == 1;
    let is_dir = path.is_dir();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let has_clip = crate::shell::clipboard_has_files();

    let mut strip = vec![
        (glyph::CUT, "Cut", true, Cmd::Cut),
        (glyph::COPY, "Copy", true, Cmd::Copy),
    ];
    if is_dir && has_clip {
        strip.push((
            glyph::PASTE,
            "Paste",
            true,
            Cmd::Paste(Some(path.to_path_buf())),
        ));
    }
    if in_folder {
        strip.push((glyph::RENAME, "Rename", true, Cmd::Rename));
    }
    if !is_dir {
        strip.push((
            glyph::SHARE,
            "Share",
            single,
            Cmd::OpenWith(path.to_path_buf()),
        ));
    }
    if in_folder {
        strip.push((glyph::DELETE, "Delete", true, Cmd::Delete(false)));
    }
    icon_strip(app, ui, &strip);

    entry(app, ui, glyph::OPEN, "Open", "Enter", Cmd::OpenSelection);
    if is_dir && single {
        let location = Location::Folder(path.to_path_buf());
        entry(
            app,
            ui,
            glyph::NEW_TAB,
            "Open in new tab",
            "",
            Cmd::NewTab(location),
        );
        entry(
            app,
            ui,
            glyph::NEW_WINDOW,
            "Open in new window",
            "",
            Cmd::NewWindow(Some(path.to_path_buf())),
        );
        let (g, label) = if app.is_pinned(path) {
            (glyph::UNPIN, "Unpin from Quick access")
        } else {
            (glyph::PIN, "Pin to Quick access")
        };
        entry(app, ui, g, label, "", Cmd::PinToggle(path.to_path_buf()));
    } else if single {
        entry(
            app,
            ui,
            glyph::OPEN_WITH,
            "Open with",
            "",
            Cmd::OpenWith(path.to_path_buf()),
        );
        if app.tab().searching() || !in_folder {
            entry(
                app,
                ui,
                glyph::FOLDER,
                "Open file location",
                "",
                Cmd::OpenFileLocation(path.to_path_buf()),
            );
        }
        if is_image_ext(&ext) {
            entry(
                app,
                ui,
                glyph::PICTURE,
                "Set as desktop background",
                "",
                Cmd::SetWallpaper(path.to_path_buf()),
            );
        }
        if explorer::is_archive_ext(&ext) {
            let folder = explorer::archive_stem(path);
            entry(
                app,
                ui,
                glyph::ZIP,
                &format!("Extract to \"{}\\\"", shorten(&folder, 22)),
                "",
                Cmd::ExtractHere(path.to_path_buf(), true),
            );
            entry(
                app,
                ui,
                "",
                "Extract here",
                "",
                Cmd::ExtractHere(path.to_path_buf(), false),
            );
        }
    }
    send_items(app, ui, &selection);
    entry(
        app,
        ui,
        glyph::ZIP,
        "Compress to ZIP file",
        "",
        Cmd::Compress(selection.clone()),
    );
    entry(
        app,
        ui,
        glyph::LINK,
        "Copy as path",
        "Ctrl+Shift+C",
        Cmd::CopyAsPath(selection.clone()),
    );
    entry(
        app,
        ui,
        glyph::INFO,
        "Properties",
        "Alt+Enter",
        Cmd::Properties(selection.clone()),
    );
    menu_separator(ui);
    if is_dir && single {
        entry(
            app,
            ui,
            glyph::TERMINAL,
            "Open in Terminal",
            "",
            Cmd::OpenTerminal(path.to_path_buf()),
        );
    }
    if cfg!(windows) {
        entry(
            app,
            ui,
            glyph::MORE,
            "Show more options",
            "Shift+F10",
            Cmd::MoreOptions(selection),
        );
    }
}

fn background_menu(app: &mut App, ui: &mut egui::Ui) {
    submenu(ui, glyph::VIEW, "View", |ui| view_menu_items(app, ui));
    submenu(ui, glyph::SORT, "Sort by", |ui| sort_menu_items(app, ui));
    submenu(ui, glyph::TILES, "Group by", |ui| group_menu_items(app, ui));
    entry(app, ui, glyph::REFRESH, "Refresh", "F5", Cmd::Refresh);
    menu_separator(ui);
    if crate::shell::clipboard_has_files() {
        entry(app, ui, glyph::PASTE, "Paste", "Ctrl+V", Cmd::Paste(None));
    }
    if let Some(label) = app.undo_label() {
        entry(app, ui, glyph::UNDO, label, "Ctrl+Z", Cmd::Undo);
    }
    submenu(ui, glyph::NEW, "New", |ui| new_menu_items(app, ui));
    menu_separator(ui);
    if let Some(dir) = app.current_dir().map(Path::to_path_buf) {
        entry(
            app,
            ui,
            glyph::TERMINAL,
            "Open in Terminal",
            "",
            Cmd::OpenTerminal(dir.clone()),
        );
        entry(
            app,
            ui,
            glyph::INFO,
            "Properties",
            "Alt+Enter",
            Cmd::Properties(vec![dir.clone()]),
        );
        if cfg!(windows) {
            entry(
                app,
                ui,
                glyph::MORE,
                "Show more options",
                "",
                Cmd::MoreOptions(vec![dir]),
            );
        }
    }
}

pub fn context_menu(app: &mut App, ctx: &egui::Context) {
    let Some(menu) = app.context_menu.take() else {
        // Re-read next time, so newly installed targets show up.
        app.send_targets = None;
        return;
    };
    let id = widgets::id("context");
    // Keep the whole menu on screen.
    let screen: Rect = ctx.content_rect();
    let height = ctx.data_mut(|d| d.get_temp::<f32>(id)).unwrap_or(420.0);
    let pos = Pos2::new(
        menu.pos.x.min(screen.right() - 300.0).max(screen.left()),
        menu.pos
            .y
            .min(screen.bottom() - height - 8.0)
            .max(screen.top()),
    );
    let dark = ctx.global_style().visuals.dark_mode;
    let mut open = true;
    let shown = egui::Popup::new(
        id,
        ctx.clone(),
        egui::PopupAnchor::Position(pos),
        egui::LayerId::new(egui::Order::Foreground, id),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .style(egui::containers::menu::menu_style)
    .frame(widgets::menu_frame(dark))
    .width(280.0)
    .open_bool(&mut open)
    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
    .show(|ui| {
        ui.set_width(280.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        match &menu.item {
            Some(path) => item_menu(app, ui, path),
            None => background_menu(app, ui),
        }
    });
    if let Some(r) = &shown {
        ctx.data_mut(|d| d.insert_temp(id, r.response.rect.height()));
    }
    // A right click elsewhere may already have asked for a new menu.
    if open && app.context_menu.is_none() {
        app.context_menu = Some(menu);
    }
}
