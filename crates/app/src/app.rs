//! The window: menus, the document, and what connects them.

use std::path::PathBuf;

use eframe::egui::{self, Button, CentralPanel, Frame, Panel, Theme, ViewportCommand};
use radium_core::doc::Document;
use radium_core::edit::{History, State};

use crate::calc_thread::CalcThread;
use crate::canvas::Canvas;
use crate::commands::{Command, MENUS};
use crate::dialogs;
use crate::recovery::Recovery;
use crate::session::{Session, Update};

pub struct RadiumApp {
    context: egui::Context,
    history: History,
    canvas: Canvas,
    calculation: CalcThread,
    session: Session,
    recovery: Recovery,
}

impl RadiumApp {
    /// Starts with a new document, or with `file`.
    pub fn new(context: &egui::Context, file: Option<PathBuf>, recovery: Recovery) -> RadiumApp {
        // The document is dark text on white paper, so the controls match it.
        context.set_theme(Theme::Light);
        let doc = Document::default();
        let mut app = RadiumApp {
            context: context.clone(),
            session: Session::new(&doc, Box::new(dialogs::show)),
            history: History::new(State::new(doc)),
            canvas: Canvas::new(),
            calculation: CalcThread::new(context),
            recovery,
        };
        if let Some(file) = file {
            let update = app.session.open_path(file, &mut app.history);
            app.apply(update);
        }
        app
    }

    fn apply(&mut self, update: Update) {
        if update.is_replaced {
            self.canvas.reset();
        }
        if let Some(message) = update.message {
            self.canvas.notify(message);
        }
    }

    fn run(&mut self, command: Command) {
        self.canvas.take_focus();
        if self.canvas.run(&mut self.history, command) {
            return;
        }
        let history = &mut self.history;
        let update = match command {
            Command::New => self.session.new_document(history),
            Command::Open => self.session.open(history),
            Command::Save => self.session.save(&history.state().doc),
            Command::SaveAs => self.session.save_as(),
            Command::Quit => self.session.quit(history),
            Command::Paste => {
                // The text arrives as an event in the next frame.
                let request = ViewportCommand::RequestPaste;
                self.context.send_viewport_cmd(request);
                Update::default()
            }
            // The canvas has done these.
            Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::Copy
            | Command::SelectAll
            | Command::Mark(_)
            | Command::Kind(_)
            | Command::Indent { .. }
            | Command::InsertMath
            | Command::MoveBlocks { .. }
            | Command::DeleteBlocks => Update::default(),
        };
        self.apply(update);
        // The session works on the next frame.
        self.context.request_repaint();
    }

    fn is_enabled(&self, command: Command) -> bool {
        match command {
            Command::Undo => self.history.can_undo(),
            Command::Redo => self.history.can_redo(),
            Command::Cut | Command::Copy => !self.history.state().selection.is_empty(),
            Command::New
            | Command::Open
            | Command::Save
            | Command::SaveAs
            | Command::Quit
            | Command::Paste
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
    /// Runs before `ui`, and also while the window is hidden.
    fn logic(&mut self, _context: &egui::Context, _frame: &mut eframe::Frame) {
        self.keep_copy();
    }

    fn on_exit(&mut self) {
        self.close();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.show(ui, Some(frame));
    }
}

impl RadiumApp {
    /// Keeps the copy for a crash up to date.
    fn keep_copy(&mut self) {
        let doc = &self.history.state().doc;
        let message = self.recovery.update(
            &self.context,
            doc,
            self.session.is_modified(doc),
            self.session.path(),
        );
        if let Some(message) = message {
            self.canvas.notify(message);
        }
    }

    fn close(&mut self) {
        let doc = &self.history.state().doc;
        let is_lost = self.session.is_modified(doc) && !self.session.may_quit();
        self.recovery
            .close(is_lost.then_some((doc, self.session.path())));
    }

    fn is_asking(&self) -> bool {
        self.recovery.is_asking() || self.session.is_asking()
    }

    /// Shows everything in the window. Tests call this without a window.
    fn show(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>) {
        let was_asking = self.is_asking();
        let update = self.session.update(&self.context, frame, &mut self.history);
        self.apply(update);
        match self.recovery.show_question(&self.context) {
            Some(Ok(restored)) => {
                let update = self.session.restore(restored, &mut self.history);
                self.apply(update);
            }
            Some(Err(message)) => self.canvas.notify(message),
            None => {}
        }
        if was_asking && !self.is_asking() {
            self.canvas.take_focus();
        }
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
            if self.is_asking() {
                self.canvas.leave_focus(ui);
            } else {
                self.canvas
                    .handle_input(ui, &mut self.history, self.calculation.outcomes());
            }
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
