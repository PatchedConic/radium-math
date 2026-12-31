//! Lays out one block: its picture, and where the caret can stand in it.

use std::panic::{AssertUnwindSafe, catch_unwind};

use radium_core::calc::Outcome;
use radium_core::design::{Design, PageSetup};
use radium_core::doc::{BlockId, BlockKind};
use radium_core::edit::{Covered, Place};
use typst_layout::Page;

use crate::image;
use crate::math::{self, MathPositions};
use crate::page::MARGIN;
use crate::picture::Picture;
use crate::positions::{Area, CaretRect, Direction, Point, TextPositions};
use crate::text;

/// The width of every text block in points (1/72 inch): that of the text on the page,
/// and the blank border around a block.
pub fn block_width(page: &PageSetup) -> f64 {
    page.text_width() + 2.0 * MARGIN
}

/// A block and what core has worked out about it.
#[derive(Debug, Clone, Copy)]
pub struct BlockContent<'a> {
    pub kind: &'a BlockKind,
    /// The number drawn with the block, such as `3.` or `Figure 3:`.
    pub number: Option<&'a str>,
    /// What the references in its text show. `None` for one that leads nowhere.
    pub references: &'a [(BlockId, Option<String>)],
    /// What to show beside a math block, or the live values in a text.
    pub outcome: &'a Outcome,
    pub design: &'a Design,
}

pub struct BlockLayout {
    pub picture: Picture,
    pub positions: Positions,
    /// Where the image is, in an image block.
    pub image: Option<Area>,
}

/// Maps places in a block to places on its picture, and back. Lengths are in
/// Typst points from the top left of the picture.
pub enum Positions {
    Text(TextPositions),
    Math(MathPositions),
}

/// Typesets one block. A failure or panic is an error for this block only
/// (REL-02).
pub fn layout_block(content: BlockContent, pixels_per_pt: f64) -> Result<BlockLayout, String> {
    contain(|| {
        let (page, positions) = typeset_block(content)?;
        let image = image::area(&page.frame);
        let picture = Picture::new(page, pixels_per_pt);
        Ok(BlockLayout {
            picture,
            positions,
            image,
        })
    })
}

/// The same for the canvas and for pages, so that the two agree (EXP-02).
pub(crate) fn typeset_block(content: BlockContent) -> Result<(Page, Positions), String> {
    let width = block_width(&content.design.page);
    match content.kind {
        BlockKind::Math { row, comment, .. } => {
            let theme = &content.design.theme;
            let (page, positions) =
                math::layout(row, content.outcome, content.number, comment, width, theme)?;
            Ok((page, Positions::Math(positions)))
        }
        BlockKind::Heading { .. }
        | BlockKind::Paragraph(_)
        | BlockKind::ListItem { .. }
        | BlockKind::Image { .. } => {
            let (page, positions) = text::layout(content, width)?;
            Ok((page, Positions::Text(positions)))
        }
    }
}

/// Runs `f`, turning a panic into an error. The next layout starts from new
/// values, so nothing half changed is seen.
pub(crate) fn contain<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("the typesetter failed on this block".into()))
}

impl Positions {
    /// Where to draw the caret. `None` if it is not a place in this block.
    pub fn caret_rect(&self, at: &Place) -> Option<CaretRect> {
        match (self, at) {
            (Positions::Text(map), Place::Text(at)) => map.caret_rect(*at),
            (Positions::Math(map), Place::Math(at)) => map.caret_rect(at),
            (Positions::Text(_), Place::Math(_)) | (Positions::Math(_), Place::Text(_)) => None,
        }
    }

    /// The caret position nearest to a point.
    pub fn hit(&self, point: Point) -> Place {
        match self {
            Positions::Text(map) => Place::Text(map.hit(point)),
            Positions::Math(map) => Place::Math(map.hit(point)),
        }
    }

    /// The caret one line up or down, as near as possible to `x`. `None` if there
    /// is no such line in this block.
    pub fn vertical(&self, at: &Place, x: f64, direction: Direction) -> Option<Place> {
        match (self, at) {
            (Positions::Text(map), Place::Text(at)) => {
                map.vertical(*at, x, direction).map(Place::Text)
            }
            (Positions::Math(map), Place::Math(at)) => {
                map.vertical(at, x, direction).map(Place::Math)
            }
            (Positions::Text(_), Place::Math(_)) | (Positions::Math(_), Place::Text(_)) => None,
        }
    }

    /// The start or end of the line that the caret is on. For math, of the whole
    /// expression.
    pub fn line_edge(&self, at: &Place, end: bool) -> Place {
        match (self, at) {
            (Positions::Text(map), Place::Text(at)) => Place::Text(map.line_edge(*at, end)),
            (Positions::Math(map), _) => Place::Math(map.edge(end)),
            (Positions::Text(_), Place::Math(_)) => at.clone(),
        }
    }

    /// The rectangles behind a selected part. None for a block covered whole,
    /// which the caller marks as one.
    pub fn areas(&self, covered: &Covered) -> Vec<Area> {
        match (self, covered) {
            (Positions::Text(map), Covered::Text(range)) => map.areas(range.clone()),
            (Positions::Math(map), Covered::Math(path, nodes)) => map.areas(path, nodes.clone()),
            (Positions::Text(_) | Positions::Math(_), _) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel_02_a_panic_in_one_block_is_an_error() {
        let result: Result<(), String> = contain(|| panic!("on purpose"));
        assert!(result.unwrap_err().contains("failed on this block"));
        assert_eq!(contain(|| Ok(1)), Ok(1));
    }
}
