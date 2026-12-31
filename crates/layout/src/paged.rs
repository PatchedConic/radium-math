//! Puts typeset blocks on pages (STY-07, EXP-02).
//!
//! Each block is laid out just as on the canvas, and then goes on a page whole or cut
//! between two lines. So a line can never break differently on screen and on paper.

use radium_core::design::Design;
use radium_core::doc::{BlockKind, Text};
use radium_core::info::Info;
use typst::foundations::Smart;
use typst::layout::{Abs, Axes, Frame, FrameItem, GroupItem, Point, Ratio, Size, Transform};
use typst::model::DocumentInfo;
use typst_layout::{Page, PagedDocument};
use typst_pdf::PdfOptions;

use crate::block::{BlockContent, Positions, contain, typeset_block};
use crate::image;
use crate::page::MARGIN;
use crate::picture::Picture;
use crate::surround::{Lines, title_block};

/// So many lines of a text stay together at the bottom and the top of a page.
const LINES_TOGETHER: usize = 2;

/// Less than this, in points, is a rounding error.
const TINY: f64 = 0.01;

/// A blank band across a block, where it can be cut. Lengths are in points from the top
/// of the block.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Gap {
    /// Where the ink above ends.
    top: f64,
    /// Where the ink below begins.
    bottom: f64,
}

impl Gap {
    fn middle(&self) -> f64 {
        (self.top + self.bottom) / 2.0
    }
}

/// A typeset block, ready to be put on pages.
pub struct PageBlock {
    page: Page,
    /// With the blank border above and below, like the picture on the canvas.
    height: f64,
    /// Where it may be cut, top to bottom.
    cuts: Vec<Gap>,
    /// Every blank band, for text or math that is taller than a page.
    gaps: Vec<Gap>,
    is_heading: bool,
    starts_page: bool,
}

impl PageBlock {
    /// `starts_page` is true for a block below a page break. One that cannot be typeset
    /// is replaced by a message, so that nothing is missing unnoticed.
    pub fn new(content: BlockContent, starts_page: bool) -> Result<PageBlock, String> {
        contain(|| PageBlock::typeset(content, starts_page)).or_else(|error| {
            let message = format!("This block cannot be shown: {error}.");
            let kind = BlockKind::Paragraph(Text::plain(&message));
            let content = BlockContent {
                kind: &kind,
                ..content
            };
            contain(|| PageBlock::typeset(content, starts_page))
        })
    }

    fn typeset(content: BlockContent, starts_page: bool) -> Result<PageBlock, String> {
        let (page, positions) = typeset_block(content)?;
        let gaps = gaps(&page.frame);
        let cuts = match &positions {
            Positions::Text(text) => cuts(&gaps, &text.line_middles()),
            // Math stays in one piece.
            Positions::Math(_) => Vec::new(),
        };
        // An image stays with its caption.
        let is_image = content.kind.image().is_some();
        let gaps = if is_image { Vec::new() } else { gaps };
        let mut height = page.frame.height().to_pt();
        // On the canvas an empty caption has a line for the caret, but not here.
        if is_image
            && content.kind.text().is_some_and(Text::is_empty)
            && let Some(area) = image::area(&page.frame)
        {
            height = area.bottom + MARGIN;
        }
        Ok(PageBlock {
            page,
            height,
            cuts,
            gaps,
            is_heading: matches!(content.kind, BlockKind::Heading { .. }),
            starts_page,
        })
    }

    /// The height of the least that can stand at the bottom of a page.
    fn first_piece(&self) -> f64 {
        let first = self.cuts.first();
        first.map_or(self.height, |cut| cut.top + MARGIN)
    }

    /// Where to cut a block that is taller than a page and has no better place: at the
    /// widest gap that leaves the page at least half full.
    fn forced_cut(&self, from: f64, room: f64) -> Option<Gap> {
        let filled = |gap: &Gap| gap.top + MARGIN - from;
        let fits = |gap: &&Gap| (room / 2.0..=room).contains(&filled(gap));
        let width = |gap: &Gap| gap.bottom - gap.top;
        let fitting = self.gaps.iter().filter(fits);
        fitting
            .max_by(|a, b| width(a).total_cmp(&width(b)))
            .copied()
    }
}

