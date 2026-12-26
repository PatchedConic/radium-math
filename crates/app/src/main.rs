//! The Radium Math window: input, drawing, files and threads (plan Section 11).

// Release builds on Windows open without a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "app is the only crate that may use files and processes (Section 11)"
)]

mod editor;
mod math_editor;

use eframe::egui;

use editor::Demo;
use math_editor::MathDemo;

/// The spike shows one demo at a time.
enum RadiumApp {
    Math(MathDemo),
    Paragraph(Demo),
}

impl eframe::App for RadiumApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                let math = matches!(self, Self::Math(_));
                if ui.selectable_label(math, "Math").clicked() {
                    *self = Self::Math(MathDemo::new());
                    ui.ctx().request_repaint();
                }
                if ui.selectable_label(!math, "Paragraph").clicked() {
                    *self = Self::Paragraph(Demo::new());
                    ui.ctx().request_repaint();
                }
            });
            ui.separator();
            match self {
                Self::Math(demo) => demo.show(ui),
                Self::Paragraph(demo) => demo.show(ui),
            }
        });
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Radium Math",
        eframe::NativeOptions::default(),
        Box::new(|_creation_context| Ok(Box::new(RadiumApp::Math(MathDemo::new())))),
    )
}
