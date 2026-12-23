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
        // On Linux/Wayland (e.g. Hyprland/Omarchy), the compositor already presents tear-free,
        // whereas EGL vsync (`eglSwapInterval(1)`) can block `eglSwapBuffers()` indefinitely
        // when a window is moved to an invisible workspace, causing compositor ping timeouts.
        // Keep vsync enabled on Windows/macOS.
        vsync: cfg!(not(target_os = "linux")),
        viewport: egui::ViewportBuilder::default()
            .with_app_id("syllarhyme")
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
