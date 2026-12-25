//! Turns the document into typeset images and PDF pages with Typst.
//!
//! No window, no files, no network (plan Section 11).

mod paragraph;
mod positions;
mod world;

pub use positions::{Area, CaretRect, Direction, Point, PositionMap};
use radium_core::edit::Run;

/// Pixels as rows of red, green, blue and alpha bytes, with the colors already
/// multiplied by alpha.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub struct ParagraphLayout {
    pub image: Image,
    pub positions: PositionMap,
}

/// Typesets one paragraph. `width` is in Typst points (1/72 inch).
pub fn layout_paragraph(
    runs: &[Run],
    width: f64,
    pixels_per_pt: f64,
) -> Result<ParagraphLayout, String> {
    let (page, pieces) = paragraph::layout(runs, width)?;
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    let positions = PositionMap::new(&page.frame, &pieces, &text, width)?;
    let options = typst_render::RenderOptions {
        pixel_per_pt: pixels_per_pt.into(),
        render_bleed: false,
    };
    let pixels = typst_render::render(&page, &options);
    let image = Image {
        width: pixels.width() as usize,
        height: pixels.height() as usize,
        rgba: pixels.take(),
    };
    Ok(ParagraphLayout { image, positions })
}
