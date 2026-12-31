//! Lays out one block of text with Typst.
//!
//! The text goes to Typst as literal strings, never as markup (SEC-01). Each
//! piece of text gets its own span, a number that Typst copies onto every glyph
//! it draws. The span and the glyph's byte offset lead back to the document.

use radium_core::calc::Outcome;
use radium_core::design::Theme;
use radium_core::doc::{BlockKind, Format, Inline, OBJECT, Text, TextScript};
use radium_core::math::MathRow;
use typst::foundations::{Content, NativeElement, Smart};
use typst::layout::{Abs, BoxElem, Em, HAlignment, HElem, PadElem, Sizing};
use typst::model::{Destination, LinkElem, ParElem, Url};
use typst::syntax::Span;
use typst::text::{FontFamily, FontList, SubElem, SuperElem, TextElem, UnderlineElem};
use typst_layout::Page;

use crate::block::BlockContent;
use crate::image;
use crate::math::{self, ERROR_COLOR, QUIET_COLOR};
use crate::page::{colored, font, part_index, points, relative_size, span, text_size, typeset};
use crate::positions::TextPositions;
use crate::world::CODE_FONT;

/// Typst stores the offset within a span in 16 bits, and reports 0 beyond that.
/// Longer runs are split into pieces of at most this many bytes.
const MAX_PIECE_BYTES: usize = 60_000;

/// The size of code, as a share of that of the text around it. The code font looks
/// larger than the text font at the same size.
const CODE_SIZE: f64 = 9.0 / 11.0;

/// How far each list level is indented, as a share of the size of ordinary text. A
/// tab is as wide, so the text of a paragraph that starts with one lines up with the
/// text of a list.
const LIST_INDENT: f64 = 20.0 / 11.0;

/// The space between a list marker and the text, as such a share too.
const MARKER_GAP: f64 = 6.0 / 11.0;

/// The space after the number of a heading and of a caption, as shares of their own font
/// size.
const HEADING_GAP: f64 = 0.75;
const CAPTION_GAP: f64 = 0.33;

