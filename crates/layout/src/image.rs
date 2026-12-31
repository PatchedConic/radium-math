//! Images: checks them, and lays one out above its caption (IMG-01 to IMG-04).
//!
//! An image comes from outside, in a file or from the clipboard. Its format and its
//! number of pixels are checked before anything decodes it (plan Section 16).

use std::io::Cursor;
use std::sync::Arc;

use image::{ExtendedColorType, ImageEncoder, ImageReader};
use radium_core::design::{Design, PageSetup};
use radium_core::doc::{BlockKind, Text};
use radium_core::image::{Align, ImageData, ImageFormat, ImageStyle};
use typst::foundations::{Bytes, Content, Derived, NativeElement, Smart};
use typst::layout::{Abs, BlockElem, Frame, FrameItem, HAlignment, Point, Rel};
use typst::loading::{DataSource, LoadSource, Loaded};
use typst::model::ParElem;
use typst::syntax::Spanned;
use typst::text::TextElem;
use typst::visualize::{ExchangeFormat, ImageElem, RasterImage, SvgImage};

use crate::block::{block_width, contain};
use crate::page::{relative_size, typeset};
use crate::positions::Area;

/// More pixels are refused. Decoded, this many take up 200 MB.
const MAX_PIXELS: u64 = 50_000_000;

/// The room for the caption of the tallest image on a page, in points.
const CAPTION_ROOM: f64 = 48.0;

/// The size of a pixel in points, as in web browsers.
const POINTS_PER_PIXEL: f64 = 0.75;

/// The size of a caption, as a share of that of the text.
const CAPTION_SIZE: f64 = 10.0 / 11.0;

/// The space between an image and its caption, in points.
const CAPTION_GAP: f64 = 6.0;

/// Makes a block of an image file, for a page of this design. The error is a message for the user.
pub fn read_image(bytes: Vec<u8>, design: &Design) -> Result<BlockKind, String> {
    let image = ImageData::new(bytes).ok_or("Only PNG, JPEG, WebP and SVG images can be used.")?;
    let image = Arc::new(image);
    contain(|| {
        let (width, _) = size(&image)?;
        // As large as in a web browser, if there is room.
        let share = 100.0 * width * POINTS_PER_PIXEL / design.page.text_width();
        let style = ImageStyle::new(share.round().min(100.0) as u8, Align::default());
        // An SVG can still fail when its parts are read, for example at a link to
        // another file.
        let content = with_caption(&image, style, Content::empty(), &design.page)?;
        typeset(content, Some(block_width(&design.page)), &design.theme).map_err(|_| broken())?;
        Ok(BlockKind::Image {
            image,
            style,
            caption: Text::default(),
        })
    })
}

/// Makes a block of an image from the clipboard: rows of red, green, blue and alpha
/// bytes, not multiplied by alpha. It is stored as PNG.
pub fn image_from_pixels(
    width: usize,
    height: usize,
    rgba: &[u8],
    design: &Design,
) -> Result<BlockKind, String> {
    check_pixels(width as u64, height as u64)?;
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    contain(|| {
        let [width, height] = [width, height].map(|side| side as u32);
        let written = encoder.write_image(rgba, width, height, ExtendedColorType::Rgba8);
        written.map_err(|_| broken())
    })?;
    read_image(png, design)
}

fn broken() -> String {
    "This image is damaged, or uses something that is not supported.".into()
}

fn check_pixels(width: u64, height: u64) -> Result<(), String> {
    if width.saturating_mul(height) > MAX_PIXELS {
        let limit = MAX_PIXELS / 1_000_000;
        return Err(format!(
            "This image has {width} × {height} pixels. The limit is {limit} million."
        ));
    }
    Ok(())
}

/// Lets Typst read the bytes where they are.
struct Shared(Arc<ImageData>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        self.0.bytes()
    }
}

