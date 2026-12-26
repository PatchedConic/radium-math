//! Turns the document into typeset images and PDF pages with Typst.
//!
//! No window, no files, no network (plan Section 11).

mod math;
mod page;
mod paged;
mod paragraph;
mod positions;
mod world;

pub use math::MathPositions;
pub use paged::{Paged, TEXT_WIDTH, canvas_breaks, paginate};
pub use positions::{Area, CaretRect, Direction, Point, PositionMap};
use radium_core::edit::Run;
use radium_core::math::MathRow;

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
    let image = draw(&page, pixels_per_pt);
    Ok(ParagraphLayout { image, positions })
}

pub struct MathLayout {
    pub image: Image,
    pub positions: MathPositions,
}

/// Typesets one math expression on a single line, as wide as it needs.
pub fn layout_math(row: &MathRow, pixels_per_pt: f64) -> Result<MathLayout, String> {
    let (page, positions) = math::layout(row)?;
    let image = draw(&page, pixels_per_pt);
    Ok(MathLayout { image, positions })
}

fn draw(page: &typst_layout::Page, pixels_per_pt: f64) -> Image {
    let options = typst_render::RenderOptions {
        pixel_per_pt: pixels_per_pt.into(),
        render_bleed: false,
    };
    let pixels = typst_render::render(page, &options);
    Image {
        width: pixels.width() as usize,
        height: pixels.height() as usize,
        rgba: pixels.take(),
    }
}
