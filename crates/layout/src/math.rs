//! Lays out one math expression with Typst, and maps its caret positions to
//! places on screen (spike, M1-T3).
//!
//! Typst resets the offset within a span to 0 in math, so every character gets
//! a span of its own. Fraction bars have one too, which gives the width of the
//! fraction.

use radium_core::math::{MathCaret, MathNode, MathRow, Part, Step};
use typst::foundations::{Content, NativeElement, SymbolElem};
use typst::layout::{Abs, Frame, FrameItem, HElem};
use typst::math::{AttachElem, EquationElem, FracElem, LrElem};
use typst::visualize::Geometry;
use typst_layout::Page;

use crate::page::{part_index, span, typeset};
use crate::positions::{CaretRect, Direction, Point};

/// Drawn where a part is empty, or where a power or subscript has no base.
const EMPTY_BOX: &str = "□";

/// Space on each side of a unit, in Typst points (1/72 inch). It also keeps the
/// caret positions inside and outside the unit slot apart.
const UNIT_GAP: f64 = 1.5;

/// Heights as a share of the font size.
const CARET_ABOVE_BASELINE: f64 = 0.75;
const CARET_BELOW_BASELINE: f64 = 0.25;
/// Fraction bars are drawn this far above the baseline.
const BAR_ABOVE_BASELINE: f64 = 0.25;

/// How much a click's height within a caret counts, against its distance to the
/// side.
const MIDDLE_WEIGHT: f64 = 0.25;

/// The tree again, with the span index of everything that is drawn.
struct Row {
    nodes: Vec<Node>,
    /// The box that stands for an empty row.
    empty: Option<usize>,
}

enum Node {
    Char(usize),
    Frac {
        bar: usize,
        num: Row,
        den: Row,
    },
    Script {
        /// The box that stands for a missing base.
        base: Option<usize>,
        sub: Option<Row>,
        sup: Option<Row>,
    },
    Paren {
        open: usize,
        close: usize,
        body: Row,
    },
    Unit(Row),
}

/// Builds Typst content, and counts the spans it hands out.
#[derive(Default)]
struct Builder {
    spans: usize,
}

impl Builder {
    fn next(&mut self) -> usize {
        self.spans += 1;
        self.spans - 1
    }

    /// One symbol, given to Typst as literal text (SEC-01).
    fn symbol(&mut self, text: impl Into<String>) -> (Content, usize) {
        let index = self.next();
        let symbol = SymbolElem::packed(text.into()).spanned(span(index));
        (symbol, index)
    }

    fn row(&mut self, row: &MathRow) -> (Content, Row) {
        let mut parts = Vec::new();
        let mut nodes = Vec::new();
        for (index, node) in row.0.iter().enumerate() {
            let before = index.checked_sub(1).map(|before| &row.0[before]);
            nodes.push(self.node(node, before, &mut parts));
        }
        let empty = nodes.is_empty().then(|| {
            let (content, index) = self.symbol(EMPTY_BOX);
            parts.push(content);
            index
        });
        (Content::sequence(parts), Row { nodes, empty })
    }

    /// Adds the content of `node` to `parts`.
    fn node(
        &mut self,
        node: &MathNode,
        before: Option<&MathNode>,
        parts: &mut Vec<Content>,
    ) -> Node {
        match node {
            MathNode::Char(c) => {
                let (content, index) = self.symbol(shown(*c));
                parts.push(content);
                Node::Char(index)
            }
            MathNode::Frac { num, den } => {
                let bar = self.next();
                let (num_content, num) = self.row(num);
                let (den_content, den) = self.row(den);
                let frac = FracElem::new(num_content, den_content);
                parts.push(frac.pack().spanned(span(bar)));
                Node::Frac { bar, num, den }
            }
            MathNode::Script { sup, sub } => {
                // Typst wants the base and its scripts as one element, so the
                // content before this node becomes the base.
                let (content, base) = match parts.pop_if(|_| has_base(before)) {
                    Some(content) => (content, None),
                    None => {
                        let (content, index) = self.symbol(EMPTY_BOX);
                        (content, Some(index))
                    }
                };
                let (sub_content, sub) = sub.as_ref().map(|row| self.row(row)).unzip();
                let (sup_content, sup) = sup.as_ref().map(|row| self.row(row)).unzip();
                let attach = AttachElem::new(content)
                    .with_br(sub_content)
                    .with_tr(sup_content);
                parts.push(attach.pack());
                Node::Script { base, sub, sup }
            }
            MathNode::Paren(body) => {
                let (open_content, open) = self.symbol("(");
                let (body_content, body) = self.row(body);
                let (close_content, close) = self.symbol(")");
                let all = Content::sequence([open_content, body_content, close_content]);
                parts.push(LrElem::new(all).pack());
                Node::Paren { open, close, body }
            }
            MathNode::Unit(body) => {
                let gap = || HElem::new(Abs::pt(UNIT_GAP).into()).pack();
                let (content, body) = self.row(body);
                let all = Content::sequence([gap(), content, gap()]);
                parts.push(all.set(EquationElem::italic, Some(false)));
                Node::Unit(body)
            }
        }
    }
}

