//! Turns the document into typeset images with Typst.
//!
//! No window, no files, no network (plan Section 11).

mod block;
mod image;
mod math;
mod page;
mod paged;
mod picture;
mod positions;
mod surround;
mod text;
mod world;

pub use block::{BlockContent, BlockLayout, Positions, block_width, layout_block};
pub use image::{image_from_pixels, read_image};
pub use page::MARGIN;
pub use paged::{PageBlock, PageStart, Pages};
pub use picture::{Image, Picture};
pub use positions::{Area, CaretRect, Direction, Point};
