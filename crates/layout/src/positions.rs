//! Maps positions in a block's text to places on screen, and back.
//!
//! Lengths are in Typst points (1/72 inch), measured from the top left of the
//! block's picture. Text is assumed to run left to right.

use std::collections::HashMap;
use std::ops::Range;

use radium_core::doc::OBJECT;
use radium_core::edit::{Side, TextCaret, boundaries};
use typst::layout::{Abs, Frame, FrameItem, Point as TypstPoint};
use typst::text::TextItem;
use typst::utils::Numeric;
use typst::visualize::Geometry;

use crate::math::{CARET_ABOVE_BASELINE, CARET_BELOW_BASELINE};
use crate::page::MARGIN;
use crate::text::Pieces;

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

/// A rectangle behind selected or underlined content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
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

pub struct TextPositions {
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
    /// Where the last piece of text on it began.
    last_left: f64,
    /// Where the inline math on it ends, which can be past the edge of the text.
    math_right: f64,
    clusters: Vec<Cluster>,
}

/// Glyphs whose baselines differ by less than this, in points, share a line.
const SAME_LINE: f64 = 0.5;

/// Less than this, in points, is not a step to the right.
const SAME_PLACE: f64 = 0.01;

impl TextPositions {
    /// `width` is the page width, margins included.
    pub(crate) fn new(
        frame: &Frame,
        pieces: &Pieces,
        text: &str,
        width: f64,
    ) -> Result<Self, String> {
        let mut raw = Vec::new();
        let mut objects = HashMap::new();
        measure(frame, TypstPoint::zero(), pieces, &mut objects);
        collect(frame, TypstPoint::zero(), pieces, &objects, &mut raw);
        if raw.is_empty() {
            return Err("this text has no lines".into());
        }

        // The caret may stand only between whole characters as a reader sees
        // them, so never between a letter and its accent.
        let boundaries: Vec<usize> = boundaries(text).collect();
        let starts: Vec<usize> = raw.iter().map(RawLine::start).collect();
        let lines = raw
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let end = starts.get(i + 1).copied().unwrap_or(text.len());
                // Invisible characters may come before the first glyph.
                let start = if i == 0 { 0 } else { starts[i] };
                line.finish(&boundaries, start, end, width - MARGIN)
            })
            .collect();
        Ok(Self { lines })
    }

    /// A height in the middle of each line, top to bottom.
    pub(crate) fn line_middles(&self) -> Vec<f64> {
        let middle = |line: &Line| (line.top + line.bottom) / 2.0;
        self.lines.iter().map(middle).collect()
    }

    /// Every caret position, line by line. A wrap gives two.
    #[cfg(test)]
    pub fn carets(&self) -> Vec<TextCaret> {
        (0..self.lines.len())
            .flat_map(|line| {
                (0..self.lines[line].stops.len()).map(move |stop| self.caret(line, stop))
            })
            .collect()
    }

    /// Where to draw the caret. `None` if it is not at a valid position.
    pub fn caret_rect(&self, at: TextCaret) -> Option<CaretRect> {
        let (line, stop) = self.find(at)?;
        let line = &self.lines[line];
        Some(CaretRect {
            x: line.stops[stop].x,
            top: line.top,
            bottom: line.bottom,
        })
    }

    /// The rectangles behind a range of text, one for each line it touches.
    pub fn areas(&self, range: Range<usize>) -> Vec<Area> {
        self.lines
            .iter()
            .filter_map(|line| {
                let mut inside = line
                    .stops
                    .iter()
                    .filter(|stop| (range.start..=range.end).contains(&stop.byte));
                let left = inside.next()?.x;
                let right = inside.next_back()?.x;
                (left < right).then_some(Area {
                    left,
                    right,
                    top: line.top,
                    bottom: line.bottom,
                })
            })
            .collect()
    }

    /// The caret one line up or down, as near as possible to `x`. `None` if there
    /// is no such line.
    pub fn vertical(&self, at: TextCaret, x: f64, direction: Direction) -> Option<TextCaret> {
        let (line, _) = self.find(at)?;
        let target = match direction {
            Direction::Up => line.checked_sub(1)?,
            Direction::Down => line + 1,
        };
        (target < self.lines.len()).then(|| self.nearest(target, x))
    }

    /// The start or end of the line the caret is on.
    pub fn line_edge(&self, at: TextCaret, end: bool) -> TextCaret {
        self.find(at).map_or(at, |(line, _)| {
            let last = self.lines[line].stops.len() - 1;
            self.caret(line, if end { last } else { 0 })
        })
    }

    /// The line and stop where a caret is.
    fn find(&self, at: TextCaret) -> Option<(usize, usize)> {
        let mut matches = self.lines.iter().enumerate().filter_map(|(i, line)| {
            let stop = line.stops.iter().position(|stop| stop.byte == at.byte)?;
            Some((i, stop))
        });
        match at.side {
            Side::LineEnd => matches.next(),
            Side::LineStart => matches.next_back(),
        }
    }

    /// The caret position nearest to a click.
    pub fn hit(&self, point: Point) -> TextCaret {
        // The first line whose lower edge, shared with the next line, is below
        // the point. Points past the last line belong to it.
        let last = self.lines.len() - 1;
        let line = (0..last)
            .find(|&i| point.y < (self.lines[i].bottom + self.lines[i + 1].top) / 2.0)
            .unwrap_or(last);
        self.nearest(line, point.x)
    }

    fn nearest(&self, line: usize, x: f64) -> TextCaret {
        let distance = |stop: &Stop| (stop.x - x).abs();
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

    fn caret(&self, line: usize, stop: usize) -> TextCaret {
        let at_wrap = line + 1 < self.lines.len() && stop + 1 == self.lines[line].stops.len();
        TextCaret {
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

    /// Finds the caret stops. The line holds the bytes from `start` to `end`,
    /// where the next line starts.
    fn finish(&self, boundaries: &[usize], start: usize, end: usize, right_edge: f64) -> Line {
        let mut stops = Vec::new();
        // Characters that draw nothing, such as a zero-width space, can have no
        // glyph. The caret can still stand before each, at the next glyph.
        let is_drawn = |byte: &usize| {
            let mut clusters = self.clusters.iter();
            clusters.any(|cluster| (cluster.start..cluster.end).contains(byte))
        };
        let invisible = |from: usize, to: usize, x: f64| {
            let bytes = boundaries.get(from..to).unwrap_or_default().iter();
            bytes
                .filter(|byte| !is_drawn(byte))
                .map(move |&byte| Stop { byte, x })
                .collect::<Vec<_>>()
        };
        let mut next = boundaries.partition_point(|&byte| byte < start);
        for cluster in &self.clusters {
            let first = boundaries.partition_point(|&byte| byte < cluster.start);
            stops.extend(invisible(next, first, cluster.left));
            let after = boundaries.partition_point(|&byte| byte < cluster.end);
            let inside = &boundaries[first..after];
            // A ligature has stops inside it. Space them evenly, because the
            // font gives no widths for its parts.
            for (i, &byte) in inside.iter().enumerate() {
                let share = i as f64 / inside.len() as f64;
                let x = cluster.left + share * (cluster.right - cluster.left);
                stops.push(Stop { byte, x });
            }
            next = next.max(after);
        }
        let right = self.clusters.last().map_or(self.left, |c| c.right);
        let last = boundaries.partition_point(|&byte| byte < end);
        stops.extend(invisible(next, last, right));
        stops.push(Stop {
            byte: end,
            x: right,
        });
        // Spaces at a line end can run past the edge of the text. Hold the caret
        // at the edge there, as word processors do.
        let limit = right_edge.max(self.left).max(self.math_right);
        for stop in &mut stops {
            stop.x = stop.x.min(limit);
        }
        Line {
            top: self.top,
            bottom: self.bottom,
            stops,
        }
    }
}

/// The place that each piece of inline math takes up. Its parts stand above and
/// below each other, so its place is known only when all of them are.
fn measure(frame: &Frame, origin: TypstPoint, pieces: &Pieces, areas: &mut HashMap<usize, Area>) {
    for (position, item) in frame.items() {
        let position = origin + *position;
        let (x, y) = (position.x.to_pt(), position.y.to_pt());
        let mut add = |span, area: Area| {
            let Some((piece, _)) = pieces.object(span) else {
                return;
            };
            let whole = areas.entry(piece).or_insert(area);
            whole.left = whole.left.min(area.left);
            whole.right = whole.right.max(area.right);
            whole.top = whole.top.min(area.top);
            whole.bottom = whole.bottom.max(area.bottom);
        };
        match item {
            FrameItem::Group(group) => measure(&group.frame, position, pieces, areas),
            FrameItem::Text(item) => {
                let size = item.size.to_pt();
                let mut left = x;
                for glyph in &item.glyphs {
                    let right = left + glyph.x_advance.at(item.size).to_pt();
                    let area = Area {
                        left,
                        right,
                        top: y - CARET_ABOVE_BASELINE * size,
                        bottom: y + CARET_BELOW_BASELINE * size,
                    };
                    add(glyph.span.0, area);
                    left = right;
                }
            }
            FrameItem::Shape(shape, span) => {
                if let Geometry::Line(end) = shape.geometry {
                    let area = Area {
                        left: x,
                        right: x + end.x.to_pt(),
                        top: y,
                        bottom: y,
                    };
                    add(*span, area);
                }
            }
            FrameItem::Image(..) | FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
}

/// Puts inline math on its line, as if it were one wide letter.
fn place_object(start: usize, area: Area, lines: &mut Vec<RawLine>) {
    let is_placed = |line: &RawLine| line.clusters.iter().any(|cluster| cluster.start == start);
    if lines.last().is_some_and(is_placed) {
        return;
    }
    // A new line goes back to the left. Heights do not tell, because a root sign is
    // drawn far below its own baseline.
    let is_back = |line: &RawLine| {
        let last = line.clusters.last();
        last.is_some_and(|cluster| area.left < cluster.right - 1.0)
    };
    if lines.last().is_none_or(is_back) {
        lines.push(RawLine {
            baseline: f64::NAN, // Unknown, and equal to no other.
            top: area.top,
            bottom: area.bottom,
            left: area.left,
            last_left: area.left,
            math_right: area.left,
            clusters: Vec::new(),
        });
    }
    let Some(line) = lines.last_mut() else { return };
    line.top = line.top.min(area.top);
    line.bottom = line.bottom.max(area.bottom);
    let before = line.clusters.last().map_or(area.left, |c| c.right);
    let left = area.left.max(before);
    line.last_left = left;
    line.math_right = area.right.max(left);
    line.clusters.push(Cluster {
        start,
        end: start + OBJECT.len_utf8(),
        left,
        right: area.right.max(left),
    });
}

/// Collects glyphs from a frame and the frames inside it, in reading order.
fn collect(
    frame: &Frame,
    origin: TypstPoint,
    pieces: &Pieces,
    objects: &HashMap<usize, Area>,
    lines: &mut Vec<RawLine>,
) {
    for (position, item) in frame.items() {
        let position = origin + *position;
        match item {
            // Text is never rotated or scaled, so the group's own
            // transform is not needed.
            FrameItem::Group(group) => collect(&group.frame, position, pieces, objects, lines),
            FrameItem::Text(item) => {
                let first = item.glyphs.first();
                match first.and_then(|glyph| pieces.object(glyph.span.0)) {
                    Some((piece, start)) => {
                        if let Some(area) = objects.get(&piece) {
                            place_object(start, *area, lines);
                        }
                    }
                    None => collect_text(item, position, pieces, lines),
                }
            }
            FrameItem::Shape(..)
            | FrameItem::Image(..)
            | FrameItem::Link(..)
            | FrameItem::Tag(_) => {}
        }
    }
}

fn collect_text(item: &TextItem, position: TypstPoint, pieces: &Pieces, lines: &mut Vec<RawLine>) {
    // A list marker has no place in the text, and so no line for the caret.
    if !item
        .glyphs
        .iter()
        .any(|glyph| pieces.holds_caret(glyph.span))
    {
        return;
    }
    let left = position.x.to_pt();
    let metrics = item.font.metrics();
    let baseline = position.y.to_pt();
    let top = baseline - metrics.ascender.at(item.size).to_pt();
    let bottom = baseline - metrics.descender.at(item.size).to_pt();
    let first_byte = item
        .glyphs
        .first()
        .and_then(|glyph| pieces.byte(glyph.span));
    // Raised, lowered and ordinary text on one line have different baselines, but
    // each piece begins to the right of the one before it. A new line goes back
    // to the left.
    let same_line = lines.last().is_some_and(|line| {
        (line.baseline - baseline).abs() < SAME_LINE || left > line.last_left + SAME_PLACE
    });
    // Typst also draws a shifted accent as a separate piece. It belongs to the
    // letter just drawn, so it does not start a line.
    let same_letter = first_byte.is_some()
        && lines
            .last()
            .and_then(|line| line.clusters.last())
            .is_some_and(|cluster| Some(cluster.start) == first_byte);
    if !same_line && !same_letter {
        lines.push(RawLine {
            baseline,
            top,
            bottom,
            left,
            last_left: left,
            math_right: left,
            clusters: Vec::new(),
        });
    }
    let Some(line) = lines.last_mut() else { return };
    // A shifted accent must not make the caret taller.
    if !same_letter {
        line.top = line.top.min(top);
        line.bottom = line.bottom.max(bottom);
        line.last_left = left;
    }

    let mut x = left;
    // Typst gives trimmed spaces zero width, so a following text item starts
    // where they began. Continue from the caret's own running position instead.
    if let Some(cluster) = line.clusters.last() {
        x = x.max(cluster.right);
    }
    for glyph in &item.glyphs {
        let Some(start) = pieces.byte(glyph.span) else {
            continue; // The placeholder in an empty block.
        };
        let trimmed_space =
            glyph.x_advance.is_zero() && item.text[glyph.range()].chars().all(char::is_whitespace);
        let advance: Abs = if trimmed_space && pieces.is_tab(glyph.span.0) {
            Abs::pt(pieces.tab_width)
        } else if trimmed_space {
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
    use radium_core::doc::{BlockKind, Format, Run, Text, TextScript};

    fn run(text: &str, bold: bool) -> Run {
        Run {
            text: text.into(),
            format: Format {
                bold,
                ..Format::default()
            },
        }
    }

    fn map(runs: &[Run], width: f64) -> TextPositions {
        let kind = BlockKind::Paragraph(Text::new(runs.to_vec()));
        crate::text::layout(crate::text::tests::plain(&kind, None), width)
            .unwrap()
            .1
    }

    fn at(byte: usize, side: Side) -> TextCaret {
        TextCaret { byte, side }
    }

    /// Checks that every character has a caret position, that carets move right
    /// along a line, and that clicking on a caret gives that caret back.
    fn assert_round_trip(runs: &[Run], width: f64) {
        let text = Text::new(runs.to_vec());
        assert_positions_round_trip(&map(runs, width), &text.to_string(), width);
    }

    fn assert_positions_round_trip(map: &TextPositions, text: &str, width: f64) {
        let mut bytes: Vec<usize> = map.carets().iter().map(|caret| caret.byte).collect();
        bytes.dedup();
        let expected: Vec<usize> = boundaries(text).collect();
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
    fn edt_02_wrapped_and_bold_text_round_trips() {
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
    fn edt_02_trailing_spaces_round_trip() {
        for text in [
            "end   ",
            "   ",
            " ",
            "   start",
            "many       spaces       wrap",
            "\t",
            "\t\tstart",
            "end\t",
            "a\tb \t c\t\t\td",
        ] {
            for width in [40.0, 80.0, 400.0] {
                assert_round_trip(&[run(text, false)], width);
            }
        }
        assert_round_trip(&[run("plain  ", false), run("  bold  ", true)], 400.0);
    }

    #[test]
    fn edt_02_trailing_spaces_move_the_caret() {
        let map = map(&[run("end  ", false)], 400.0);
        let x = |byte| map.caret_rect(at(byte, Side::LineStart)).unwrap().x;
        assert!(x(4) > x(3) + 1.0);
        assert!(x(5) > x(4) + 1.0);
    }

    #[test]
    fn edt_06_every_tab_has_the_same_width() {
        for text in ["\t", "\t\ta", "ab\t", "a\tb", "a \t\t"] {
            for bold in [false, true] {
                let map = map(&[run(text, bold)], 400.0);
                let x = |byte| map.caret_rect(at(byte, Side::LineStart)).unwrap().x;
                for (byte, _) in text.match_indices('\t') {
                    let width = x(byte + 1) - x(byte);
                    assert!((width - 20.0).abs() < 0.01, "{text:?}: {width}");
                }
            }
        }
    }

    #[test]
    fn edt_02_wrap_has_two_carets() {
        let map = map(&[run("aaaa bbbb", false)], 45.0);
        let end = map.caret_rect(at(5, Side::LineEnd)).unwrap();
        let start = map.caret_rect(at(5, Side::LineStart)).unwrap();
        assert!(end.top < start.top);
        assert!((start.x - MARGIN).abs() < 0.01);
        assert!(end.x > start.x);
    }

    #[test]
    fn edt_02_accents_and_ligatures_round_trip() {
        assert_round_trip(
            &[run(
                "office ﬁ fjord caf\u{e9} cafe\u{301} x\u{304}\u{302}",
                false,
            )],
            400.0,
        );
    }

    #[test]
    fn edt_02_ligature_has_a_stop_inside() {
        let map = map(&[run("fi", false)], 400.0);
        let x = |byte| map.caret_rect(at(byte, Side::LineStart)).unwrap().x;
        assert!(x(0) < x(1) && x(1) < x(2));
    }

    #[test]
    fn edt_02_empty_paragraph_has_a_full_height_caret() {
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
    fn edt_02_clicks_outside_the_text_find_the_nearest_position() {
        let map = map(&[run("aaaa bbbb", false)], 45.0);
        let hit = |x, y| map.hit(Point { x, y });
        assert_eq!(hit(-50.0, -50.0), at(0, Side::LineStart));
        assert_eq!(hit(900.0, 900.0), at(9, Side::LineStart));
    }

    #[test]
    fn edt_02_selection_covers_each_line_it_touches() {
        let map = map(&[run("aaaa bbbb cccc", false)], 45.0);
        let areas = map.areas(2..12);
        assert_eq!(areas.len(), 3);
        let x = |byte, side| map.caret_rect(at(byte, side)).unwrap().x;
        assert_eq!(areas[0].left, x(2, Side::LineStart));
        assert_eq!(areas[0].right, x(5, Side::LineEnd));
        assert_eq!(
            (areas[1].left, areas[1].right),
            (MARGIN, x(10, Side::LineEnd))
        );
        assert_eq!(
            (areas[2].left, areas[2].right),
            (MARGIN, x(12, Side::LineStart))
        );
        // Selecting one whole line must not mark the lines beside it.
        assert_eq!(map.areas(5..10).len(), 1);
        assert_eq!(map.areas(5..5).len(), 0);
    }

    #[test]
    fn edt_02_up_and_down_keep_the_column() {
        let map = map(&[run("aaaaaaaa b cccccccc", false)], 75.0);
        assert_eq!(map.lines.len(), 2, "{:?}", map.carets());
        let start = at(6, Side::LineStart);
        let x = map.caret_rect(start).unwrap().x;
        let down = map.vertical(start, x, Direction::Down).unwrap();
        assert!(down.byte > 9);
        assert_eq!(map.vertical(down, x, Direction::Up), Some(start));
        assert_eq!(map.vertical(start, x, Direction::Up), None);
        assert_eq!(map.vertical(down, x, Direction::Down), None);
    }

    #[test]
    fn edt_02_home_and_end_stay_on_the_line() {
        let map = map(&[run("aaaa bbbb", false)], 45.0);
        let end = map.line_edge(at(2, Side::LineStart), true);
        assert_eq!(end, at(5, Side::LineEnd));
        assert_eq!(map.line_edge(end, true), end);
        assert_eq!(map.line_edge(end, false), at(0, Side::LineStart));
        assert_eq!(
            map.line_edge(at(7, Side::LineStart), false),
            at(5, Side::LineStart)
        );
        assert_eq!(
            map.line_edge(at(5, Side::LineStart), true),
            at(9, Side::LineStart)
        );
    }

    #[test]
    fn txt_01_raised_and_lowered_text_stays_on_its_line() {
        let script = |text: &str, script| Run {
            text: text.into(),
            format: Format {
                script: Some(script),
                ..Format::default()
            },
        };
        let runs = [
            script("up", TextScript::Super),
            run("x", false),
            script("low", TextScript::Sub),
            script("high", TextScript::Super),
            run(" and more text x", false),
            script("2", TextScript::Super),
        ];
        assert_eq!(map(&runs, 400.0).lines.len(), 1);
        for width in [30.0, 60.0, 90.0, 400.0] {
            assert_round_trip(&runs, width);
        }
    }

    #[test]
    fn txt_02_the_caret_stays_right_of_the_list_marker() {
        let item = |text: &str, depth| BlockKind::ListItem {
            ordered: true,
            depth,
            text: Text::plain(text),
        };
        let start = |map: &TextPositions| map.caret_rect(TextCaret::at(0)).unwrap();
        let layout = |kind| {
            crate::text::layout(crate::text::tests::plain(&kind, Some("1.")), 120.0)
                .unwrap()
                .1
        };
        let map = layout(item("an item that wraps", 0));
        assert_eq!(map.lines.len(), 2);
        assert_positions_round_trip(&map, "an item that wraps", 120.0);
        // Both lines, and an empty item, begin at the same place.
        let second = map.line_edge(TextCaret::at(18), false);
        assert!((map.caret_rect(second).unwrap().x - start(&map).x).abs() < 0.01);
        assert!((start(&layout(item("", 0))).x - start(&map).x).abs() < 0.01);
        assert!(start(&map).x > MARGIN + 10.0);
        assert!(start(&layout(item("a", 1))).x > start(&map).x + 10.0);
    }

    fn object(inline: &str) -> Run {
        Run {
            text: OBJECT.to_string(),
            format: Format {
                inline: radium_core::doc::Inline::math(inline),
                ..Format::default()
            },
        }
    }

    #[test]
    fn txt_03_the_caret_stands_before_and_after_inline_math() {
        let fraction = "((a+b)/c)/(d_1)";
        let runs = [
            object(fraction),
            run(" begins, then comes ", false),
            object("σ_max=(F)/(A^2)"),
            object("√(x)"),
            run(" and some more text ", true),
            object("∑(i;1;n;i^2)"),
            object("x"),
            run("e\u{301}", false),
            object(fraction),
        ];
        for width in (90..500).step_by(7).map(f64::from) {
            assert_round_trip(&runs, width);
        }
        // Alone, and one of them on each line.
        assert_round_trip(&[object(fraction)], 200.0);
        let many: Vec<_> = (0..12).map(|i| object(&format!("(x_{i})/2"))).collect();
        for width in (30..200).step_by(5).map(f64::from) {
            assert_round_trip(&many, width);
        }
    }

    #[test]
    fn txt_03_inline_math_keeps_the_text_on_its_line() {
        let with = map(
            &[run("ab ", false), object("(a)/(b)"), run(" cd", false)],
            400.0,
        );
        assert_eq!(with.lines.len(), 1);
        let end = |map: &TextPositions| map.lines[0].stops.last().unwrap().x;
        assert!(end(&with) > end(&map(&[run("ab  cd", false)], 400.0)) + 4.0);
    }
}
