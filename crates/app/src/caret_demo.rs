//! Shows one paragraph and steps a caret through it (spike, M1-T1).

use eframe::egui::{
    self, Color32, ColorImage, Key, Modifiers, Rect, Sense, TextureHandle, TextureOptions, pos2,
    vec2,
};
use radium_layout::{PositionMap, Run, layout_paragraph};

/// Screen units per Typst point, so that 11 pt text is easy to read.
const ZOOM: f32 = 1.6;

/// A laid-out paragraph, and the width and scale it was made for.
struct Shown {
    width: f32,
    pixels_per_point: f32,
    texture: TextureHandle,
    positions: PositionMap,
}

pub struct CaretDemo {
    samples: Vec<(&'static str, Vec<Run>)>,
    selected: usize,
    /// Index into the list of caret positions.
    caret: usize,
    shown: Option<Result<Shown, String>>,
}

fn run(text: &str, bold: bool) -> Run {
    Run {
        text: text.into(),
        bold,
    }
}

impl CaretDemo {
    pub fn new() -> Self {
        let mixed = vec![
            run("The bracket carries the full thrust load, so its ", false),
            run("bending stress must stay below the yield strength", true),
            run(
                " of the material. Resize the window to rewrap this office caf\u{e9} text, \
                 and use the arrow keys to move the caret through every position.",
                false,
            ),
        ];
        Self {
            samples: vec![
                ("Mixed", mixed),
                (
                    "Trailing spaces",
                    vec![run("Five spaces follow.     ", false)],
                ),
                ("Empty", Vec::new()),
            ],
            selected: 0,
            caret: 0,
            shown: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        // Taken before the buttons see them, which would move the focus instead.
        let (left, right) = ui.input_mut(|input| {
            (
                input.count_and_consume_key(Modifiers::NONE, Key::ArrowLeft),
                input.count_and_consume_key(Modifiers::NONE, Key::ArrowRight),
            )
        });

        ui.horizontal(|ui| {
            for (index, (name, _)) in self.samples.iter().enumerate() {
                if ui.selectable_label(self.selected == index, *name).clicked() {
                    self.selected = index;
                    self.caret = 0;
                    self.shown = None;
                }
            }
        });

        let width = ui.available_width().max(80.0);
        let pixels_per_point = ui.ctx().pixels_per_point();
        let current = matches!(&self.shown, Some(Ok(shown))
            if shown.width == width && shown.pixels_per_point == pixels_per_point);
        // A failed layout is not retried until the sample changes.
        if !current && !matches!(self.shown, Some(Err(_))) {
            let runs = &self.samples[self.selected].1;
            self.shown = Some(lay_out(ui.ctx(), runs, width, pixels_per_point));
        }
        let shown = match &self.shown {
            Some(Ok(shown)) => shown,
            Some(Err(message)) => {
                ui.colored_label(Color32::RED, message);
                return;
            }
            None => return,
        };

        let carets = shown.positions.carets();
        self.caret = (self.caret + right)
            .saturating_sub(left)
            .min(carets.len().saturating_sub(1));
        let caret = carets[self.caret];

        let size = shown.texture.resolution_vec2() / pixels_per_point;
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(shown.texture.id(), area, whole, Color32::WHITE);
        if let Some(rect) = shown.positions.caret_rect(caret) {
            let top_left = area.min + vec2(rect.x as f32, rect.top as f32) * ZOOM;
            let height = (rect.bottom - rect.top) as f32 * ZOOM;
            let bar = Rect::from_min_size(top_left, vec2(1.5, height));
            ui.painter().rect_filled(bar, 0.0, Color32::BLUE);
        }
        ui.label(format!(
            "Position {} of {}: byte {}, {:?}",
            self.caret + 1,
            carets.len(),
            caret.byte,
            caret.side
        ));
    }
}

fn lay_out(
    ctx: &egui::Context,
    runs: &[Run],
    width: f32,
    pixels_per_point: f32,
) -> Result<Shown, String> {
    let layout = layout_paragraph(
        runs,
        f64::from(width / ZOOM),
        f64::from(ZOOM * pixels_per_point),
    )?;
    let size = [layout.image.width, layout.image.height];
    let image = ColorImage::from_rgba_premultiplied(size, &layout.image.rgba);
    Ok(Shown {
        width,
        pixels_per_point,
        texture: ctx.load_texture("paragraph", image, TextureOptions::LINEAR),
        positions: layout.positions,
    })
}