/// Where a page begins in the document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageStart {
    /// The place of the block among those laid out.
    pub block: usize,
    /// How far down in the block, in points from the top of its picture. 0 if the whole
    /// block is on this page.
    pub y: f64,
}

/// The space below the title block, in points.
const TITLE_GAP: f64 = 12.0;

/// The document on pages.
#[derive(Default)]
pub struct Pages {
    pages: Vec<Page>,
    starts: Vec<PageStart>,
    /// The width and height of the paper, in points.
    size: (f64, f64),
    /// For the properties of the PDF.
    title: String,
    author: String,
}

impl Pages {
    pub fn new<'a>(
        blocks: impl IntoIterator<Item = &'a PageBlock>,
        design: &Design,
        info: &Info,
    ) -> Result<Pages, String> {
        let blocks: Vec<&PageBlock> = blocks.into_iter().collect();
        contain(|| Pages::fill(&blocks, design, info))
    }

    fn fill(blocks: &[&PageBlock], design: &Design, info: &Info) -> Result<Pages, String> {
        let setup = &design.page;
        let mut writer = Writer {
            pages: Pages {
                size: setup.paper_points(),
                title: info.title.clone(),
                author: info.author.clone(),
                ..Pages::default()
            },
            corner: setup.corner(),
            // The borders of the first and last block reach into the margins.
            room: setup.text_height() + 2.0 * MARGIN + TINY,
            y: 0.0,
        };
        for (index, block) in blocks.iter().enumerate() {
            let is_new = index == 0 || block.starts_page;
            let wanted = least_height(&blocks[index..]);
            // Headings move on together with what they introduce, if that can help.
            let is_lonely =
                block.is_heading && writer.y + wanted > writer.room && wanted <= writer.room;
            if is_new || (is_lonely && writer.y > 0.0) {
                writer.start_page(index, 0.0, block);
            }
            if index == 0 && info.has_title_block {
                writer.add_title(&title_block(design, info)?);
            }
            writer.add(index, block);
        }
        let mut pages = writer.pages;
        // Only now it is known how many there are.
        let count = pages.len();
        let mut lines = Lines::new(design, info);
        for (index, page) in pages.pages.iter_mut().enumerate() {
            lines.draw(&mut page.frame, index + 1, count)?;
        }
        Ok(pages)
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Where each page begins.
    pub fn starts(&self) -> &[PageStart] {
        &self.starts
    }

    /// The page on which a block begins, counted from 0.
    pub fn page_of(&self, block: usize) -> usize {
        let is_above =
            |start: &PageStart| start.block < block || (start.block == block && start.y == 0.0);
        let above = self.starts.partition_point(is_above);
        above.saturating_sub(1)
    }

    /// The width and height of the paper, in points.
    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    /// The picture of a page, without the white of the paper.
    pub fn picture(&self, page: usize, pixels_per_pt: f64) -> Option<Picture> {
        let page = self.pages.get(page)?;
        Some(Picture::new(page.clone(), pixels_per_pt))
    }
}

impl Pages {
    /// The pages as a PDF file (EXP-01). The same pages always give the same bytes,
    /// because no date or time goes in.
    pub fn pdf(&self) -> Result<Vec<u8>, String> {
        self.pdf_with(false)
    }

    /// `is_readable` leaves the parts of the file uncompressed.
    fn pdf_with(&self, is_readable: bool) -> Result<Vec<u8>, String> {
        let options = PdfOptions {
            creator: Smart::Custom(Some("Radium Notebook".into())),
            // The tags would come from Typst's own layout of pages.
            tagged: false,
            pretty: is_readable,
            ..PdfOptions::default()
        };
        contain(|| {
            let pages = self.pages.iter().cloned().collect();
            let filled = |text: &String| (!text.is_empty()).then(|| text.as_str().into());
            let info = DocumentInfo {
                title: filled(&self.title),
                author: filled(&self.author).into_iter().collect(),
                ..DocumentInfo::default()
            };
            let document = PagedDocument::new(pages, info);
            typst_pdf::pdf(&document, &options)
                .map_err(|errors| format!("the PDF could not be made: {errors:?}"))
        })
    }
}

