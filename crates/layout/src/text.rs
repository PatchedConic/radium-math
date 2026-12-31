//! Lays out one block of text with Typst.
//!
//! The text goes to Typst as literal strings, never as markup (SEC-01). Each
//! piece of text gets its own span, a number that Typst copies onto every glyph
//! it draws. The span and the glyph's byte offset lead back to the document.

use radium_core::calc::Outcome;
use radium_core::doc::{BlockKind, Format, Inline, OBJECT, Text, TextScript};
use radium_core::math::MathRow;
use typst::foundations::{Content, NativeElement, Smart};
use typst::layout::{Abs, BoxElem, HAlignment, HElem, PadElem, Sizing};
use typst::model::ParElem;
use typst::syntax::Span;
use typst::text::{FontFamily, FontList, SubElem, SuperElem, TextElem, UnderlineElem};
use typst_layout::Page;

use crate::block::BlockContent;
use crate::image;
use crate::math::{self, ERROR_COLOR, QUIET_COLOR};
use crate::page::{MARGIN, Rgb, colored, part_index, span, text_size, typeset};
use crate::positions::TextPositions;
use crate::world::CODE_FONT;

/// Typst stores the offset within a span in 16 bits, and reports 0 beyond that.
/// Longer runs are split into pieces of at most this many bytes.
const MAX_PIECE_BYTES: usize = 60_000;

/// The size of each heading level, in points. M5-T2 makes them part of a theme.
const HEADING_SIZES: [f64; 4] = [18.0, 14.0, 12.0, 11.0];

/// The code font looks larger than the text font at the same size.
const CODE_SIZE: f64 = 9.0;

/// How far each list level is indented, in points.
const LIST_INDENT: f64 = 20.0;

/// The width of a tab, in points. The text of a paragraph that starts with one lines
/// up with the text of a list.
pub(crate) const TAB_WIDTH: f64 = LIST_INDENT;

/// The space between a list marker and the text, in points.
const MARKER_GAP: f64 = 6.0;

const LINK_COLOR: Rgb = (0x1a, 0x4f, 0xa0);

/// The start of each piece of text, as a byte offset into the whole block. Piece
/// `i` has the span `span(i)`.
pub(crate) struct Pieces {
    starts: Vec<usize>,
    /// The pieces that stand for one character, `OBJECT`: math and live values.
    objects: Vec<usize>,
    /// The pieces that consist of tabs.
    tabs: Vec<usize>,
    /// The span of the character that keeps the line open in a block where
    /// nothing else is drawn.
    placeholder: Option<usize>,
}

impl Pieces {
    /// The byte of the block's text that a glyph came from. `None` for glyphs
    /// that are not document text.
    pub(crate) fn byte(&self, (span, offset): (Span, u16)) -> Option<usize> {
        Some(self.starts.get(part_index(span)?)? + usize::from(offset))
    }

    /// The piece and byte of the math or live value that something was drawn for.
    pub(crate) fn object(&self, span: Span) -> Option<(usize, usize)> {
        let piece = part_index(span).filter(|piece| self.objects.contains(piece))?;
        Some((piece, *self.starts.get(piece)?))
    }

    pub(crate) fn is_tab(&self, span: Span) -> bool {
        part_index(span).is_some_and(|piece| self.tabs.binary_search(&piece).is_ok())
    }

    /// True for a glyph on whose line the caret can stand.
    pub(crate) fn holds_caret(&self, glyph: (Span, u16)) -> bool {
        self.byte(glyph).is_some()
            || (self.placeholder.is_some() && part_index(glyph.0) == self.placeholder)
    }
}

