//! Lays out one math block with Typst, and maps its caret positions to places on
//! screen.
//!
//! Typst resets the offset within a span to 0 in math, so every character gets a
//! span of its own. Fraction bars and root signs have one too, which gives the
//! width of the structure.

use std::ops::Range;

use radium_core::calc::{Outcome, Shown};
use radium_core::design::{Color, Theme};
use radium_core::math::{BigOp, MathCaret, MathNode, MathRow, Part, Step, result_slot};
use typst::foundations::{Content, IntoValue, NativeElement, Smart, SymbolElem};
use typst::layout::{
    Abs, BlockElem, BoxElem, Frame, FrameItem, HAlignment, HElem, Point as TypstPoint, Rel, Size,
};
use typst::math::{
    AlignPointElem, AttachElem, ClassElem, EquationElem, FracElem, LrElem, RootElem,
};
use typst::model::ParElem;
use typst::text::{LinebreakElem, TextElem};
use typst::visualize::Geometry;
use typst_layout::Page;

use crate::page::{MARGIN, colored, part_index, relative_size, span, typeset};
use crate::paged::visit;
use crate::positions::{Area, CaretRect, Direction, Point};

/// Drawn where a part is empty, or where a power or subscript has no base.
const EMPTY_BOX: &str = "□";

/// Space on each side of a unit, and after a root and an integral, in Typst
/// points (1/72 inch). It keeps the caret positions inside and outside apart.
const GAP: f64 = 1.5;

/// How far the later lines of a wide equation are indented, in points.
const LATER_LINE_INDENT: f64 = 20.0;

/// The least space before the number of an equation, in points.
const NUMBER_GAP: f64 = 12.0;

/// The space above the comment of an equation, in points.
const COMMENT_GAP: f64 = 4.0;

/// The space before "pass" or "fail", in points.
const CHECK_GAP: f64 = 24.0;

/// Heights as a share of the font size.
pub(crate) const CARET_ABOVE_BASELINE: f64 = 0.75;
pub(crate) const CARET_BELOW_BASELINE: f64 = 0.25;
/// Fraction bars are drawn this far above the baseline.
const BAR_ABOVE_BASELINE: f64 = 0.25;

/// How much a click's height within a caret counts, against its distance to the
/// side.
const MIDDLE_WEIGHT: f64 = 0.25;

/// The blank sides of the empty box, in points. A click there can also mean the
/// place before or after the box.
const BOX_SIDE: f64 = 0.4;

pub(crate) const ERROR_COLOR: Color = Color([0xb0, 0x1c, 0x1c]);
const PASS_COLOR: Color = Color([0x1a, 0x70, 0x30]);
pub(crate) const QUIET_COLOR: Color = Color([0x70, 0x70, 0x70]);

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
    Root {
        sign: usize,
        index: Option<Row>,
        body: Row,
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
    Big {
        /// Everything drawn that is not in a part.
        signs: Vec<usize>,
        parts: Vec<(Part, Row)>,
    },
}

/// Builds Typst content, and counts the spans it hands out.
#[derive(Default)]
struct Builder {
    spans: usize,
    /// Inside text, everything has this span instead.
    only: Option<usize>,
}

impl Builder {
    fn next(&mut self) -> usize {
        if let Some(only) = self.only {
            return only;
        }
        self.spans += 1;
        self.spans - 1
    }

    /// One symbol, given to Typst as literal text (SEC-01).
    fn symbol(&mut self, text: impl Into<String>) -> (Content, usize) {
        let index = self.next();
        let symbol = SymbolElem::packed(text.into()).spanned(span(index));
        (symbol, index)
    }

    /// Builds a row. `breaks` holds the nodes that start a new line. `inserted`
    /// is drawn before the node with that index, and has no caret positions.
    fn row(
        &mut self,
        row: &MathRow,
        breaks: &[usize],
        mut inserted: Option<(usize, Content)>,
    ) -> (Content, Row) {
        let mut parts = Vec::new();
        let mut nodes = Vec::new();
        for (index, node) in row.0.iter().enumerate() {
            if breaks.contains(&index) {
                parts.extend(line_break());
            }
            if let Some((_, content)) = inserted.take_if(|(at, _)| *at == index) {
                parts.push(content);
            }
            let before = index.checked_sub(1).map(|before| &row.0[before]);
            let start = parts.len();
            nodes.push(self.node(node, before, &mut parts));
            if is_in_function_name(&row.0, index) && parts.len() == start + 1 {
                let name = parts.pop();
                parts.extend(name.map(upright));
            }
        }
        let empty = nodes.is_empty().then(|| {
            let (content, index) = self.symbol(EMPTY_BOX);
            parts.push(colored(content, QUIET_COLOR));
            index
        });
        (Content::sequence(parts), Row { nodes, empty })
    }