/// The least height that the headings at the start of `blocks` need on a page, together
/// with the beginning of what follows them.
fn least_height(blocks: &[&PageBlock]) -> f64 {
    let mut height = 0.0;
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 && block.starts_page {
            break;
        }
        if !block.is_heading {
            return height + block.first_piece();
        }
        height += block.height;
    }
    height
}

struct Writer {
    pages: Pages,
    /// The left and top margin of the page, in points.
    corner: (f64, f64),
    /// The height for blocks on a page.
    room: f64,
    /// How much of it is filled on the last page.
    y: f64,
}

impl Writer {
    fn start_page(&mut self, index: usize, y: f64, block: &PageBlock) {
        let (width, height) = self.pages.size;
        self.pages.pages.push(Page {
            frame: Frame::hard(Size::new(Abs::pt(width), Abs::pt(height))),
            ..block.page.clone()
        });
        self.pages.starts.push(PageStart { block: index, y });
        self.y = 0.0;
    }

    /// Puts the title block at the top of the first page.
    fn add_title(&mut self, title: &Frame) {
        let (left, top) = self.corner;
        if let Some(page) = self.pages.pages.last_mut() {
            let at = Point::new(Abs::pt(left), Abs::pt(top));
            visit(title, &mut |place, item| page.frame.push(at + place, item));
            self.y = title.height().to_pt() + TITLE_GAP;
        }
    }

    fn add(&mut self, index: usize, block: &PageBlock) {
        // The part that is still to be placed: where it begins, with its border, and the
        // middle of the gap above it.
        let mut from = 0.0;
        let mut above = f64::NEG_INFINITY;
        loop {
            let room = self.room - self.y;
            let height = block.height - from;
            if height <= room {
                self.place(block, from, above..f64::INFINITY, 1.0);
                self.y += height;
                return;
            }
            let fits = |cut: &&Gap| cut.middle() > above && cut.top + MARGIN - from <= room;
            let mut cut = block.cuts.iter().rfind(fits).copied();
            if cut.is_none() && self.y == 0.0 {
                cut = block.forced_cut(from, room);
                if cut.is_none() {
                    // Nothing can be cut, so all of it shrinks. Nothing gets lost.
                    self.place(block, from, above..f64::INFINITY, room / height);
                    self.y = self.room;
                    return;
                }
            }
            if let Some(cut) = cut {
                self.place(block, from, above..cut.middle(), 1.0);
                above = cut.middle();
                from = cut.bottom - MARGIN;
            }
            self.start_page(index, if cut.is_some() { above } else { from }, block);
        }
    }

    /// Draws the part of a block whose ink lies in `rows` at the end of the page.
    fn place(&mut self, block: &PageBlock, from: f64, rows: std::ops::Range<f64>, scale: f64) {
        let Some(page) = self.pages.pages.last_mut() else {
            return;
        };
        let (left, top) = self.corner;
        let origin = Point::new(Abs::pt(left - MARGIN), Abs::pt(top - MARGIN + self.y));
        let up = Point::with_y(Abs::pt(-from));
        draw(&mut page.frame, origin, &block.page.frame, up, &rows, scale);
    }
}

/// Draws what is in `rows` of a frame, moved by `shift` and then scaled, at a place of
/// another one.
pub(crate) fn draw(
    target: &mut Frame,
    at: Point,
    frame: &Frame,
    shift: Point,
    rows: &std::ops::Range<f64>,
    scale: f64,
) {
    if scale == 1.0 {
        copy(frame, Point::zero(), rows, &mut |place, item| {
            target.push(at + shift + place, item);
        });
        return;
    }
    let mut part = Frame::soft(frame.size());
    copy(frame, Point::zero(), rows, &mut |place, item| {
        part.push(shift + place, item);
    });
    let mut group = GroupItem::new(part);
    group.transform = Transform::scale(Ratio::new(scale), Ratio::new(scale));
    target.push(at, FrameItem::Group(group));
}

