//! Duplicate finder. At least one copy of every file always stays.

use eframe::egui;

use super::*;

pub fn selection(app: &App) -> Vec<TrashMoveRequest> {
    app.dup_results
        .iter()
        .flat_map(|g| g.copies.iter().map(move |c| (g, c)))
        .filter(|(_, c)| app.dup_selected.contains(&c.path))
        .map(|(g, c)| request(&c.path, &c.name, g.size_bytes, "Duplicates"))
        .collect()
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    header(
        ui,
        "Duplicate finder",
        "Files with identical content. One copy of each is always kept.",
    );
    if let Some(root) = location_picker(app, ui, &app.dup_root) {
        app.dup_root = root;
    }
    if app.scanning_dups {
        busy(ui, "Comparing file contents. Big folders take a while...");
        return;
    }
    let groups = app.dup_results.clone();
    if groups.is_empty() {
        let text = format!(
            "Looks at files of {} MB and larger.",
            app.settings.duplicate_min_mb
        );
        if empty(
            ui,
            glyph::COPY,
            "Find duplicate files",
            &text,
            "Scan for duplicates",
        ) {
            app.start_duplicates_scan();
        }
        return;
    }

    let total: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!(
                "{} can be freed in {} groups",
                format_bytes(total),
                groups.len()
            ))
            .font(style::semibold(14.0)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, "Rescan", false, true) {
                app.start_duplicates_scan();
            }
            if button(ui, "Select extras (keep oldest)", true, true) {
                app.dup_selected = groups
                    .iter()
                    .flat_map(|g| g.copies.iter().filter(|c| !c.is_oldest))
                    .map(|c| c.path.clone())
                    .collect();
            }
        });
    });

    for g in &groups {
        card(ui, |ui| {
            let name = g.copies.first().map(|c| c.name.as_str()).unwrap_or("");
            ui.label(
                egui::RichText::new(format!(
                    "{name}  \u{00B7}  {} copies  \u{00B7}  {} each",
                    g.copies.len(),
                    format_bytes(g.size_bytes)
                ))
                .font(style::semibold(13.0)),
            );
            let chosen = g
                .copies
                .iter()
                .filter(|c| app.dup_selected.contains(&c.path))
                .count();
            for c in &g.copies {
                let on = app.dup_selected.contains(&c.path);
                let state = match (on, c.is_oldest) {
                    (true, _) => "Remove",
                    (false, true) => "Keep (oldest)",
                    (false, false) => "Keep",
                };
                let mut row = Row::new(&c.name, &c.parent_dir);
                row.glyph = file_glyph(&c.path);
                row.tint = if on { RED } else { GREEN };
                row.value = state;
                row.checked = Some(on);
                row.reveal = true;
                match row.show(ui).0 {
                    Hit::Toggle | Hit::Open => {
                        if on {
                            app.dup_selected.remove(&c.path);
                        } else if chosen + 1 < g.copies.len() {
                            app.dup_selected.insert(c.path.clone());
                        } else {
                            app.set_toast("One copy has to stay.".into(), false);
                        }
                    }
                    Hit::Reveal => reveal(app, &c.path),
                    Hit::None => {}
                }
            }
        });
    }
}