/// Checks and decodes an image. Returns its width and height in pixels, as shown:
/// a photo can be stored on its side. Typst remembers the decoded image.
fn size(image: &Arc<ImageData>) -> Result<(f64, f64), String> {
    let bytes = Bytes::new(Shared(Arc::clone(image)));
    let format = match image.format() {
        ImageFormat::Png => ExchangeFormat::Png,
        ImageFormat::Jpeg => ExchangeFormat::Jpg,
        ImageFormat::Webp => ExchangeFormat::Webp,
        ImageFormat::Svg => {
            let text = std::str::from_utf8(image.bytes()).map_err(|_| broken())?;
            check_svg(text)?;
            let svg = SvgImage::new(bytes).map_err(|_| broken())?;
            return Ok((svg.width(), svg.height()));
        }
    };
    // Reads only the head of the file.
    let reader = ImageReader::new(Cursor::new(image.bytes())).with_guessed_format();
    let head = reader.map_err(|_| broken())?.into_dimensions();
    let (width, height) = head.map_err(|_| broken())?;
    check_pixels(width.into(), height.into())?;
    let decoded = RasterImage::plain(bytes, format).map_err(|_| broken())?;
    Ok((decoded.width().into(), decoded.height().into()))
}

/// An SVG can hold other images as `data:` addresses, whose size nothing checks.
/// Letters can also be written as numbers (`&#100;`) or through entities, so numbers
/// are read first, and entities are refused.
fn check_svg(text: &str) -> Result<(), String> {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("&#") {
        let (before, coded) = rest.split_at(start);
        plain.push_str(before);
        let digits = &coded[2..];
        let end = digits.find(|c: char| !c.is_ascii_alphanumeric());
        let (code, tail) = digits.split_at(end.unwrap_or(digits.len()));
        let number = match code.strip_prefix('x') {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => code.parse(),
        };
        plain.extend(number.ok().and_then(char::from_u32));
        rest = tail.strip_prefix(';').unwrap_or(tail);
    }
    plain.push_str(rest);
    plain.retain(|c| !c.is_whitespace() && !c.is_control());
    plain.make_ascii_lowercase();
    if plain.contains("<!entity") {
        return Err("This SVG defines XML entities, which are not supported.".into());
    }
    if ["href=\"data:", "href='data:"]
        .iter()
        .any(|start| plain.contains(start))
    {
        let message = "This SVG has another image inside it, which is not supported. Save it as \
                       PNG instead.";
        return Err(message.into());
    }
    Ok(())
}

/// The image and its caption, both at the same side.
pub(crate) fn with_caption(
    image: &Arc<ImageData>,
    style: ImageStyle,
    caption: Content,
    page: &PageSetup,
) -> Result<Content, String> {
    let (width, height) = size(image)?;
    if !(width > 0.0 && height > 0.0) {
        return Err(broken());
    }
    let wanted = page.text_width() * f64::from(style.width) / 100.0;
    let shown = wanted.min((page.text_height() - CAPTION_ROOM) * width / height);
    let bytes = Bytes::new(Shared(Arc::clone(image)));
    let loaded = Loaded::new(Spanned::detached(LoadSource::Bytes), bytes.clone());
    let source = Derived::new(DataSource::Bytes(bytes), loaded);
    let image = ImageElem::new(source).with_width(Smart::Custom(Abs::pt(shown).into()));
    let side = match style.align {
        Align::Left => HAlignment::Left,
        Align::Center => HAlignment::Center,
        Align::Right => HAlignment::Right,
    };
    let caption = ParElem::new(caption.set(TextElem::size, relative_size(CAPTION_SIZE)));
    let gap = Smart::Custom(Abs::pt(CAPTION_GAP).into());
    let row = |content: Content| {
        BlockElem::new()
            .with_width(Smart::Custom(Rel::one()))
            .with_above(gap)
            .with_below(gap)
            .with_body(Some(typst::layout::BlockBody::Content(
                content.aligned(side.into()),
            )))
            .pack()
    };
    Ok(Content::sequence([row(image.pack()), row(caption.pack())]))
}

/// Where the image is on a typeset block.
pub(crate) fn area(frame: &Frame) -> Option<Area> {
    fn find(frame: &Frame, origin: Point) -> Option<Area> {
        frame.items().find_map(|(position, item)| {
            let at = origin + *position;
            match item {
                FrameItem::Group(group) => find(&group.frame, at),
                FrameItem::Image(_, size, _) => Some(Area {
                    left: at.x.to_pt(),
                    right: (at.x + size.x).to_pt(),
                    top: at.y.to_pt(),
                    bottom: (at.y + size.y).to_pt(),
                }),
                FrameItem::Text(_)
                | FrameItem::Shape(..)
                | FrameItem::Link(..)
                | FrameItem::Tag(_) => None,
            }
        })
    }
    find(frame, Point::zero())
}

#[cfg(test)]
mod tests;
