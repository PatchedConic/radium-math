//! The images of a document: their bytes, and how they stand on the page. Core
//! never decodes them. It only knows the four kinds of file apart (IMG-01).

use std::fmt;
use std::sync::Arc;

/// Limits for one document, so that it stays below the largest file that is opened.
pub const MAX_IMAGES: usize = 900;
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

/// The narrowest image, in percent of the width of the text.
pub const MIN_IMAGE_WIDTH: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Svg,
}

impl ImageFormat {
    /// The format that the first bytes show, whatever the file is called.
    pub fn of(bytes: &[u8]) -> Option<ImageFormat> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Some(ImageFormat::Png);
        }
        if bytes.starts_with(b"\xff\xd8\xff") {
            return Some(ImageFormat::Jpeg);
        }
        if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            return Some(ImageFormat::Webp);
        }
        // Only plain text, because a compressed SVG can unpack into a huge one.
        let text = std::str::from_utf8(bytes).ok()?;
        let text = text.trim_start_matches('\u{FEFF}').trim_start();
        let is_svg = text.starts_with('<') && (text.contains("<svg") || text.contains(":svg"));
        is_svg.then_some(ImageFormat::Svg)
    }

    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
            ImageFormat::Svg => "svg",
        }
    }
}

/// An image file, exactly as it was inserted (IMG-04).
#[derive(Clone, PartialEq, Eq)]
pub struct ImageData {
    format: ImageFormat,
    bytes: Vec<u8>,
}

impl ImageData {
    /// `None` if it is none of the known formats.
    pub fn new(bytes: Vec<u8>) -> Option<ImageData> {
        let format = ImageFormat::of(&bytes)?;
        Some(ImageData { format, bytes })
    }

    pub fn format(&self) -> ImageFormat {
        self.format
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Without the bytes, which can be millions.
impl fmt::Debug for ImageData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} of {} bytes", self.format, self.bytes.len())
    }
}

/// How an image stands on the page. Its height follows from its width (IMG-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageStyle {
    /// In percent of the width of the text, from `MIN_IMAGE_WIDTH` to 100.
    pub width: u8,
    pub align: Align,
}

impl ImageStyle {
    pub fn new(width: u8, align: Align) -> ImageStyle {
        ImageStyle {
            width: width.clamp(MIN_IMAGE_WIDTH, 100),
            align,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// Adds an image to a list of different ones, unless it is there already.
pub fn add_distinct<'a>(images: &mut Vec<&'a Arc<ImageData>>, image: &'a Arc<ImageData>) {
    if !images.contains(&image) {
        images.push(image);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Enough of a PNG for core, which looks only at its first bytes.
    pub fn png(rest: &[u8]) -> Arc<ImageData> {
        let bytes = [b"\x89PNG\r\n\x1a\n", rest].concat();
        Arc::new(ImageData::new(bytes).unwrap())
    }

    #[test]
    fn img_01_formats_are_known_by_their_first_bytes() {
        for (bytes, format) in [
            (&b"\x89PNG\r\n\x1a\nrest"[..], Some(ImageFormat::Png)),
            (b"\xff\xd8\xff\xe0", Some(ImageFormat::Jpeg)),
            (b"RIFF\0\0\0\0WEBPVP8 ", Some(ImageFormat::Webp)),
            (b"<svg xmlns=''/>", Some(ImageFormat::Svg)),
            (
                b"\xef\xbb\xbf <?xml version='1.0'?><a:svg/>",
                Some(ImageFormat::Svg),
            ),
            (b"", None),
            (b"RIFF", None),
            (b"GIF89a", None),
            (b"%PDF-1.7", None),
            (b"<html></html>", None),
            (b"see <svg", None),
            // A compressed SVG.
            (b"\x1f\x8b\x08\0<svg", None),
        ] {
            assert_eq!(ImageFormat::of(bytes), format, "{bytes:?}");
        }
        assert_eq!(format!("{:?}", png(b"12")), "Png of 10 bytes");
    }
}
