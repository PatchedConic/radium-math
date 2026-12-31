//! Writing the comment of an equation (STY-08).

use eframe::egui::{self, Id, Key, Modal, TextEdit};
use radium_core::edit::Action;

pub struct CommentDialog {
    written: String,
}

impl CommentDialog {
    pub fn new(comment: &str) -> CommentDialog {
        let written = comment.to_owned();
        CommentDialog { written }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("comment")).show(context, |ui| {
            ui.heading("Comment on this equation");
            ui.add_space(8.0);
            let edit = TextEdit::singleline(&mut self.written)
                .hint_text("Such as a reference: Shigley's, Eq. 3-68")
                .desired_width(400.0);
            let field = ui.add(edit);
            ui.add_space(4.0);
            ui.label("It is shown below the equation, at the right. Without text it is removed.");
            ui.add_space(12.0);
            let is_enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let buttons = ui.horizontal(|ui| [ui.button("Set"), ui.button("Cancel")]);
            let [set, cancel] = buttons.inner;
            if set.clicked() || is_enter {
                let comment = std::mem::take(&mut self.written);
                answer = Some(Some(Action::SetComment(comment)));
            } else if cancel.clicked() {
                answer = Some(None);
            }
            // So that typing can start at once.
            let responses = [&field, &set, &cancel];
            if !responses.iter().any(|response| response.has_focus()) {
                field.request_focus();
            }
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }
}
