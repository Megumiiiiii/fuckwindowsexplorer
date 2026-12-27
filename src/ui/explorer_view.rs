use std::path::PathBuf;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, StrokeKind};
use egui_extras::{Column, TableBuilder};

use crate::app::{ActiveView, AppModal, FuckExplorerApp};
use crate::explorer;
use crate::icons;
use crate::models::{ClipboardOp, DirEntryItem, FileClipboard, SortColumn, SortDir, TrashMoveRequest, ViewMode};
use crate::theme::{self, ACCENT, ACCENT_SOFT, BG_BASE, BG_CHROME, BG_ELEVATED, BG_HOVER, BG_PANEL, BORDER, DANGER, TEXT_MUTED, TEXT_PRIMARY, WARNING};
use crate::thumbnails;

pub fn show_explorer(app: &mut FuckExplorerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    // -----------------------------------------------------------------------
    // Row 1: Windows 11 Tab Strip
    // -----------------------------------------------------------------------
    egui::Frame::new()
        .fill(BG_CHROME)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut switch_to = None;
                let mut close_idx = None;
                for (idx, tab) in app.tabs.iter().enumerate() {
                    let active = idx == app.active_tab;
                    let fill = if active { BG_ELEVATED } else { BG_CHROME };
                    let stroke = if active {
                        Stroke::new(1.0_f32, Color32::from_rgb(65, 65, 65))
                    } else {
                        Stroke::NONE
                    };
                    egui::Frame::new()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius {
                            nw: 6,
                            ne: 6,
                            sw: 0,
                            se: 0,
                        })
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                if tab.is_this_pc {
                                    icons::draw_quick_access_icon(ui.painter(), icon_rect, "This PC");
                                } else {
                                    icons::draw_folder_icon(ui.painter(), icon_rect);
                                }
                                let label = if tab.title.len() > 22 {
                                    format!("{}...", &tab.title[..19])
                                } else {
                                    tab.title.clone()
                                };
                                if ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(label)
                                                .size(12.0)
                                                .color(if active { TEXT_PRIMARY } else { TEXT_MUTED }),
                                        )
                                        .sense(egui::Sense::click()),
                                    )
                                    .clicked()
                                {
                                    switch_to = Some(idx);
                                }
                                if app.tabs.len() > 1
                                    && ui
                                        .small_button(RichText::new("x").size(10.0).color(TEXT_MUTED))
                                        .clicked()
                                {
                                    close_idx = Some(idx);
                                }
                            });
                        });
                }
                if ui.small_button("+").on_hover_text("New Tab (Ctrl+T)").clicked() {
                    let dir = app.current_dir().clone();
                    if app.tabs[app.active_tab].is_this_pc {
                        app.new_this_pc_tab();
                    } else {
                        app.new_tab(dir);
                    }
                }
                if let Some(idx) = switch_to {
                    app.active_tab = idx;
                    app.path_bar_text = if app.tabs[idx].is_this_pc {
                        "This PC".to_string()
                    } else {
                        app.tabs[idx].current_dir.to_string_lossy().to_string()
                    };
                }
                if let Some(idx) = close_idx {
                    app.close_tab(idx);
                }
            });
        });

    let (can_back, can_fwd, is_this_pc, current_dir, view_mode, has_selection) = {
        let t = &app.tabs[app.active_tab];
        (
            !t.history_back.is_empty(),
            !t.history_forward.is_empty(),
            t.is_this_pc,
            t.current_dir.clone(),
            t.view_mode,
            !t.selected.is_empty(),
        )
    };

    // -----------------------------------------------------------------------
    // Row 2: Windows 11 Navigation & Address Bar
    // -----------------------------------------------------------------------
    egui::Frame::new()
        .fill(BG_CHROME)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.add_enabled(can_back, egui::Button::new("<-")).on_hover_text("Back (Alt+Left)").clicked() {
                    app.go_back();
                }
                if ui.add_enabled(can_fwd, egui::Button::new("->")).on_hover_text("Forward (Alt+Right)").clicked() {
                    app.go_forward();
                }
                if ui.button("^").on_hover_text("Up (Alt+Up)").clicked() {
                    app.go_up();
                }
                if ui.button("R").on_hover_text("Refresh (F5)").clicked() {
                    app.refresh_active_tab();
                }

                let addr_w = (ui.available_width() - 250.0).max(160.0);
                if app.editing_path {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut app.path_bar_text)
                            .desired_width(addr_w),
                    );
                    if app.focus_path_bar {
                        resp.request_focus();
                        app.focus_path_bar = false;
                    }
                    if resp.lost_focus() {
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let trimmed = app.path_bar_text.trim();
                            if trimmed.eq_ignore_ascii_case("This PC") {
                                app.navigate_to_this_pc();
                            } else {
                                let target = PathBuf::from(trimmed);
                                if target.is_dir() {
                                    app.navigate_to(target);
                                } else {
                                    app.set_toast(format!("Path not found: {}", trimmed), true);
                                }
                            }
                        }
                        app.editing_path = false;
                    }
                } else {
                    egui::Frame::new()
                        .fill(BG_PANEL)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.set_min_width(addr_w);
                            ui.set_max_width(addr_w);
                            ui.horizontal(|ui| {
                                let (icon_r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                if is_this_pc {
                                    icons::draw_quick_access_icon(ui.painter(), icon_r, "This PC");
                                    ui.label(RichText::new("This PC").size(12.0));
                                } else {
                                    icons::draw_folder_icon(ui.painter(), icon_r);
                                    if ui.small_button(RichText::new("This PC").size(11.5).color(TEXT_MUTED)).clicked() {
                                        app.navigate_to_this_pc();
                                    }
                                    ui.label(RichText::new(">").size(11.0).color(TEXT_MUTED));
                                    let comps: Vec<_> = current_dir.components().collect();
                                    let mut acc = PathBuf::new();
                                    let mut nav_target = None;
                                    for (i, c) in comps.iter().enumerate() {
                                        acc.push(c.as_os_str());
                                        let label = c.as_os_str().to_string_lossy().to_string();
                                        if label == "\\" || label.is_empty() {
                                            continue;
                                        }
                                        if ui.small_button(RichText::new(label).size(11.5)).clicked() {
                                            nav_target = Some(acc.clone());
                                        }
                                        if i + 1 < comps.len() {
                                            ui.label(RichText::new(">").size(11.0).color(TEXT_MUTED));
                                        }
                                    }
                                    if let Some(t) = nav_target {
                                        app.navigate_to(t);
                                    }
                                }
                                let rem = ui.available_rect_before_wrap();
                                if ui.interact(rem, ui.id().with("addr_click"), egui::Sense::click()).clicked() {
                                    app.editing_path = true;
                                    app.focus_path_bar = true;
                                    app.path_bar_text = if is_this_pc {
                                        "This PC".to_string()
                                    } else {
                                        current_dir.to_string_lossy().to_string()
                                    };
                                }
                            });
                        });
                }

                // Inline search box
                let hint = if is_this_pc {
                    "Search This PC".to_string()
                } else {
                    format!("Search {}", app.tabs[app.active_tab].title)
                };
                ui.add(
                    egui::TextEdit::singleline(&mut app.tabs[app.active_tab].filter_text)
                        .hint_text(hint)
                        .desired_width(160.0),
                );
                if ui
                    .button(RichText::new("All").color(ACCENT))
                    .on_hover_text("Global Search across all drives (Ctrl+F)")
                    .clicked()
                {
                    app.active_view = ActiveView::GlobalSearch;
                    app.focus_global_search = true;
                }
            });
        });

    // -----------------------------------------------------------------------
    // Row 3: Windows 11 Command Bar
    // -----------------------------------------------------------------------
    egui::Frame::new()
        .fill(BG_CHROME)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button(RichText::new("+ New").color(TEXT_PRIMARY), |ui| {
                    if ui.add_enabled(!is_this_pc, egui::Button::new("Folder")).clicked() {
                        app.modal = Some(AppModal::NewFolder {
                            parent: current_dir.clone(),
                            name: String::new(),
                        });
                        ui.close_menu();
                    }
                    if ui.add_enabled(!is_this_pc, egui::Button::new("Text Document")).clicked() {
                        app.modal = Some(AppModal::NewFile {
                            parent: current_dir.clone(),
                            name: "New Text Document.txt".to_string(),
                        });
                        ui.close_menu();
                    }
                });

                ui.separator();

                if ui.add_enabled(has_selection && !is_this_pc, egui::Button::new("Cut")).clicked() {
                    let paths: Vec<_> = app.tabs[app.active_tab].selected.iter().cloned().collect();
                    app.clipboard = Some(FileClipboard { op: ClipboardOp::Cut, paths });
                    app.set_toast("Cut to clipboard".into(), false);
                }
                if ui.add_enabled(has_selection && !is_this_pc, egui::Button::new("Copy")).clicked() {
                    let paths: Vec<_> = app.tabs[app.active_tab].selected.iter().cloned().collect();
                    app.clipboard = Some(FileClipboard { op: ClipboardOp::Copy, paths });
                    app.set_toast("Copied to clipboard".into(), false);
                }
                if ui.add_enabled(app.clipboard.is_some() && !is_this_pc, egui::Button::new("Paste")).clicked() {
                    app.paste_into_current_tab(ctx);
                }
                if ui.add_enabled(has_selection && !is_this_pc, egui::Button::new("Rename")).clicked() {
                    if let Some(p) = app.tabs[app.active_tab].selected.iter().next().cloned() {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        app.modal = Some(AppModal::Rename { path: p, new_name: name });
                    }
                }
                if ui.add_enabled(has_selection && !is_this_pc, egui::Button::new(RichText::new("Delete").color(WARNING))).clicked() {
                    let reqs: Vec<TrashMoveRequest> = app.tabs[app.active_tab]
                        .selected
                        .iter()
                        .map(|p| {
                            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let sz = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                            TrashMoveRequest {
                                path: p.to_string_lossy().to_string(),
                                name,
                                size_bytes: sz,
                                category: "Explorer".into(),
                            }
                        })
                        .collect();
                    app.start_move_to_trash(reqs, ctx);
                }

                ui.separator();

                ui.menu_button("Sort", |ui| {
                    let mut chosen = None;
                    for (col, lbl) in [
                        (SortColumn::Name, "Name"),
                        (SortColumn::Modified, "Date modified"),
                        (SortColumn::Kind, "Type"),
                        (SortColumn::Size, "Size"),
                    ] {
                        let active = app.tabs[app.active_tab].sort_col == col;
                        if ui.selectable_label(active, lbl).clicked() {
                            chosen = Some(col);
                            ui.close_menu();
                        }
                    }
                    if let Some(col) = chosen {
                        let tab = &mut app.tabs[app.active_tab];
                        if tab.sort_col == col {
                            tab.sort_dir = match tab.sort_dir {
                                SortDir::Asc => SortDir::Desc,
                                SortDir::Desc => SortDir::Asc,
                            };
                        } else {
                            tab.sort_col = col;
                            tab.sort_dir = SortDir::Asc;
                        }
                        explorer::sort_entries(&mut tab.entries, tab.sort_col, tab.sort_dir);
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.selectable_label(view_mode == ViewMode::Details, "Details").clicked() {
                        app.tabs[app.active_tab].view_mode = ViewMode::Details;
                        ui.close_menu();
                    }
                    if ui.selectable_label(view_mode == ViewMode::MediumIcons, "Medium icons").clicked() {
                        app.tabs[app.active_tab].view_mode = ViewMode::MediumIcons;
                        ui.close_menu();
                    }
                    if ui.selectable_label(view_mode == ViewMode::LargeIcons, "Large icons").clicked() {
                        app.tabs[app.active_tab].view_mode = ViewMode::LargeIcons;
                        ui.close_menu();
                    }
                    ui.separator();
                    let mut hidden = app.settings.show_hidden;
                    if ui.checkbox(&mut hidden, "Hidden items").changed() {
                        app.settings.show_hidden = hidden;
                        let _ = crate::purge::history::save_settings(&app.settings);
                        app.refresh_active_tab();
                        ui.close_menu();
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let preview_lbl = if app.show_preview { "Preview: On" } else { "Preview" };
                    if ui.selectable_label(app.show_preview, preview_lbl).clicked() {
                        app.show_preview = !app.show_preview;
                    }
                    if !is_this_pc {
                        ui.menu_button("Scan", |ui| {
                            if ui.button("Find Duplicates here").clicked() {
                                app.dup_root = current_dir.to_string_lossy().to_string();
                                app.active_view = ActiveView::Duplicates;
                                app.start_duplicates_scan(ctx);
                                ui.close_menu();
                            }
                            if ui.button("Find Large Files here").clicked() {
                                app.large_root = current_dir.to_string_lossy().to_string();
                                app.active_view = ActiveView::LargeFiles;
                                app.start_large_files_scan(ctx);
                                ui.close_menu();
                            }
                            if ui.button("Storage Map here").clicked() {
                                app.map_root = current_dir.to_string_lossy().to_string();
                                app.active_view = ActiveView::StorageMap;
                                app.start_storage_map_scan(ctx);
                                ui.close_menu();
                            }
                        });
                    }
                });
            });
        });

    ui.add_space(2.0);

    // -----------------------------------------------------------------------
    // Main Content Area (This PC | Details | Icon Grid) + Right Preview Pane
    // -----------------------------------------------------------------------
    let show_preview = app.show_preview && !is_this_pc && has_selection;
    let preview_width = if show_preview { 260.0 } else { 0.0 };
    let main_w = (ui.available_width() - preview_width - if show_preview { 10.0 } else { 0.0 }).max(260.0);

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(main_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                if is_this_pc {
                    show_this_pc(app, ui);
                } else {
                    let err_msg = app.tabs[app.active_tab].error.clone();
                    if let Some(err) = err_msg {
                        ui.add_space(12.0);
                        ui.colored_label(DANGER, err);
                        return;
                    }
                    let filter = app.tabs[app.active_tab].filter_text.trim().to_lowercase();
                    let visible_entries: Vec<DirEntryItem> = app.tabs[app.active_tab]
                        .entries
                        .iter()
                        .filter(|e| filter.is_empty() || e.name.to_lowercase().contains(&filter))
                        .cloned()
                        .collect();

                    match view_mode {
                        ViewMode::Details => show_details_table(app, ui, ctx, &visible_entries),
                        ViewMode::MediumIcons => show_icon_grid(app, ui, ctx, &visible_entries, 96.0, 96),
                        ViewMode::LargeIcons => show_icon_grid(app, ui, ctx, &visible_entries, 140.0, 128),
                    }
                }
            },
        );

        if show_preview {
            ui.separator();
            show_preview_pane(app, ui, ctx, preview_width);
        }
    });
}