    fn part(&mut self, row: &MathRow) -> (Content, Row) {
        self.row(row, &[], None)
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
                let (num_content, num) = self.part(num);
                let (den_content, den) = self.part(den);
                let frac = FracElem::new(num_content, den_content);
                parts.push(frac.pack().spanned(span(bar)));
                Node::Frac { bar, num, den }
            }
            MathNode::Root { index, body } => {
                let sign = self.next();
                let (index_content, index) = index.as_ref().map(|row| self.part(row)).unzip();
                let (body_content, body) = self.part(body);
                let root = RootElem::new(body_content).with_index(index_content);
                let root = root.pack().spanned(span(sign));
                parts.push(one_symbol(Content::sequence([root, gap(GAP)])));
                Node::Root { sign, index, body }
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
                let (sub_content, sub) = sub.as_ref().map(|row| self.part(row)).unzip();
                let (sup_content, sup) = sup.as_ref().map(|row| self.part(row)).unzip();
                let attach = AttachElem::new(content)
                    .with_br(sub_content)
                    .with_tr(sup_content);
                parts.push(attach.pack());
                Node::Script { base, sub, sup }
            }
            MathNode::Paren(body) => {
                let (content, open, close, body) = self.parentheses(body);
                parts.push(content);
                Node::Paren { open, close, body }
            }
            MathNode::Unit(body) => {
                let (content, body) = self.part(body);
                let unit = Content::sequence([gap(GAP), upright(content), gap(GAP)]);
                // As one ordinary symbol, so that a + after it keeps its space.
                parts.push(one_symbol(unit));
                Node::Unit(body)
            }
            MathNode::Big {
                op,
                var,
                from,
                to,
                body,
            } => self.big(*op, [var, from, to, body], parts),
        }
    }

    fn parentheses(&mut self, body: &MathRow) -> (Content, usize, usize, Row) {
        let (open_content, open) = self.symbol("(");
        let (body_content, body) = self.part(body);
        let (close_content, close) = self.symbol(")");
        let all = Content::sequence([open_content, body_content, close_content]);
        (LrElem::new(all).pack(), open, close, body)
    }

    fn big(&mut self, op: BigOp, rows: [&MathRow; 4], parts: &mut Vec<Content>) -> Node {
        let [var, from, to, body] = rows;
        let (sign, sign_index) = self.symbol(op.symbol());
        let mut signs = vec![sign_index];
        let (var_content, var) = self.part(var);
        let (from_content, from) = self.part(from);
        let (to_content, to) = self.part(to);
        match op {
            BigOp::Sum => {
                let (equals, index) = self.symbol("=");
                signs.push(index);
                let below = Content::sequence([var_content, equals, from_content]);
                let sign = AttachElem::new(sign)
                    .with_b(Some(below))
                    .with_t(Some(to_content));
                // Parentheses show how far the sum reaches.
                let (content, open, close, body) = self.parentheses(body);
                signs.extend([open, close]);
                parts.extend([sign.pack(), content]);
                let var = (Part::Var, var);
                let parts = vec![var, (Part::From, from), (Part::To, to), (Part::Body, body)];
                Node::Big { signs, parts }
            }
            BigOp::Integral => {
                let sign = AttachElem::new(sign)
                    .with_br(Some(from_content))
                    .with_tr(Some(to_content));
                let (content, body) = self.part(body);
                let (d, index) = self.symbol("d");
                signs.push(index);
                let var_content = one_symbol(Content::sequence([var_content, gap(GAP)]));
                parts.extend([sign.pack(), content, gap(GAP), upright(d), var_content]);
                let limits = [(Part::From, from), (Part::To, to)];
                let last = [(Part::Body, body), (Part::Var, var)];
                let parts = limits.into_iter().chain(last).collect();
                Node::Big { signs, parts }
            }
        }
    }

    /// A result as it is shown after the equals sign. In front of a unit slot,
    /// which already shows the unit, it is only the number.
    fn value(&mut self, value: &Shown, before_slot: bool) -> Content {
        let digits = value.number.digits.chars();
        let mut parts: Vec<_> = digits.map(|c| self.symbol(shown(c)).0).collect();
        if let Some(exponent) = value.number.exponent {
            let power = exponent.to_string();
            let power: Vec<_> = power.chars().map(|c| self.symbol(shown(c)).0).collect();
            let (times, _) = self.symbol("×");
            let (one, _) = self.symbol("1");
            let (zero, _) = self.symbol("0");
            let ten = AttachElem::new(zero).with_tr(Some(Content::sequence(power)));
            parts.extend([times, one, ten.pack()]);
        }
        if before_slot {
            // The slot has the other half of the space.
            parts.push(gap(GAP));
            return Content::sequence(parts);
        }
        // The unit is written the way an author would type it.
        if let Ok(unit) = value.unit.to_string().parse::<MathRow>()
            && !unit.0.is_empty()
        {
            let (unit, _) = self.part(&unit);
            parts.extend([gap(2.0 * GAP), upright(unit)]);
        }
        Content::sequence(parts)
    }

    /// What stands on the same line as the expression.
    fn beside(&mut self, outcome: &Outcome, before_slot: bool) -> Option<Content> {
        let word = |text: &str, color: Color| {
            let text = colored(TextElem::packed(text), color);
            Some(Content::sequence([gap(CHECK_GAP), text]))
        };
        match outcome {
            Outcome::Value(value) => Some(self.value(value, before_slot)),
            Outcome::Check { pass: true, .. } => word("pass", PASS_COLOR),
            Outcome::Check { pass: false, .. } => word("fail", ERROR_COLOR),
            Outcome::Pending => word("…", QUIET_COLOR),
            Outcome::Nothing | Outcome::Live(_) | Outcome::Incomplete(_) | Outcome::Error(_) => {
                None
            }
        }
    }
}

