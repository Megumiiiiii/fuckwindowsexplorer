use eframe::egui::{self, RichText};

use crate::app::{App, Cmd};
use crate::purge::history;
use crate::theme::TEXT_MUTED;

pub fn show_settings(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Settings");
    ui.separator();

    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("Default file manager").strong());
        let mut default = app.is_default;
        if ui
            .checkbox(&mut default, "Replace Windows File Explorer (Win+E, folders, drives)")
            .changed()
        {
            app.cmds.push(Cmd::SetDefaultExplorer(default));
        }
        ui.label(
            RichText::new(
                "Changes your user's registry only and points it at this program, so install it with Setup first. \
                 Untick to restore; if the app will not start, run it with --unset-default. \
                 \"Show in folder\" from browsers still opens Windows' Explorer.",
            )
            .small()
            .color(TEXT_MUTED),
        );
        ui.add_space(8.0);

        ui.label(RichText::new("Search from anywhere").strong());
        let mut search = app.search_hotkey;
        if ui
            .checkbox(&mut search, "Alt+Space opens a floating search (starts with Windows)")
            .changed()
        {
            app.cmds.push(Cmd::SetSearchHotkey(search));
        }
        ui.label(
            RichText::new(
                "A small background process keeps the file index in memory. \
                 If another app already owns Alt+Space, Ctrl+Shift+Space is used.",
            )
            .small()
            .color(TEXT_MUTED),
        );
        ui.add_space(8.0);

        ui.label(RichText::new("Explorer").strong());
        let mut hidden = app.show_hidden();
        if ui
            .checkbox(&mut hidden, "Show hidden files & folders (Ctrl+H)")
            .changed()
        {
            app.cmds.push(Cmd::ToggleHidden);
        }
        ui.add_space(8.0);

        ui.label(RichText::new("Purge Cleaner").strong());
        changed |= ui
            .checkbox(
                &mut app.settings.skip_running_apps,
                "Skip caches belonging to running apps",
            )
            .changed();
        ui.horizontal(|ui| {
            ui.label("Large file minimum (MB):");
            changed |= ui
                .add(egui::DragValue::new(&mut app.settings.large_file_min_mb).range(10..=10000))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Duplicate minimum (MB):");
            changed |= ui
                .add(egui::DragValue::new(&mut app.settings.duplicate_min_mb).range(1..=1000))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Dev project stale threshold (days):");
            changed |= ui
                .add(egui::DragValue::new(&mut app.settings.dev_stale_days).range(0..=365))
                .changed();
        });

        ui.add_space(10.0);
        ui.label(RichText::new("Never-Touch Exclusions").strong());
        ui.label(
            RichText::new("Paths listed here are permanently blocked from Trash and Purge scans.")
                .small()
                .color(TEXT_MUTED),
        );
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.never_touch_input)
                    .hint_text("C:\\Important")
                    .desired_width(280.0),
            );
            if ui.button("Add").clicked() && !app.never_touch_input.trim().is_empty() {
                app.settings
                    .never_touch
                    .push(app.never_touch_input.trim().to_string());
                app.never_touch_input.clear();
                changed = true;
            }
            if ui.button("Browse...").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    app.settings
                        .never_touch
                        .push(dir.to_string_lossy().to_string());
                    changed = true;
                }
            }
        });

        let mut remove_idx = None;
        for (i, p) in app.settings.never_touch.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(p).monospace().size(12.0));
                if ui.small_button("Remove").clicked() {
                    remove_idx = Some(i);
                }
            });
        }
        if let Some(i) = remove_idx {
            app.settings.never_touch.remove(i);
            changed = true;
        }

        ui.add_space(12.0);
        ui.label(RichText::new("Search Index").strong());
        let count = app.index.read().map(|i| i.entries.len()).unwrap_or(0);
        ui.label(format!("Currently indexed: {} files & folders", count));
        if app.indexing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Indexing drives in background...");
            });
        } else if ui.button("Rebuild Full Disk Index").clicked() {
            app.start_reindex();
        }
    });

    if changed {
        if let Err(e) = history::save_settings(&app.settings) {
            app.set_toast(e, true);
        }
    }
}
