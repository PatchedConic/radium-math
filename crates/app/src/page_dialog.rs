//! Choosing the paper and the margins (STY-01).

use eframe::egui::{self, DragValue, Grid, Id, Key, Modal};
use radium_core::design::{
    INCH, MAX_MARGIN, MILLIMETER, MIN_MARGIN, Micrometers, PageSetup, Paper,
};
use radium_core::edit::Action;

const PAPERS: [(Paper, &str); 2] = [
    (Paper::Letter, "Letter (8.5 × 11 in)"),
    (Paper::A4, "A4 (210 × 297 mm)"),
];

pub struct PageDialog {
    page: PageSetup,
    is_new: bool,
}

impl PageDialog {
    pub fn new(page: PageSetup) -> PageDialog {
        PageDialog { page, is_new: true }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("page")).show(context, |ui| {
            ui.heading("Page setup");
            ui.add_space(8.0);
            for (paper, name) in PAPERS {
                ui.radio_value(&mut self.page.paper, paper, name);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.page.is_landscape, false, "Portrait");
                ui.radio_value(&mut self.page.is_landscape, true, "Landscape");
            });
            ui.add_space(8.0);
            self.show_margins(ui);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let set = ui.button("Set");
                // So that Enter works at once.
                if std::mem::take(&mut self.is_new) {
                    set.request_focus();
                }
                if set.clicked() {
                    answer = Some(Some(Action::SetPage(self.page)));
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }

    /// The margins, in the unit that the paper is measured in.
    fn show_margins(&mut self, ui: &mut egui::Ui) {
        let (unit, suffix, decimals, speed) = match self.page.paper {
            Paper::Letter => (INCH, " in", 2, 0.01),
            Paper::A4 => (MILLIMETER, " mm", 1, 0.5),
        };
        let margins = &mut self.page.margins;
        let rows = [
            ("Left", &mut margins.left),
            ("Right", &mut margins.right),
            ("Top", &mut margins.top),
            ("Bottom", &mut margins.bottom),
        ];
        Grid::new("margins").show(ui, |ui| {
            for (name, margin) in rows {
                let label = ui.label(format!("{name} margin"));
                let range = in_unit(MIN_MARGIN, unit)..=in_unit(MAX_MARGIN, unit);
                let mut value = in_unit(*margin, unit);
                let field = DragValue::new(&mut value)
                    .range(range)
                    .speed(speed)
                    .max_decimals(decimals)
                    .suffix(suffix);
                if ui.add(field).labelled_by(label.id).changed() {
                    *margin = (value * f64::from(unit)).round() as Micrometers;
                }
                ui.end_row();
            }
        });
    }
}

fn in_unit(length: Micrometers, unit: Micrometers) -> f64 {
    f64::from(length) / f64::from(unit)
}