/// What to draw for a character of the document.
fn shown(c: char) -> char {
    match c {
        '*' => '⋅',
        '-' => '−',
        _ => c,
    }
}

/// True if a power or subscript can sit on the node before it.
fn has_base(before: Option<&MathNode>) -> bool {
    match before {
        Some(MathNode::Char(c)) => c.is_alphanumeric() || *c == '.',
        Some(MathNode::Frac { .. } | MathNode::Paren(_) | MathNode::Unit(_)) => true,
        Some(MathNode::Script { .. }) | None => false,
    }
}

/// What Typst drew for one span: a symbol or a fraction bar.
#[derive(Clone, Copy)]
struct Ink {
    left: f64,
    right: f64,
    /// The baseline of a symbol, or the height of a bar.
    y: f64,
    /// The font size. Zero for a bar.
    size: f64,
}

/// Finds the ink of every span.
fn collect(frame: &Frame, x: f64, y: f64, inks: &mut [Option<Ink>]) {
    let mut add = |index: Option<usize>, ink: Ink| {
        let Some(slot) = index.and_then(|index| inks.get_mut(index)) else {
            return;
        };
        // A tall parenthesis can be drawn as several glyphs.
        *slot = Some(slot.map_or(ink, |old| Ink {
            left: old.left.min(ink.left),
            right: old.right.max(ink.right),
            ..old
        }));
    };
    let mut groups = Vec::new();
    for (position, item) in frame.items() {
        let (x, y) = (x + position.x.to_pt(), y + position.y.to_pt());
        match item {
            // Nothing we use is rotated or scaled, so the group's own transform
            // is not needed.
            FrameItem::Group(group) => groups.push((&group.frame, x, y)),
            FrameItem::Text(text) => {
                let mut left = x;
                for glyph in &text.glyphs {
                    let right = left + glyph.x_advance.at(text.size).to_pt();
                    let size = text.size.to_pt();
                    add(
                        part_index(glyph.span.0),
                        Ink {
                            left,
                            right,
                            y,
                            size,
                        },
                    );
                    left = right;
                }
            }
            FrameItem::Shape(shape, span) => {
                if let Geometry::Line(end) = shape.geometry {
                    let right = x + end.x.to_pt();
                    add(
                        part_index(*span),
                        Ink {
                            left: x,
                            right,
                            y,
                            size: 0.0,
                        },
                    );
                }
            }
            FrameItem::Image(..) | FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
    for (frame, x, y) in groups {
        collect(frame, x, y, inks);
    }
}

/// Where the caret can stand in an expression. Lengths are in Typst points,
/// from the top left of the image.
pub struct MathPositions {
    /// Never empty.
    stops: Vec<(MathCaret, CaretRect)>,
}

/// The space a row or node takes up from left to right, and the line its text
/// stands on.
#[derive(Clone, Copy)]
struct Extent {
    left: f64,
    right: f64,
    baseline: f64,
    size: f64,
}

struct Mapper<'a> {
    inks: &'a [Option<Ink>],
    path: Vec<Step>,
    stops: Vec<(MathCaret, CaretRect)>,
}

impl Mapper<'_> {
    fn ink(&self, index: usize) -> Result<Extent, String> {
        let ink = self.inks.get(index).copied().flatten();
        let ink = ink.ok_or("part of the expression was not drawn")?;
        Ok(Extent {
            left: ink.left,
            right: ink.right,
            baseline: ink.y,
            size: ink.size,
        })
    }

    fn part(&mut self, index: usize, part: Part, row: &Row) -> Result<Extent, String> {
        self.path.push(Step { index, part });
        let extent = self.row(row);
        self.path.pop();
        extent
    }

    /// Adds the stops of a row and of everything in it.
    fn row(&mut self, row: &Row) -> Result<Extent, String> {
        let nodes = row.nodes.iter().enumerate();
        let extents = nodes
            .map(|(index, node)| self.node(index, node))
            .collect::<Result<Vec<_>, _>>()?;
        let extents = match row.empty {
            Some(empty) => vec![self.ink(empty)?],
            None => extents,
        };
        let (Some(first), Some(last)) = (extents.first(), extents.last()) else {
            return Err("a row has nothing in it".into());
        };
        // The largest text sets the caret height. Scripts and the parts of a
        // small fraction are smaller than the row they are in.
        let line = extents
            .iter()
            .fold(*first, |best, e| if e.size > best.size { *e } else { best });
        let rect = |x| CaretRect {
            x,
            top: line.baseline - CARET_ABOVE_BASELINE * line.size,
            bottom: line.baseline + CARET_BELOW_BASELINE * line.size,
        };
        // An empty row has one stop, to the left of its box.
        let after = extents.iter().take(row.nodes.len()).map(|e| e.right);
        for (index, x) in std::iter::once(first.left).chain(after).enumerate() {
            let path = self.path.clone();
            self.stops.push((MathCaret { path, index }, rect(x)));
        }
        Ok(Extent {
            left: first.left,
            right: last.right,
            ..line
        })
    }

    fn node(&mut self, index: usize, node: &Node) -> Result<Extent, String> {
        match node {
            Node::Char(ink) => self.ink(*ink),
            Node::Frac { bar, num, den } => {
                let num = self.part(index, Part::Num, num)?;
                let den = self.part(index, Part::Den, den)?;
                let bar = self.ink(*bar)?;
                let size = num.size.max(den.size);
                Ok(Extent {
                    baseline: bar.baseline + BAR_ABOVE_BASELINE * size,
                    size,
                    ..bar
                })
            }
            Node::Script { base, sub, sup } => {
                let base = base.map(|base| self.ink(base)).transpose()?;
                let sub = sub.as_ref().map(|row| self.part(index, Part::Sub, row));
                let sup = sup.as_ref().map(|row| self.part(index, Part::Sup, row));
                let scripts = [sub.transpose()?, sup.transpose()?];
                base.into_iter()
                    .chain(scripts.into_iter().flatten())
                    .reduce(|a, b| Extent {
                        left: a.left.min(b.left),
                        right: a.right.max(b.right),
                        ..a
                    })
                    .ok_or_else(|| "a script has no parts".into())
            }
            Node::Paren { open, close, body } => {
                let body = self.part(index, Part::Paren, body)?;
                Ok(Extent {
                    left: self.ink(*open)?.left,
                    right: self.ink(*close)?.right,
                    ..body
                })
            }
            Node::Unit(body) => {
                let body = self.part(index, Part::Unit, body)?;
                Ok(Extent {
                    left: body.left - UNIT_GAP,
                    right: body.right + UNIT_GAP,
                    ..body
                })
            }
        }
    }
}