/// Math in a line of text (TXT-03). It never breaks, and all of it has the same
/// span, because the caret cannot stand inside.
pub(crate) fn inline(row: &MathRow, part: usize) -> Content {
    let mut builder = Builder {
        only: Some(part),
        ..Builder::default()
    };
    let (content, _) = builder.part(row);
    let equation = EquationElem::new(content).with_block(false).pack();
    BoxElem::new().with_body(Some(equation)).pack()
}

/// The expression with values in place of names, which stands between the
/// expression and its result (MTH-10).
fn work_of(outcome: &Outcome) -> Option<&MathRow> {
    match outcome {
        Outcome::Value(shown) => shown.work.as_ref(),
        Outcome::Check { work, .. } => work.as_ref(),
        Outcome::Nothing
        | Outcome::Live(_)
        | Outcome::Incomplete(_)
        | Outcome::Error(_)
        | Outcome::Pending => None,
    }
}

/// Content that is spaced like a letter.
fn one_symbol(content: Content) -> Content {
    let class = "normal".into_value().cast();
    // Typst knows the class "normal", so this always succeeds.
    class.map_or(content.clone(), |class| {
        ClassElem::new(class, content).pack()
    })
}

/// Blank space, in points.
fn gap(width: f64) -> Content {
    HElem::new(Abs::pt(width).into()).pack()
}

fn upright(content: Content) -> Content {
    content.set(EquationElem::italic, Some(false))
}

/// Ends a line and begins the next one, indented.
fn line_break() -> [Content; 3] {
    [
        LinebreakElem::shared().clone(),
        AlignPointElem::shared().clone(),
        gap(LATER_LINE_INDENT),
    ]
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
        Some(
            MathNode::Char(_)
            | MathNode::Frac { .. }
            | MathNode::Root { .. }
            | MathNode::Paren(_)
            | MathNode::Unit(_),
        ) => before.is_some_and(|node| node.char().is_none() || node.word_char().is_some()),
        Some(MathNode::Script { .. } | MathNode::Big { .. }) | None => false,
    }
}

/// True for a letter of a name of several letters before parentheses, such as
/// sin(x). Function names are upright.
fn is_in_function_name(row: &[MathNode], index: usize) -> bool {
    let word = |node: &MathNode| node.word_char().is_some();
    if !word(&row[index]) {
        return false;
    }
    let start = index - row[..index].iter().rev().take_while(|n| word(n)).count();
    let end = index + row[index..].iter().take_while(|n| word(n)).count();
    end - start > 1
        && matches!(row.get(end), Some(MathNode::Paren(_)))
        && row[start].word_char().is_some_and(char::is_alphabetic)
}

/// The nodes before which a line may break: operators with something before them.
fn break_points(row: &MathRow) -> Vec<usize> {
    let is_operator = |node: &MathNode| node.char().is_some_and(|c| "+-*·×=:<>≤≥".contains(c));
    let operators = row.0.iter().enumerate().skip(1);
    operators
        // A sign after an operator belongs to the number. In :=, the = does too.
        .filter(|(i, node)| is_operator(node) && !is_operator(&row.0[i - 1]))
        .map(|(i, _)| i)
        .collect()
}