/// Builds the runs of a text. `is_blank` is true if nothing in it is drawn.
fn runs(text: &Text, outcome: &Outcome, is_blank: bool) -> (Content, Pieces) {
    let mut starts = Vec::new();
    let mut objects = Vec::new();
    let mut tabs = Vec::new();
    let mut parts = Vec::new();
    let mut byte = 0;
    for run in text.runs() {
        if let Some(inline) = &run.format.inline {
            for _ in run.text.chars() {
                let content = object(inline, outcome, starts.len());
                parts.push(formatted(content, &run.format));
                objects.push(starts.len());
                starts.push(byte);
                byte += OBJECT.len_utf8();
            }
            continue;
        }
        let mut rest = run.text.as_str();
        while !rest.is_empty() {
            // Tabs are pieces of their own.
            let is_tab = rest.starts_with('\t');
            let end = rest.find(|c| (c == '\t') != is_tab).unwrap_or(rest.len());
            let end = rest.floor_char_boundary(end.min(MAX_PIECE_BYTES));
            let (piece, tail) = rest.split_at(end);
            let text = if is_tab {
                // Typst has no tabs. A wide space takes up as many bytes.
                tabs.push(starts.len());
                let spaces = TextElem::packed(" ".repeat(piece.len()));
                let spaces = spaces.spanned(span(starts.len()));
                spaces.set(TextElem::spacing, Abs::pt(TAB_WIDTH).into())
            } else {
                TextElem::packed(piece).spanned(span(starts.len()))
            };
            parts.push(formatted(text, &run.format));
            starts.push(byte);
            byte += piece.len();
            rest = tail;
        }
    }
    let placeholder = (is_blank || parts.is_empty()).then(|| {
        // Typst makes no line for an empty paragraph. A no-break space draws
        // nothing but does make one. (A zero-width space gets no glyph, and so
        // no line.)
        let index = starts.len();
        parts.push(TextElem::packed("\u{A0}").spanned(span(index)));
        index
    });
    let pieces = Pieces {
        starts,
        objects,
        tabs,
        placeholder,
    };
    (Content::sequence(parts), pieces)
}

/// Math or a live value in the text. A value that does not exist shows its name in
/// red, and never an older value (MTH-12).
fn object(inline: &Inline, outcome: &Outcome, piece: usize) -> Content {
    let after = |name: &MathRow, sign: &str, color| {
        let sign = TextElem::packed(sign).spanned(span(piece));
        colored(Content::sequence([math::inline(name, piece), sign]), color)
    };
    match inline {
        Inline::Math(row) => math::inline(row, piece),
        Inline::Value(name) => {
            let values = match outcome {
                Outcome::Live(values) => values.as_slice(),
                Outcome::Nothing
                | Outcome::Value(_)
                | Outcome::Check { .. }
                | Outcome::Incomplete(_)
                | Outcome::Error(_)
                | Outcome::Pending => &[],
            };
            match values.iter().find(|(other, _)| other == name) {
                Some((_, Ok(value))) => math::inline(value, piece),
                Some((_, Err(_))) => after(name, "?", ERROR_COLOR),
                None => after(name, "…", QUIET_COLOR),
            }
        }
    }
}

fn formatted(mut content: Content, format: &Format) -> Content {
    if format.bold {
        content = content.strong();
    }
    if format.italic {
        content = content.emph();
    }
    if format.code {
        let font = FontList(vec![FontFamily::new(CODE_FONT)]);
        content = content
            .set(TextElem::font, font)
            .set(TextElem::size, text_size(CODE_SIZE));
    }
    match format.script {
        // Typst raises and shrinks the letters itself, so that every letter works
        // and not only those that the font has a raised form of.
        Some(TextScript::Super) => {
            let raised = SuperElem::new(content).with_typographic(false);
            content = raised.pack();
        }
        Some(TextScript::Sub) => {
            let lowered = SubElem::new(content).with_typographic(false);
            content = lowered.pack();
        }
        None => {}
    }
    if format.link.is_some() {
        content = colored(content, LINK_COLOR);
    }
    if format.underline || format.link.is_some() {
        content = UnderlineElem::new(content).pack();
    }
    content
}

/// The text of a list item, with its marker hanging in front.
fn list_item(content: Content, marker: &str, depth: u8) -> Content {
    let marker = Content::sequence([
        TextElem::packed(marker),
        HElem::new(Abs::pt(MARKER_GAP).into()).pack(),
    ]);
    let marker = BoxElem::new()
        .with_width(Sizing::Rel(Abs::pt(LIST_INDENT).into()))
        .with_body(Some(marker.aligned(HAlignment::Right.into())));
    let line = ParElem::new(Content::sequence([marker.pack(), content]))
        .with_hanging_indent(Abs::pt(LIST_INDENT).into());
    let left = Abs::pt(f64::from(depth) * LIST_INDENT);
    PadElem::new(line.pack()).with_left(left.into()).pack()
}

