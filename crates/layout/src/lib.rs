//! Turns the document into typeset images and PDF pages with Typst.
//!
//! No window, no files, no network (plan Section 11).

mod math;
mod page;
mod paged;
mod paragraph;
mod picture;
mod positions;
mod world;

pub use math::MathPositions;
pub use paged::{Paged, TEXT_WIDTH, canvas_breaks, paginate};
pub use picture::{Image, Picture};
pub use positions::{Area, CaretRect, Direction, Point, PositionMap};
use radium_core::edit::Run;
use radium_core::math::MathRow;

pub struct ParagraphLayout {
    pub picture: Picture,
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
    let picture = Picture::new(page, pixels_per_pt);
    Ok(ParagraphLayout { picture, positions })
}

pub struct MathLayout {
    pub picture: Picture,
    pub positions: MathPositions,
}

/// Typesets one math expression on a single line, as wide as it needs.
pub fn layout_math(row: &MathRow, pixels_per_pt: f64) -> Result<MathLayout, String> {
    let (page, positions) = math::layout(row)?;
    let picture = Picture::new(page, pixels_per_pt);
    Ok(MathLayout { picture, positions })
}