/// A place where a line may break.
#[derive(Clone, Copy)]
struct Edge {
    /// Its position in the list of places.
    place: usize,
    x: f64,
    /// Before a multiplication, which holds its factors closer together than
    /// other operators.
    is_product: bool,
}

/// Chooses where to break an expression that is too wide. `edges` holds the
/// places where it may break, in order, and `right` is where it ends.
fn choose_breaks(edges: &[Edge], left: f64, right: f64, width: f64) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut start = left;
    let mut room = width;
    while right - start > room {
        let later = edges.iter().filter(|edge| edge.x > start);
        let mut fits = later.clone().filter(|edge| edge.x - start <= room);
        // The last place that fits, but not within a product if another place
        // fills at least half the line. If none fits, the first that does not.
        let outside_product = fits
            .clone()
            .rfind(|edge| !edge.is_product && edge.x - start >= room / 2.0);
        let best = outside_product.or_else(|| fits.next_back());
        let Some(edge) = best.or_else(|| later.clone().next()) else {
            break;
        };
        breaks.push(edge.place);
        start = edge.x;
        room = width - LATER_LINE_INDENT;
    }
    breaks
}

/// What Typst drew for one span: a symbol, a fraction bar or a root sign.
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
                    let ink = Ink {
                        left,
                        right,
                        y,
                        size,
                    };
                    add(part_index(glyph.span.0), ink);
                    left = right;
                }
            }
            FrameItem::Shape(shape, span) => {
                if let Geometry::Line(end) = shape.geometry {
                    let ink = Ink {
                        left: x,
                        right: x + end.x.to_pt(),
                        y,
                        size: 0.0,
                    };
                    add(part_index(*span), ink);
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
/// from the top left of the picture.
pub struct MathPositions {
    /// Never empty, and in the order Right visits them.
    stops: Vec<Stop>,
    /// The place of every node, by the way to its row and its index there.
    nodes: Vec<(Vec<Step>, usize, Area)>,
    /// The boxes of empty rows, each with the caret inside it.
    boxes: Vec<(MathCaret, Area)>,
    /// The nodes that start a new line.
    breaks: Vec<usize>,
}

struct Stop {
    caret: MathCaret,
    rect: CaretRect,
}

/// The space that a row or node takes up, and the line its text stands on.
#[derive(Clone, Copy)]
struct Extent {
    area: Area,
    baseline: f64,
    size: f64,
}

impl Extent {
    /// This extent, grown to hold another one.
    fn with(self, other: Extent) -> Extent {
        let (a, b) = (self.area, other.area);
        let area = Area {
            left: a.left.min(b.left),
            right: a.right.max(b.right),
            top: a.top.min(b.top),
            bottom: a.bottom.max(b.bottom),
        };
        Extent { area, ..self }
    }
}

struct Mapper<'a> {
    inks: &'a [Option<Ink>],
    path: Vec<Step>,
    positions: MathPositions,
}

impl Mapper<'_> {
    fn ink(&self, index: usize) -> Result<Extent, String> {
        let ink = self.inks.get(index).copied().flatten();
        let ink = ink.ok_or("part of the expression was not drawn")?;
        let area = Area {
            left: ink.left,
            right: ink.right,
            top: ink.y - CARET_ABOVE_BASELINE * ink.size,
            bottom: ink.y + CARET_BELOW_BASELINE * ink.size,
        };
        Ok(Extent {
            area,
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

    /// Adds a caret position in the current row, and returns its number.
    fn add_stop(&mut self, index: usize) -> usize {
        let path = self.path.clone();
        let rect = CaretRect {
            x: 0.0,
            top: 0.0,
            bottom: 0.0,
        };
        let caret = MathCaret { path, index };
        self.positions.stops.push(Stop { caret, rect });
        self.positions.stops.len() - 1
    }

    /// Adds the stops of a row and of everything in it. The outermost row can
    /// have several lines.
    fn row(&mut self, row: &Row) -> Result<Extent, String> {
        // Stops go in the order Right visits them, so those of this row lie
        // between those of its nodes. Their places on screen are filled in below.
        let mut own_stops = Vec::new();
        let mut extents = Vec::new();
        for (index, node) in row.nodes.iter().enumerate() {
            own_stops.push(self.add_stop(index));
            let extent = self.node(index, node)?;
            let path = self.path.clone();
            self.positions.nodes.push((path, index, extent.area));
            extents.push(extent);
        }
        own_stops.push(self.add_stop(row.nodes.len()));
        if let Some(empty) = row.empty {
            let extent = self.ink(empty)?;
            let caret = MathCaret {
                path: self.path.clone(),
                index: 0,
            };
            self.positions.boxes.push((caret, extent.area));
            extents.push(extent);
        }

        let mut starts = vec![0];
        if self.path.is_empty() {
            starts.extend(&self.positions.breaks);
        }
        let mut rects = Vec::new();
        for (line, &start) in starts.iter().enumerate() {
            let is_last = line + 1 == starts.len();
            let end = starts.get(line + 1).copied().unwrap_or(extents.len());
            let line = &extents[start..end];
            let first = line.first().ok_or("a row has nothing in it")?;
            // The largest text sets the caret height. Scripts and the parts of a
            // small fraction are smaller than the row they are in.
            let largest = line
                .iter()
                .fold(*first, |best, e| if e.size > best.size { *e } else { best });
            let rect = |x| CaretRect {
                x,
                top: largest.baseline - CARET_ABOVE_BASELINE * largest.size,
                bottom: largest.baseline + CARET_BELOW_BASELINE * largest.size,
            };
            rects.push(rect(first.area.left));
            // At a line break, the caret stands at the start of the next line. An
            // empty row has one stop, to the left of its box.
            let after = if is_last {
                line
            } else {
                &line[..line.len() - 1]
            };
            let after = after.iter().take(row.nodes.len());
            rects.extend(after.map(|extent| rect(extent.area.right)));
        }
        for (stop, rect) in own_stops.into_iter().zip(rects) {
            self.positions.stops[stop].rect = rect;
        }

        let largest = extents.iter().copied().reduce(|best, e| {
            if e.size > best.size {
                e.with(best)
            } else {
                best.with(e)
            }
        });
        largest.ok_or_else(|| "a row has nothing in it".into())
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
                    ..bar.with(num).with(den)
                })
            }
            Node::Root {
                sign,
                index: root_index,
                body,
            } => {
                let root_index = root_index
                    .as_ref()
                    .map(|row| self.part(index, Part::Index, row))
                    .transpose()?;
                let body = self.part(index, Part::Body, body)?;
                let mut whole = body.with(self.ink(*sign)?);
                whole.area.right += GAP;
                Ok(root_index.map_or(whole, |root_index| whole.with(root_index)))
            }
            Node::Script { base, sub, sup } => {
                let base = base.map(|base| self.ink(base)).transpose()?;
                let sub = sub.as_ref().map(|row| self.part(index, Part::Sub, row));
                let sup = sup.as_ref().map(|row| self.part(index, Part::Sup, row));
                let scripts = [sub.transpose()?, sup.transpose()?];
                base.into_iter()
                    .chain(scripts.into_iter().flatten())
                    .reduce(Extent::with)
                    .ok_or_else(|| "a script has no parts".into())
            }
            Node::Paren { open, close, body } => {
                let body = self.part(index, Part::Paren, body)?;
                Ok(body.with(self.ink(*open)?).with(self.ink(*close)?))
            }
            Node::Unit(body) => {
                let mut body = self.part(index, Part::Unit, body)?;
                body.area.left -= GAP;
                body.area.right += GAP;
                Ok(body)
            }
            Node::Big { signs, parts } => {
                let ends_with_part = matches!(parts.last(), Some((Part::Var, _)));
                let mut whole: Option<Extent> = None;
                for (part, row) in parts {
                    let extent = self.part(index, *part, row)?;
                    whole = Some(match whole {
                        // The body stands on the line of the whole expression.
                        Some(whole) if *part == Part::Body => extent.with(whole),
                        Some(whole) => whole.with(extent),
                        None => extent,
                    });
                }
                for sign in signs {
                    let sign = self.ink(*sign)?;
                    whole = whole.map(|whole| whole.with(sign));
                }
                let mut whole = whole.ok_or("a sum or integral has no parts")?;
                if ends_with_part {
                    whole.area.right += GAP;
                }
                Ok(whole)
            }
        }
    }
}