fn content(block: BlockContent, is_blank: bool, width: f64) -> Result<(Content, Pieces), String> {
    let BlockContent {
        kind,
        number,
        outcome,
    } = block;
    let empty = Text::default();
    let (content, pieces) = runs(kind.text().unwrap_or(&empty), outcome, is_blank);
    let content = match kind {
        BlockKind::Heading { level, .. } => {
            let index = usize::from(*level).saturating_sub(1);
            let size = HEADING_SIZES[index.min(HEADING_SIZES.len() - 1)];
            let heading = content.strong().set(TextElem::size, text_size(size));
            ParElem::new(heading).pack()
        }
        BlockKind::ListItem { depth, .. } => {
            let marker = match number {
                Some(number) => format!("{number}."),
                None if depth.is_multiple_of(2) => "•".to_owned(),
                None => "–".to_owned(),
            };
            list_item(content, &marker, *depth)
        }
        BlockKind::Image { image, style, .. } => {
            image::with_caption(image, *style, content, width - 2.0 * MARGIN)?
        }
        BlockKind::Paragraph(_) | BlockKind::Math { .. } => ParElem::new(content).pack(),
    };
    Ok((content, pieces))
}

/// Lays out a block of text. `width` is in Typst points and includes the margins.
pub(crate) fn layout(block: BlockContent, width: f64) -> Result<(Page, TextPositions), String> {
    // Text of invisible characters only, such as a zero-width space, has no line.
    // Then lay it out again with a line held open.
    lay_out(block, width, false).or_else(|_| lay_out(block, width, true))
}

