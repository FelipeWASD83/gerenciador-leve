#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fmt;
mod gpu;
mod i18n;
mod monitor;
mod settings;
mod theme;
mod winutil;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Gerenciador Leve")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([780.0, 480.0])
            .with_icon(theme::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Gerenciador Leve",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
