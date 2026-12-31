//! What is on a page besides the blocks: headers and footers (STY-03). They are plain
//! text in the font of the theme.

use std::collections::HashMap;

use radium_core::design::{Design, Theme};
use radium_core::info::Info;
use typst::foundations::NativeElement;
use typst::layout::{Abs, Frame, Point};
use typst::model::ParElem;
use typst::text::TextElem;

use crate::page::{MARGIN, relative_size, typeset};
use crate::paged::draw;

/// The size of headers and footers, as a share of ordinary text.
const SMALL: f64 = 9.0 / 11.0;
/// The least space between two parts of a header, in points.
const PART_GAP: f64 = 12.0;
/// Draws the header and footer of page `page` of `pages`, counted from 1.
pub(crate) struct Lines<'a> {
    design: &'a Design,
    info: &'a Info,
    /// Most texts are the same on every page.
    typeset: HashMap<String, Frame>,
}

impl<'a> Lines<'a> {
    pub fn new(design: &'a Design, info: &'a Info) -> Lines<'a> {
        Lines {
            design,
            info,
            typeset: HashMap::new(),
        }
    }

    pub fn draw(&mut self, target: &mut Frame, page: usize, pages: usize) -> Result<(), String> {
        let (_, height) = self.design.page.paper_points();
        let (_, top) = self.design.page.corner();
        let bottom = height - top - self.design.page.text_height();
        let info = self.info;
        for (texts, start, band) in [
            (&info.header, 0.0, top),
            (&info.footer, height - bottom, bottom),
        ] {
            let texts = texts.each_ref().map(|text| info.fill(text, page, pages));
            self.draw_line(target, texts, start, band)?;
        }
        Ok(())
    }

    /// Draws three texts beside each other, in the middle of a margin. They shrink if
    /// there is no room for them, so that they never cover each other.
    fn draw_line(
        &mut self,
        target: &mut Frame,
        texts: [String; 3],
        start: f64,
        band: f64,
    ) -> Result<(), String> {
        let mut parts = Vec::new();
        for text in texts {
            parts.push(self.line(text)?);
        }
        let width = |part: &Option<Frame>| {
            part.as_ref()
                .map_or(0.0, |frame| frame.width().to_pt() - 2.0 * MARGIN)
        };
        let tallest = parts.iter().flatten().map(|frame| frame.height().to_pt());
        let tallest = tallest.fold(0.0, f64::max) - 2.0 * MARGIN;
        let widths: Vec<f64> = parts.iter().map(width).collect();
        let gaps = parts.iter().flatten().count().saturating_sub(1) as f64 * PART_GAP;
        let needed = widths.iter().sum::<f64>() + gaps;
        let room = self.design.page.text_width();
        let scale = (room / needed).min(band / tallest).min(1.0);
        let [left, middle, right] = [0, 1, 2].map(|part| widths[part] * scale);
        let gap = PART_GAP * scale;
        // The middle one moves aside for a long neighbor.
        let from = if left > 0.0 { left + gap } else { 0.0 };
        let to = if right > 0.0 { right + gap } else { 0.0 };
        let center = ((room - middle) / 2.0).min(room - to - middle).max(from);
        let (corner, _) = self.design.page.corner();
        for (part, x) in parts.iter().zip([0.0, center, room - right]) {
            let Some(part) = part else { continue };
            let border = MARGIN * scale;
            let y = start + (band - part.height().to_pt() * scale) / 2.0;
            let at = Point::new(Abs::pt(corner + x - border), Abs::pt(y));
            draw_all(target, at, part, scale);
        }
        Ok(())
    }

    /// `None` if there is nothing to draw.
    fn line(&mut self, text: String) -> Result<Option<Frame>, String> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        if let Some(frame) = self.typeset.get(&text) {
            return Ok(Some(frame.clone()));
        }
        let frame = typeset_line(&text, &self.design.theme)?;
        self.typeset.insert(text, frame.clone());
        Ok(Some(frame))
    }
}

/// The text goes to Typst as a literal string, never as markup (SEC-01).
fn typeset_line(text: &str, theme: &Theme) -> Result<Frame, String> {
    let content = TextElem::packed(text).set(TextElem::size, relative_size(SMALL));
    Ok(typeset(ParElem::new(content).pack(), None, theme)?.frame)
}

fn draw_all(target: &mut Frame, at: Point, frame: &Frame, scale: f64) {
    let everything = f64::NEG_INFINITY..f64::INFINITY;
    draw(target, at, frame, Point::zero(), &everything, scale);
}
