//! Window layout.

use eframe::egui::{self, Align2, Frame, Margin, Panel, Pos2, Rect, Stroke};

pub mod chrome;
pub mod cleanup_view;
pub mod content;
pub mod duplicates_view;
pub mod history_view;
pub mod keys;
pub mod large_files_view;
pub mod launcher_view;
pub mod menus;
pub mod pages;
pub mod panes;
pub mod settings_view;
pub mod sidebar;
pub mod storage_map_view;
pub mod style;
pub mod widgets;

use crate::app::{App, Cmd};
use crate::models::{Location, Tool};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let p = style::pal(ui);
    app.drag.targets.clear();
    ui.spacing_mut().item_spacing.y = 0.0;

    let bare = |fill| Frame::new().fill(fill);
    Panel::top("tabs")
        .exact_size(42.0)
        .show_separator_line(false)
        .frame(bare(p.mica))
        .show(ui, |ui| chrome::tab_strip(app, ui));
    Panel::top("nav")
        .exact_size(48.0)
        .frame(bare(p.bar))
        .show(ui, |ui| chrome::nav_bar(app, ui));

    let location = app.tab().location.clone();
    if !matches!(location, Location::Tool(_)) {
        Panel::top("commands")
            .exact_size(46.0)
            .frame(bare(p.bar))
            .show(ui, |ui| chrome::command_bar(app, ui));
    }
    Panel::bottom("status")
        .exact_size(26.0)
        .show_separator_line(false)
        .frame(bare(p.content))
        .show(ui, |ui| panes::status_bar(app, ui));

    if app.settings.nav_pane {
        Panel::left("navpane")
            .resizable(true)
            .default_size(230.0)
            .size_range(150.0..=420.0)
            .frame(bare(p.content))
            .show(ui, |ui| sidebar::show(app, ui));
    }
    if matches!(
        location,
        Location::Folder(_) | Location::Home | Location::Gallery
    ) {
        if app.settings.details_pane {
            Panel::right("details")
                .resizable(true)
                .default_size(280.0)
                .size_range(220.0..=480.0)
                .frame(bare(p.content).inner_margin(Margin::same(16)))
                .show(ui, |ui| panes::details(app, ui));
        } else if app.settings.preview_pane {
            Panel::right("preview")
                .resizable(true)
                .default_size(360.0)
                .size_range(220.0..=800.0)
                .frame(bare(p.content).inner_margin(Margin::same(12)))
                .show(ui, |ui| panes::preview(app, ui));
        }
    }

    egui::CentralPanel::default()
        .frame(bare(p.content))
        .show(ui, |ui| {
            let searching = app.tab().searching();
            match app.tab().location.clone() {
                _ if searching => content::show(app, ui),
                Location::Folder(_) => content::show(app, ui),
                Location::ThisPc => pages::this_pc(app, ui),
                Location::Home => pages::home(app, ui),
                Location::Gallery => pages::gallery(app, ui),
                Location::Tool(tool) => {
                    Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        match tool {
                            Tool::CleanUp => cleanup_view::show_cleanup(app, ui),
                            Tool::Duplicates => duplicates_view::show_duplicates(app, ui),
                            Tool::LargeFiles => large_files_view::show_large_files(app, ui),
                            Tool::StorageMap => storage_map_view::show_storage_map(app, ui),
                            Tool::History => history_view::show_history(app, ui),
                            Tool::Settings => settings_view::show_settings(app, ui),
                        }
                    });
                }
            }
        });

    menus::context_menu(app, &ctx);
    launcher_overlay(app, &ctx);
    finish_drag(app, &ctx);
}

/// The search box floating over an Explorer window.
fn launcher_overlay(app: &mut App, ctx: &egui::Context) {
    if !app.launcher_open {
        return;
    }
    let dark = ctx.global_style().visuals.dark_mode;
    let event = egui::Window::new("launcher_overlay")
        .title_bar(false)
        .resizable(false)
        .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 90.0))
        .frame(widgets::menu_frame(dark).inner_margin(Margin::ZERO))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let index = app.index.read().ok();
            app.launcher.ui(ui, &mut app.thumbnails, index.as_deref())
        })
        .and_then(|r| r.inner.flatten());
    match event {
        Some(launcher_view::Event::Close) => app.launcher_open = false,
        Some(launcher_view::Event::Run(outcome)) => {
            app.launcher_open = false;
            app.launch(outcome);
        }
        None => {}
    }
}

/// Draw the drag ghost, and drop on release.
fn finish_drag(app: &mut App, ctx: &egui::Context) {
    if app.drag.paths.is_empty() {
        return;
    }
    let (down, pos, ctrl, shift, escape) = ctx.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
            i.modifiers.command,
            i.modifiers.shift,
            i.key_pressed(egui::Key::Escape),
        )
    });
    if escape {
        app.drag.paths.clear();
        return;
    }
    let Some(pos) = pos else { return };
    // The smallest area under the pointer is the most specific target.
    let target = app
        .drag
        .targets
        .iter()
        .filter(|(r, _)| r.contains(pos))
        .min_by(|a, b| a.0.area().total_cmp(&b.0.area()))
        .map(|(_, p)| p.clone());
    // Same drive moves, another drive copies; Ctrl and Shift override.
    let moving = target.as_ref().is_some_and(|t| {
        let same_drive = app.drag.paths[0].components().next() == t.components().next();
        shift || (!ctrl && same_drive)
    });
    // Dropping a file back where it came from does nothing.
    let target =
        target.filter(|t| !(moving && app.drag.paths.iter().all(|p| p.parent() == Some(t))));

    if down {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            widgets::id("drag"),
        ));
        let count = app.drag.paths.len();
        let text = match &target {
            Some(t) => format!(
                "{} to {}",
                if moving { "Move" } else { "Copy" },
                crate::models::dir_display_title(t)
            ),
            None => format!("{count} item{}", if count == 1 { "" } else { "s" }),
        };
        let visuals = ctx.global_style().visuals.clone();
        let color = visuals.override_text_color.unwrap_or(egui::Color32::GRAY);
        let galley = painter.layout_no_wrap(text, style::font(12.0), color);
        let rect = Rect::from_min_size(
            pos + egui::vec2(14.0, 14.0),
            galley.size() + egui::vec2(16.0, 10.0),
        );
        painter.rect(
            rect,
            4.0,
            visuals.window_fill,
            Stroke::new(1.0, visuals.selection.stroke.color),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
            galley,
            color,
        );
        ctx.request_repaint();
    } else {
        let paths = std::mem::take(&mut app.drag.paths);
        if let Some(target) = target {
            app.cmds.push(Cmd::Transfer(paths, target, moving));
        }
    }
}
