//! The Radium Math window: input, drawing, files and threads (plan Section 11).

// Release builds on Windows open without a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "app is the only crate that may use files and processes (Section 11)"
)]

mod caret_demo;

use eframe::egui;

use caret_demo::CaretDemo;

struct RadiumApp {
    demo: CaretDemo,
}

impl eframe::App for RadiumApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.demo.show(ui));
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Radium Math",
        eframe::NativeOptions::default(),
        Box::new(|_creation_context| {
            Ok(Box::new(RadiumApp {
                demo: CaretDemo::new(),
            }))
        }),
    )
}
