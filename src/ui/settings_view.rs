use eframe::egui::{self, RichText};

use crate::app::FuckExplorerApp;
use crate::purge::history;
use crate::theme::{self, SUCCESS, TEXT_MUTED};

pub fn show_settings(app: &mut FuckExplorerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.heading("Settings");
    ui.separator();

    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("Explorer").strong());
        if ui.checkbox(&mut app.settings.show_hidden, "Show hidden files & folders (Ctrl+H)").changed() {
            changed = true;
            app.refresh_active_tab();
        }
        ui.add_space(8.0);

        ui.label(RichText::new("Purge Cleaner").strong());
        changed |= ui
            .checkbox(&mut app.settings.skip_running_apps, "Skip caches belonging to running apps")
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
        ui.label(RichText::new("Paths listed here are permanently blocked from Trash and Purge scans.").small().color(TEXT_MUTED));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.never_touch_input).hint_text("C:\\Important").desired_width(280.0));
            if ui.button("Add").clicked() && !app.never_touch_input.trim().is_empty() {
                app.settings.never_touch.push(app.never_touch_input.trim().to_string());
                app.never_touch_input.clear();
                changed = true;
            }
            if ui.button("Browse...").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    app.settings.never_touch.push(dir.to_string_lossy().to_string());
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
            app.start_reindex(ctx);
        }

        ui.add_space(12.0);
        ui.label(RichText::new("Performance").strong());
        ui.label(
            RichText::new(format!("Current Process RAM: {}", theme::format_bytes(app.process_ram_bytes)))
                .color(SUCCESS),
        );
        ui.label(RichText::new("Pure Rust + egui (glow) — zero WebView2 / Chromium overhead.").small().color(TEXT_MUTED));
    });

    if changed {
        if let Err(e) = history::save_settings(&app.settings) {
            app.set_toast(e, true);
        }
    }
}
