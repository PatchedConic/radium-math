//! Choosing how numbers are written, for the document or for some math (MTH-11).

use eframe::egui::{self, Button, ComboBox, DragValue, Id, Key, Modal};
use radium_core::edit::Action;
use radium_core::numfmt::{Digits, MAX_DIGITS, Notation, NumberFormat, format_number};

const NOTATIONS: [(Notation, &str); 4] = [
    (Notation::Auto, "Automatic"),
    (Notation::Fixed, "Fixed"),
    (Notation::Scientific, "Scientific"),
    (Notation::Engineering, "Engineering"),
];

/// Written in the chosen format, to show what it does.
const EXAMPLES: [f64; 3] = [12_345.678_9, 0.001_234_567, 9.876_543_21e8];

pub struct NumberDialog {
    numbers: NumberFormat,
    /// For some math and not the document. Then it can also go back to the
    /// document's format.
    is_block: bool,
    is_new: bool,
}

impl NumberDialog {
    pub fn for_document(numbers: NumberFormat) -> NumberDialog {
        NumberDialog {
            numbers,
            is_block: false,
            is_new: true,
        }
    }

    /// `own` is the format the math has now, if any, and `shared` the document's.
    pub fn for_block(own: Option<NumberFormat>, shared: NumberFormat) -> NumberDialog {
        NumberDialog {
            numbers: own.unwrap_or(shared),
            is_block: true,
            is_new: true,
        }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("numbers")).show(context, |ui| {
            ui.heading(if self.is_block {
                "Number format of this math"
            } else {
                "Number format of the document"
            });
            ui.add_space(8.0);
            self.show_choices(ui);
            ui.add_space(8.0);
            let examples = EXAMPLES.map(|value| self.example(value));
            ui.label(format!("Examples: {}", examples.join(",  ")));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let set = ui.button("Set format");
                // So that Enter works at once.
                if std::mem::take(&mut self.is_new) {
                    set.request_focus();
                }
                if set.clicked() {
                    answer = Some(Some(if self.is_block {
                        Action::SetBlockNumbers(Some(self.numbers))
                    } else {
                        Action::SetNumbers(self.numbers)
                    }));
                }
                let shared = Button::new("Use the document's format");
                if self.is_block && ui.add(shared).clicked() {
                    answer = Some(Some(Action::SetBlockNumbers(None)));
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }

    fn show_choices(&mut self, ui: &mut egui::Ui) {
        let (Digits::Significant(mut count) | Digits::Decimals(mut count)) = self.numbers.digits;
        let mut is_significant = matches!(self.numbers.digits, Digits::Significant(_));
        ui.horizontal(|ui| {
            let least = u8::from(is_significant);
            ui.add(DragValue::new(&mut count).range(least..=MAX_DIGITS));
            ui.radio_value(&mut is_significant, true, "significant figures");
            ui.radio_value(&mut is_significant, false, "decimals");
        });
        self.numbers.digits = if is_significant {
            Digits::Significant(count.max(1))
        } else {
            Digits::Decimals(count)
        };
        ui.add_space(4.0);
        let name = |notation| {
            let found = NOTATIONS.iter().find(|(other, _)| *other == notation);
            found.map_or("", |(_, name)| name)
        };
        ComboBox::from_label("notation")
            .selected_text(name(self.numbers.notation))
            .show_ui(ui, |ui| {
                for (notation, name) in NOTATIONS {
                    ui.selectable_value(&mut self.numbers.notation, notation, name);
                }
            });
    }

    fn example(&self, value: f64) -> String {
        let number = format_number(value, self.numbers);
        match number.exponent {
            Some(exponent) => format!("{} × 10^{exponent}", number.digits),
            None => number.digits,
        }
    }
}
