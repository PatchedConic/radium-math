use radium_core::calc::Outcome;
use radium_core::edit::{Place, TextCaret};

use super::*;
use crate::page::MARGIN;
use crate::{BlockContent, BlockLayout, layout_block};

fn read(bytes: Vec<u8>) -> Result<BlockKind, String> {
    read_image(bytes, &Design::default())
}

fn from_pixels(width: usize, height: usize, rgba: &[u8]) -> Result<BlockKind, String> {
    image_from_pixels(width, height, rgba, &Design::default())
}

/// A red image.
fn pixels(width: usize, height: usize) -> BlockKind {
    from_pixels(width, height, &[200, 0, 0, 255].repeat(width * height)).unwrap()
}

fn parts(kind: &BlockKind) -> (&Arc<ImageData>, ImageStyle) {
    let (image, style) = kind.image().unwrap();
    (image, *style)
}

fn lay_out(kind: &BlockKind) -> Result<BlockLayout, String> {
    let outcome = &Outcome::Nothing;
    layout_block(
        BlockContent {
            kind,
            number: None,
            references: &[],
            outcome,
            design: &Design::default(),
        },
        1.0,
    )
}

fn styled(kind: &BlockKind, width: u8, align: Align, text: &str) -> BlockKind {
    BlockKind::Image {
        image: Arc::clone(parts(kind).0),
        style: ImageStyle { width, align },
        caption: Text::plain(text),
    }
}

fn svg(body: &str) -> Result<BlockKind, String> {
    let start = "<svg xmlns=\"http://www.w3.org/2000/svg\" \
                 xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"40\" height=\"20\">";
    read(format!("{start}{body}</svg>").into_bytes())
}

