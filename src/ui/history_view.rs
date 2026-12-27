use eframe::egui::{self, RichText};

use crate::app::App;
use crate::purge::{history, safety};
use crate::theme::{self, SUCCESS, TEXT_MUTED, WARNING};

pub fn show_history(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Recently Removed");
        ui.add_space(10.0);
        if ui.button("Refresh").clicked() {
            app.history = history::load_history();
        }
        if !app.history.is_empty()
            && ui
                .button(RichText::new("Clear History").color(WARNING))
                .clicked()
        {
            let _ = history::save_history(&[]);
            app.history.clear();
            app.set_toast("Cleared removal history".into(), false);
        }
    });
    ui.separator();

    if app.history.is_empty() {
        ui.label(RichText::new("No removal sessions recorded yet.").color(TEXT_MUTED));
        return;
    }

    let mut restore_target: Option<(String, String)> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        for session in &app.history {
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .stroke(egui::Stroke::new(1.0_f32, ui.visuals().window_stroke.color))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} — {} ({} items)",
                                theme::format_iso_short(&Some(session.created_at.clone())),
                                theme::format_bytes(session.total_bytes),
                                session.items.len()
                            ))
                            .strong(),
                        );
                    });
                    for item in &session.items {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&item.name).size(12.0));
                            ui.label(
                                RichText::new(theme::format_bytes(item.size_bytes))
                                    .color(TEXT_MUTED)
                                    .size(11.5),
                            );
                            ui.label(RichText::new(&item.category).small().color(TEXT_MUTED));
                            if item.restored {
                                ui.colored_label(SUCCESS, RichText::new("Restored").small());
                            } else if ui.small_button("Restore").clicked() {
                                restore_target =
                                    Some((item.id.clone(), item.original_path.clone()));
                            }
                        });
                        ui.label(
                            RichText::new(format!("  {}", item.original_path))
                                .small()
                                .color(TEXT_MUTED),
                        );
                    }
                });
            ui.add_space(6.0);
        }
    });

    if let Some((id, orig_path)) = restore_target {
        match safety::restore_from_recycle_bin(&orig_path) {
            Ok(()) => {
                let _ = history::mark_item_restored(&id);
                app.history = history::load_history();
                app.set_toast(format!("Restored {}", orig_path), false);
            }
            Err(e) => app.set_toast(e, true),
        }
    }
}
