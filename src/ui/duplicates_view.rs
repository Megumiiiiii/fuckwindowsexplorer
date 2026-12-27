use eframe::egui::{self, RichText};
use std::path::PathBuf;

use crate::app::{App, Cmd};
use crate::models::TrashMoveRequest;
use crate::theme::{self, SUCCESS, TEXT_MUTED, WARNING};

pub fn show_duplicates(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Duplicate Finder");
        ui.add_space(10.0);
        if app.scanning_dups {
            ui.spinner();
            ui.label(
                RichText::new("Hashing candidates (Size -> Partial -> Full SHA-256)...")
                    .color(TEXT_MUTED),
            );
        } else if ui.button("Scan Duplicates").clicked() {
            app.start_duplicates_scan();
        }
    });

    ui.horizontal(|ui| {
        ui.label("Root:");
        ui.add(egui::TextEdit::singleline(&mut app.dup_root).desired_width(300.0));
        if ui.button("Browse").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                app.dup_root = dir.to_string_lossy().to_string();
            }
        }
        ui.label(
            RichText::new(format!("Min: {} MB", app.settings.duplicate_min_mb)).color(TEXT_MUTED),
        );
    });

    ui.separator();

    let groups = app.dup_results.clone();
    if groups.is_empty() {
        ui.label(
            RichText::new(
                "No duplicates loaded. Choose a folder or drive and click 'Scan Duplicates'.",
            )
            .color(TEXT_MUTED),
        );
        return;
    }

    let mut selected_bytes: u64 = 0;
    let mut reqs: Vec<TrashMoveRequest> = Vec::new();
    for g in &groups {
        for c in &g.copies {
            if app.dup_selected.contains(&c.path) {
                selected_bytes = selected_bytes.saturating_add(g.size_bytes);
                reqs.push(TrashMoveRequest {
                    path: c.path.clone(),
                    name: c.name.clone(),
                    size_bytes: g.size_bytes,
                    category: "Duplicates".into(),
                });
            }
        }
    }

    ui.horizontal(|ui| {
        if ui.button("Select All Extra Copies (Keep Oldest)").clicked() {
            app.dup_selected.clear();
            for g in &groups {
                for c in &g.copies {
                    if !c.is_oldest {
                        app.dup_selected.insert(c.path.clone());
                    }
                }
            }
        }
        if ui.button("Clear Selection").clicked() {
            app.dup_selected.clear();
        }
        ui.separator();
        if ui
            .add_enabled(
                !reqs.is_empty(),
                egui::Button::new(
                    RichText::new(format!(
                        "Move {} Copies to Recycle Bin ({})",
                        reqs.len(),
                        theme::format_bytes(selected_bytes)
                    ))
                    .color(WARNING),
                ),
            )
            .clicked()
        {
            app.start_move_to_trash(reqs);
        }
    });

    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        for g in &groups {
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .stroke(egui::Stroke::new(1.0_f32, ui.visuals().window_stroke.color))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} copies x {} — Reclaimable: {}",
                                g.copies.len(),
                                theme::format_bytes(g.size_bytes),
                                theme::format_bytes(g.reclaimable_bytes)
                            ))
                            .strong(),
                        );
                        ui.label(
                            RichText::new(format!("SHA256: {}", &g.hash[..g.hash.len().min(12)]))
                                .monospace()
                                .small()
                                .color(TEXT_MUTED),
                        );
                    });
                    for c in &g.copies {
                        ui.horizontal(|ui| {
                            let mut checked = app.dup_selected.contains(&c.path);
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    app.dup_selected.insert(c.path.clone());
                                } else {
                                    app.dup_selected.remove(&c.path);
                                }
                            }
                            if c.is_oldest {
                                ui.colored_label(
                                    SUCCESS,
                                    RichText::new("[OLDEST - KEEP]").small().strong(),
                                );
                            }
                            ui.label(RichText::new(&c.name).size(12.5));
                            ui.label(RichText::new(&c.parent_dir).small().color(TEXT_MUTED));
                            if ui.small_button("Explorer").clicked() {
                                app.cmds.push(Cmd::OpenFileLocation(PathBuf::from(&c.path)));
                            }
                        });
                    }
                });
            ui.add_space(6.0);
        }
    });
}