fn show_this_pc(app: &mut FuckExplorerApp, ui: &mut egui::Ui) {
    ui.add_space(10.0);
    ui.label(
        RichText::new(format!("Devices and drives ({})", app.drives.len()))
            .strong()
            .size(13.5),
    );
    ui.add_space(8.0);

    let mut open_drive: Option<PathBuf> = None;
    let card_w = 240.0;
    let card_h = 66.0;
    let avail = ui.available_width();
    let cols = ((avail / (card_w + 10.0)).floor() as usize).max(1);

    egui::Grid::new("this_pc_drives_grid")
        .spacing(egui::vec2(10.0, 10.0))
        .show(ui, |ui| {
            for (i, d) in app.drives.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(card_w, card_h), egui::Sense::click());
                let hovered = resp.hovered();
                let bg = if hovered { BG_HOVER } else { BG_PANEL };
                ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, if hovered { ACCENT } else { BORDER }),
                    StrokeKind::Inside,
                );

                let icon_rect = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 14.0), egui::vec2(38.0, 38.0));
                icons::draw_drive_icon(ui.painter(), icon_rect);
                if d.mount_point.to_ascii_uppercase().starts_with("C:") {
                    let badge = egui::Rect::from_min_size(icon_rect.min + egui::vec2(-2.0, 2.0), egui::vec2(12.0, 12.0));
                    let win_blue = Color32::from_rgb(0, 164, 239);
                    let cell = egui::vec2(5.0, 5.0);
                    ui.painter().rect_filled(egui::Rect::from_min_size(badge.min, cell), CornerRadius::ZERO, win_blue);
                    ui.painter().rect_filled(egui::Rect::from_min_size(badge.min + egui::vec2(6.0, 0.0), cell), CornerRadius::ZERO, win_blue);
                    ui.painter().rect_filled(egui::Rect::from_min_size(badge.min + egui::vec2(0.0, 6.0), cell), CornerRadius::ZERO, win_blue);
                    ui.painter().rect_filled(egui::Rect::from_min_size(badge.min + egui::vec2(6.0, 6.0), cell), CornerRadius::ZERO, win_blue);
                }

                let text_x = rect.left() + 56.0;
                ui.painter().text(
                    egui::pos2(text_x, rect.top() + 14.0),
                    egui::Align2::LEFT_TOP,
                    &d.name,
                    egui::FontId::proportional(12.5),
                    TEXT_PRIMARY,
                );

                let bar_rect = egui::Rect::from_min_size(
                    egui::pos2(text_x, rect.top() + 34.0),
                    egui::vec2(card_w - 68.0, 10.0),
                );
                ui.painter().rect_filled(bar_rect, CornerRadius::same(2), Color32::from_rgb(56, 56, 56));
                let frac = if d.total_bytes > 0 {
                    (d.used_bytes as f32 / d.total_bytes as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fill_color = if frac >= 0.9 {
                    Color32::from_rgb(218, 38, 38)
                } else {
                    Color32::from_rgb(38, 160, 218)
                };
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(bar_rect.min, egui::vec2(bar_rect.width() * frac, 10.0)),
                    CornerRadius::same(2),
                    fill_color,
                );

                ui.painter().text(
                    egui::pos2(text_x, rect.top() + 48.0),
                    egui::Align2::LEFT_TOP,
                    format!(
                        "{} free of {}",
                        theme::format_bytes(d.free_bytes),
                        theme::format_bytes(d.total_bytes)
                    ),
                    egui::FontId::proportional(10.5),
                    TEXT_MUTED,
                );

                if resp.clicked() || resp.double_clicked() {
                    open_drive = Some(PathBuf::from(&d.mount_point));
                }
                if (i + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });

    if let Some(p) = open_drive {
        app.navigate_to(p);
    }
}