/// Stores a small image in another format.
fn encoded(format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let picture = image::DynamicImage::new_rgb8(40, 20);
    picture.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

#[test]
fn img_01_every_format_can_be_shown() {
    let from_file = [
        image::ImageFormat::Png,
        image::ImageFormat::Jpeg,
        image::ImageFormat::WebP,
    ]
    .map(|format| read(encoded(format)));
    let vector = svg("<rect width=\"40\" height=\"20\"/><text y=\"9\">a</text>");
    for kind in from_file.into_iter().chain([vector]) {
        let kind = kind.unwrap();
        let area = lay_out(&kind).unwrap().image.unwrap();
        let ratio = (area.right - area.left) / (area.bottom - area.top);
        assert!((ratio - 2.0).abs() < 1e-6, "{kind:?}");
    }
    assert!(read(b"GIF89a".to_vec()).unwrap_err().contains("Only PNG"));
}

#[test]
fn img_01_pasted_pixels_keep_their_colors() {
    let half_clear = [10, 20, 30, 128, 255, 255, 255, 0];
    let kind = from_pixels(2, 1, &half_clear).unwrap();
    let decoded = image::load_from_memory(parts(&kind).0.bytes()).unwrap();
    assert_eq!(decoded.to_rgba8().into_raw(), half_clear);
    // Too few bytes for the size.
    assert!(from_pixels(2, 2, &half_clear).is_err());
    assert!(from_pixels(0, 0, &[]).is_err());
}

#[test]
fn img_03_the_width_is_kept_and_the_shape_too() {
    let room = 468.0;
    // 312 pixels are 234 points, half of the width of the text.
    let small = pixels(312, 78);
    assert_eq!(parts(&small).1, ImageStyle::new(50, Align::Center));
    assert_eq!(parts(&pixels(3000, 10)).1.width, 100);
    for (width, align, left) in [
        (50, Align::Left, MARGIN),
        (50, Align::Center, MARGIN + room / 4.0),
        (50, Align::Right, MARGIN + room / 2.0),
        (100, Align::Right, MARGIN),
    ] {
        let area = lay_out(&styled(&small, width, align, "")).unwrap().image;
        let area = area.unwrap();
        let shown = area.right - area.left;
        assert!((shown - room * f64::from(width) / 100.0).abs() < 1e-6);
        assert!((shown / (area.bottom - area.top) - 4.0).abs() < 1e-6);
        assert!((area.left - left).abs() < 1e-6, "{align:?}: {}", area.left);
    }
    // A tall image still fits on a page.
    let area = lay_out(&pixels(400, 4000)).unwrap().image.unwrap();
    assert!((area.bottom - area.top - 600.0).abs() < 1e-6);
    // Shapes so extreme that a side rounds to nothing.
    for (width, height) in [(60_000, 1), (1, 60_000)] {
        let layout = lay_out(&pixels(width, height)).unwrap();
        layout.picture.draw(0..layout.picture.height()).unwrap();
    }
}

#[test]
fn img_02_the_caption_stands_below_the_image() {
    let image = pixels(300, 100);
    for align in [Align::Left, Align::Center, Align::Right] {
        for text in [
            "",
            "The bracket and its loads. ",
            &"A long caption. ".repeat(20),
        ] {
            let layout = lay_out(&styled(&image, 60, align, text)).unwrap();
            let area = layout.image.unwrap();
            for byte in [0, text.len()] {
                let place = Place::Text(TextCaret::at(byte));
                let rect = layout.positions.caret_rect(&place).unwrap();
                assert!(rect.top > area.bottom, "{align:?} {text:?}");
                assert!((MARGIN - 0.1..=480.0).contains(&rect.x));
            }
            // A click on the image puts the caret in the caption.
            let click = crate::Point {
                x: 0.0,
                y: area.top,
            };
            assert_eq!(layout.positions.hit(click), Place::Text(TextCaret::at(0)));
        }
    }
}

#[test]
fn sec_06_an_svg_cannot_load_anything() {
    let image = |href: &str| {
        svg(&format!(
            "<image xlink:href=\"{href}\" width=\"9\" height=\"9\"/>"
        ))
    };
    let png = "data:image/png;base64,iVBORw0KGgo=";
    for href in [
        "other.png",
        "../other.svg",
        "/etc/hostname",
        "file:///etc/hostname",
        "http://example.com/a.png",
        png,
        "&#100;ata:image/png;base64,AA",
        "&#x64;&#x41;ta:,x",
        "&#9;d\nata:text/plain,x",
    ] {
        assert!(image(href).is_err(), "{href}");
    }
    assert!(svg(&format!("<image href = '{png}'/>")).is_err());
    let entity =
        "<!DOCTYPE svg [<!ENTITY a \"data:\">]><svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    assert!(read(entity.into()).unwrap_err().contains("entities"));
    // Scripts are ignored, and fonts inside the file are allowed.
    let harmless = "<script>alert(1)</script><style>@font-face{src:url(data:font/woff,x)}</style>\
                    <rect width=\"9\" height=\"9\" onclick=\"alert(1)\"/>&#955;&#0;&#xffffffff;";
    let result = svg(&harmless.replace("&#0;&#xffffffff;", ""));
    assert!(result.is_ok(), "{result:?}");
    assert!(svg(harmless).is_err());
}

#[test]
fn sec_06_the_number_of_pixels_is_checked_before_decoding() {
    // The head of a PNG that claims to be 60,000 pixels wide and high.
    let mut bytes = encoded(image::ImageFormat::Png);
    bytes[16..20].copy_from_slice(&60_000_u32.to_be_bytes());
    bytes[20..24].copy_from_slice(&60_000_u32.to_be_bytes());
    let head: Vec<u8> = bytes[12..29].to_vec();
    bytes[29..33].copy_from_slice(&crc32(&head).to_be_bytes());
    let error = read(bytes.clone()).unwrap_err();
    assert!(error.contains("60000 × 60000"), "{error}");
    // The same in a document that was opened.
    let kind = BlockKind::Image {
        image: Arc::new(ImageData::new(bytes).unwrap()),
        style: ImageStyle::new(50, Align::Left),
        caption: Text::default(),
    };
    assert!(lay_out(&kind).is_err());
    assert!(
        from_pixels(10_000, 10_000, &[])
            .unwrap_err()
            .contains("million")
    );
}

/// The checksum that a PNG needs, or else its head is not read at all.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |mut crc, byte| {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 * (crc & 1));
        }
        crc
    })
}

#[test]
fn sec_10_damaged_images_are_refused() {
    for format in [
        image::ImageFormat::Png,
        image::ImageFormat::Jpeg,
        image::ImageFormat::WebP,
    ] {
        let bytes = encoded(format);
        for end in [12, bytes.len() / 3] {
            assert!(read(bytes[..end].to_vec()).is_err(), "{format:?} {end}");
        }
    }
    assert!(read(b"<svg".to_vec()).is_err());
    assert!(read(b"<svg xmlns='http://www.w3.org/2000/svg' width='0'/>".to_vec()).is_err());
}
