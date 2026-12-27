use eframe::egui::{self, RichText};
use std::path::PathBuf;

use crate::app::{App, Cmd};
use crate::models::TrashMoveRequest;
use crate::theme::{self, ACCENT, CYAN, ORANGE, PINK, PURPLE, SUCCESS, TEXT_MUTED, WARNING};

pub fn show_storage_map(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Storage Map");
        ui.add_space(10.0);
        if app.scanning_map {
            ui.spinner();
            ui.label(RichText::new("Measuring directory sizes in parallel...").color(TEXT_MUTED));
        } else if ui.button("Scan").clicked() {
            app.start_storage_map_scan();
        }
    });

    ui.horizontal(|ui| {
        if ui.button("^ Up").clicked() {
            if let Some(parent) = PathBuf::from(&app.map_root).parent() {
                app.map_root = parent.to_string_lossy().to_string();
                app.start_storage_map_scan();
            }
        }
        ui.add(egui::TextEdit::singleline(&mut app.map_root).desired_width(340.0));
        if ui.button("Browse").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                app.map_root = dir.to_string_lossy().to_string();
                app.start_storage_map_scan();
            }
        }
    });

    ui.separator();

    let Some(node) = app.map_result.clone() else {
        ui.label(
            RichText::new("Choose a folder or drive and click 'Scan' to visualize space usage.")
                .color(TEXT_MUTED),
        );
        return;
    };

    ui.label(
        RichText::new(format!(
            "{} — Total measured: {} ({} top entries)",
            node.path,
            theme::format_bytes(node.size_bytes),
            node.item_count
        ))
        .strong(),
    );
    ui.add_space(6.0);

    let palette = [ACCENT, PURPLE, CYAN, SUCCESS, WARNING, ORANGE, PINK];
    let total = node.size_bytes.max(1) as f32;
    let mut drill_into: Option<String> = None;
    let mut trash_req: Option<TrashMoveRequest> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        for (i, child) in node.children.iter().enumerate() {
            let pct = (child.size_bytes as f32 / total * 100.0).clamp(0.0, 100.0);
            let color = palette[i % palette.len()];

            ui.horizontal(|ui| {
                let kind = if child.is_dir { "[DIR]" } else { "[FIL]" };
                ui.colored_label(color, RichText::new(kind).monospace().size(11.0));
                if child.is_dir {
                    if ui.link(RichText::new(&child.name).size(12.5)).clicked() {
                        drill_into = Some(child.path.clone());
                    }
                } else {
                    ui.label(RichText::new(&child.name).size(12.5));
                }
                ui.label(
                    RichText::new(format!(
                        "{} ({:.1}%)",
                        theme::format_bytes(child.size_bytes),
                        pct
                    ))
                    .color(TEXT_MUTED)
                    .size(11.5),
                );
                if ui.small_button("Explorer").clicked() {
                    app.cmds
                        .push(Cmd::OpenFileLocation(PathBuf::from(&child.path)));
                }
                if ui
                    .small_button(RichText::new("Trash").color(WARNING))
                    .clicked()
                {
                    trash_req = Some(TrashMoveRequest {
                        path: child.path.clone(),
                        name: child.name.clone(),
                        size_bytes: child.size_bytes,
                        category: "Storage Map".into(),
                    });
                }
            });

            let bar_w = (ui.available_width() - 8.0).max(80.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 8.0), egui::Sense::hover());
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius::same(3),
                ui.visuals().faint_bg_color,
            );
            let fill_w = (rect.width() * (pct / 100.0)).max(2.0);
            let fill_rect = egui::Rect::from_min_size(rect.min, egui::vec2(fill_w, 8.0));
            ui.painter()
                .rect_filled(fill_rect, egui::CornerRadius::same(3), color);
            ui.add_space(4.0);
        }
    });

    if let Some(p) = drill_into {
        app.map_root = p;
        app.start_storage_map_scan();
    }
    if let Some(req) = trash_req {
        app.start_move_to_trash(vec![req]);
    }
}
