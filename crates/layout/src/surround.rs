//! What is on a page besides the blocks: headers and footers (STY-03) and the title
//! block (STY-06). They are plain text in the fonts of the theme.

use std::collections::HashMap;

use radium_core::design::{Design, Theme};
use radium_core::info::Info;
use typst::foundations::{Content, NativeElement};
use typst::layout::{Abs, Frame, FrameItem, Point, Size};
use typst::model::ParElem;
use typst::syntax::Span;
use typst::text::TextElem;
use typst::visualize::{Color, FixedStroke, Geometry};

use crate::math::QUIET_COLOR;
use crate::page::{MARGIN, colored, font, relative_size, typeset};
use crate::paged::{draw, visit};

/// The size of headers, footers and the values in the title block, as a share of
/// ordinary text.
const SMALL: f64 = 9.0 / 11.0;
/// The size of the names of the fields in the title block, in the same way.
const LABEL: f64 = 7.0 / 11.0;
/// The least space between two parts of a header, in points.
const PART_GAP: f64 = 12.0;
/// The space between the lines of the title block and its text, in points.
const PADDING: f64 = 4.0;
/// The title block takes at most this share of the text height.
const MAX_SHARE: f64 = 0.5;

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
        let frame = paragraph(&text, SMALL, None, &self.design.theme)?;
        self.typeset.insert(text, frame.clone());
        Ok(Some(frame))
    }
}

/// The text goes to Typst as a literal string, never as markup (SEC-01).
fn paragraph(text: &str, size: f64, width: Option<f64>, theme: &Theme) -> Result<Frame, String> {
    let content = TextElem::packed(text).set(TextElem::size, relative_size(size));
    set(content, width, theme)
}

fn set(content: Content, width: Option<f64>, theme: &Theme) -> Result<Frame, String> {
    let width = width.map(|width| width + 2.0 * MARGIN);
    Ok(typeset(ParElem::new(content).pack(), width, theme)?.frame)
}

fn draw_all(target: &mut Frame, at: Point, frame: &Frame, scale: f64) {
    let everything = f64::NEG_INFINITY..f64::INFINITY;
    draw(target, at, frame, Point::zero(), &everything, scale);
}

/// The title block, as wide as the text. Without a border.
pub(crate) fn title_block(design: &Design, info: &Info) -> Result<Frame, String> {
    let theme = &design.theme;
    let width = design.page.text_width();
    let title = |room| {
        let size = f64::from(theme.headings[1].size) / f64::from(theme.text_size);
        let title = TextElem::packed(blank_if_empty(&info.title));
        let title = title.strong().set(TextElem::size, relative_size(size));
        let title = title.set(TextElem::font, font(theme.heading_font));
        set(colored(title, theme.heading_color), Some(room), theme)
    };
    // In sixths of the width. An empty field stays, to be filled in by hand.
    let rows: [&[(&str, &str, f64)]; 2] = [
        &[
            ("Title", &info.title, 4.0),
            ("Document number", &info.number, 2.0),
        ],
        &[
            ("Prepared by", &info.author, 2.0),
            ("Checked by", &info.checker, 2.0),
            ("Revision", &info.revision, 1.0),
            ("Date", &info.date, 1.0),
        ],
    ];
    let mut block = Frame::soft(Size::zero());
    let mut top = 0.0;
    line(&mut block, (0.0, 0.0), (width, 0.0));
    for (row, fields) in rows.into_iter().enumerate() {
        let mut cells = Vec::new();
        for (column, (label, value, share)) in fields.iter().enumerate() {
            let cell = width * share / 6.0;
            let room = cell - 2.0 * PADDING;
            let label = TextElem::packed(*label).set(TextElem::size, relative_size(LABEL));
            let label = set(colored(label, QUIET_COLOR), Some(room), theme)?;
            let value = if (row, column) == (0, 0) {
                title(room)?
            } else {
                paragraph(blank_if_empty(value), SMALL, Some(room), theme)?
            };
            cells.push((cell, label, value));
        }
        // Without the borders between and around the two.
        let height = |(_, label, value): &(f64, Frame, Frame)| {
            (label.height() + value.height()).to_pt() - 4.0 * MARGIN
        };
        let tallest = cells.iter().map(height).fold(0.0, f64::max);
        let bottom = top + tallest + 3.0 * PADDING;
        let mut left = 0.0;
        for (cell, label, value) in &cells {
            line(&mut block, (left, top), (left, bottom));
            let x = Abs::pt(left + PADDING - MARGIN);
            let y = top + PADDING - MARGIN;
            draw_all(&mut block, Point::new(x, Abs::pt(y)), label, 1.0);
            let below = y + label.height().to_pt() - 2.0 * MARGIN + PADDING;
            // A long word without a place to break must not leave its cell.
            let scale = ((cell - 2.0 * PADDING) / ink_width(value)).min(1.0);
            let border = MARGIN * (1.0 - scale);
            let at = Point::new(x + Abs::pt(border), Abs::pt(below + border));
            draw_all(&mut block, at, value, scale);
            left += cell;
        }
        line(&mut block, (width, top), (width, bottom));
        line(&mut block, (0.0, bottom), (width, bottom));
        top = bottom;
    }
    block.set_size(Size::new(Abs::pt(width), Abs::pt(top)));
    let scale = design.page.text_height() * MAX_SHARE / top;
    if scale >= 1.0 {
        return Ok(block);
    }
    let mut smaller = Frame::soft(block.size() * scale);
    draw_all(&mut smaller, Point::zero(), &block, scale);
    Ok(smaller)
}

/// A no-break space keeps the line open, as in an empty paragraph.
fn blank_if_empty(text: &str) -> &str {
    if text.is_empty() { "\u{A0}" } else { text }
}

/// How far the text in a frame reaches to the right of its border.
fn ink_width(frame: &Frame) -> f64 {
    let mut end: f64 = 0.0;
    visit(frame, &mut |position, item| {
        if let FrameItem::Text(text) = item {
            end = end.max((position.x + text.width()).to_pt() - MARGIN);
        }
    });
    end
}

fn line(frame: &mut Frame, from: (f64, f64), to: (f64, f64)) {
    let point = |(x, y)| Point::new(Abs::pt(x), Abs::pt(y));
    let stroke = FixedStroke::from_pair(Color::BLACK, Abs::pt(0.5));
    let shape = Geometry::Line(point(to) - point(from)).stroked(stroke);
    frame.push(point(from), FrameItem::Shape(shape, Span::detached()));
}
