//! Choosing the theme, or making one (STY-02).

use eframe::egui::{self, ComboBox, DragValue, Grid, Id, Key, Modal};
use radium_core::design::{
    FontFamily, HalfPoints, MAX_HEADING_SIZE, MAX_LINE_SPACING, MAX_TEXT_SIZE, MIN_SIZE, THEMES,
    Theme,
};
use radium_core::edit::Action;

const FONTS: [(FontFamily, &str); 2] = [(FontFamily::Serif, "Serif"), (FontFamily::Sans, "Sans")];

pub struct ThemeDialog {
    theme: Theme,
    is_new: bool,
}

impl ThemeDialog {
    pub fn new(theme: Theme) -> ThemeDialog {
        ThemeDialog {
            theme,
            is_new: true,
        }
    }

    /// `None` while it is open, and then what to do, if anything.
    pub fn show(&mut self, context: &egui::Context) -> Option<Option<Action>> {
        let mut answer = None;
        Modal::new(Id::unique("theme")).show(context, |ui| {
            ui.heading("Theme of the document");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Start from");
                for (name, theme) in THEMES {
                    // It is marked until something is changed.
                    ui.selectable_value(&mut self.theme, theme, name);
                }
            });
            ui.separator();
            self.show_text(ui);
            ui.separator();
            self.show_headings(ui);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let set = ui.button("Set");
                // So that Enter works at once.
                if std::mem::take(&mut self.is_new) {
                    set.request_focus();
                }
                if set.clicked() {
                    answer = Some(Some(Action::SetTheme(self.theme)));
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(None))
    }

    fn show_text(&mut self, ui: &mut egui::Ui) {
        let theme = &mut self.theme;
        Grid::new("text").show(ui, |ui| {
            ui.label("Text");
            choose_font(ui, "text font", &mut theme.text_font);
            choose_size(ui, &mut theme.text_size, MAX_TEXT_SIZE);
            ui.end_row();
            ui.label("Line spacing");
            let spacing = DragValue::new(&mut theme.line_spacing).range(100..=MAX_LINE_SPACING);
            ui.add(spacing.suffix(" %"));
            ui.end_row();
            ui.label("Links");
            ui.color_edit_button_srgb(&mut theme.link_color.0);
            ui.end_row();
        });
    }

    fn show_headings(&mut self, ui: &mut egui::Ui) {
        let theme = &mut self.theme;
        Grid::new("headings").show(ui, |ui| {
            ui.label("Headings");
            choose_font(ui, "heading font", &mut theme.heading_font);
            ui.color_edit_button_srgb(&mut theme.heading_color.0);
            ui.end_row();
            for (index, heading) in theme.headings.iter_mut().enumerate() {
                ui.label(format!("Heading {}", index + 1));
                choose_size(ui, &mut heading.size, MAX_HEADING_SIZE);
                ui.checkbox(&mut heading.bold, "Bold");
                ui.checkbox(&mut heading.italic, "Italic");
                ui.end_row();
            }
        });
    }
}

fn choose_font(ui: &mut egui::Ui, id: &str, font: &mut FontFamily) {
    let name = |font| match font {
        FontFamily::Serif => FONTS[0].1,
        FontFamily::Sans => FONTS[1].1,
    };
    ComboBox::from_id_salt(id)
        .selected_text(name(*font))
        .show_ui(ui, |ui| {
            for (family, name) in FONTS {
                ui.selectable_value(font, family, name);
            }
        });
}

/// A size in points, in steps of a half.
fn choose_size(ui: &mut egui::Ui, size: &mut HalfPoints, max: HalfPoints) {
    let points = |size: HalfPoints| f64::from(size) / 2.0;
    let mut value = points(*size);
    let field = DragValue::new(&mut value)
        .range(points(MIN_SIZE)..=points(max))
        .speed(0.1)
        .max_decimals(1)
        .suffix(" pt");
    if ui.add(field).changed() {
        *size = (value * 2.0).round() as HalfPoints;
    }
}
