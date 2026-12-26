//! Lays out a whole document into pages, and finds where its lines break
//! (spike, M1-T4).

use std::ops::Range;

use radium_core::edit::Run;
use radium_core::sample::Block;
use typst::foundations::{Content, Smart};
use typst::layout::{Abs, Frame, FrameItem, Length, Margin, PageElem, Sides};
use typst_layout::Page;

use crate::math;
use crate::page::{MARGIN, part_index, run};
use crate::paragraph::{self, Pieces};

/// US Letter with 1 inch margins, in Typst points (1/72 inch).
const PAGE_WIDTH: f64 = 612.0;
const PAGE_HEIGHT: f64 = 792.0;
const PAGE_MARGIN: f64 = 72.0;

/// The width to give `layout_paragraph` so that its lines are as long as those
/// on a page. It includes the border around a canvas block.
pub const TEXT_WIDTH: f64 = PAGE_WIDTH - 2.0 * PAGE_MARGIN + 2.0 * MARGIN;

pub struct Paged {
    pub pages: usize,
    /// For each block, the bytes at which its lines start. Empty for math.
    pub breaks: Vec<Vec<usize>>,
}

/// Lays out the whole document into pages.
pub fn paginate(blocks: &[Block]) -> Result<Paged, String> {
    let mut first = 0;
    let mut parts = Vec::new();
    let mut text = Vec::new();
    for (block, content) in blocks.iter().enumerate() {
        let part = match content {
            Block::Paragraph(runs) => {
                let (part, pieces) = paragraph::content(runs, first);
                let spans = first..pieces.end();
                first = spans.end;
                text.push(Text {
                    block,
                    spans,
                    pieces,
                });
                part
            }
            Block::Math(row) => {
                let (part, end) = math::content(row, first);
                first = end;
                part
            }
        };
        parts.push(part);
    }

    let points = |length: f64| Smart::Custom(Length::from(Abs::pt(length)));
    let margin = Smart::Custom(Abs::pt(PAGE_MARGIN).into());
    let body = Content::sequence(parts)
        .set(PageElem::width, points(PAGE_WIDTH))
        .set(PageElem::height, points(PAGE_HEIGHT))
        .set(
            PageElem::margin,
            Smart::Custom(Margin {
                sides: Sides::splat(Some(margin)),
                two_sided: None,
            }),
        );
    let pages = run(&body)?;
    Ok(Paged {
        pages: pages.len(),
        breaks: breaks(&pages, &text, blocks.len()),
    })
}

/// The bytes at which the lines of one canvas paragraph start.
pub fn canvas_breaks(runs: &[Run]) -> Result<Vec<usize>, String> {
    let (page, pieces) = paragraph::layout(runs, TEXT_WIDTH)?;
    let spans = 0..pieces.end();
    let text = [Text {
        block: 0,
        spans,
        pieces,
    }];
    Ok(breaks(&[page], &text, 1).remove(0))
}

/// Which spans belong to which paragraph.
struct Text {
    block: usize,
    spans: Range<usize>,
    pieces: Pieces,
}

fn breaks(pages: &[Page], text: &[Text], blocks: usize) -> Vec<Vec<usize>> {
    let mut finder = Finder {
        text,
        last: None,
        breaks: vec![Vec::new(); blocks],
    };
    for (page, content) in pages.iter().enumerate() {
        finder.frame(&content.frame, page, 0.0);
    }
    finder.breaks
}

/// Reads glyphs in order, and notes where a new line starts.
struct Finder<'a> {
    text: &'a [Text],
    /// The block, page and baseline of the glyph before.
    last: Option<(usize, usize, f64)>,
    breaks: Vec<Vec<usize>>,
}