fn show_details_table(
    app: &mut FuckExplorerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    visible_entries: &[DirEntryItem],
) {
    let mut actions = PendingActions::default();
    let sort_col = app.tabs[app.active_tab].sort_col;
    let sort_dir = app.tabs[app.active_tab].sort_dir;
    let arrow = match sort_dir {
        SortDir::Asc => " ^",
        SortDir::Desc => " v",
    };

    TableBuilder::new(ui)
        .striped(false)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().at_least(220.0))
        .column(Column::initial(135.0).at_least(100.0))
        .column(Column::initial(95.0).at_least(65.0))
        .column(Column::initial(95.0).at_least(70.0))
        .header(24.0, |mut header| {
            header.col(|ui| {
                let lbl = if sort_col == SortColumn::Name { format!("Name{}", arrow) } else { "Name".into() };
                if ui.button(RichText::new(lbl).size(11.5).color(TEXT_MUTED)).clicked() {
                    actions.sort = Some(SortColumn::Name);
                }
            });
            header.col(|ui| {
                let lbl = if sort_col == SortColumn::Modified { format!("Date modified{}", arrow) } else { "Date modified".into() };
                if ui.button(RichText::new(lbl).size(11.5).color(TEXT_MUTED)).clicked() {
                    actions.sort = Some(SortColumn::Modified);
                }
            });
            header.col(|ui| {
                let lbl = if sort_col == SortColumn::Kind { format!("Type{}", arrow) } else { "Type".into() };
                if ui.button(RichText::new(lbl).size(11.5).color(TEXT_MUTED)).clicked() {
                    actions.sort = Some(SortColumn::Kind);
                }
            });
            header.col(|ui| {
                let lbl = if sort_col == SortColumn::Size { format!("Size{}", arrow) } else { "Size".into() };
                if ui.button(RichText::new(lbl).size(11.5).color(TEXT_MUTED)).clicked() {
                    actions.sort = Some(SortColumn::Size);
                }
            });
        })
        .body(|body| {
            body.rows(24.0, visible_entries.len(), |mut row| {
                let entry = &visible_entries[row.index()];
                let is_selected = app.tabs[app.active_tab].selected.contains(&entry.path);
                row.set_selected(is_selected);

                row.col(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    if entry.is_dir {
                        icons::draw_folder_icon(ui.painter(), icon_rect);
                    } else {
                        icons::draw_file_icon(ui.painter(), icon_rect, &entry.extension);
                    }
                    let text_color = if entry.is_hidden { TEXT_MUTED } else { TEXT_PRIMARY };
                    let r = ui.selectable_label(
                        is_selected,
                        RichText::new(&entry.name).color(text_color).size(12.5),
                    );
                    handle_entry_interaction(app, entry, &r, &mut actions);
                });
                row.col(|ui| {
                    ui.label(RichText::new(theme::format_timestamp(entry.modified_secs)).color(TEXT_MUTED).size(11.5));
                });
                row.col(|ui| {
                    let txt = if entry.is_dir {
                        "File folder".to_string()
                    } else if entry.extension.is_empty() {
                        "File".to_string()
                    } else {
                        format!("{} File", entry.extension.to_uppercase())
                    };
                    ui.label(RichText::new(txt).color(TEXT_MUTED).size(11.5));
                });
                row.col(|ui| {
                    let txt = if entry.is_dir { String::new() } else { theme::format_bytes(entry.size_bytes) };
                    ui.label(RichText::new(txt).color(TEXT_MUTED).size(11.5));
                });
            });
        });

    apply_actions(app, ctx, actions);
}

