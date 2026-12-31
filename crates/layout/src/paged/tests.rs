use std::sync::Arc;

use radium_core::calc::Outcome;
use radium_core::design::{MIN_MARGIN, Paper};
use radium_core::image::{Align, ImageStyle};
use radium_core::math::MathRow;

use super::*;
use crate::image_from_pixels;

fn block_with(kind: &BlockKind, starts_page: bool, design: &Design) -> PageBlock {
    let content = BlockContent {
        kind,
        number: None,
        outcome: &Outcome::Nothing,
        design,
    };
    PageBlock::new(content, starts_page).unwrap()
}

fn block(kind: &BlockKind) -> PageBlock {
    block_with(kind, false, &Design::default())
}

fn paragraph(text: &str) -> BlockKind {
    BlockKind::Paragraph(Text::plain(text))
}

fn heading(text: &str) -> BlockKind {
    BlockKind::Heading {
        level: 1,
        text: Text::plain(text),
    }
}

fn math(text: &str) -> BlockKind {
    BlockKind::from(text.parse::<MathRow>().unwrap())
}

fn pages_with(blocks: &[PageBlock], design: &Design, info: &Info) -> Pages {
    Pages::new(blocks, design, info).unwrap()
}

fn pages(blocks: &[PageBlock]) -> Pages {
    pages_with(blocks, &Design::default(), &Info::default())
}

/// The lines of text in a frame, each with its baseline.
fn lines(frame: &Frame) -> Vec<(f64, String)> {
    let mut found: Vec<(f64, String)> = Vec::new();
    let everything = f64::NEG_INFINITY..f64::INFINITY;
    copy(frame, Point::zero(), &everything, &mut |position, item| {
        let FrameItem::Text(item) = item else { return };
        let y = position.y.to_pt();
        match found.last_mut() {
            Some((last, line)) if (*last - y).abs() < 0.01 => line.push_str(&item.text),
            _ => found.push((y, item.text.to_string())),
        }
    });
    found
}

fn only_text(frames: impl IntoIterator<Item = Frame>) -> Vec<String> {
    let frames = frames.into_iter();
    let lines = frames.flat_map(|frame| lines(&frame));
    lines.map(|(_, line)| line).collect()
}

const WORDS: &str = "The load path of the bracket, as in the office (é) test, ends here. ";

#[test]
fn exp_02_pages_hold_the_same_lines_as_the_canvas() {
    let kinds: Vec<_> = (1..60)
        .flat_map(|i| {
            [
                heading(&format!("Part {i}")),
                paragraph(&WORDS.repeat(1 + i % 17)),
                math("σ_max:=(12{kN}*3)/(4{mm}*5{mm})"),
                BlockKind::ListItem {
                    ordered: false,
                    depth: 1,
                    text: Text::plain(&WORDS.repeat(i % 5)),
                },
            ]
        })
        .collect();
    for paper in [Paper::Letter, Paper::A4] {
        for is_landscape in [false, true] {
            let mut design = Design::default();
            design.page.paper = paper;
            design.page.is_landscape = is_landscape;
            let blocks: Vec<_> = kinds
                .iter()
                .map(|kind| block_with(kind, false, &design))
                .collect();
            let pages = pages_with(&blocks, &design, &Info::default());
            assert!(pages.len() > 10);
            assert_eq!(pages.len(), pages.starts().len());
            let on_canvas = only_text(blocks.iter().map(|block| block.page.frame.clone()));
            let on_pages = only_text(pages.pages.iter().map(|page| page.frame.clone()));
            assert_eq!(on_pages, on_canvas);
            // Every line is between the margins, below the one before.
            let (_, top) = design.page.corner();
            let bottom = top + design.page.text_height();
            for page in &pages.pages {
                let lines = lines(&page.frame);
                assert!(!lines.is_empty());
                assert!(lines.iter().all(|(y, _)| (top..=bottom + 1.0).contains(y)));
            }
        }
    }
}

/// How many lines of the last block, one paragraph, are on each page.
fn split(above: usize, sentences: usize) -> Vec<usize> {
    let mut blocks: Vec<_> = (0..above).map(|_| block(&paragraph("x"))).collect();
    blocks.push(block(&paragraph(&WORDS.repeat(sentences))));
    let pages = pages(&blocks);
    let of_last = |(_, line): &(f64, String)| line != "x";
    let count = |page: &Page| lines(&page.frame).iter().filter(|l| of_last(l)).count();
    pages.pages.iter().map(count).collect()
}