impl MathPositions {
    /// Where to draw the caret. `None` if it is not in this expression.
    pub fn caret_rect(&self, at: &MathCaret) -> Option<CaretRect> {
        let stop = self.stops.iter().find(|stop| stop.caret == *at);
        stop.map(|stop| stop.rect)
    }

    /// The start or end of the expression.
    pub fn edge(&self, end: bool) -> MathCaret {
        let stop = if end {
            self.stops.last()
        } else {
            self.stops.first()
        };
        stop.map(|stop| stop.caret.clone()).unwrap_or_default()
    }

    /// The caret position nearest to a click.
    pub fn hit(&self, point: Point) -> MathCaret {
        // Anywhere in an empty box is inside it.
        let inside = |area: &Area| {
            (area.left + BOX_SIDE..=area.right - BOX_SIDE).contains(&point.x)
                && (area.top..=area.bottom).contains(&point.y)
        };
        if let Some((caret, _)) = self.boxes.iter().find(|(_, area)| inside(area)) {
            return caret.clone();
        }
        self.nearest(self.stops.iter(), point)
            .unwrap_or_else(|| self.edge(false))
    }

    fn nearest<'a>(
        &self,
        stops: impl Iterator<Item = &'a Stop>,
        point: Point,
    ) -> Option<MathCaret> {
        // Caret heights overlap, as in a power beside its base. The distance from
        // the caret's middle decides there, so it counts too, but for less.
        let distance = |rect: &CaretRect| {
            let outside = (rect.top - point.y).max(point.y - rect.bottom).max(0.0);
            let from_middle = ((rect.top + rect.bottom) / 2.0 - point.y).abs();
            (rect.x - point.x).abs() + outside + MIDDLE_WEIGHT * from_middle
        };
        stops
            .min_by(|a, b| distance(&a.rect).total_cmp(&distance(&b.rect)))
            .map(|stop| stop.caret.clone())
    }

    /// The line of the expression that a caret is on.
    fn line(&self, caret: &MathCaret) -> usize {
        let node = caret.path.first().map_or(caret.index, |step| step.index);
        self.breaks.partition_point(|&start| start <= node)
    }

    /// The caret after Up or Down: from the denominator to the numerator, from a
    /// subscript to its power, or between the limits of a sum, and back. From
    /// anywhere else, to the next line of a wide equation. `None` if there is
    /// nowhere to go.
    pub fn vertical(&self, at: &MathCaret, x: f64, direction: Direction) -> Option<MathCaret> {
        let here = self.caret_rect(at)?;
        // From the innermost structure outward.
        let inside = at.path.iter().enumerate().rev().find_map(|(depth, step)| {
            let part = other_part(step.part, direction)?;
            let mut path = at.path[..depth].to_vec();
            path.push(Step { part, ..*step });
            let stops = self.stops.iter().filter(|stop| stop.caret.path == path);
            self.nearest(stops, Point { x, y: here.top })
        });
        inside.or_else(|| {
            let line = match direction {
                Direction::Up => self.line(at).checked_sub(1)?,
                Direction::Down => self.line(at) + 1,
            };
            let on_line = |stop: &&Stop| self.line(&stop.caret) == line;
            let first = self.stops.iter().find(on_line)?;
            let y = (first.rect.top + first.rect.bottom) / 2.0;
            self.nearest(self.stops.iter().filter(on_line), Point { x, y })
        })
    }

    /// The rectangles behind some nodes of the row that `path` leads to, one for
    /// each line.
    pub fn areas(&self, path: &[Step], nodes: Range<usize>) -> Vec<Area> {
        let mut areas: Vec<(usize, Area)> = Vec::new();
        for (node_path, index, area) in &self.nodes {
            if node_path != path || !nodes.contains(index) {
                continue;
            }
            let line = if path.is_empty() {
                self.breaks.partition_point(|start| start <= index)
            } else {
                0
            };
            match areas.last_mut() {
                Some((same, whole)) if *same == line => {
                    whole.left = whole.left.min(area.left);
                    whole.right = whole.right.max(area.right);
                    whole.top = whole.top.min(area.top);
                    whole.bottom = whole.bottom.max(area.bottom);
                }
                Some(_) | None => areas.push((line, *area)),
            }
        }
        areas.into_iter().map(|(_, area)| area).collect()
    }
}