fn show_icon_grid(
    app: &mut FuckExplorerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    visible_entries: &[DirEntryItem],
    card_w: f32,
    thumb_px: u32,
) {
    let mut actions = PendingActions::default();
    let spacing = 8.0;
    let avail_w = ui.available_width().max(card_w);
    let cols = ((avail_w / (card_w + spacing)).floor() as usize).max(1);
    let row_h = card_w + 30.0;
    let total_rows = (visible_entries.len() + cols - 1) / cols;

    egui::ScrollArea::vertical()
        .id_salt("icon_grid_scroll")
        .show_rows(ui, row_h + spacing, total_rows, |ui, row_range| {
            for r_idx in row_range {
                ui.horizontal(|ui| {
                    let start = r_idx * cols;
                    let end = (start + cols).min(visible_entries.len());
                    for entry in &visible_entries[start..end] {
                        let is_selected = app.tabs[app.active_tab].selected.contains(&entry.path);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(card_w, row_h), egui::Sense::click());
                        let hovered = resp.hovered();

                        let bg = if is_selected {
                            ACCENT_SOFT
                        } else if hovered {
                            BG_HOVER
                        } else {
                            BG_BASE
                        };
                        ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                        if is_selected {
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(6),
                                Stroke::new(1.0_f32, ACCENT),
                                StrokeKind::Inside,
                            );
                        }

                        let img_box = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.top() + card_w * 0.46),
                            egui::vec2(card_w * 0.72, card_w * 0.72),
                        );

                        if entry.is_dir {
                            icons::draw_folder_icon(ui.painter(), img_box);
                        } else if thumbnails::is_thumbnailable_ext(&entry.extension) {
                            if let Some(tex) = app.thumbnails.request_or_get(&entry.path, thumb_px, ctx) {
                                let sz = tex.size_vec2();
                                let scale = (img_box.width() / sz.x.max(1.0))
                                    .min(img_box.height() / sz.y.max(1.0));
                                let draw_rect = egui::Rect::from_center_size(
                                    img_box.center(),
                                    sz * scale,
                                );
                                ui.painter().image(
                                    tex.id(),
                                    draw_rect,
                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                if thumbnails::is_video_ext(&entry.extension) {
                                    let c = draw_rect.center();
                                    ui.painter().circle_filled(c, 12.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
                                    ui.painter().add(egui::Shape::convex_polygon(
                                        vec![
                                            egui::pos2(c.x - 4.0, c.y - 6.0),
                                            egui::pos2(c.x + 6.0, c.y),
                                            egui::pos2(c.x - 4.0, c.y + 6.0),
                                        ],
                                        Color32::WHITE,
                                        Stroke::NONE,
                                    ));
                                }
                            } else {
                                icons::draw_file_icon(ui.painter(), img_box, &entry.extension);
                            }
                        } else {
                            icons::draw_file_icon(ui.painter(), img_box, &entry.extension);
                        }

                        let display_name = if entry.name.len() > 16 {
                            format!("{}...", &entry.name[..13])
                        } else {
                            entry.name.clone()
                        };
                        ui.painter().text(
                            egui::pos2(rect.center().x, rect.bottom() - 20.0),
                            egui::Align2::CENTER_TOP,
                            display_name,
                            egui::FontId::proportional(11.0),
                            if entry.is_hidden { TEXT_MUTED } else { TEXT_PRIMARY },
                        );

                        handle_entry_interaction(app, entry, &resp, &mut actions);
                        ui.add_space(spacing - 4.0);
                    }
                });
                ui.add_space(spacing);
            }
        });

    apply_actions(app, ctx, actions);
}

