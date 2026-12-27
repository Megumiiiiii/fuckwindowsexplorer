use eframe::egui::{self, RichText};
use std::path::PathBuf;

use crate::app::{App, Cmd};
use crate::models::{SafetyTier, TrashMoveRequest};
use crate::theme::{self, SUCCESS, TEXT_MUTED, WARNING};

pub fn show_cleanup(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Clean Up");
        ui.add_space(10.0);
        if app.scanning_cleanup {
            ui.spinner();
            ui.label(RichText::new("Scanning across CPU cores...").color(TEXT_MUTED));
        } else if ui.button("Scan Now").clicked() {
            app.start_cleanup_scan();
        }
    });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Drive:").color(TEXT_MUTED));
        for d in app.drives.clone() {
            let selected = app.cleanup_drive == d.mount_point;
            if ui
                .selectable_label(
                    selected,
                    format!("{} ({} free)", d.name, theme::format_bytes(d.free_bytes)),
                )
                .clicked()
            {
                app.cleanup_drive = d.mount_point;
            }
        }
    });

    ui.separator();

    let Some(scan) = app.cleanup_result.clone() else {
        ui.add_space(20.0);
        ui.label(RichText::new("Select a drive and click 'Scan Now' to detect safe caches, GPU shaders, package caches, and stale dev folders.").color(TEXT_MUTED));
        return;
    };

    // Storage Overview Bar
    let ov = &scan.overview;
    let total = ov.drive.total_bytes.max(1) as f32;
    ui.label(
        RichText::new(format!(
            "{} — {} used / {} total ({} free)",
            ov.drive.name,
            theme::format_bytes(ov.drive.used_bytes),
            theme::format_bytes(ov.drive.total_bytes),
            theme::format_bytes(ov.drive.free_bytes)
        ))
        .strong(),
    );

    let bar_height = 14.0;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), bar_height),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(4),
        ui.visuals().faint_bg_color,
    );
    let mut x = rect.left();
    for slice in &ov.slices {
        if slice.bytes == 0 {
            continue;
        }
        let w = (slice.bytes as f32 / total) * rect.width();
        let seg = egui::Rect::from_min_size(
            egui::pos2(x, rect.top()),
            egui::vec2(w.max(2.0), bar_height),
        );
        ui.painter().rect_filled(
            seg,
            egui::CornerRadius::same(0),
            theme::parse_hex_color(&slice.color),
        );
        x += w;
    }

    ui.horizontal_wrapped(|ui| {
        for slice in &ov.slices {
            if slice.bytes == 0 {
                continue;
            }
            ui.colored_label(theme::parse_hex_color(&slice.color), "■");
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    slice.label,
                    theme::format_bytes(slice.bytes)
                ))
                .size(11.5)
                .color(TEXT_MUTED),
            );
        }
    });

    ui.add_space(8.0);

    // Selection controls
    let mut selected_bytes: u64 = 0;
    let mut selected_reqs: Vec<TrashMoveRequest> = Vec::new();
    for cat in &scan.categories {
        for item in &cat.items {
            if app.cleanup_selected.contains(&item.path) {
                selected_bytes = selected_bytes.saturating_add(item.size_bytes);
                selected_reqs.push(TrashMoveRequest {
                    path: item.path.clone(),
                    name: item.name.clone(),
                    size_bytes: item.size_bytes,
                    category: cat.title.clone(),
                });
            }
        }
    }

    ui.horizontal(|ui| {
        if ui.button("Select All Safe").clicked() {
            app.cleanup_selected.clear();
            for cat in &scan.categories {
                if cat.tier == SafetyTier::Safe {
                    for item in &cat.items {
                        app.cleanup_selected.insert(item.path.clone());
                    }
                }
            }
        }
        if ui.button("Clear Selection").clicked() {
            app.cleanup_selected.clear();
        }
        ui.separator();
        let btn_lbl = format!(
            "Move {} Selected to Recycle Bin ({})",
            selected_reqs.len(),
            theme::format_bytes(selected_bytes)
        );
        if ui
            .add_enabled(
                !selected_reqs.is_empty(),
                egui::Button::new(RichText::new(btn_lbl).color(WARNING)),
            )
            .clicked()
        {
            app.start_move_to_trash(selected_reqs);
        }
    });

    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        for cat in &scan.categories {
            let tier_color = match cat.tier {
                SafetyTier::Safe => SUCCESS,
                SafetyTier::Review => WARNING,
            };
            let tier_label = match cat.tier {
                SafetyTier::Safe => "SAFE",
                SafetyTier::Review => "REVIEW",
            };
            let header = format!(
                "{} — {} ({} items) [{}]",
                cat.title,
                theme::format_bytes(cat.total_bytes),
                cat.items.len(),
                tier_label
            );

            egui::CollapsingHeader::new(RichText::new(header).strong().color(tier_color))
                .default_open(cat.tier == SafetyTier::Safe)
                .show(ui, |ui| {
                    ui.label(RichText::new(&cat.description).small().color(TEXT_MUTED));
                    if !cat.skipped_running.is_empty() {
                        ui.label(
                            RichText::new(format!(
                                "Skipped (app running): {}",
                                cat.skipped_running.join(", ")
                            ))
                            .small()
                            .color(WARNING),
                        );
                    }
                    ui.add_space(4.0);
                    for item in &cat.items {
                        ui.horizontal(|ui| {
                            let mut checked = app.cleanup_selected.contains(&item.path);
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    app.cleanup_selected.insert(item.path.clone());
                                } else {
                                    app.cleanup_selected.remove(&item.path);
                                }
                            }
                            ui.label(RichText::new(&item.name).size(12.5));
                            ui.label(
                                RichText::new(theme::format_bytes(item.size_bytes))
                                    .color(tier_color)
                                    .size(12.0),
                            );
                            if ui.small_button("Explorer").clicked() {
                                app.cmds
                                    .push(Cmd::OpenFileLocation(PathBuf::from(&item.path)));
                            }
                        });
                        ui.label(
                            RichText::new(format!("    {}", item.path))
                                .small()
                                .color(TEXT_MUTED),
                        );
                    }
                });
            ui.add_space(4.0);
        }
    });
}
