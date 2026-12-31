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
mod check_list;
mod commands;
mod dialogs;
mod files;
mod inline_dialog;
mod links;
mod number_dialog;
mod recovery;
mod session;
mod strip;
mod unit_menu;

use eframe::egui;

use app::RadiumApp;
use recovery::{INTERVAL, Recovery};

fn main() -> eframe::Result {
    // A document can be named on the command line, which is also how the operating
    // system opens a file with this app.
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let recovery = recovery::folder(|name| std::env::var_os(name));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 800.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "Radium Math",
        options,
        Box::new(|creation| {
            let recovery = Recovery::new(recovery.as_deref(), INTERVAL);
            Ok(Box::new(RadiumApp::new(&creation.egui_ctx, file, recovery)))
        }),
    )
}
