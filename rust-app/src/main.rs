//! Aayush TV — native Windows desktop app (Rust + egui/eframe, glow renderer).
// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod app;
mod image_cache;
mod models;
mod player;
mod theme;
mod widgets;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Aayush TV")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Aayush TV",
        options,
        Box::new(|cc| Ok(Box::new(app::AayushTvApp::new(cc)))),
    )
}