impl Finder<'_> {
    fn frame(&mut self, frame: &Frame, page: usize, y: f64) {
        for (position, item) in frame.items() {
            let y = y + position.y.to_pt();
            match item {
                FrameItem::Group(group) => self.frame(&group.frame, page, y),
                FrameItem::Text(item) => {
                    for glyph in &item.glyphs {
                        // The text is in span order, so search it by halves.
                        let Some(part) = part_index(glyph.span.0) else {
                            continue;
                        };
                        let at = self.text.partition_point(|text| text.spans.end <= part);
                        let Some(text) = self.text.get(at) else {
                            continue;
                        };
                        let Some(byte) = text.pieces.byte(glyph.span) else {
                            continue; // Math.
                        };
                        // An accent moves the baseline by less than half a line.
                        let same = self.last.is_some_and(|(block, on, baseline)| {
                            let near = (baseline - y).abs() < item.size.to_pt() / 2.0;
                            block == text.block && on == page && near
                        });
                        if !same {
                            self.breaks[text.block].push(byte);
                            self.last = Some((text.block, page, y));
                        }
                    }
                }
                FrameItem::Shape(..)
                | FrameItem::Image(..)
                | FrameItem::Link(..)
                | FrameItem::Tag(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use radium_core::sample::{LONG_BLOCK, document, paragraph as sample_paragraph};
    use std::time::Instant;

    #[test]
    fn exp_02_canvas_and_page_lines_break_alike_in_50_pages() {
        let blocks = document();
        let paged = paginate(&blocks).unwrap();
        assert!((48..=54).contains(&paged.pages), "{} pages", paged.pages);
        let mut lines = 0;
        for (block, on_page) in blocks.iter().zip(&paged.breaks) {
            if let Block::Paragraph(runs) = block {
                assert_eq!(canvas_breaks(runs).unwrap(), *on_page);
                lines += on_page.len();
            }
        }
        assert!(lines > 1000, "only {lines} lines were compared");
    }

    /// Prints timings. Run it with
    /// `cargo test --release -p radium-layout measure -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure() {
        // Display scaling of 250%, and a strip about as tall as a window.
        const SCALE: f64 = 4.0;
        const STRIP: usize = 2_000;
        let ms = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
        // Each round changes the text, as typing does, so nothing is reused.
        let report = |name: &str, times: &mut Vec<f64>| {
            times.sort_by(f64::total_cmp);
            let (middle, high) = (times[times.len() / 2], times[times.len() * 95 / 100]);
            println!("{name}: median {middle:.1} ms, 95% within {high:.1} ms");
        };
        crate::layout_paragraph(&sample_paragraph(0, 100), TEXT_WIDTH, SCALE).unwrap();
        for chars in [600, 3_000, 6_000, 12_000, 24_000, 48_000] {
            let mut runs = sample_paragraph(7, chars);
            let (mut layout, mut all) = (Vec::new(), Vec::new());
            let mut height = 0;
            for _ in 0..40 {
                let middle = runs.len() / 2;
                runs[middle].text.push('e');
                let start = Instant::now();
                let laid_out = crate::layout_paragraph(&runs, TEXT_WIDTH, SCALE).unwrap();
                height = laid_out.picture.height();
                let first = height.saturating_sub(STRIP) / 2;
                laid_out.picture.draw(first..height.min(first + STRIP));
                all.push(ms(start));
                runs[middle].text.push('e');
                let start = Instant::now();
                paragraph::layout(&runs, TEXT_WIDTH).unwrap();
                layout.push(ms(start));
            }
            println!("{chars} characters, {height} pixels tall");
            report("  layout only", &mut layout);
            report("  layout, positions and drawing a strip", &mut all);
        }

        let mut blocks = document();
        for round in ["first", "again after typing", "again after typing"] {
            let start = Instant::now();
            let pages = paginate(&blocks).unwrap().pages;
            println!("{pages} pages, {round}: {:.0} ms", ms(start));
            if let Block::Paragraph(runs) = &mut blocks[LONG_BLOCK] {
                runs[1].text.push('e');
            }
        }
    }
}
