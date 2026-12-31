//! Choosing the section, equation or figure that a reference in the text leads to
//! (STY-04).

use eframe::egui::{self, Button, Id, Key, Modal, ScrollArea};
use radium_core::doc::{BlockId, Inline};
use radium_core::edit::Action;
use radium_core::numbering::Target;

const WIDTH: f32 = 420.0;
const LIST_HEIGHT: f32 = 320.0;

pub struct ReferenceDialog {
    targets: Vec<Target>,
    /// Where the reference at the caret leads now.
    current: Option<BlockId>,
    is_new: bool,
}

impl ReferenceDialog {
    pub fn new(targets: Vec<Target>, current: Option<BlockId>) -> ReferenceDialog {
        ReferenceDialog {
            targets,
            current,
            is_new: true,
        }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("reference")).show(context, |ui| {
            ui.set_width(WIDTH);
            ui.heading("Reference to");
            ui.add_space(8.0);
            if self.targets.is_empty() {
                ui.label(
                    "Nothing in this document has a number yet. Equations and sections get \
                     theirs in Document → Numbering…, and images when they have a caption.",
                );
            }
            // The arrow keys go through the buttons, and Enter chooses one.
            let area = ScrollArea::vertical().max_height(LIST_HEIGHT);
            area.show(ui, |ui| {
                for (index, target) in self.targets.iter().enumerate() {
                    let is_current = self.current == Some(target.id);
                    let text = format!("{}   {}", target.name, target.text);
                    let button = Button::selectable(is_current, text).truncate();
                    let response = ui.add(button);
                    let is_first = index == 0 && self.current.is_none();
                    if self.is_new && (is_first || is_current) {
                        response.request_focus();
                    }
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        let inline = Inline::Reference(target.id);
                        answer = Some(Some(Action::SetInline(inline)));
                    }
                }
            });
            self.is_new = false;
            ui.add_space(12.0);
            if ui.button("Cancel").clicked() {
                answer = Some(None);
            }
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }
}
