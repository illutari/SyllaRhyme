#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod phonetics;
mod theme;
mod ui;

use std::path::PathBuf;

use eframe::egui;

use crate::app::SyllaRhymeApp;

fn main() -> eframe::Result<()> {
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SyllaRhyme")
            .with_inner_size([920.0, 720.0])
            .with_min_inner_size([480.0, 360.0]),
        ..Default::default()
    };

    eframe::run_native(
        "SyllaRhyme",
        native_options,
        Box::new(move |_cc| Ok(Box::new(SyllaRhymeApp::new(initial_file)))),
    )
}
