//! Turns the document into typeset images with Typst.
//!
//! No window, no files, no network (plan Section 11).

mod block;
mod math;
mod page;
mod picture;
mod positions;
mod text;
mod world;

pub use block::{BlockContent, BlockLayout, PAGE_WIDTH, Positions, layout_block};
pub use page::MARGIN;
pub use picture::{Image, Picture};
pub use positions::{Area, CaretRect, Direction, Point};