/// The part above or below another part of the same structure.
fn other_part(part: Part, direction: Direction) -> Option<Part> {
    match (part, direction) {
        (Part::Den, Direction::Up) => Some(Part::Num),
        (Part::Num, Direction::Down) => Some(Part::Den),
        (Part::Sub, Direction::Up) => Some(Part::Sup),
        (Part::Sup, Direction::Down) => Some(Part::Sub),
        (Part::From, Direction::Up) => Some(Part::To),
        (Part::To, Direction::Down) => Some(Part::From),
        (
            Part::Num
            | Part::Den
            | Part::Sub
            | Part::Sup
            | Part::From
            | Part::To
            | Part::Index
            | Part::Body
            | Part::Paren
            | Part::Unit
            | Part::Var,
            _,
        ) => None,
    }
}

/// The equation and what stands below it.
fn page(equation: Content, outcome: &Outcome, width: f64, theme: &Theme) -> Result<Page, String> {
    // A block equation draws fractions at full size, but Typst centers it. In a
    // box it stands at the left.
    let equation = EquationElem::new(equation).with_block(true).pack();
    let line = ParElem::new(BoxElem::new().with_body(Some(equation)).pack()).pack();
    let message = match outcome {
        Outcome::Error(message) => Some((message, ERROR_COLOR)),
        Outcome::Incomplete(message) => Some((message, QUIET_COLOR)),
        Outcome::Nothing
        | Outcome::Live(_)
        | Outcome::Value(_)
        | Outcome::Check { .. }
        | Outcome::Pending => None,
    };
    let message = message.map(|(message, color)| {
        // Literal text again (SEC-01): a message can quote the document.
        let text = colored(TextElem::packed(message.as_str()), color);
        let text = text.set(TextElem::size, relative_size(MESSAGE_SIZE));
        BlockElem::new()
            .with_width(Smart::Custom(Rel::from(Abs::pt(width - 2.0 * MARGIN))))
            .with_body(Some(typst::layout::BlockBody::Content(
                ParElem::new(text).pack(),
            )))
            .pack()
    });
    typeset(
        Content::sequence([line].into_iter().chain(message)),
        None,
        theme,
    )
}

