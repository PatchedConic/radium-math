//! Choosing what is numbered (STY-04, IMG-02).

use eframe::egui::{self, Id, Key, Modal};
use radium_core::design::Numbering;
use radium_core::edit::Action;

const SECTIONS: [(Option<u8>, &str); 3] = [
    (None, "No section numbers"),
    (Some(1), "From heading 1"),
    (Some(2), "From heading 2, if heading 1 is the title"),
];

pub struct NumberingDialog {
    numbering: Numbering,
    is_new: bool,
}

impl NumberingDialog {
    pub fn new(numbering: Numbering) -> NumberingDialog {
        NumberingDialog {
            numbering,
            is_new: true,
        }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("numbering")).show(context, |ui| {
            ui.heading("Numbering");
            ui.add_space(8.0);
            let numbering = &mut self.numbering;
            ui.checkbox(&mut numbering.equations, "Number the equations");
            ui.checkbox(
                &mut numbering.figures,
                "Number the figures that have a caption",
            );
            ui.add_space(8.0);
            ui.label("Sections");
            for (level, name) in SECTIONS {
                ui.radio_value(&mut numbering.sections, level, name);
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let set = ui.button("Set");
                // So that Enter works at once.
                if std::mem::take(&mut self.is_new) {
                    set.request_focus();
                }
                if set.clicked() {
                    answer = Some(Some(Action::SetNumbering(self.numbering)));
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }
}