#[test]
fn sty_07_no_line_of_a_paragraph_is_alone_on_a_page() {
    let mut was_split = false;
    for above in 20..36 {
        for sentences in [1, 3, 4, 6, 10] {
            let counts = split(above, sentences);
            let total: usize = counts.iter().sum();
            was_split |= counts.len() == 2 && counts[0] > 0;
            assert!(total == 1 || !counts.contains(&1), "{above}: {counts:?}");
        }
    }
    assert!(was_split);
}

#[test]
fn sty_07_a_heading_stays_with_what_follows_it() {
    let mut moved = false;
    for above in 15..36 {
        let mut kinds = vec![paragraph("x"); above];
        kinds.extend([heading("A"), heading("B"), paragraph(&WORDS.repeat(5))]);
        let blocks: Vec<_> = kinds.iter().map(block).collect();
        let pages = pages(&blocks);
        for page in &pages.pages {
            let last = lines(&page.frame).pop().unwrap().1;
            assert!(!["A", "B"].contains(&last.as_str()), "{above}");
        }
        moved |= pages.starts().get(1)
            == Some(&PageStart {
                block: above,
                y: 0.0,
            });
    }
    assert!(moved);
    // One at the end has nothing to stay with.
    assert_eq!(pages(&[block(&heading("A"))]).len(), 1);
}

#[test]
fn sty_07_a_page_break_starts_a_page() {
    let design = Design::default();
    let blocks = [
        // Without effect on the first block.
        block_with(&heading("a"), true, &design),
        block_with(&paragraph("b"), true, &design),
        block(&paragraph("c")),
        block_with(&math("d"), true, &design),
    ];
    let pages = pages(&blocks);
    let starts: Vec<_> = pages.starts().iter().map(|start| start.block).collect();
    assert_eq!(starts, [0, 1, 3]);
    let of_blocks: Vec<_> = (0..4).map(|block| pages.page_of(block)).collect();
    assert_eq!(of_blocks, [0, 1, 1, 2]);
    // The first line is at the top margin on every page.
    let tops: Vec<_> = pages.pages.iter().map(|p| lines(&p.frame)[0].0).collect();
    assert!((tops[1] - tops[2]).abs() < 6.0, "{tops:?}");
    assert_eq!(pages_with(&[], &design, &Info::default()).len(), 0);
}

#[test]
fn sty_07_a_marker_is_between_the_lines_it_separates() {
    let long = block(&paragraph(&WORDS.repeat(150)));
    let all = lines(&long.page.frame);
    let pages = pages(&[long]);
    assert!(pages.len() >= 3);
    let mut before = 0;
    for (page, start) in pages.starts().iter().enumerate() {
        assert_eq!(start.block, 0);
        let above = all.iter().filter(|(y, _)| *y < start.y).count();
        assert_eq!(above, before);
        before += lines(&pages.pages[page].frame).len();
    }
    assert_eq!(pages.page_of(0), 0);
}

#[test]
fn sty_07_a_fraction_in_a_line_is_not_cut() {
    let fraction = "a/b".parse::<MathRow>().unwrap();
    let format = radium_core::doc::Format {
        inline: Some(radium_core::doc::Inline::Math(fraction)),
        ..Default::default()
    };
    let part = Text::with_format("\u{FFFC}", format);
    let mut text = Text::default();
    for _ in 0..200 {
        let end = text.len();
        text = text.replace(end..end, Text::plain(WORDS));
        let end = text.len();
        text = text.replace(end..end, part.clone());
    }
    let pages = pages(&[block(&BlockKind::Paragraph(text))]);
    assert!(pages.len() > 3);
    // As many names above as below a bar.
    for page in &pages.pages {
        let all: String = lines(&page.frame).into_iter().map(|(_, l)| l).collect();
        let count = |c| all.matches(c).count();
        assert!(count('𝑎') > 5);
        assert_eq!(count('𝑎'), count('𝑏'));
    }
}

#[test]
fn sty_07_math_taller_than_a_page_is_cut_and_never_lost() {
    // Lines of an equation, as many as fill several pages.
    let sum = vec!["12345678"; 1000].join("+");
    let block = block(&math(&sum));
    let height = block.height;
    let before = only_text([block.page.frame.clone()]).concat();
    let pages = pages(&[block]);
    assert!(pages.len() as f64 >= height / 660.0 && pages.len() > 1);
    let after = only_text(pages.pages.iter().map(|page| page.frame.clone())).concat();
    assert_eq!(after, before);
}

