//! Draws a typeset block, or only some of its pixel rows.
//!
//! A long paragraph can be many screens tall. Drawing all of it for every
//! keystroke is too slow, so the app asks for the rows it shows.

use std::ops::Range;

use typst::layout::{Abs, Frame, FrameItem, Point, Size, Transform};
use typst_layout::Page;

use crate::block::contain;

/// Pixels as rows of red, green, blue and alpha bytes, with the colors already
/// multiplied by alpha.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// A typeset block, ready to be drawn.
pub struct Picture {
    page: Page,
    pixels_per_pt: f64,
}

impl Picture {
    pub(crate) fn new(page: Page, pixels_per_pt: f64) -> Self {
        Self {
            page,
            pixels_per_pt,
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.pixels(self.page.frame.width())
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.pixels(self.page.frame.height())
    }

    fn pixels(&self, length: Abs) -> usize {
        (length.to_pt() * self.pixels_per_pt).round().max(1.0) as usize
    }

    /// Draws the given pixel rows, counted from the top of the block. A panic is
    /// an error for this block only (REL-02).
    pub fn draw(&self, rows: Range<usize>) -> Result<Image, String> {
        contain(|| Ok(self.render(rows)))
    }

    fn render(&self, rows: Range<usize>) -> Image {
        let points = |rows: usize| Abs::pt(rows as f64 / self.pixels_per_pt);
        let full = &self.page.frame;
        // The same page moved up, on a frame that ends below the last row.
        let mut strip = Frame::soft(Size::new(full.width(), points(rows.len())));
        add_visible(full, Point::with_y(-points(rows.start)), &mut strip);
        let page = Page {
            frame: strip,
            ..self.page.clone()
        };
        let options = typst_render::RenderOptions {
            pixel_per_pt: self.pixels_per_pt.into(),
            render_bleed: false,
        };
        let pixels = typst_render::render(&page, &options);
        Image {
            width: pixels.width() as usize,
            height: pixels.height() as usize,
            rgba: pixels.take(),
        }
    }
}

/// Copies the parts of `frame` that show on `strip`. `origin` is where the frame
/// begins on it. Typst would spend time on every letter, even those outside.
fn add_visible(frame: &Frame, origin: Point, strip: &mut Frame) {
    for (position, item) in frame.items() {
        let position = origin + *position;
        match item {
            FrameItem::Group(group)
                if group.transform == Transform::identity() && group.clip.is_none() =>
            {
                add_visible(&group.frame, position, strip);
            }
            FrameItem::Text(text) => {
                // No letter reaches two font sizes from its baseline.
                let reach = text.size * 2.0;
                if position.y + reach > Abs::zero() && position.y - reach < strip.height() {
                    strip.push(position, item.clone());
                }
            }
            FrameItem::Group(_)
            | FrameItem::Shape(..)
            | FrameItem::Image(..)
            | FrameItem::Link(..)
            | FrameItem::Tag(_) => strip.push(position, item.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use radium_core::calc::Outcome;
    use radium_core::design::Design;
    use radium_core::doc::{BlockKind, Text};

    use crate::{BlockContent, layout_block};

    #[test]
    fn rel_02_a_panic_while_drawing_is_an_error() {
        let kind = BlockKind::Paragraph(Text::plain("a"));
        let content = BlockContent {
            kind: &kind,
            number: None,
            references: &[],
            outcome: &Outcome::Nothing,
            design: &Design::default(),
        };
        // Typst panics on a picture that is billions of pixels wide.
        let picture = layout_block(content, 1e7).unwrap().picture;
        assert!(picture.draw(0..1).is_err());
    }

    #[test]
    fn prf_03_a_strip_equals_the_same_rows_of_the_whole_image() {
        let text = "The load path of the bracket, as in the office (é) test. ".repeat(50);
        let kind = BlockKind::Paragraph(Text::plain(&text));
        let content = BlockContent {
            kind: &kind,
            number: None,
            references: &[],
            outcome: &Outcome::Nothing,
            design: &Design::default(),
        };
        // Display scaling of 100%, 125% and 250%.
        for pixels_per_pt in [1.6, 2.0, 4.0] {
            let picture = layout_block(content, pixels_per_pt).unwrap().picture;
            let whole = picture.draw(0..picture.height()).unwrap();
            assert_eq!(whole.width, picture.width());
            assert_eq!(whole.height, picture.height());
            for start in [0, 1, 37, 250, 401] {
                let rows = start..start + 200;
                let strip = picture.draw(rows.clone()).unwrap();
                assert_eq!((strip.width, strip.height), (whole.width, 200));
                let row = whole.width * 4;
                let expected = &whole.rgba[rows.start * row..rows.end * row];
                let differences = strip.rgba.iter().zip(expected);
                let largest = differences.map(|(a, b)| a.abs_diff(*b)).max();
                // The renderer rounds positions, so a color can be off by 1 of 255.
                assert!(largest <= Some(1), "{pixels_per_pt} pixels/pt, row {start}");
            }
        }
    }
}