impl MathPositions {
    /// Where to draw the caret. `None` if it is not in this expression.
    pub fn caret_rect(&self, at: &MathCaret) -> Option<CaretRect> {
        let stop = self.stops.iter().find(|(caret, _)| caret == at);
        stop.map(|(_, rect)| *rect)
    }

    /// The caret position nearest to a click.
    pub fn hit(&self, point: Point) -> MathCaret {
        // Caret heights overlap, as in a power beside its base. The distance from
        // the caret's middle decides there, so it counts too, but for less.
        let distance = |rect: &CaretRect| {
            let outside = (rect.top - point.y).max(point.y - rect.bottom).max(0.0);
            let from_middle = ((rect.top + rect.bottom) / 2.0 - point.y).abs();
            (rect.x - point.x).abs() + outside + MIDDLE_WEIGHT * from_middle
        };
        let nearest = self
            .stops
            .iter()
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)));
        nearest.map(|(caret, _)| caret.clone()).unwrap_or_default()
    }

    /// The caret after Up or Down: from the denominator to the numerator, or
    /// from a subscript to its power, and back. `None` if there is nowhere to go.
    pub fn vertical(&self, at: &MathCaret, direction: Direction) -> Option<MathCaret> {
        let x = self.caret_rect(at)?.x;
        // From the innermost structure outward.
        at.path.iter().enumerate().rev().find_map(|(depth, step)| {
            let part = match (step.part, direction) {
                (Part::Den, Direction::Up) => Part::Num,
                (Part::Num, Direction::Down) => Part::Den,
                (Part::Sub, Direction::Up) => Part::Sup,
                (Part::Sup, Direction::Down) => Part::Sub,
                (
                    Part::Num | Part::Den | Part::Sub | Part::Sup | Part::Paren | Part::Unit,
                    Direction::Up | Direction::Down,
                ) => return None,
            };
            let mut path = at.path[..depth].to_vec();
            path.push(Step { part, ..*step });
            let inside = self.stops.iter().filter(|(caret, _)| caret.path == path);
            let nearest =
                inside.min_by(|(_, a), (_, b)| (a.x - x).abs().total_cmp(&(b.x - x).abs()));
            nearest.map(|(caret, _)| caret.clone())
        })
    }
}

