//! Filling in the title and other metadata, the headers and the footers (STY-03).

use eframe::egui::{self, Grid, Id, Key, Modal, TextEdit, vec2};
use radium_core::edit::Action;
use radium_core::info::{FIELDS, Info, MAX_FIELD};

pub struct InfoDialog {
    info: Info,
    is_new: bool,
}

impl InfoDialog {
    pub fn new(info: &Info) -> InfoDialog {
        InfoDialog {
            info: info.clone(),
            is_new: true,
        }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("info")).show(context, |ui| {
            ui.heading("Title, header and footer");
            ui.add_space(8.0);
            let mut is_entered = self.show_fields(ui);
            ui.separator();
            is_entered |= self.show_lines(ui);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Set").clicked() || is_entered {
                    answer = Some(Some(Action::SetInfo(Box::new(self.info.clone()))));
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }

    /// True if Enter was pressed in a field.
    fn show_fields(&mut self, ui: &mut egui::Ui) -> bool {
        let info = &mut self.info;
        let rows = [
            ("Title", &mut info.title),
            ("Document number", &mut info.number),
            ("Revision", &mut info.revision),
            ("Prepared by", &mut info.author),
            ("Checked by", &mut info.checker),
            ("Date", &mut info.date),
        ];
        let mut is_entered = false;
        Grid::new("fields").show(ui, |ui| {
            for (name, text) in rows {
                let label = ui.label(name);
                let field = ui.add(edit(text, name, 400.0)).labelled_by(label.id);
                // The first field, so that typing works at once.
                if std::mem::take(&mut self.is_new) {
                    field.request_focus();
                }
                is_entered |= is_enter(ui, &field);
                ui.end_row();
            }
        });
        is_entered
    }

    /// The header and the footer, in the same way.
    fn show_lines(&mut self, ui: &mut egui::Ui) -> bool {
        let info = &mut self.info;
        let mut is_entered = false;
        Grid::new("lines").show(ui, |ui| {
            for name in ["", "Left", "Middle", "Right"] {
                ui.label(name);
            }
            ui.end_row();
            for (name, parts) in [("Header", &mut info.header), ("Footer", &mut info.footer)] {
                let label = ui.label(name);
                for (place, part) in ["left", "middle", "right"].into_iter().zip(parts) {
                    let field = ui
                        .add(edit(part, &format!("{name} {place}"), 170.0))
                        .labelled_by(label.id);
                    is_entered |= is_enter(ui, &field);
                }
                ui.end_row();
            }
        });
        ui.label(format!("Fields: {}", FIELDS.join(" ")));
        if ui.button("Usual header and footer").clicked() {
            let texts = |texts: [&str; 3]| texts.map(str::to_owned);
            info.header = texts(["{title}", "", "{number}"]);
            info.footer = texts(["Revision {revision}", "{date}", "Page {page} of {pages}"]);
        }
        is_entered
    }
}

fn edit<'a>(text: &'a mut String, name: &str, width: f32) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .id(field_id(name))
        .char_limit(MAX_FIELD)
        // A grid offers only the width that the column already has.
        .min_size(vec2(width, 0.0))
}

/// The ID of the field with this name, such as `Title` or `Footer left`.
pub fn field_id(name: &str) -> Id {
    Id::unique(("info", name))
}

fn is_enter(ui: &egui::Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
}