/// The size of error messages, in points.
const MESSAGE_SIZE: f64 = 9.0 / 11.0;

/// A place where a new line begins, as an index into a row. The number of nodes in
/// the row stands for the end, where the result follows.
#[derive(Clone, Copy, PartialEq)]
enum Break {
    Row(usize),
    /// In the work, which has no carets.
    Work(usize),
}

struct Drawn {
    page: Page,
    positions: MathPositions,
    /// Where the nodes of the work are.
    work: Option<MathPositions>,
}

/// Builds and draws the equation with the given line breaks.
fn draw(
    row: &MathRow,
    outcome: &Outcome,
    width: f64,
    theme: &Theme,
    breaks: &[Break],
) -> Result<Drawn, String> {
    let mut builder = Builder::default();
    let slot = result_slot(row);
    let mut beside = builder.beside(outcome, slot.is_some());
    let in_work: Vec<usize> = breaks
        .iter()
        .filter_map(|at| match at {
            Break::Work(at) => Some(*at),
            Break::Row(_) => None,
        })
        .collect();
    let work = work_of(outcome).map(|work| {
        let (content, drawn) = builder.row(work, &in_work, None);
        let mut parts = vec![content];
        if let Outcome::Value(_) = outcome {
            if in_work.contains(&work.0.len()) {
                parts.extend(line_break());
            }
            parts.push(builder.symbol("=").0);
        } else {
            // A check has no equals sign before its work.
            parts.insert(0, gap(CHECK_GAP));
        }
        parts.extend(beside.take());
        beside = Some(Content::sequence(parts));
        drawn
    });
    // The number of a result stands between the = and the slot for its unit.
    let number = slot.and_then(|slot| Some((slot, beside.take()?)));
    let mut in_row: Vec<usize> = breaks
        .iter()
        .filter_map(|at| match at {
            Break::Row(at) => Some(*at),
            Break::Work(_) => None,
        })
        .collect();
    let (mut content, drawn) = builder.row(row, &in_row, number);
    if let Some(beside) = beside {
        let mut parts = vec![content];
        if in_row.last() == Some(&row.0.len()) {
            parts.extend(line_break());
        }
        parts.push(beside);
        content = Content::sequence(parts);
    }
    if !breaks.is_empty() {
        // Typst lines up what follows these points, so every line is flush left.
        content = Content::sequence([AlignPointElem::shared().clone(), content]);
    }
    let page = page(content, outcome, width, theme)?;
    let mut inks = vec![None; builder.spans];
    collect(&page.frame, 0.0, 0.0, &mut inks);
    // A result on a line of its own has no caret.
    in_row.retain(|at| *at < row.0.len());
    // If the work has several lines, the slot after it is on the last one.
    in_row.extend(slot.filter(|_| !in_work.is_empty()));
    let map = |row: &Row, breaks: Vec<usize>| {
        let mut mapper = Mapper {
            inks: &inks,
            path: Vec::new(),
            positions: MathPositions {
                stops: Vec::new(),
                nodes: Vec::new(),
                boxes: Vec::new(),
                breaks,
            },
        };
        mapper.row(row).map(|_| mapper.positions)
    };
    let positions = map(&drawn, in_row)?;
    let in_work = in_work.into_iter().filter(|at| *at > 0);
    let in_work = in_work.filter(|at| work_of(outcome).is_some_and(|work| *at < work.0.len()));
    let work = work.map(|work| map(&work, in_work.collect())).transpose()?;
    Ok(Drawn {
        page,
        positions,
        work,
    })
}