#[test]
fn sty_07_an_image_too_tall_for_its_caption_shrinks() {
    let mut design = Design::default();
    design.page.is_landscape = true;
    design.theme.text_size = 32;
    let red = [200, 0, 0, 255].repeat(100 * 400);
    let kind = image_from_pixels(100, 400, &red, &design).unwrap();
    let (image, _) = kind.image().unwrap();
    let kind = BlockKind::Image {
        image: Arc::clone(image),
        style: ImageStyle::new(100, Align::Center),
        // Three lines, which stay together. In large letters there is no room for them.
        caption: Text::plain(&WORDS.repeat(4)),
    };
    let blocks = [
        block_with(&paragraph("a"), false, &design),
        block_with(&kind, false, &design),
        block_with(&paragraph("b"), false, &design),
    ];
    let pages = pages_with(&blocks, &design, &Info::default());
    let starts: Vec<_> = pages.starts().iter().map(|start| start.block).collect();
    assert_eq!(lines(&blocks[1].page.frame).len(), 3);
    assert_eq!(starts, [0, 1, 2]);
    let is_scaled = |item: &FrameItem| matches!(item, FrameItem::Group(group) if group.transform.sx < Ratio::one());
    let mut items = pages.pages[1].frame.items();
    assert!(items.any(|(_, item)| is_scaled(item)));
}

#[test]
fn img_02_an_empty_caption_takes_no_room_on_a_page() {
    let red = [200, 0, 0, 255].repeat(10 * 10);
    let kind = image_from_pixels(10, 10, &red, &Design::default()).unwrap();
    let block = block(&kind);
    let canvas = block.page.frame.height().to_pt();
    assert!(block.height < canvas - 10.0);
}

#[test]
fn rel_02_a_block_that_fails_leaves_a_message() {
    let kind = BlockKind::Image {
        image: Arc::new(radium_core::image::ImageData::new(b"<svg/>".to_vec()).unwrap()),
        style: ImageStyle::new(50, Align::Left),
        caption: Text::default(),
    };
    let block = block(&kind);
    let text = only_text([block.page.frame.clone()]).join(" ");
    assert!(text.starts_with("This block cannot be shown"), "{text}");
}

fn contains(bytes: &[u8], part: &str) -> bool {
    bytes.windows(part.len()).any(|w| w == part.as_bytes())
}

#[test]
fn exp_01_the_pdf_has_text_and_not_pictures_of_it() {
    let link = radium_core::doc::Format {
        link: Some("https://example.com/a".into()),
        ..Default::default()
    };
    let blocks = [
        block(&paragraph("The office")),
        block(&math("σ:=F/A")),
        block(&BlockKind::Paragraph(Text::with_format("site", link))),
    ];
    let pdf = pages(&blocks).pdf_with(true).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7"));
    assert!(!contains(&pdf, "/Subtype /Image"));
    // The fonts are in the file, with the characters that their glyphs stand for: the
    // letter T, and the italic sigma of math.
    assert!(contains(&pdf, "/FontFile3") && contains(&pdf, "/ToUnicode"));
    assert!(contains(&pdf, "<0054>") && contains(&pdf, "<D835DF0E>"));
    assert!(contains(&pdf, "https://example.com/a"));
}

#[test]
fn exp_01_the_same_document_gives_the_same_pdf() {
    let make = |breaks: bool| {
        let design = Design::default();
        let kinds = [heading("a"), paragraph(&WORDS.repeat(90)), math("x:=1/2")];
        let blocks: Vec<_> = kinds
            .iter()
            .map(|kind| block_with(kind, breaks, &design))
            .collect();
        pages(&blocks).pdf().unwrap()
    };
    assert_eq!(make(false), make(false));
    assert_ne!(make(false), make(true));
}

fn full_info() -> Info {
    Info {
        title: "Bracket".into(),
        number: "C-12".into(),
        revision: "B".into(),
        author: "Ann".into(),
        checker: "Bob".into(),
        date: "30 Dec".into(),
        header: ["{title}".into(), "".into(), "{number}".into()],
        footer: [
            "{date}".into(),
            "mid".into(),
            "Page {page} of {pages}".into(),
        ],
        has_title_block: true,
    }
}

/// Where each text on a page is: its left and right end, and its baseline.
fn texts(page: &Page) -> Vec<(String, f64, f64, f64)> {
    let mut found = Vec::new();
    visit(&page.frame, &mut |at, item| {
        if let FrameItem::Text(text) = item {
            let (x, width) = (at.x.to_pt(), text.width().to_pt());
            found.push((text.text.to_string(), x, x + width, at.y.to_pt()));
        }
    });
    found
}

fn find<'a>(texts: &'a [(String, f64, f64, f64)], part: &str) -> &'a (String, f64, f64, f64) {
    let found = texts.iter().rfind(|(text, ..)| text == part);
    found.unwrap_or_else(|| panic!("no {part} in {texts:?}"))
}

