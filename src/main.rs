#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod hotkeys;
mod icon_art;
mod ui;

use eframe::egui;

const ICON_SIZE: u32 = 256;

fn main() -> eframe::Result {
    let icon = egui::IconData {
        rgba: icon_art::render_icon(ICON_SIZE),
        width: ICON_SIZE,
        height: ICON_SIZE,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("EchoPad")
            .with_icon(icon)
            .with_decorations(false)
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([820.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "EchoPad",
        options,
        Box::new(|cc| Ok(Box::new(ui::EchoPadApp::new(cc)))),
    )
}