/// Hands on everything drawn in a frame.
pub(crate) fn visit(frame: &Frame, see: &mut dyn FnMut(Point, FrameItem)) {
    copy(
        frame,
        Point::zero(),
        &(f64::NEG_INFINITY..f64::INFINITY),
        see,
    );
}

/// Hands on everything drawn in a frame whose middle lies in `rows`.
fn copy(
    frame: &Frame,
    origin: Point,
    rows: &std::ops::Range<f64>,
    push: &mut dyn FnMut(Point, FrameItem),
) {
    for (position, item) in frame.items() {
        let position = origin + *position;
        if let Some(group) = plain_group(item) {
            copy(&group.frame, position, rows, push);
            continue;
        }
        // Tags are for Typst's own layout of pages.
        if let FrameItem::Tag(_) = item {
            continue;
        }
        let (top, bottom) = extent(item).unwrap_or((0.0, 0.0));
        let middle = position.y.to_pt() + (top + bottom) / 2.0;
        if rows.contains(&middle) {
            push(position, item.clone());
        }
    }
}

/// A group that only holds other things in their place.
fn plain_group(item: &FrameItem) -> Option<&GroupItem> {
    match item {
        FrameItem::Group(group)
            if group.transform == Transform::identity() && group.clip.is_none() =>
        {
            Some(group)
        }
        FrameItem::Group(_)
        | FrameItem::Text(_)
        | FrameItem::Shape(..)
        | FrameItem::Image(..)
        | FrameItem::Link(..)
        | FrameItem::Tag(_) => None,
    }
}

/// How far the ink reaches above and below the position of something drawn. `None` if
/// it has none, such as a space.
fn extent(item: &FrameItem) -> Option<(f64, f64)> {
    let of = |size: &Axes<Abs>| (0.0, size.y.to_pt());
    let (a, b) = match item {
        FrameItem::Group(group) => of(&group.frame.size()),
        FrameItem::Text(text) => {
            let area = text.bbox();
            (area.min.y.to_pt(), area.max.y.to_pt())
        }
        FrameItem::Shape(shape, _) => {
            let area = shape.bbox(true);
            (area.min.y.to_pt(), area.max.y.to_pt())
        }
        FrameItem::Image(_, size, _) | FrameItem::Link(_, size) => of(size),
        FrameItem::Tag(_) => return None,
    };
    (a.is_finite() && b.is_finite()).then_some((a.min(b), a.max(b)))
}

/// The blank bands of a frame, top to bottom, but not those at its edges.
fn gaps(frame: &Frame) -> Vec<Gap> {
    let mut inks = Vec::new();
    visit(frame, &mut |position, item| {
        // The area of a link is taller than its ink.
        if let FrameItem::Link(..) = item {
            return;
        }
        let y = position.y.to_pt();
        inks.extend(extent(&item).map(|(top, bottom)| (y + top, y + bottom)));
    });
    inks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut found = Vec::new();
    let mut end: Option<f64> = None;
    for (top, bottom) in inks {
        if let Some(end) = end.filter(|end| top > *end) {
            found.push(Gap {
                top: end,
                bottom: top,
            });
        }
        end = Some(end.map_or(bottom, |end| end.max(bottom)));
    }
    found
}

/// Where a text can be cut: at the widest gap between two lines. A fraction in a line
/// has gaps too, but narrower ones. `lines` are the middles of the lines.
fn cuts(gaps: &[Gap], lines: &[f64]) -> Vec<Gap> {
    let last = lines.len().saturating_sub(LINES_TOGETHER);
    let between = |line: usize| {
        let (above, below) = (*lines.get(line - 1)?, *lines.get(line)?);
        let inside = gaps
            .iter()
            .filter(|gap| (above..below).contains(&gap.middle()));
        let width = |gap: &Gap| gap.bottom - gap.top;
        inside.max_by(|a, b| width(a).total_cmp(&width(b))).copied()
    };
    (LINES_TOGETHER..=last).filter_map(between).collect()
}

#[cfg(test)]
mod tests;
