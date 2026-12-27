//! The Radium Math window: input, drawing, files and threads (plan Section 11).

// Release builds on Windows open without a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "app is the only crate that may use files and processes (Section 11)"
)]

mod app;
mod calc_thread;
mod canvas;
mod commands;
mod strip;
mod unit_menu;

use eframe::egui;

use app::RadiumApp;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 800.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "Radium Math",
        options,
        Box::new(|creation| Ok(Box::new(RadiumApp::new(&creation.egui_ctx)))),
    )
}