/// The start of each piece of text, as a byte offset into the whole block. Piece
/// `i` has the span `span(i)`.
pub(crate) struct Pieces {
    starts: Vec<usize>,
    /// The pieces that stand for one character, `OBJECT`: math and live values.
    objects: Vec<usize>,
    /// The pieces that consist of tabs.
    tabs: Vec<usize>,
    /// In points.
    pub(crate) tab_width: f64,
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
fn runs(block: BlockContent, text: &Text, is_blank: bool) -> (Content, Pieces) {
    let theme = &block.design.theme;
    let tab_width = LIST_INDENT * points(theme.text_size);
    let mut starts = Vec::new();
    let mut objects = Vec::new();
    let mut tabs = Vec::new();
    let mut parts = Vec::new();
    let mut byte = 0;
    for run in text.runs() {
        if let Some(inline) = &run.format.inline {
            for _ in run.text.chars() {
                let content = object(inline, block, starts.len());
                parts.push(formatted(content, &run.format, theme));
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
                spaces.set(TextElem::spacing, Abs::pt(tab_width).into())
            } else {
                TextElem::packed(piece).spanned(span(starts.len()))
            };
            parts.push(formatted(text, &run.format, theme));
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
        tab_width,
        placeholder,
    };
    (Content::sequence(parts), pieces)
}

/// Math, a live value or a reference in the text. A value that does not exist shows its
/// name in red, and never an older value (MTH-12). A reference that leads nowhere is a
/// red question mark.
fn object(inline: &Inline, block: BlockContent, piece: usize) -> Content {
    let after = |name: &MathRow, sign: &str, color| {
        let sign = TextElem::packed(sign).spanned(span(piece));
        colored(Content::sequence([math::inline(name, piece), sign]), color)
    };
    match inline {
        Inline::Math(row) => math::inline(row, piece),
        Inline::Reference(id) => {
            let found = block.references.iter().find(|(other, _)| other == id);
            let name = found.and_then(|(_, name)| name.as_deref());
            let text = TextElem::packed(name.unwrap_or("?")).spanned(span(piece));
            // In a box it never breaks, like a letter.
            let text = BoxElem::new().with_body(Some(text)).pack();
            match name {
                Some(_) => text,
                None => colored(text, ERROR_COLOR),
            }
        }
        Inline::Value(name) => {
            let values = match block.outcome {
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

fn formatted(mut content: Content, format: &Format, theme: &Theme) -> Content {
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
            .set(TextElem::size, relative_size(CODE_SIZE));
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
    if let Some(address) = &format.link {
        content = colored(content, theme.link_color);
        // For the PDF. In the app, the address is shown before it opens (SEC-09).
        if let Ok(url) = Url::new(address.as_str()) {
            content = content.set(LinkElem::current, Some(Destination::Url(url)));
        }
    }
    if format.underline || format.link.is_some() {
        content = UnderlineElem::new(content).pack();
    }
    content
}

/// The text of a list item, with its marker hanging in front.
fn list_item(content: Content, marker: &str, depth: u8, theme: &Theme) -> Content {
    let size = points(theme.text_size);
    let indent = LIST_INDENT * size;
    let marker = Content::sequence([
        TextElem::packed(marker),
        HElem::new(Abs::pt(MARKER_GAP * size).into()).pack(),
    ]);
    let marker = BoxElem::new()
        .with_width(Sizing::Rel(Abs::pt(indent).into()))
        .with_body(Some(marker.aligned(HAlignment::Right.into())));
    let line = ParElem::new(Content::sequence([marker.pack(), content]))
        .with_hanging_indent(Abs::pt(indent).into());
    let left = Abs::pt(f64::from(depth) * indent);
    PadElem::new(line.pack()).with_left(left.into()).pack()
}

/// Text with a number in front. The number is in a box of its own, so that it is not
/// taken for a part of the text. `gap` is a share of the font size.
fn numbered(number: Option<&str>, gap: f64, content: Content) -> Content {
    let Some(number) = number else {
        return content;
    };
    let number = BoxElem::new().with_body(Some(TextElem::packed(number)));
    let gap = HElem::new(Em::new(gap).into()).pack();
    Content::sequence([number.pack(), gap, content])
}

fn content(block: BlockContent, is_blank: bool) -> Result<(Content, Pieces), String> {
    let BlockContent {
        kind,
        number,
        design,
        ..
    } = block;
    let theme = &design.theme;
    let empty = Text::default();
    let (content, pieces) = runs(block, kind.text().unwrap_or(&empty), is_blank);
    let content = match kind {
        BlockKind::Heading { level, .. } => {
            let index = usize::from(*level).saturating_sub(1);
            let style = theme.headings[index.min(theme.headings.len() - 1)];
            let content = numbered(number, HEADING_GAP, content);
            let mut heading = colored(content, theme.heading_color);
            if style.bold {
                heading = heading.strong();
            }
            if style.italic {
                heading = heading.emph();
            }
            // Set outside the paragraph, so that its line spacing follows the size.
            ParElem::new(heading)
                .pack()
                .set(TextElem::font, font(theme.heading_font))
                .set(TextElem::size, text_size(points(style.size)))
        }
        BlockKind::ListItem { depth, .. } => {
            let marker = match number {
                Some(number) => number.to_owned(),
                None if depth.is_multiple_of(2) => "•".to_owned(),
                None => "–".to_owned(),
            };
            list_item(content, &marker, *depth, theme)
        }
        BlockKind::Image { image, style, .. } => {
            let content = numbered(number, CAPTION_GAP, content);
            image::with_caption(image, *style, content, &design.page)?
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
    let (body, pieces) = content(block, is_blank)?;
    let body = body.set(TextElem::hyphenate, Smart::Custom(false));
    let page = typeset(body, Some(width), &block.design.theme)?;
    let text = block.kind.text().map(Text::to_string).unwrap_or_default();
    let positions = TextPositions::new(&page.frame, &pieces, &text, width)?;
    Ok((page, positions))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::world::{SANS_FONT, SERIF_FONT};
    use radium_core::design::{Design, THEMES};
    use radium_core::doc::{BlockId, Run};
    use radium_core::edit::Mark;
    use typst::layout::{Frame, FrameItem};

    /// A block without live values.
    pub(crate) fn plain<'a>(kind: &'a BlockKind, number: Option<&'a str>) -> BlockContent<'a> {
        BlockContent {
            kind,
            number,
            references: &[],
            outcome: &Outcome::Nothing,
            design: &STANDARD,
        }
    }

    static STANDARD: std::sync::LazyLock<Design> = std::sync::LazyLock::new(Design::default);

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
                        [SERIF_FONT, CODE_FONT].contains(&family.as_str()),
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
        let (body, pieces) = content(plain(kind, Some("12.")), false).unwrap();
        let page = typeset(body, Some(width), &STANDARD.theme).unwrap();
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

    #[test]
    fn sty_04_the_caret_stands_after_the_number() {
        let text = Text::plain("Loads and their directions in the office");
        let heading = |number| {
            let level = 2;
            let text = text.clone();
            let kind = BlockKind::Heading { level, text };
            for width in [100.0, 400.0] {
                let (body, pieces) = content(plain(&kind, number), false).unwrap();
                let page = typeset(body, Some(width), &STANDARD.theme).unwrap();
                let mut covered = vec![false; kind.text().unwrap().len()];
                let text = kind.text().unwrap().to_string();
                check(&page.frame, &pieces, &text, &mut covered);
                assert!(covered.iter().all(|c| *c));
            }
            let (_, positions) = layout(plain(&kind, number), 400.0).unwrap();
            let place = |byte| {
                let caret = radium_core::edit::TextCaret::at(byte);
                positions.caret_rect(caret).unwrap().x
            };
            (place(0), place(5) - place(0))
        };
        let (plain_start, plain_width) = heading(None);
        let (start, width) = heading(Some("1.2"));
        assert!(start - plain_start > 20.0, "{start}");
        assert!((width - plain_width).abs() < 0.01);
    }

    #[test]
    fn sty_04_a_reference_is_drawn_as_its_name() {
        let id = BlockId(7);
        let format = Format {
            inline: Some(Inline::Reference(id)),
            ..Format::default()
        };
        let kind = BlockKind::Paragraph(Text::with_format("\u{FFFC}", format));
        let draw = |references: &[(BlockId, Option<String>)]| {
            let block = BlockContent {
                references,
                ..plain(&kind, None)
            };
            let (page, positions) = layout(block, 400.0).unwrap();
            let mut drawn = String::new();
            crate::paged::visit(&page.frame, &mut |_, item| {
                if let FrameItem::Text(item) = item {
                    drawn.push_str(&item.text);
                }
            });
            let place = |byte| {
                let caret = radium_core::edit::TextCaret::at(byte);
                positions.caret_rect(caret).unwrap().x
            };
            (drawn, place(OBJECT.len_utf8()) - place(0))
        };
        let (drawn, long) = draw(&[(id, Some("Equation (12)".into()))]);
        assert_eq!(drawn, "Equation (12)");
        let (drawn, short) = draw(&[(id, None)]);
        assert_eq!(drawn, "?");
        assert!(long > 8.0 * short);
    }

    #[test]
    fn sty_02_a_theme_restyles_every_kind_of_text() {
        /// The font and size of the first letter.
        fn first(frame: &Frame) -> Option<(String, f64)> {
            frame.items().find_map(|(_, item)| match item {
                FrameItem::Group(group) => first(&group.frame),
                FrameItem::Text(item) => Some((item.font.info().family.clone(), item.size.to_pt())),
                FrameItem::Shape(..)
                | FrameItem::Image(..)
                | FrameItem::Link(..)
                | FrameItem::Tag(_) => None,
            })
        }
        let mut theme = THEMES[0].1;
        theme.heading_font = radium_core::design::FontFamily::Sans;
        theme.text_size = 32;
        theme.headings[1].size = 50;
        let design = Design {
            theme,
            ..Design::default()
        };
        let look = |kind: &BlockKind| {
            let block = BlockContent {
                design: &design,
                ..plain(kind, None)
            };
            first(&layout(block, 400.0).unwrap().0.frame).unwrap()
        };
        let text = Text::plain("abc");
        let heading = BlockKind::Heading {
            level: 2,
            text: text.clone(),
        };
        assert_eq!(look(&heading), (SANS_FONT.to_owned(), 25.0));
        let paragraph = BlockKind::Paragraph(text);
        assert_eq!(look(&paragraph), (SERIF_FONT.to_owned(), 16.0));
        let code = BlockKind::Paragraph(self::text(&[("abc", &[Mark::Code])]));
        let (font, size) = look(&code);
        assert_eq!(font, CODE_FONT);
        assert!((size - 16.0 * 9.0 / 11.0).abs() < 1e-9);
    }

    #[test]
    fn sty_02_line_spacing_and_tabs_follow_the_theme() {
        let kind = BlockKind::Paragraph(Text::plain(&"\tword ".repeat(30)));
        let measure = |line_spacing, text_size| {
            let theme = Theme {
                line_spacing,
                text_size,
                ..Theme::default()
            };
            let design = Design {
                theme,
                ..Design::default()
            };
            let block = BlockContent {
                design: &design,
                ..plain(&kind, None)
            };
            let (page, positions) = layout(block, 400.0).unwrap();
            let caret = |byte| {
                let caret = radium_core::edit::TextCaret::at(byte);
                positions.caret_rect(caret).unwrap()
            };
            let end = kind.text().unwrap().len();
            let height = caret(end).top - caret(0).top;
            assert!(height < page.frame.height().to_pt());
            (height, caret(1).x - caret(0).x)
        };
        let (height, tab) = measure(100, 22);
        let (double, _) = measure(200, 22);
        assert!((double / height - 2.0).abs() < 0.01, "{height} {double}");
        assert!((tab - 20.0).abs() < 1e-6);
        let (_, tab) = measure(100, 33);
        assert!((tab - 30.0).abs() < 1e-6);
    }
}
