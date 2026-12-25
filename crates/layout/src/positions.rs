//! Maps positions in a paragraph's text to places on screen, and back.
//!
//! Lengths are in Typst points (1/72 inch), measured from the top left of the
//! paragraph image. Text is assumed to run left to right.

use typst::layout::{Abs, Frame, FrameItem, Point as TypstPoint};
use typst::text::TextItem;
use typst::utils::Numeric;
use unicode_segmentation::UnicodeSegmentation;

use crate::paragraph::{MARGIN, Pieces};

/// Where a line wraps, one text position has two places on screen: the end of
/// one line and the start of the next. The side says which one is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    LineEnd,
    LineStart,
}

/// A position between two characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caret {
    /// Byte offset into the paragraph text.
    pub byte: usize,
    /// Matters only where a line wraps. Elsewhere it is `LineStart`.
    pub side: Side,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A caret has no width of its own, only a place and a height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretRect {
    pub x: f64,
    pub top: f64,
    pub bottom: f64,
}

/// A place in a line where the caret can stand.
struct Stop {
    byte: usize,
    x: f64,
}

struct Line {
    top: f64,
    bottom: f64,
    /// In text order. The last stop is the end of the line.
    stops: Vec<Stop>,
}

pub struct PositionMap {
    /// Never empty, and no line is without stops.
    lines: Vec<Line>,
}

/// One or more glyphs drawn for the same characters: a letter, a ligature such
/// as "fi", or a letter with its accents.
struct Cluster {
    start: usize,
    end: usize,
    left: f64,
    right: f64,
}

/// A line while its glyphs are being collected.
struct RawLine {
    baseline: f64,
    top: f64,
    bottom: f64,
    left: f64,
    clusters: Vec<Cluster>,
}

/// Glyphs whose baselines differ by less than this, in points, share a line.
const SAME_LINE: f64 = 0.5;

impl PositionMap {
    /// `width` is the page width, margins included.
    pub(crate) fn new(
        frame: &Frame,
        pieces: &Pieces,
        text: &str,
        width: f64,
    ) -> Result<Self, String> {
        let mut raw = Vec::new();
        collect(frame, TypstPoint::zero(), pieces, &mut raw);
        if raw.is_empty() {
            return Err("the paragraph has no lines".into());
        }

        // The caret may stand only between whole characters as a reader sees
        // them, so never between a letter and its accent.
        let boundaries: Vec<usize> = text
            .grapheme_indices(true)
            .map(|(byte, _)| byte)
            .chain([text.len()])
            .collect();
        let starts: Vec<usize> = raw.iter().map(RawLine::start).collect();
        let lines = raw
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let end = starts.get(i + 1).copied().unwrap_or(text.len());
                line.finish(&boundaries, end, width - MARGIN)
            })
            .collect();
        Ok(Self { lines })
    }

    /// Every caret position, line by line. A wrap gives two.
    pub fn carets(&self) -> Vec<Caret> {
        (0..self.lines.len())
            .flat_map(|line| {
                (0..self.lines[line].stops.len()).map(move |stop| self.caret(line, stop))
            })
            .collect()
    }

    /// Where to draw the caret. `None` if it is not at a valid position.
    pub fn caret_rect(&self, at: Caret) -> Option<CaretRect> {
        let mut matches = self.lines.iter().filter_map(|line| {
            let stop = line.stops.iter().find(|stop| stop.byte == at.byte)?;
            Some(CaretRect {
                x: stop.x,
                top: line.top,
                bottom: line.bottom,
            })
        });
        match at.side {
            Side::LineEnd => matches.next(),
            Side::LineStart => matches.next_back(),
        }
    }

    /// The caret position nearest to a click.
    pub fn hit(&self, point: Point) -> Caret {
        // The first line whose lower edge, shared with the next line, is below
        // the point. Points past the last line belong to it.
        let last = self.lines.len() - 1;
        let line = (0..last)
            .find(|&i| point.y < (self.lines[i].bottom + self.lines[i + 1].top) / 2.0)
            .unwrap_or(last);
        let distance = |stop: &Stop| (stop.x - point.x).abs();
        let stops = &self.lines[line].stops;
        let nearest = (1..stops.len()).fold(0, |best, i| {
            if distance(&stops[i]) < distance(&stops[best]) {
                i
            } else {
                best
            }
        });
        self.caret(line, nearest)
    }

    fn caret(&self, line: usize, stop: usize) -> Caret {
        let at_wrap = line + 1 < self.lines.len() && stop + 1 == self.lines[line].stops.len();
        Caret {
            byte: self.lines[line].stops[stop].byte,
            side: if at_wrap {
                Side::LineEnd
            } else {
                Side::LineStart
            },
        }
    }
}