fn show_preview_pane(
    app: &mut FuckExplorerApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    width: f32,
) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.available_height()),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            let selected_path = app.tabs[app.active_tab].selected.iter().next().cloned();
            let Some(path) = selected_path else { return };

            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();

            ui.label(RichText::new("Preview").strong().size(13.0));
            ui.separator();

            if path.is_file() && thumbnails::is_thumbnailable_ext(&ext) {
                if let Some(tex) = app.thumbnails.request_or_get(&path, 240, ctx) {
                    let sz = tex.size_vec2();
                    let max_w = (width - 12.0).max(80.0);
                    let scale = (max_w / sz.x.max(1.0)).min(220.0 / sz.y.max(1.0)).min(1.0);
                    ui.image((tex.id(), sz * scale));
                    ui.add_space(6.0);
                }
            }

            ui.label(RichText::new(&name).strong().color(TEXT_PRIMARY));
            if let Ok(meta) = std::fs::metadata(&path) {
                ui.add_space(4.0);
                if meta.is_file() {
                    ui.label(RichText::new(format!("Size: {}", theme::format_bytes(meta.len()))).small().color(TEXT_MUTED));
                } else {
                    ui.label(RichText::new("Type: File folder").small().color(TEXT_MUTED));
                }
            }
            ui.label(RichText::new(path.to_string_lossy().to_string()).small().color(TEXT_MUTED));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.small_button("Open").clicked() {
                    let _ = explorer::open_path(&path);
                }
                if ui.small_button("Copy Path").clicked() {
                    ctx.copy_text(path.to_string_lossy().to_string());
                    app.set_toast("Copied full path".into(), false);
                }
                if ui.small_button("Explorer").clicked() {
                    let _ = explorer::reveal_in_windows_explorer(&path);
                }
            });

            if path.is_file() && !thumbnails::is_thumbnailable_ext(&ext) {
                if app.preview_cache.as_ref().map(|(p, _)| p != &path).unwrap_or(true) {
                    let txt = explorer::read_text_preview(&path, 8192);
                    app.preview_cache = Some((path.clone(), txt));
                }
                if let Some((_, Some(ref text))) = app.preview_cache {
                    ui.add_space(8.0);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("preview_text_scroll")
                        .show(ui, |ui| {
                            ui.label(RichText::new(text).monospace().size(11.0).color(TEXT_PRIMARY));
                        });
                }
            }
        },
    );
}

