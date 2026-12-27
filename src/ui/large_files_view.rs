use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::path::PathBuf;

use crate::app::{App, Cmd};
use crate::models::TrashMoveRequest;
use crate::theme::{self, TEXT_MUTED, WARNING};

pub fn show_large_files(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Large Files");
        ui.add_space(10.0);
        if app.scanning_large {
            ui.spinner();
            ui.label(RichText::new("Scanning...").color(TEXT_MUTED));
        } else if ui.button("Scan Large Files").clicked() {
            app.start_large_files_scan();
        }
    });

    ui.horizontal(|ui| {
        ui.label("Root:");
        ui.add(egui::TextEdit::singleline(&mut app.large_root).desired_width(280.0));
        if ui.button("Browse").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                app.large_root = dir.to_string_lossy().to_string();
            }
        }
        ui.label("Min MB:");
        ui.add(egui::DragValue::new(&mut app.settings.large_file_min_mb).range(10..=10000));
    });

    ui.separator();

    let items = app.large_results.clone();
    let mut selected_bytes: u64 = 0;
    let mut reqs: Vec<TrashMoveRequest> = Vec::new();
    for item in &items {
        if app.large_selected.contains(&item.path) {
            selected_bytes = selected_bytes.saturating_add(item.size_bytes);
            reqs.push(TrashMoveRequest {
                path: item.path.clone(),
                name: item.name.clone(),
                size_bytes: item.size_bytes,
                category: "Large Files".into(),
            });
        }
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} files found", items.len())).color(TEXT_MUTED));
        if ui.button("Clear Selection").clicked() {
            app.large_selected.clear();
        }
        if ui
            .add_enabled(
                !reqs.is_empty(),
                egui::Button::new(
                    RichText::new(format!(
                        "Move {} Selected to Recycle Bin ({})",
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

    TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::initial(30.0))
        .column(Column::initial(220.0).at_least(120.0))
        .column(Column::initial(95.0))
        .column(Column::remainder().at_least(180.0))
        .column(Column::initial(120.0))
        .column(Column::initial(70.0))
        .header(22.0, |mut h| {
            h.col(|_| {});
            h.col(|ui| {
                ui.label(RichText::new("Name").strong());
            });
            h.col(|ui| {
                ui.label(RichText::new("Size").strong());
            });
            h.col(|ui| {
                ui.label(RichText::new("Folder").strong());
            });
            h.col(|ui| {
                ui.label(RichText::new("Modified").strong());
            });
            h.col(|_| {});
        })
        .body(|body| {
            body.rows(22.0, items.len(), |mut row| {
                let item = &items[row.index()];
                row.col(|ui| {
                    let mut checked = app.large_selected.contains(&item.path);
                    if ui.checkbox(&mut checked, "").changed() {
                        if checked {
                            app.large_selected.insert(item.path.clone());
                        } else {
                            app.large_selected.remove(&item.path);
                        }
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(&item.name).size(12.0));
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(theme::format_bytes(item.size_bytes))
                            .color(WARNING)
                            .size(12.0),
                    );
                });
                row.col(|ui| {
                    ui.label(RichText::new(&item.parent_dir).color(TEXT_MUTED).size(11.5));
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(theme::format_iso_short(&item.modified_at))
                            .color(TEXT_MUTED)
                            .size(11.5),
                    );
                });
                row.col(|ui| {
                    if ui.small_button("Explorer").clicked() {
                        app.cmds
                            .push(Cmd::OpenFileLocation(PathBuf::from(&item.path)));
                    }
                });
            });
        });
}