#[test]
fn sty_03_every_page_has_its_header_and_footer_in_the_margins() {
    let blocks: Vec<_> = (0..3)
        .map(|_| block_with(&paragraph("x"), true, &Design::default()))
        .collect();
    let mut info = full_info();
    info.has_title_block = false;
    let pages = pages_with(&blocks, &Design::default(), &info);
    assert_eq!(pages.len(), 3);
    for (index, page) in pages.pages.iter().enumerate() {
        let texts = texts(page);
        let (_, left, _, y) = find(&texts, "Bracket");
        assert!((left - 72.0).abs() < 0.01 && (30.0..45.0).contains(y));
        let (_, _, right, _) = find(&texts, "C-12");
        assert!((right - 540.0).abs() < 0.01, "{right}");
        let (_, left, right, y) = find(&texts, "mid");
        assert!(((left + right) / 2.0 - 306.0).abs() < 0.01);
        assert!((750.0..765.0).contains(y));
        find(&texts, &format!("Page {} of 3", index + 1));
    }
    // They take no room from the text.
    let plain = pages_with(&blocks, &Design::default(), &Info::default());
    assert_eq!(plain.starts(), pages.starts());
}

#[test]
fn sty_03_long_headers_shrink_and_never_overlap() {
    let mut design = Design::default();
    design.page.margins.top = MIN_MARGIN;
    let blocks = [block(&paragraph("x"))];
    for header in [
        ["long ".repeat(40), "mid".into(), "end".into()],
        ["a".into(), "long ".repeat(12), "b ".repeat(60)],
        ["x".repeat(200), "x".repeat(200), "x".repeat(200)],
    ] {
        let header = header.map(|text: String| text.trim().to_owned());
        let info = Info {
            header: header.clone(),
            ..Info::default()
        };
        let pages = pages_with(&blocks, &design, &info);
        let mut ends = Vec::new();
        for (at, item) in pages.pages[0].frame.items() {
            let FrameItem::Group(group) = item else {
                continue;
            };
            let scale = group.transform.sx.get();
            let start = at.x.to_pt() + MARGIN * scale;
            let width = group.frame.width().to_pt() - 2.0 * MARGIN;
            ends.push((start, start + width * scale));
        }
        assert_eq!(ends.len(), 3);
        assert!(ends[0].0 >= 71.99 && ends[2].1 <= 540.01, "{ends:?}");
        assert!(ends[0].1 < ends[1].0 && ends[1].1 < ends[2].0, "{ends:?}");
    }
}

#[test]
fn sty_06_the_title_block_is_above_the_first_text() {
    let info = full_info();
    let blocks = [block(&paragraph("First")), block(&paragraph("Second"))];
    let with = pages_with(&blocks, &Design::default(), &info);
    let page = texts(&with.pages[0]);
    let first = find(&page, "First").3;
    for value in ["Bracket", "C-12", "Ann", "Bob", "B", "30 Dec", "Checked by"] {
        let inside = |(text, _, _, y): &(String, f64, f64, f64)| {
            text == value && (72.0..first - 15.0).contains(y)
        };
        assert!(page.iter().any(inside), "{value}: {page:?}");
    }
    // The text moves down by as much as the block takes.
    let without = pages(&blocks);
    let moved = first - find(&texts(&without.pages[0]), "First").3;
    assert!((50.0..100.0).contains(&moved), "{moved}");
}

#[test]
fn sty_06_a_title_block_with_long_fields_leaves_room_for_text() {
    let long = "x".repeat(200);
    let info = Info {
        title: "word ".repeat(40).trim().into(),
        number: long.clone(),
        revision: long.clone(),
        author: "word ".repeat(40).trim().into(),
        checker: long.clone(),
        date: long,
        ..full_info()
    };
    let mut design = Design::default();
    design.page.is_landscape = true;
    design.page.margins.top = radium_core::design::MAX_MARGIN;
    design.page.margins.bottom = radium_core::design::MAX_MARGIN;
    let title = title_block(&design, &info).unwrap();
    assert!(title.height().to_pt() <= design.page.text_height() / 2.0 + 0.01);
    assert!(title.width().to_pt() <= design.page.text_width() + 0.01);
    let blocks = [block_with(&paragraph("First"), false, &design)];
    let pages = pages_with(&blocks, &design, &info);
    assert_eq!(pages.len(), 1);
    // Longer text goes on below it and on the next page.
    let tall = [block_with(&paragraph(&WORDS.repeat(60)), false, &design)];
    assert!(pages_with(&tall, &design, &info).len() > 1);
}

#[test]
fn exp_01_the_pdf_knows_its_title_and_author() {
    let blocks = [block(&paragraph("x"))];
    let pdf = pages_with(&blocks, &Design::default(), &full_info());
    let pdf = pdf.pdf_with(true).unwrap();
    assert!(contains(&pdf, "(Bracket)") && contains(&pdf, "(Ann)"));
}
