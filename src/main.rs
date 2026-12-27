#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod explorer;
mod icons;
mod indexer;
mod launcher;
mod models;
mod purge;
mod theme;
mod thumbnails;
mod ui;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("fuckwindowsexplorer — Fast Explorer & Purge"),
        ..Default::default()
    };

    eframe::run_native(
        "fuckwindowsexplorer",
        options,
        Box::new(|cc| Ok(Box::new(app::FuckExplorerApp::new(cc)))),
    )
}