fn lay_out(
    block: BlockContent,
    width: f64,
    is_blank: bool,
) -> Result<(Page, TextPositions), String> {
    let (body, pieces) = content(block, is_blank, width)?;
    let body = body.set(TextElem::hyphenate, Smart::Custom(false));
    let page = typeset(body, Some(width))?;
    let text = block.kind.text().map(Text::to_string).unwrap_or_default();
    let positions = TextPositions::new(&page.frame, &pieces, &text, width)?;
    Ok((page, positions))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::world::TEXT_FONT;
    use radium_core::doc::Run;
    use radium_core::edit::Mark;
    use typst::layout::{Frame, FrameItem};

    /// A block without live values.
    pub(crate) fn plain(kind: &BlockKind, number: Option<u32>) -> BlockContent<'_> {
        BlockContent {
            kind,
            number,
            outcome: &Outcome::Nothing,
        }
    }

    pub(crate) fn text(parts: &[(&str, &[Mark])]) -> Text {
        Text::new(parts.iter().map(|(text, marks)| {
            let mut format = Format::default();
            marks.iter().for_each(|mark| mark.set(&mut format, true));
            let text = (*text).to_owned();
            Run { text, format }
        }))
    }

    /// Checks every glyph against the source text, and marks the bytes covered.
    fn check(frame: &Frame, pieces: &Pieces, text: &str, covered: &mut [bool]) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => check(&group.frame, pieces, text, covered),
                FrameItem::Text(item) => {
                    let family = &item.font.info().family;
                    assert!(
                        [TEXT_FONT, CODE_FONT].contains(&family.as_str()),
                        "{family}"
                    );
                    for glyph in &item.glyphs {
                        // A list marker has no place in the text.
                        let Some(start) = pieces.byte(glyph.span) else {
                            continue;
                        };
                        let drawn = &item.text[glyph.range()];
                        let source = text[start..start + drawn.len()].replace('\t', " ");
                        assert_eq!(source, drawn);
                        covered[start..start + drawn.len()].fill(true);
                    }
                }
                FrameItem::Shape(..)
                | FrameItem::Image(..)
                | FrameItem::Link(..)
                | FrameItem::Tag(_) => {}
            }
        }
    }

    fn assert_every_letter_is_drawn(kind: &BlockKind, width: f64) {
        let text = kind.text().unwrap().to_string();
        let (body, pieces) = content(plain(kind, Some(12)), false, 480.0).unwrap();
        let page = typeset(body, Some(width)).unwrap();
        let mut covered = vec![false; text.len()];
        check(&page.frame, &pieces, &text, &mut covered);
        let missing = covered.iter().position(|c| !c);
        assert_eq!(missing, None, "byte with no glyph");
    }

    #[test]
    fn txt_01_every_glyph_leads_back_to_its_text() {
        let text = text(&[
            ("Every glyph must lead back to its text, ", &[]),
            ("including bold words that wrap ", &[Mark::Bold]),
            (
                "onto new lines, the office ligatures and é, e\u{301}.  ",
                &[],
            ),
            ("Italic, ", &[Mark::Italic]),
            ("both\t\tand tabs\t", &[Mark::Italic, Mark::Bold]),
            ("underlined ", &[Mark::Underline]),
            ("code() ", &[Mark::Code]),
            ("x", &[]),
            ("low and ", &[Mark::Subscript]),
            ("high (100%)", &[Mark::Superscript, Mark::Bold]),
        ]);
        let kinds = [
            BlockKind::Paragraph(text.clone()),
            BlockKind::Heading {
                level: 1,
                text: text.clone(),
            },
            BlockKind::ListItem {
                ordered: true,
                depth: 1,
                text,
            },
        ];
        for kind in &kinds {
            for width in [90.0, 200.0, 1000.0] {
                assert_every_letter_is_drawn(kind, width);
            }
        }
    }

    #[test]
    fn txt_01_the_caret_can_stand_beside_invisible_characters() {
        for text in [
            "\u{200b}",
            "\u{202e}",
            "\u{200b}a",
            "a\u{200b}",
            "a\u{200b}\u{200b}b",
        ] {
            let kind = BlockKind::Paragraph(Text::plain(text));
            let (_, positions) = layout(plain(&kind, None), 200.0).unwrap();
            for byte in radium_core::edit::boundaries(text) {
                let caret = radium_core::edit::TextCaret::at(byte);
                assert!(positions.caret_rect(caret).is_some(), "{text:?} at {byte}");
            }
        }
    }

    #[test]
    fn txt_01_runs_longer_than_16_bit_offsets_trace_back() {
        let long = Text::plain(&"word é ".repeat(10_000));
        assert_every_letter_is_drawn(&BlockKind::Paragraph(long), 400.0);
    }

    #[test]
    fn sec_01_typst_markup_in_text_stays_literal() {
        let markup = "#panic() *a* $x$ = \\ _b_ #read(\"/etc/passwd\") -- ... 'q' https://a";
        assert_every_letter_is_drawn(&BlockKind::Paragraph(Text::plain(markup)), 1000.0);
    }

    #[test]
    fn txt_04_a_live_value_is_drawn_from_its_outcome() {
        let row = |text: &str| text.parse::<MathRow>().unwrap();
        let format = Format {
            inline: Inline::value("MS"),
            ..Format::default()
        };
        let kind = BlockKind::Paragraph(Text::with_format("\u{FFFC}", format));
        let width = |outcome: &Outcome| {
            let block = BlockContent {
                outcome,
                ..plain(&kind, None)
            };
            let (_, positions) = layout(block, 400.0).unwrap();
            let place = |byte| {
                let caret = radium_core::edit::TextCaret::at(byte);
                positions.caret_rect(caret).unwrap().x
            };
            place(OBJECT.len_utf8()) - place(0)
        };
        let live = |value| Outcome::Live(vec![(row("MS"), value)]);
        let short = width(&live(Ok(row("2"))));
        let long = width(&live(Ok(row("123.456{MPa}"))));
        assert!(short > 2.0 && long > 4.0 * short);
        // The name itself, with a sign.
        for missing in [
            Outcome::Pending,
            Outcome::Nothing,
            live(Err("#panic()".into())),
        ] {
            assert!(width(&missing) > 2.0 * short);
        }
    }
}
