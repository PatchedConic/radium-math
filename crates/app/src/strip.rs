//! Shows the visible part of a typeset block (spike, M1-T4).

use std::ops::Range;

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};
use radium_layout::Picture;

/// Drawn above and below the visible rows, as a share of the visible height, so
/// that a short scroll needs no new image.
const MARGIN: f32 = 0.25;

/// The part of a block that has an image now.
#[derive(Default)]
pub struct Strip {
    drawn: Option<(Range<usize>, TextureHandle)>,
}

impl Strip {
    /// Paints the visible part of `picture`, which fills `area`.
    pub fn paint(&mut self, ui: &egui::Ui, picture: &Picture, area: Rect) -> Result<(), String> {
        let scale = ui.ctx().pixels_per_point();
        let window = ui.clip_rect();
        let visible = window.intersect(area);
        if !visible.is_positive() {
            return Ok(());
        }
        let height = picture.height();
        // Whole rows, never outside the picture.
        let rows = |top: f32, bottom: f32| {
            let first = ((top - area.top()) * scale).floor().max(0.0) as usize;
            let last = ((bottom - area.top()) * scale).ceil().max(0.0) as usize;
            first.min(height)..last.min(height)
        };
        let needed = rows(visible.top(), visible.bottom());
        let covers = |have: &Range<usize>| have.start <= needed.start && needed.end <= have.end;
        if !self.drawn.as_ref().is_some_and(|(have, _)| covers(have)) {
            // A block that fits in the window is drawn once, whole.
            let wanted = if area.height() <= window.height() {
                0..height
            } else {
                let margin = window.height() * MARGIN;
                rows(visible.top() - margin, visible.bottom() + margin)
            };
            let limit = ui.input(|input| input.max_texture_side);
            if picture.width().max(wanted.len()) > limit {
                return Err("this block is too large to draw".into());
            }
            let image = picture.draw(wanted.clone());
            let size = [image.width, image.height];
            let image = ColorImage::from_rgba_premultiplied(size, &image.rgba);
            let texture = ui
                .ctx()
                .load_texture("block", image, TextureOptions::LINEAR);
            self.drawn = Some((wanted, texture));
        }
        if let Some((have, texture)) = &self.drawn {
            let top_left = area.min + vec2(0.0, have.start as f32 / scale);
            let size = vec2(area.width(), have.len() as f32 / scale);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let rect = Rect::from_min_size(top_left, size);
            ui.painter()
                .image(texture.id(), rect, whole, Color32::WHITE);
        }
        Ok(())
    }

    /// The rows that have an image.
    #[cfg(test)]
    pub fn rows(&self) -> Range<usize> {
        self.drawn.as_ref().map_or(0..0, |(rows, _)| rows.clone())
    }
}
