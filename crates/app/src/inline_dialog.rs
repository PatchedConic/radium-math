//! Writing math, or the name of a live value, that stands in a line of text
//! (TXT-03, TXT-04).

use eframe::egui::{self, Button, Id, Key, Modal, TextEdit};
use radium_core::doc::Inline;

pub struct InlineDialog {
    written: String,
    is_value: bool,
    /// Whether it changes one that is there already.
    is_change: bool,
}

impl InlineDialog {
    pub fn new(inline: Option<&Inline>) -> InlineDialog {
        let (written, is_value) = match inline {
            Some(Inline::Math(row)) => (row.to_string(), false),
            Some(Inline::Value(name)) => (name.to_string(), true),
            // A reference has a dialog of its own, and stays as it is.
            Some(Inline::Reference(_)) | None => (String::new(), false),
        };
        InlineDialog {
            written,
            is_value,
            is_change: matches!(inline, Some(Inline::Math(_) | Inline::Value(_))),
        }
    }

    /// `None` while it is open, and then what to insert, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Inline>> {
        let mut answer = None;
        Modal::new(Id::unique("inline")).show(context, |ui| {
            ui.heading("Math in text");
            ui.add_space(8.0);
            let choices = ui.horizontal(|ui| {
                let math = ui.radio_value(&mut self.is_value, false, "Math, only shown");
                [
                    math,
                    ui.radio_value(&mut self.is_value, true, "Value of a name"),
                ]
            });
            let [math, value] = choices.inner;
            ui.add_space(4.0);
            let hint = if self.is_value {
                "sigma_max"
            } else {
                "sigma = F/A"
            };
            let edit = TextEdit::singleline(&mut self.written)
                .hint_text(hint)
                .desired_width(400.0);
            let field = ui.add(edit);
            let inline = self.read();
            ui.add_space(4.0);
            ui.label(match (&inline, self.is_value) {
                (Some(Inline::Math(row) | Inline::Value(row)), _) => row.to_string(),
                (Some(Inline::Reference(_)) | None, true) => {
                    "This must be one name that is defined above.".to_owned()
                }
                (Some(Inline::Reference(_)) | None, false) => {
                    "Units stand in braces, as in 5{kN}, and long parts of a fraction in \
                     parentheses, as in (a+b)/(2*c)."
                        .to_owned()
                }
            });
            ui.add_space(12.0);
            let is_enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let buttons = ui.horizontal(|ui| {
                let name = if self.is_change { "Change" } else { "Insert" };
                [
                    ui.add_enabled(inline.is_some(), Button::new(name)),
                    ui.button("Cancel"),
                ]
            });
            let [set, cancel] = buttons.inner;
            if (set.clicked() || is_enter) && inline.is_some() {
                answer = Some(inline);
            } else if cancel.clicked() {
                answer = Some(None);
            }
            // So that typing can start at once.
            if ![&math, &value, &field, &set, &cancel]
                .iter()
                .any(|response| response.has_focus())
            {
                field.request_focus();
            }
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }

    fn read(&self) -> Option<Inline> {
        if self.is_value {
            Inline::value(&self.written)
        } else {
            Inline::math(&self.written)
        }
    }
}
