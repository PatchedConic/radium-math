//! Lays out one paragraph with Typst (spike, M1-T1).
//!
//! The text goes to Typst as literal strings, never as markup (SEC-01). Each
//! piece of text gets its own span, a number that Typst copies onto every glyph
//! it draws. The span and the glyph's byte offset lead back to the document.

use std::num::NonZeroU64;

use typst::World;
use typst::comemo::Track;
use typst::engine::{Engine, Route, Sink, Traced};
use typst::foundations::{Content, NativeElement, Smart, StyleChain};
use typst::introspection::{EmptyIntrospector, Introspector};
use typst::layout::{Abs, Length, Margin, PageElem, Sides};
use typst::model::ParElem;
use typst::syntax::Span;
use typst::text::TextElem;
use typst::utils::Protected;
use typst_layout::{Page, layout_document};

use crate::world::WORLD;

/// Text with one format.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
}

/// Blank border around the paragraph in Typst points (1/72 inch), so that the
/// caret on the first and last lines is not cut off.
pub(crate) const MARGIN: f64 = 6.0;

/// Typst stores the offset within a span in 16 bits, and reports 0 beyond that.
/// Longer runs are split into pieces of at most this many bytes.
const MAX_PIECE_BYTES: usize = 60_000;

/// Span numbers 0 and 1 are reserved by Typst.
const FIRST_SPAN_NUMBER: u64 = 2;

/// The start of each piece, as a byte offset into the whole paragraph text.
/// Piece `i` has span number `FIRST_SPAN_NUMBER + i`.
pub(crate) struct Pieces(Vec<usize>);

impl Pieces {
    /// The paragraph byte offset that a glyph came from. `None` for glyphs that
    /// are not document text.
    pub(crate) fn byte(&self, (span, offset): (Span, u16)) -> Option<usize> {
        span.id()?;
        let number = span.into_raw().get() & ((1 << 48) - 1);
        let index = usize::try_from(number.checked_sub(FIRST_SPAN_NUMBER)?).ok()?;
        Some(self.0.get(index)? + usize::from(offset))
    }
}

/// Builds a span as Typst packs it: file ID in the high 16 bits, number in the
/// low 48. The file ID is a real one, so Typst can look it up without a panic.
fn span(piece: usize) -> Span {
    let file = u64::from(WORLD.main().into_raw().get());
    let raw = (file << 48) | (FIRST_SPAN_NUMBER + piece as u64);
    Span::from_raw(NonZeroU64::new(raw).expect("the file ID is not zero"))
}

fn content(runs: &[Run]) -> (Content, Pieces) {
    let mut starts = Vec::new();
    let mut parts = Vec::new();
    let mut byte = 0;
    for run in runs {
        let mut rest = run.text.as_str();
        while !rest.is_empty() {
            let (piece, tail) = rest.split_at(rest.floor_char_boundary(MAX_PIECE_BYTES));
            let text = TextElem::packed(piece).spanned(span(starts.len()));
            parts.push(if run.bold { text.strong() } else { text });
            starts.push(byte);
            byte += piece.len();
            rest = tail;
        }
    }
    if parts.is_empty() {
        // Typst makes no line for an empty paragraph. A no-break space draws
        // nothing but does make one. It has no span, so it is not taken for
        // document text. (A zero-width space gets no glyph, and so no line.)
        parts.push(TextElem::packed("\u{A0}"));
    }
    (Content::sequence(parts), Pieces(starts))
}

/// Lays out `runs` on one page as tall as the text. `width` is in Typst points
/// and includes the margins.
pub(crate) fn layout(runs: &[Run], width: f64) -> Result<(Page, Pieces), String> {
    let (body, pieces) = content(runs);
    let margin = Smart::Custom(Abs::pt(MARGIN).into());
    let body = ParElem::new(body)
        .pack()
        .set(PageElem::width, Smart::Custom(Length::from(Abs::pt(width))))
        .set(PageElem::height, Smart::Auto)
        .set(
            PageElem::margin,
            Smart::Custom(Margin {
                sides: Sides::splat(Some(margin)),
                two_sided: None,
            }),
        );

    let world: &dyn World = &*WORLD;
    let introspector: &dyn Introspector = &EmptyIntrospector;
    let traced = Traced::default();
    let mut sink = Sink::new();
    let mut engine = Engine {
        world: world.track(),
        library: WORLD.library(),
        introspector: Protected::new(introspector.track()),
        traced: traced.track(),
        sink: sink.track_mut(),
        route: Route::default(),
    };
    let styles = StyleChain::new(&WORLD.library().styles);
    let document = layout_document(&mut engine, &body, styles)
        .map_err(|errors| format!("layout failed: {errors:?}"))?;
    // Typst caches every layout. Drop entries unused in the last 10 layouts.
    typst::comemo::evict(10);

    let page = document.pages().first().ok_or("layout made no page")?;
    Ok((page.clone(), pieces))
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::layout::{Frame, FrameItem};

    fn run(text: &str, bold: bool) -> Run {
        Run {
            text: text.into(),
            bold,
        }
    }

    /// Checks every glyph against the source text, and returns the bytes covered.
    fn check(frame: &Frame, pieces: &Pieces, text: &str, covered: &mut [bool]) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => check(&group.frame, pieces, text, covered),
                FrameItem::Text(item) => {
                    for glyph in &item.glyphs {
                        let start = pieces.byte(glyph.span).expect("glyph lost its span");
                        let drawn = &item.text[glyph.range()];
                        assert_eq!(&text[start..start + drawn.len()], drawn);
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

    fn assert_every_glyph_traces_back(runs: &[Run], width: f64) {
        let text: String = runs.iter().map(|run| run.text.as_str()).collect();
        let (page, pieces) = layout(runs, width).unwrap();
        let mut covered = vec![false; text.len()];
        check(&page.frame, &pieces, &text, &mut covered);
        let missing = covered.iter().position(|c| !c);
        assert_eq!(missing, None, "byte with no glyph");
    }

    #[test]
    fn edt_our_span_numbers_survive_layout() {
        let runs = [
            run("Every glyph must lead back to its text, ", false),
            run("including bold words that wrap ", true),
            run(
                "onto new lines, the office ligatures and é, e\u{301}.  ",
                false,
            ),
        ];
        for width in [60.0, 120.0, 200.0, 1000.0] {
            assert_every_glyph_traces_back(&runs, width);
        }
    }

    #[test]
    fn edt_runs_longer_than_16_bit_offsets_trace_back() {
        assert_every_glyph_traces_back(&[run(&"word é ".repeat(10_000), false)], 400.0);
    }

    #[test]
    fn sec_01_typst_markup_in_text_stays_literal() {
        let text = "#panic() *a* $x$ = \\ _b_ #read(\"/etc/passwd\")";
        assert_every_glyph_traces_back(&[run(text, false)], 1000.0);
    }
}
