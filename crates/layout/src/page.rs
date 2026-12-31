//! Runs Typst on one block, and numbers the parts of it (plan Section 13.1).
//!
//! Each part gets its own span, a number that Typst copies onto what it draws
//! for that part. The number leads back to the document.

use std::num::NonZeroU64;

use radium_core::design::{self, HalfPoints, Theme};
use typst::World;
use typst::comemo::Track;
use typst::engine::{Engine, Route, Sink, Traced};
use typst::foundations::{Content, Smart, StyleChain};
use typst::introspection::{EmptyIntrospector, Introspector};
use typst::layout::{Abs, Em, Length, Margin, PageElem, Sides};
use typst::model::ParElem;
use typst::syntax::Span;
use typst::text::{FontFamily, FontList, TextElem, TextSize};
use typst::utils::Protected;
use typst::visualize::Color;
use typst_layout::{Page, layout_document};

use crate::world::{SANS_FONT, SERIF_FONT, WORLD};

/// Blank border around a block in Typst points (1/72 inch), so that the caret
/// at its edges is not cut off.
pub const MARGIN: f64 = 6.0;

/// Typst's own distance between the ink of two lines, and that between their
/// baselines, both as shares of the font size.
const LEADING: f64 = 0.65;
const LINE: f64 = 1.33;

/// Span numbers 0 and 1 are reserved by Typst.
const FIRST_SPAN_NUMBER: u64 = 2;

/// Builds the span for part `index` as Typst packs it: file ID in the high 16
/// bits, number in the low 48. The file ID is a real one, so Typst can look it
/// up without a panic.
pub(crate) fn span(index: usize) -> Span {
    let file = u64::from(WORLD.main().into_raw().get());
    let raw = (file << 48) | (FIRST_SPAN_NUMBER + index as u64);
    Span::from_raw(NonZeroU64::new(raw).expect("the file ID is not zero"))
}

/// The part a span was made for. `None` if it is not one of ours.
pub(crate) fn part_index(span: Span) -> Option<usize> {
    span.id()?;
    let number = span.into_raw().get() & ((1 << 48) - 1);
    usize::try_from(number.checked_sub(FIRST_SPAN_NUMBER)?).ok()
}

/// Lays out `body` on one page as tall as its content. `width` is in Typst
/// points and includes the margins. Without it, the page is as wide as the
/// content.
pub(crate) fn typeset(body: Content, width: Option<f64>, theme: &Theme) -> Result<Page, String> {
    let margin = Smart::Custom(Abs::pt(MARGIN).into());
    let width = width.map_or(Smart::Auto, |width| {
        Smart::Custom(Length::from(Abs::pt(width)))
    });
    let more = f64::from(theme.line_spacing) / 100.0 - 1.0;
    let body = body
        .set(TextElem::font, font(theme.text_font))
        .set(TextElem::size, text_size(points(theme.text_size)))
        .set(ParElem::leading, Em::new(LEADING + more * LINE).into())
        .set(PageElem::width, width)
        .set(PageElem::height, Smart::Auto)
        .set(
            PageElem::margin,
            Smart::Custom(Margin {
                sides: Sides::splat(Some(margin)),
                two_sided: None,
            }),
        );

    let page = run(&body)?.into_iter().next();
    page.ok_or_else(|| "layout made no page".into())
}

pub(crate) fn font(family: design::FontFamily) -> FontList {
    let name = match family {
        design::FontFamily::Serif => SERIF_FONT,
        design::FontFamily::Sans => SANS_FONT,
    };
    FontList(vec![FontFamily::new(name)])
}

pub(crate) fn points(size: HalfPoints) -> f64 {
    f64::from(size) / 2.0
}

/// A size as a share of that of the text around it.
pub(crate) fn relative_size(share: f64) -> TextSize {
    TextSize(Em::new(share).into())
}

pub(crate) fn text_size(points: f64) -> TextSize {
    TextSize(Abs::pt(points).into())
}

pub(crate) fn colored(content: Content, design::Color([r, g, b]): design::Color) -> Content {
    content.set(TextElem::fill, Color::from_u8(r, g, b, u8::MAX).into())
}

fn run(body: &Content) -> Result<Vec<Page>, String> {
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
    let document = layout_document(&mut engine, body, styles)
        .map_err(|errors| format!("layout failed: {errors:?}"))?;
    // Typst caches every layout. Drop entries unused in the last 10 layouts.
    typst::comemo::evict(10);

    Ok(document.pages().to_vec())
}
