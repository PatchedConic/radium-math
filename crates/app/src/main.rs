//! The Radium Math window: input, drawing, files and threads (plan Section 11).

// Release builds on Windows open without a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "app is the only crate that may use files and processes (Section 11)"
)]

mod document;
mod editor;
mod math_editor;
mod strip;

use eframe::egui;

use document::DocumentDemo;
use editor::Demo;
use math_editor::MathDemo;

/// The spike shows one demo at a time.
enum RadiumApp {
    Document(Box<DocumentDemo>),
    Math(MathDemo),
    Paragraph(Demo),
}

impl eframe::App for RadiumApp {
    fn raw_input_hook(&mut self, _context: &egui::Context, input: &mut egui::RawInput) {
        if let Self::Document(demo) = self {
            demo.before_frame(input);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                let document = matches!(self, Self::Document(_));
                let math = matches!(self, Self::Math(_));
                let paragraph = matches!(self, Self::Paragraph(_));
                if ui.selectable_label(document, "50 pages").clicked() {
                    *self = Self::Document(Box::new(DocumentDemo::new()));
                    ui.ctx().request_repaint();
                }
                if ui.selectable_label(math, "Math").clicked() {
                    *self = Self::Math(MathDemo::new());
                    ui.ctx().request_repaint();
                }
                if ui.selectable_label(paragraph, "Paragraph").clicked() {
                    *self = Self::Paragraph(Demo::new());
                    ui.ctx().request_repaint();
                }
            });
            ui.separator();
            match self {
                Self::Document(demo) => demo.show(ui, frame.info().cpu_usage),
                Self::Math(demo) => demo.show(ui),
                Self::Paragraph(demo) => demo.show(ui),
            }
        });
    }
}

fn main() -> eframe::Result {
    let mut document = DocumentDemo::new();
    // Measures at once, and prints the results in the terminal.
    if std::env::args().any(|argument| argument == "--measure") {
        document.start_measuring();
    }
    eframe::run_native(
        "Radium Math",
        eframe::NativeOptions::default(),
        Box::new(|_creation_context| Ok(Box::new(RadiumApp::Document(Box::new(document))))),
    )
}