#[derive(Default)]
struct PendingActions {
    open: Option<PathBuf>,
    new_tab: Option<PathBuf>,
    reveal: Option<PathBuf>,
    terminal: Option<PathBuf>,
    trash: Option<Vec<TrashMoveRequest>>,
    rename: Option<(PathBuf, String)>,
    copy: Option<Vec<PathBuf>>,
    cut: Option<Vec<PathBuf>>,
    paste: bool,
    copy_path: Option<String>,
    sort: Option<SortColumn>,
    toggle_pin: Option<PathBuf>,
    extract: Option<(PathBuf, bool)>,
    compress: Option<Vec<PathBuf>>,
    set_wallpaper: Option<PathBuf>,
    send_to: Option<(Vec<PathBuf>, PathBuf)>,
    desktop_shortcut: Option<PathBuf>,
    properties: Option<PathBuf>,
}

fn handle_entry_interaction(
    app: &mut FuckExplorerApp,
    entry: &DirEntryItem,
    resp: &egui::Response,
    actions: &mut PendingActions,
) {
    if resp.clicked() {
        let ctrl = resp.ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let tab = &mut app.tabs[app.active_tab];
        if !ctrl {
            tab.selected.clear();
            tab.selected.insert(entry.path.clone());
        } else if !tab.selected.remove(&entry.path) {
            tab.selected.insert(entry.path.clone());
        }
        app.preview_cache = None;
    }
    if resp.double_clicked() {
        actions.open = Some(entry.path.clone());
    }
    let drives_for_sendto = app.drives.clone();
    let is_pinned = entry.is_dir && app.is_pinned_folder(&entry.path);
    resp.context_menu(|ui| {
        if ui.button("Open").clicked() {
            actions.open = Some(entry.path.clone());
            ui.close_menu();
        }
        if entry.is_dir && ui.button("Open in New Tab").clicked() {
            actions.new_tab = Some(entry.path.clone());
            ui.close_menu();
        }
        if entry.is_dir && ui.button("Open Terminal Here").clicked() {
            actions.terminal = Some(entry.path.clone());
            ui.close_menu();
        }
        if entry.is_dir {
            let lbl = if is_pinned {
                "Unpin from Quick Access"
            } else {
                "Pin to Quick Access"
            };
            if ui.button(lbl).clicked() {
                actions.toggle_pin = Some(entry.path.clone());
                ui.close_menu();
            }
        }
        ui.separator();
        if !entry.is_dir && explorer::is_archive_ext(&entry.extension) {
            if ui.button("Extract Here").clicked() {
                actions.extract = Some((entry.path.clone(), false));
                ui.close_menu();
            }
            let stem = entry.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "folder".into());
            if ui.button(format!("Extract to \"{}/\"", stem)).clicked() {
                actions.extract = Some((entry.path.clone(), true));
                ui.close_menu();
            }
        }
        if ui.button("Compress to ZIP").clicked() {
            actions.compress = Some(vec![entry.path.clone()]);
            ui.close_menu();
        }
        if !entry.is_dir && thumbnails::is_image_ext(&entry.extension) {
            if ui.button("Set as desktop background").clicked() {
                actions.set_wallpaper = Some(entry.path.clone());
                ui.close_menu();
            }
        }
        ui.menu_button("Send to", |ui| {
            if ui.button("Desktop (create shortcut)").clicked() {
                actions.desktop_shortcut = Some(entry.path.clone());
                ui.close_menu();
            }
            if ui.button("Compressed (zipped) folder").clicked() {
                actions.compress = Some(vec![entry.path.clone()]);
                ui.close_menu();
            }
            ui.separator();
            if let Some(docs) = dirs::document_dir() {
                if ui.button("Documents").clicked() {
                    actions.send_to = Some((vec![entry.path.clone()], docs));
                    ui.close_menu();
                }
            }
            if let Some(dl) = dirs::download_dir() {
                if ui.button("Downloads").clicked() {
                    actions.send_to = Some((vec![entry.path.clone()], dl));
                    ui.close_menu();
                }
            }
            for d in &drives_for_sendto {
                if ui.button(&d.name).clicked() {
                    actions.send_to = Some((vec![entry.path.clone()], PathBuf::from(&d.mount_point)));
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if ui.button("Copy").clicked() {
            actions.copy = Some(vec![entry.path.clone()]);
            ui.close_menu();
        }
        if ui.button("Cut").clicked() {
            actions.cut = Some(vec![entry.path.clone()]);
            ui.close_menu();
        }
        if app.clipboard.is_some() && ui.button("Paste Here").clicked() {
            actions.paste = true;
            ui.close_menu();
        }
        if ui.button("Rename (F2)").clicked() {
            actions.rename = Some((entry.path.clone(), entry.name.clone()));
            ui.close_menu();
        }
        if ui.button("Copy Full Path").clicked() {
            actions.copy_path = Some(entry.path.to_string_lossy().to_string());
            ui.close_menu();
        }
        ui.separator();
        if ui.button(RichText::new("Move to Recycle Bin").color(WARNING)).clicked() {
            actions.trash = Some(vec![TrashMoveRequest {
                path: entry.path.to_string_lossy().to_string(),
                name: entry.name.clone(),
                size_bytes: entry.size_bytes,
                category: "Explorer".into(),
            }]);
            ui.close_menu();
        }
        if ui.button("Reveal in Windows Explorer").clicked() {
            actions.reveal = Some(entry.path.clone());
            ui.close_menu();
        }
        if ui.button("Properties").clicked() {
            actions.properties = Some(entry.path.clone());
            ui.close_menu();
        }
    });
}

fn apply_actions(app: &mut FuckExplorerApp, ctx: &egui::Context, actions: PendingActions) {
    if let Some(col) = actions.sort {
        let tab = &mut app.tabs[app.active_tab];
        if tab.sort_col == col {
            tab.sort_dir = match tab.sort_dir {
                SortDir::Asc => SortDir::Desc,
                SortDir::Desc => SortDir::Asc,
            };
        } else {
            tab.sort_col = col;
            tab.sort_dir = SortDir::Asc;
        }
        explorer::sort_entries(&mut tab.entries, tab.sort_col, tab.sort_dir);
    }
    if let Some(p) = actions.open {
        if p.is_dir() {
            app.navigate_to(p);
        } else if let Err(e) = explorer::open_path(&p) {
            app.set_toast(e, true);
        }
    }
    if let Some(p) = actions.new_tab {
        app.new_tab(p);
    }
    if let Some(p) = actions.reveal {
        if let Err(e) = explorer::reveal_in_windows_explorer(&p) {
            app.set_toast(e, true);
        }
    }
    if let Some(p) = actions.terminal {
        if let Err(e) = explorer::open_terminal_here(&p) {
            app.set_toast(e, true);
        }
    }
    if let Some(paths) = actions.copy {
        app.clipboard = Some(FileClipboard { op: ClipboardOp::Copy, paths });
        app.set_toast("Copied to clipboard".into(), false);
    }
    if let Some(paths) = actions.cut {
        app.clipboard = Some(FileClipboard { op: ClipboardOp::Cut, paths });
        app.set_toast("Cut to clipboard".into(), false);
    }
    if actions.paste {
        app.paste_into_current_tab(ctx);
    }
    if let Some((path, name)) = actions.rename {
        app.modal = Some(AppModal::Rename { path, new_name: name });
    }
    if let Some(path_str) = actions.copy_path {
        ctx.copy_text(path_str);
        app.set_toast("Copied full path".into(), false);
    }
    if let Some(reqs) = actions.trash {
        app.start_move_to_trash(reqs, ctx);
    }
    if let Some(p) = actions.toggle_pin {
        app.toggle_pin_folder(&p);
    }
    if let Some((archive, into_sub)) = actions.extract {
        app.set_toast("Extracting archive...".into(), false);
        app.spawn_bg_action(ctx, move || {
            let dest = explorer::extract_archive(&archive, into_sub)?;
            Ok(format!("Extracted to {}", dest.display()))
        });
    }
    if let Some(paths) = actions.compress {
        app.set_toast("Compressing to ZIP...".into(), false);
        app.spawn_bg_action(ctx, move || {
            let zip = explorer::compress_to_zip(&paths)?;
            Ok(format!("Created {}", zip.file_name().unwrap_or_default().to_string_lossy()))
        });
    }
    if let Some(img) = actions.set_wallpaper {
        match explorer::set_desktop_wallpaper(&img) {
            Ok(()) => app.set_toast("Desktop background updated".into(), false),
            Err(e) => app.set_toast(e, true),
        }
    }
    if let Some((paths, dest)) = actions.send_to {
        app.set_toast(format!("Sending to {}...", dest.display()), false);
        app.spawn_bg_action(ctx, move || {
            let n = explorer::send_to_folder(&paths, &dest)?;
            Ok(format!("Sent {} item(s) to {}", n, dest.display()))
        });
    }
    if let Some(target) = actions.desktop_shortcut {
        app.spawn_bg_action(ctx, move || {
            explorer::create_desktop_shortcut(&target)?;
            Ok("Created Desktop shortcut".to_string())
        });
    }
    if let Some(p) = actions.properties {
        if let Err(e) = explorer::show_properties_dialog(&p) {
            app.set_toast(e, true);
        }
    }
}

pub fn show_global_search(app: &mut FuckExplorerApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.horizontal(|ui| {
        ui.heading("Instant Search");
        ui.add_space(10.0);
        ui.label(
            RichText::new(format!(
                "{} matches in {:.2} ms ({} indexed)",
                app.search_results.total_matches,
                app.search_results.elapsed_ms,
                app.search_results.indexed_count
            ))
            .color(TEXT_MUTED)
            .size(12.0),
        );
    });
    ui.add_space(6.0);

    let mut trigger_search = false;
    ui.horizontal(|ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut app.search_query)
                .hint_text("Type filename, path, folder:, file:, ext:mp4 ...")
                .desired_width((ui.available_width() - 120.0).max(200.0)),
        );
        if app.focus_global_search {
            resp.request_focus();
            app.focus_global_search = false;
        }
        if resp.changed() {
            trigger_search = true;
        }
        if ui.button("Rebuild Index").clicked() {
            app.start_reindex(ctx);
        }
    });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (id, label) in [
            ("all", "All"),
            ("folders", "Folders"),
            ("files", "Files"),
            ("video", "Video"),
            ("image", "Images"),
            ("docs", "Docs"),
            ("code", "Code"),
            ("archive", "Archives"),
        ] {
            if ui.selectable_label(app.search_category == id, label).clicked() {
                app.search_category = id.to_string();
                trigger_search = true;
            }
        }
        ui.separator();
        if ui.selectable_label(app.search_drive == "ALL", "All Drives").clicked() {
            app.search_drive = "ALL".to_string();
            trigger_search = true;
        }
        for d in app
            .drives
            .iter()
            .map(|d| d.mount_point.trim_end_matches('\\').to_uppercase())
            .collect::<Vec<_>>()
        {
            if ui.selectable_label(app.search_drive == d, &d).clicked() {
                app.search_drive = d;
                trigger_search = true;
            }
        }
    });

    if trigger_search {
        app.run_search();
    }

    ui.separator();

    let hits = app.search_results.hits.clone();
    let mut jump_to: Option<(PathBuf, PathBuf)> = None;
    let mut open_direct: Option<PathBuf> = None;
    let mut reveal: Option<PathBuf> = None;

    TableBuilder::new(ui)
        .striped(false)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::initial(260.0).at_least(150.0))
        .column(Column::remainder().at_least(220.0))
        .column(Column::initial(90.0))
        .column(Column::initial(120.0))
        .header(22.0, |mut header| {
            header.col(|ui| { ui.label(RichText::new("Name").size(11.5).color(TEXT_MUTED)); });
            header.col(|ui| { ui.label(RichText::new("Folder").size(11.5).color(TEXT_MUTED)); });
            header.col(|ui| { ui.label(RichText::new("Size").size(11.5).color(TEXT_MUTED)); });
            header.col(|ui| { ui.label(RichText::new("Modified").size(11.5).color(TEXT_MUTED)); });
        })
        .body(|body| {
            body.rows(22.0, hits.len(), |mut row| {
                let hit = &hits[row.index()];
                row.col(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    if hit.is_dir {
                        icons::draw_folder_icon(ui.painter(), icon_rect);
                    } else {
                        icons::draw_file_icon(ui.painter(), icon_rect, &hit.extension);
                    }
                    let r = ui.selectable_label(false, RichText::new(&hit.name).size(12.5));
                    if r.clicked() {
                        jump_to = Some((PathBuf::from(&hit.parent_dir), PathBuf::from(&hit.path)));
                    }
                    if r.double_clicked() {
                        open_direct = Some(PathBuf::from(&hit.path));
                    }
                    r.context_menu(|ui| {
                        if ui.button("Open in Explorer Tab").clicked() {
                            jump_to = Some((PathBuf::from(&hit.parent_dir), PathBuf::from(&hit.path)));
                            ui.close_menu();
                        }
                        if ui.button("Open Directly").clicked() {
                            open_direct = Some(PathBuf::from(&hit.path));
                            ui.close_menu();
                        }
                        if ui.button("Reveal in Windows Explorer").clicked() {
                            reveal = Some(PathBuf::from(&hit.path));
                            ui.close_menu();
                        }
                        if ui.button("Copy Full Path").clicked() {
                            ctx.copy_text(hit.path.clone());
                            ui.close_menu();
                        }
                    });
                });
                row.col(|ui| {
                    ui.label(RichText::new(&hit.parent_dir).color(TEXT_MUTED).size(11.5));
                });
                row.col(|ui| {
                    let s = if hit.is_dir { String::new() } else { theme::format_bytes(hit.size_bytes) };
                    ui.label(RichText::new(s).color(TEXT_MUTED).size(11.5));
                });
                row.col(|ui| {
                    ui.label(RichText::new(theme::format_timestamp(hit.modified_secs)).color(TEXT_MUTED).size(11.5));
                });
            });
        });

    if let Some((parent, full)) = jump_to {
        app.active_view = ActiveView::Explorer;
        app.navigate_to(parent);
        app.tabs[app.active_tab].selected.clear();
        app.tabs[app.active_tab].selected.insert(full);
    }
    if let Some(p) = open_direct {
        if p.is_dir() {
            app.active_view = ActiveView::Explorer;
            app.navigate_to(p);
        } else {
            let _ = explorer::open_path(&p);
        }
    }
    if let Some(p) = reveal {
        let _ = explorer::reveal_in_windows_explorer(&p);
    }
}