/// Builds one expression for a longer document. `first` is the first span number
/// it may use. Also returns the first one left over.
pub(crate) fn content(row: &MathRow, first: usize) -> (Content, usize) {
    let mut builder = Builder { spans: first };
    let (body, _) = builder.row(row);
    let equation = EquationElem::new(body).with_block(true);
    (equation.pack(), builder.spans)
}

pub(crate) fn layout(row: &MathRow) -> Result<(Page, MathPositions), String> {
    let mut builder = Builder::default();
    let (content, drawn) = builder.row(row);
    // A block equation draws fractions at full size.
    let page = typeset(EquationElem::new(content).with_block(true).pack(), None)?;
    let mut inks = vec![None; builder.spans];
    collect(&page.frame, 0.0, 0.0, &mut inks);
    let mut mapper = Mapper {
        inks: &inks,
        path: Vec::new(),
        stops: Vec::new(),
    };
    mapper.row(&drawn)?;
    let stops = mapper.stops;
    Ok((page, MathPositions { stops }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use radium_core::math::{MathAction, MathState, apply};

    /// Types `keys`, where `>` stands for the Right arrow.
    fn typed(keys: &str) -> MathState {
        keys.chars().fold(MathState::default(), |state, key| {
            let action = match key {
                '>' => MathAction::MoveRight,
                _ => MathAction::Type(key),
            };
            apply(&state, action)
        })
    }

    const CASES: [&str; 16] = [
        "sigma_max>:=F/A*2 in^2",
        "sigma_max>^2>+1",
        "",
        "/",
        "x^",
        "^2",
        "a+_i",
        "2 ",
        "()",
        "((a/b)/c",
        "a/b>/c>/d",
        "(a/b)^2>/c",
        "2 kg*m/s^2",
        "x^y^z",
        "a/b>^2",
        "2 m>_i>^j",
    ];

    #[test]
    fn mth_01_every_caret_position_is_on_screen_once() {
        for keys in CASES {
            let row = typed(keys).row;
            let (_, positions) = layout(&row).unwrap();
            let carets = row.carets();
            assert_eq!(positions.stops.len(), carets.len(), "{keys}");
            for caret in carets {
                let rect = positions.caret_rect(&caret).unwrap();
                assert!(rect.bottom - rect.top > 3.0, "{keys} {caret:?} {rect:?}");
            }
        }
    }

    #[test]
    fn mth_01_clicking_a_caret_position_returns_it() {
        for keys in CASES {
            let row = typed(keys).row;
            let (_, positions) = layout(&row).unwrap();
            for (caret, rect) in &positions.stops {
                let y = (rect.top + rect.bottom) / 2.0;
                // Screen positions are rounded, so a tiny error must not matter.
                for error in [-0.01, 0.0, 0.01] {
                    let x = rect.x + error;
                    let hit = positions.hit(Point { x, y });
                    assert_eq!(hit, *caret, "{keys} at {rect:?}");
                }
            }
        }
    }

    #[test]
    fn mth_01_positions_in_a_part_run_left_to_right() {
        let row = typed(CASES[0]).row;
        let (_, positions) = layout(&row).unwrap();
        let rects = |path: &[Step]| -> Vec<f64> {
            let inside = positions.stops.iter().filter(|(c, _)| c.path == path);
            inside.map(|(_, rect)| rect.x).collect()
        };
        for (caret, _) in &positions.stops {
            assert!(rects(&caret.path).is_sorted(), "{caret:?}");
        }
    }

    #[test]
    fn mth_01_up_and_down_cross_the_fraction_bar() {
        // The caret is inside the power of the unit in the denominator.
        let state = typed("F/A*2 in^2");
        let (_, positions) = layout(&state.row).unwrap();
        let up = positions.vertical(&state.caret, Direction::Up).unwrap();
        assert_eq!(up.path.last().unwrap().part, Part::Num);
        assert_eq!(up.index, 1);
        let down = positions.vertical(&up, Direction::Down).unwrap();
        assert_eq!(down.path.last().unwrap().part, Part::Den);
        assert_eq!(positions.vertical(&up, Direction::Up), None);
    }

    #[test]
    fn sec_05_deepest_expression_lays_out() {
        for key in ["(", "/", "^"] {
            let row = typed(&key.repeat(50)).row;
            let (_, positions) = layout(&row).unwrap();
            assert_eq!(positions.stops.len(), row.carets().len());
        }
    }
}
