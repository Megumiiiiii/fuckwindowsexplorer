//! Options, as a column of plain switches.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind};

use super::*;
use crate::purge::history;

/// A labelled toggle switch. Returns true when flipped.
fn switch(ui: &mut egui::Ui, title: &str, detail: &str, on: bool) -> bool {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), CLICK);
    let width = rect.width() - 70.0;
    text_line(
        ui,
        rect.left() + 4.0,
        rect.top() + 17.0,
        title,
        13.0,
        p.text,
        width,
    );
    text_line(
        ui,
        rect.left() + 4.0,
        rect.top() + 36.0,
        detail,
        11.0,
        p.dim,
        width,
    );
    let track = Rect::from_center_size(
        Pos2::new(rect.right() - 26.0, rect.center().y),
        egui::vec2(40.0, 20.0),
    );
    let fill = if on { p.accent } else { Color32::TRANSPARENT };
    ui.painter().rect(
        track,
        10.0,
        fill,
        Stroke::new(1.0, p.dim),
        StrokeKind::Inside,
    );
    let knob = if on {
        track.right() - 10.0
    } else {
        track.left() + 10.0
    };
    let color = if on { p.on_accent } else { p.dim };
    ui.painter()
        .circle_filled(Pos2::new(knob, track.center().y), 6.0, color);
    resp.clicked()
}

fn number(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u64,
    range: std::ops::RangeInclusive<u64>,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(range)).changed()
    })
    .inner
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    header(ui, "Options", "Changes apply right away.");
    let mut changed = false;

    card(ui, |ui| {
        if switch(
            ui,
            "Keep in the tray when closed",
            "X closes the window, Alt+Space keeps working from the tray. Starts with Windows.",
            app.search_hotkey,
        ) {
            app.cmds.push(Cmd::SetSearchHotkey(!app.search_hotkey));
        }
        if switch(
            ui,
            "Replace Windows File Explorer",
            "Win+E, folders, drives and \"Show in folder\" open here. Switch off to restore.",
            app.is_default,
        ) {
            app.cmds.push(Cmd::SetDefaultExplorer(!app.is_default));
        }
        if switch(ui, "Show hidden items", "Ctrl+H", app.show_hidden()) {
            app.cmds.push(Cmd::ToggleHidden);
        }
        if switch(
            ui,
            "Skip caches of running apps",
            "Clean up leaves them alone.",
            app.settings.skip_running_apps,
        ) {
            app.settings.skip_running_apps = !app.settings.skip_running_apps;
            changed = true;
        }
    });

    card(ui, |ui| {
        ui.label(egui::RichText::new("Scan limits").font(style::semibold(13.0)));
        changed |= number(
            ui,
            "Large file minimum (MB)",
            &mut app.settings.large_file_min_mb,
            10..=10000,
        );
        changed |= number(
            ui,
            "Duplicate minimum (MB)",
            &mut app.settings.duplicate_min_mb,
            1..=1000,
        );
        changed |= number(
            ui,
            "Project is stale after (days)",
            &mut app.settings.dev_stale_days,
            0..=365,
        );
    });

    card(ui, |ui| {
        let p = pal(ui);
        ui.label(egui::RichText::new("Never touch").font(style::semibold(13.0)));
        ui.label(egui::RichText::new("The disk tools and delete leave these alone.").color(p.dim));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.never_touch_input)
                    .hint_text("C:\\Important")
                    .desired_width(300.0),
            );
            let typed = app.never_touch_input.trim().to_string();
            if button(ui, "Add", false, !typed.is_empty()) {
                app.settings.never_touch.push(typed);
                app.never_touch_input.clear();
                changed = true;
            }
            if button(ui, "Choose folder...", false, true) {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    app.settings
                        .never_touch
                        .push(dir.to_string_lossy().into_owned());
                    changed = true;
                }
            }
        });
        let mut remove = None;
        for (i, path) in app.settings.never_touch.iter().enumerate() {
            ui.horizontal(|ui| {
                if button(ui, "Remove", false, true) {
                    remove = Some(i);
                }
                ui.label(path);
            });
        }
        if let Some(i) = remove {
            app.settings.never_touch.remove(i);
            changed = true;
        }
    });

    card(ui, |ui| {
        let count = app.index.read().map(|i| i.entries.len()).unwrap_or(0);
        ui.label(egui::RichText::new("Search index").font(style::semibold(13.0)));
        ui.label(format!("{count} files and folders"));
        if app.indexing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Indexing...");
            });
        } else if button(ui, "Rebuild", false, true) {
            app.start_reindex();
        }
    });
    if changed {
        if let Err(e) = history::save_settings(&app.settings) {
            app.set_toast(e, true);
        }
    }
}
