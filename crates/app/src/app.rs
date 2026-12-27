//! The window: menus, the document, and what connects them.

use eframe::egui::{self, Button, CentralPanel, Frame, Panel, Theme, ViewportCommand};
use radium_core::doc::Document;
use radium_core::edit::{History, State};

use crate::calc_thread::CalcThread;
use crate::canvas::Canvas;
use crate::commands::{Command, MENUS};

pub struct RadiumApp {
    context: egui::Context,
    history: History,
    canvas: Canvas,
    calculation: CalcThread,
}

impl RadiumApp {
    pub fn new(context: &egui::Context) -> RadiumApp {
        // The document is dark text on white paper, so the controls match it.
        context.set_theme(Theme::Light);
        RadiumApp {
            context: context.clone(),
            history: History::new(State::new(Document::default())),
            canvas: Canvas::new(),
            calculation: CalcThread::new(context),
        }
    }

    fn run(&mut self, command: Command) {
        self.canvas.take_focus();
        if self.canvas.run(&mut self.history, command) {
            return;
        }
        if command == Command::Paste {
            // The text arrives as an event in the next frame.
            self.context
                .send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    }

    fn is_enabled(&self, command: Command) -> bool {
        match command {
            Command::Undo => self.history.can_undo(),
            Command::Redo => self.history.can_redo(),
            Command::Cut | Command::Copy => !self.history.state().selection.is_empty(),
            Command::Paste
            | Command::SelectAll
            | Command::Mark(_)
            | Command::Kind(_)
            | Command::Indent { .. }
            | Command::InsertMath
            | Command::MoveBlocks { .. }
            | Command::DeleteBlocks => true,
        }
    }

    fn show_menus(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let mut chosen = None;
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in &MENUS {
                ui.menu_button(menu.title, |ui| {
                    for (i, group) in menu.groups.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        for entry in *group {
                            let mut button = Button::new(entry.name);
                            if let Some(shortcut) = &entry.shortcut {
                                button = button.shortcut_text(ui.ctx().format_shortcut(shortcut));
                            }
                            let enabled = self.is_enabled(entry.command);
                            if ui.add_enabled(enabled, button).clicked() {
                                chosen = Some(entry.command);
                                ui.close();
                            }
                        }
                    }
                });
            }
        });
        chosen
    }
}

impl eframe::App for RadiumApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl RadiumApp {
    /// Shows everything in the window. Tests call this without a window.
    fn show(&mut self, ui: &mut egui::Ui) {
        let chosen = Panel::top("menus").show(ui, |ui| self.show_menus(ui)).inner;
        if let Some(command) = chosen {
            self.run(command);
        }
        if let Some(message) = self.canvas.notice().map(str::to_owned) {
            Panel::bottom("notice").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Dismiss").clicked() {
                        self.canvas.dismiss_notice();
                    }
                    ui.label(message);
                });
            });
        }
        CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            self.canvas
                .handle_input(ui, &mut self.history, self.calculation.outcomes());
            for command in self.canvas.take_requests() {
                self.run(command);
            }
            self.calculation.update(&self.history.state().doc);
            self.canvas
                .show(ui, &mut self.history, self.calculation.outcomes());
            // The mouse can move blocks too.
            if self.calculation.is_outdated(&self.history.state().doc) {
                ui.ctx().request_repaint();
            }
        });
    }
}

#[cfg(test)]
mod tests;