impl RawLine {
    fn start(&self) -> usize {
        self.clusters.first().map_or(0, |cluster| cluster.start)
    }

    /// Finds the caret stops. `end` is the byte where the next line starts.
    fn finish(&self, boundaries: &[usize], end: usize, right_edge: f64) -> Line {
        let mut stops = Vec::new();
        for cluster in &self.clusters {
            let first = boundaries.partition_point(|&byte| byte < cluster.start);
            let after = boundaries.partition_point(|&byte| byte < cluster.end);
            let inside = &boundaries[first..after];
            // A ligature has stops inside it. Space them evenly, because the
            // font gives no widths for its parts.
            for (i, &byte) in inside.iter().enumerate() {
                let share = i as f64 / inside.len() as f64;
                let x = cluster.left + share * (cluster.right - cluster.left);
                stops.push(Stop { byte, x });
            }
        }
        let right = self.clusters.last().map_or(self.left, |c| c.right);
        stops.push(Stop {
            byte: end,
            x: right,
        });
        // Spaces at a line end can run past the edge of the text. Hold the caret
        // at the edge there, as word processors do.
        for stop in &mut stops {
            stop.x = stop.x.min(right_edge.max(self.left));
        }
        Line {
            top: self.top,
            bottom: self.bottom,
            stops,
        }
    }
}

/// Collects glyphs from a frame and the frames inside it, in reading order.
fn collect(frame: &Frame, origin: TypstPoint, pieces: &Pieces, lines: &mut Vec<RawLine>) {
    for (position, item) in frame.items() {
        let position = origin + *position;
        match item {
            // Paragraph text is never rotated or scaled, so the group's own
            // transform is not needed.
            FrameItem::Group(group) => collect(&group.frame, position, pieces, lines),
            FrameItem::Text(item) => collect_text(item, position, pieces, lines),
            FrameItem::Shape(..)
            | FrameItem::Image(..)
            | FrameItem::Link(..)
            | FrameItem::Tag(_) => {}
        }
    }
}