/// Lays out an expression and its outcome. One that is wider than `width`, in
/// Typst points with margins, is broken onto several lines (plan Section 13.5).
pub(crate) fn layout(
    row: &MathRow,
    outcome: &Outcome,
    number: Option<&str>,
    comment: &str,
    width: f64,
    theme: &Theme,
) -> Result<(Page, MathPositions), String> {
    let number = number.map(|number| typeset(TextElem::packed(number), None, theme));
    let number = number.transpose()?.map(|page| page.frame);
    let taken = number.as_ref().map_or(0.0, |number| {
        number.width().to_pt() - 2.0 * MARGIN + NUMBER_GAP
    });
    let (mut page, positions) = lay_out(row, outcome, width - taken, theme)?;
    if let Some(number) = number {
        // At the right edge of the text, on the first line of the expression.
        let first = positions.stops.first().ok_or("no caret")?.rect;
        // The caret is as high as the font size.
        let baseline = first.bottom - CARET_BELOW_BASELINE * (first.bottom - first.top);
        let mut own = 0.0;
        visit(&number, &mut |at, _| own = at.y.to_pt());
        let at = TypstPoint::new(Abs::pt(width) - number.width(), Abs::pt(baseline - own));
        add(&mut page.frame, at, &number);
    }
    if !comment.is_empty() {
        // Below the number, as it belongs to it. Always literal text (SEC-01).
        let text = colored(TextElem::packed(comment), QUIET_COLOR);
        let text = ParElem::new(text.set(TextElem::size, relative_size(MESSAGE_SIZE)));
        let text = text.pack().aligned(HAlignment::Right.into());
        let comment = typeset(text, Some(width), theme)?.frame;
        // Their borders lie on each other.
        let top = page.frame.height() - Abs::pt(2.0 * MARGIN - COMMENT_GAP);
        add(&mut page.frame, TypstPoint::with_y(top), &comment);
    }
    Ok((page, positions))
}

/// Draws one frame on another, which grows as needed.
fn add(frame: &mut Frame, at: TypstPoint, added: &Frame) {
    let end = at + added.size().to_point();
    let size = Size::new(frame.width().max(end.x), frame.height().max(end.y));
    frame.set_size(size);
    let everything = f64::NEG_INFINITY..f64::INFINITY;
    crate::paged::draw(frame, at, added, TypstPoint::zero(), &everything, 1.0);
}

fn lay_out(
    row: &MathRow,
    outcome: &Outcome,
    width: f64,
    theme: &Theme,
) -> Result<(Page, MathPositions), String> {
    let drawn = draw(row, outcome, width, theme, &[])?;
    let right = drawn.page.frame.width().to_pt() - MARGIN;
    if right <= width - MARGIN {
        return Ok((drawn.page, drawn.positions));
    }
    let result = matches!(
        outcome,
        Outcome::Value(_) | Outcome::Check { .. } | Outcome::Pending
    );
    let mut places: Vec<Break> = break_points(row).into_iter().map(Break::Row).collect();
    if let Some(work) = work_of(outcome) {
        let inside = break_points(work);
        let end = matches!(outcome, Outcome::Value(_)).then_some(work.0.len());
        let all = [0].into_iter().chain(inside).chain(end);
        places.extend(all.map(Break::Work));
    } else {
        let after_all = (result && !row.0.is_empty()).then_some(row.0.len());
        places.extend(result_slot(row).or(after_all).map(Break::Row));
    }
    let edge = |(place, at): (usize, &Break)| {
        let (map, row, index) = match *at {
            Break::Row(index) => (Some(&drawn.positions), Some(row), index),
            Break::Work(index) => (drawn.work.as_ref(), work_of(outcome), index),
        };
        let caret = MathCaret {
            path: Vec::new(),
            index,
        };
        let operator = row?.0.get(index).and_then(MathNode::char);
        Some(Edge {
            place,
            x: map?.caret_rect(&caret)?.x,
            is_product: operator.is_some_and(|c| "*·×".contains(c)),
        })
    };
    let edges: Vec<_> = places.iter().enumerate().filter_map(edge).collect();
    let chosen = choose_breaks(&edges, MARGIN, right, width - 2.0 * MARGIN);
    let breaks: Vec<_> = chosen.into_iter().map(|place| places[place]).collect();
    if breaks.is_empty() {
        return Ok((drawn.page, drawn.positions));
    }
    let drawn = draw(row, outcome, width, theme, &breaks)?;
    Ok((drawn.page, drawn.positions))
}

#[cfg(test)]
mod tests;
