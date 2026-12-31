//! Choosing the size and place of an image (IMG-03).

use eframe::egui::{self, Id, Key, Modal, Slider};
use radium_core::edit::Action;
use radium_core::image::{Align, ImageStyle, MIN_IMAGE_WIDTH};

const PLACES: [(Align, &str); 3] = [
    (Align::Left, "Left"),
    (Align::Center, "Center"),
    (Align::Right, "Right"),
];

pub struct ImageDialog {
    style: ImageStyle,
    is_new: bool,
}

impl ImageDialog {
    pub fn new(style: ImageStyle) -> ImageDialog {
        ImageDialog {
            style,
            is_new: true,
        }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("image")).show(context, |ui| {
            ui.heading("Size and place of the image");
            ui.add_space(8.0);
            let width = Slider::new(&mut self.style.width, MIN_IMAGE_WIDTH..=100).suffix(" %");
            ui.add(width.text("of the text width"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (align, name) in PLACES {
                    ui.radio_value(&mut self.style.align, align, name);
                }
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let set = ui.button("Set");
                // So that Enter works at once.
                if std::mem::take(&mut self.is_new) {
                    set.request_focus();
                }
                if set.clicked() {
                    answer = Some(Some(Action::SetImageStyle(self.style)));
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