fn collect_text(item: &TextItem, position: TypstPoint, pieces: &Pieces, lines: &mut Vec<RawLine>) {
    let metrics = item.font.metrics();
    let baseline = position.y.to_pt();
    let top = baseline - metrics.ascender.at(item.size).to_pt();
    let bottom = baseline - metrics.descender.at(item.size).to_pt();
    let first_byte = item
        .glyphs
        .first()
        .and_then(|glyph| pieces.byte(glyph.span));
    let same_baseline = lines
        .last()
        .is_some_and(|line| (line.baseline - baseline).abs() < SAME_LINE);
    // Typst draws a raised or lowered accent as an item with its own baseline.
    // It belongs to the letter just drawn, so it does not start a line.
    let same_letter = first_byte.is_some()
        && lines
            .last()
            .and_then(|line| line.clusters.last())
            .is_some_and(|cluster| Some(cluster.start) == first_byte);
    if !same_baseline && !same_letter {
        lines.push(RawLine {
            baseline,
            top,
            bottom,
            left: position.x.to_pt(),
            clusters: Vec::new(),
        });
    }
    let Some(line) = lines.last_mut() else { return };
    // A shifted accent must not make the caret taller.
    if same_baseline {
        line.top = line.top.min(top);
        line.bottom = line.bottom.max(bottom);
    }

    let mut x = position.x.to_pt();
    // Typst gives trimmed spaces zero width, so a following text item starts
    // where they began. Continue from the caret's own running position instead.
    if let Some(cluster) = line.clusters.last() {
        x = x.max(cluster.right);
    }
    for glyph in &item.glyphs {
        let Some(start) = pieces.byte(glyph.span) else {
            continue; // The placeholder in an empty paragraph.
        };
        let trimmed_space =
            glyph.x_advance.is_zero() && item.text[glyph.range()].chars().all(char::is_whitespace);
        let advance: Abs = if trimmed_space {
            let natural = item.font.x_advance(glyph.id).unwrap_or(glyph.x_advance);
            natural.at(item.size)
        } else {
            glyph.x_advance.at(item.size)
        };
        let left = x;
        x += advance.to_pt();
        let end = start + glyph.range().len();
        match line.clusters.last_mut() {
            Some(cluster) if cluster.start == start => cluster.right = x,
            Some(_) | None => line.clusters.push(Cluster {
                start,
                end,
                left,
                right: x,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Run, layout_paragraph};

    fn run(text: &str, bold: bool) -> Run {
        Run {
            text: text.into(),
            bold,
        }
    }

    fn map(runs: &[Run], width: f64) -> PositionMap {
        layout_paragraph(runs, width, 1.0).unwrap().positions
    }

    fn at(byte: usize, side: Side) -> Caret {
        Caret { byte, side }
    }

    /// Checks that every character has a caret position, that carets move right
    /// along a line, and that clicking on a caret gives that caret back.
    fn assert_round_trip(runs: &[Run], width: f64) {
        let text: String = runs.iter().map(|run| run.text.as_str()).collect();
        let map = map(runs, width);
        let mut bytes: Vec<usize> = map.carets().iter().map(|caret| caret.byte).collect();
        bytes.dedup();
        let expected: Vec<usize> = text
            .grapheme_indices(true)
            .map(|(byte, _)| byte)
            .chain([text.len()])
            .collect();
        assert_eq!(bytes, expected, "width {width}");

        let mut previous: Option<CaretRect> = None;
        for caret in map.carets() {
            let rect = map.caret_rect(caret).unwrap();
            if let Some(previous) = previous.filter(|p| p.top == rect.top) {
                assert!(rect.x >= previous.x, "{caret:?} moved left");
            }
            previous = Some(rect);

            let hit = map.hit(Point {
                x: rect.x,
                y: (rect.top + rect.bottom) / 2.0,
            });
            // Carets held at the right edge share one place, so compare places.
            assert_eq!(
                map.caret_rect(hit),
                Some(rect),
                "{caret:?} at width {width}"
            );
            if rect.x < width - MARGIN - 0.01 {
                assert_eq!(hit, caret, "width {width}");
            }
        }
    }

    #[test]
    fn edt_wrapped_and_bold_text_round_trips() {
        let runs = [
            run("Plain text that wraps, then ", false),
            run("bold text that also wraps, ", true),
            run("then half", false),
            run("bold", true),
            run(" words and an end.", false),
        ];
        for width in [50.0, 90.0, 150.0, 300.0, 2000.0] {
            assert_round_trip(&runs, width);
        }
    }

    #[test]
    fn edt_trailing_spaces_round_trip() {
        for text in [
            "end   ",
            "   ",
            " ",
            "   start",
            "many       spaces       wrap",
        ] {
            for width in [40.0, 80.0, 400.0] {
                assert_round_trip(&[run(text, false)], width);
            }
        }
        assert_round_trip(&[run("plain  ", false), run("  bold  ", true)], 400.0);
    }

    #[test]
    fn edt_trailing_spaces_move_the_caret() {
        let map = map(&[run("end  ", false)], 400.0);
        let x = |byte| map.caret_rect(at(byte, Side::LineStart)).unwrap().x;
        assert!(x(4) > x(3) + 1.0);
        assert!(x(5) > x(4) + 1.0);
    }

    #[test]
    fn edt_wrap_has_two_carets() {
        let map = map(&[run("aaaa bbbb", false)], 45.0);
        let end = map.caret_rect(at(5, Side::LineEnd)).unwrap();
        let start = map.caret_rect(at(5, Side::LineStart)).unwrap();
        assert!(end.top < start.top);
        assert!((start.x - MARGIN).abs() < 0.01);
        assert!(end.x > start.x);
    }

    #[test]
    fn edt_accents_and_ligatures_round_trip() {
        assert_round_trip(
            &[run(
                "office ﬁ fjord caf\u{e9} cafe\u{301} x\u{304}\u{302}",
                false,
            )],
            400.0,
        );
    }

    #[test]
    fn edt_ligature_has_a_stop_inside() {
        let map = map(&[run("fi", false)], 400.0);
        let x = |byte| map.caret_rect(at(byte, Side::LineStart)).unwrap().x;
        assert!(x(0) < x(1) && x(1) < x(2));
    }

    #[test]
    fn edt_empty_paragraph_has_a_full_height_caret() {
        for runs in [vec![], vec![run("", false)]] {
            let empty = map(&runs, 400.0);
            assert_eq!(empty.carets(), [at(0, Side::LineStart)]);
            let rect = empty.caret_rect(at(0, Side::LineStart)).unwrap();
            let typed = map(&[run("x", false)], 400.0);
            // Typing the first letter must not move the caret's starting place.
            assert_eq!(typed.caret_rect(at(0, Side::LineStart)), Some(rect));
        }
    }

    #[test]
    fn edt_clicks_outside_the_text_find_the_nearest_position() {
        let map = map(&[run("aaaa bbbb", false)], 45.0);
        let hit = |x, y| map.hit(Point { x, y });
        assert_eq!(hit(-50.0, -50.0), at(0, Side::LineStart));
        assert_eq!(hit(900.0, 900.0), at(9, Side::LineStart));
    }
}
