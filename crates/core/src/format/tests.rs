use proptest::prelude::*;

use super::*;
use crate::calc::UnitSystem;
use crate::doc::{BlockKind, Settings, Text};
use crate::edit::{History, State};
use crate::math::MathRow;
use crate::numfmt::{Digits, Notation, NumberFormat};

fn sample() -> Document {
    let markdown = "# Bracket\n\nThe **peak** *load* is `P`<sub>1</sub>, see \
                    [site](https://a.b).\n\n- one\n    1. two\n\n$$σ_max:=(F+1)/(2{in^2})$$";
    let settings = Settings {
        units: UnitSystem::UsCustomary,
        numbers: NumberFormat {
            digits: Digits::Decimals(2),
            notation: Notation::Engineering,
        },
    };
    Document::new(settings, crate::markdown::read(markdown))
}

/// A zip with these files.
fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let entries: Vec<_> = files
        .iter()
        .map(|(name, content)| Entry {
            name,
            content: content.as_bytes(),
        })
        .collect();
    archive::write(&entries).unwrap()
}

const GOOD_MANIFEST: &str =
    r#"{ "format": "radium-math", "schemaVersion": 3, "appVersion": "0.1.0" }"#;

fn with_document(json: &str) -> Vec<u8> {
    zip_of(&[(MANIFEST, GOOD_MANIFEST), (DOCUMENT, json)])
}

/// The JSON of a document with these blocks.
fn json(blocks: &str) -> String {
    format!(
        r#"{{ "settings": {{ "units": "si", "digits": {{ "significant": 4 }}, "notation": "auto" }},
            "nextId": 100, "blocks": [{blocks}] }}"#
    )
}

#[test]
fn txt_03_inline_math_and_values_are_saved() {
    use crate::doc::Inline;
    use crate::edit::{Action, State, apply};
    let mut state = State::new(Document::default());
    for inline in [Inline::math("(x_1^2)/3"), Inline::value("x_(a,b)")] {
        state = apply(&state, Action::Type("a".into()));
        state = apply(&state, Action::SetInline(inline.unwrap()));
    }
    let bytes = write(&state.doc).unwrap();
    assert_eq!(read(&bytes).unwrap(), state.doc);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(r#""math": "(x_1^2)/3""#));
    // Files that break a rule.
    let object = '\u{FFFC}';
    for run in [
        format!(r#"{{ "text": "{object}" }}"#),
        r#"{ "text": "ab", "math": "x" }"#.to_owned(),
        format!(r#"{{ "text": "{object}", "math": "x)" }}"#),
        format!(r#"{{ "text": "{object}", "value": "x+1" }}"#),
        format!(r#"{{ "text": "{object}", "value": "x", "math": "x" }}"#),
    ] {
        let block = format!(r#"{{ "type": "paragraph", "id": 1, "text": [{run}] }}"#);
        let result = read(&with_document(&json(&block)));
        assert!(matches!(result, Err(FileError::Damaged(_))), "{run}");
    }
}

#[test]
fn edt_06_tabs_in_text_are_saved() {
    use crate::edit::{Action, apply};
    let state = apply(&State::new(sample()), Action::Tab { forward: true });
    assert_ne!(state.doc, sample());
    let text = state.doc.blocks[0].kind.text().unwrap().to_string();
    assert_eq!(text, "\tBracket");
    assert_eq!(read(&write(&state.doc).unwrap()), Ok(state.doc));
}

#[test]
fn fil_01_a_written_document_is_read_back() {
    // A definition that shows its value in a chosen unit (UNT-03).
    let shown = crate::markdown::read("$$x:=2{m}={mm}$$");
    let shown = Document::new(Settings::default(), shown);
    let mut own_format = State::new(sample());
    own_format = crate::edit::apply(&own_format, crate::edit::Action::SelectAll);
    let numbers = NumberFormat {
        digits: Digits::Decimals(1),
        notation: Notation::Fixed,
    };
    let numbers = crate::edit::Action::SetBlockNumbers(Some(numbers));
    own_format = crate::edit::apply(&own_format, numbers);
    own_format = crate::edit::apply(&own_format, crate::edit::Action::SetShowWork(true));
    let bytes = write(&own_format.doc).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains(r#""showWork": true"#));
    assert_ne!(own_format.doc, sample());
    for doc in [Document::default(), sample(), shown, own_format.doc] {
        let bytes = write(&doc).unwrap();
        assert_eq!(read(&bytes), Ok(doc.clone()));
        // FIL-05
        assert_eq!(write(&doc).unwrap(), bytes);
    }
}

/// Saved with version 1. If this fails, documents of users would not open, or
/// would change when saved again.
#[test]
fn fil_02_a_file_of_version_1_still_opens() {
    let bytes = include_bytes!("../../../../tests/golden/files/v1.rmath");
    assert_eq!(read(bytes).unwrap(), sample());
    // The manifest changes with every version of the app.
    let document = |bytes: &[u8]| archive::read(bytes, 2).unwrap()[1].content.to_vec();
    assert_eq!(document(&write(&sample()).unwrap()), document(bytes));
}

/// Version 1 allowed U+FFFC anywhere in text, and pasted text can hold it.
#[test]
fn fil_02_version_1_text_can_hold_the_character_of_inline_math() {
    let document = |text: &str| {
        let block = format!(r#"{{ "type": "paragraph", "id": 1, "text": [{text}] }}"#);
        json(&block)
    };
    let text = r#"{ "text": "a\uFFFC" }, { "text": "\uFFFC", "bold": true }, { "text": "b" },
                  { "text": "c", "bold": true }"#;
    let old_manifest = r#"{ "format": "radium-math", "schemaVersion": 1, "appVersion": "0.1.0" }"#;
    let old = |text: &str| {
        read(&zip_of(&[
            (MANIFEST, old_manifest),
            (DOCUMENT, &document(text)),
        ]))
    };
    let doc = old(text).unwrap();
    let runs = doc.blocks[0].kind.text().unwrap().runs();
    let texts: Vec<_> = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(texts, ["ab", "c"]);
    assert_eq!(read(&write(&doc).unwrap()), Ok(doc));
    // In version 2 the character needs its math, and other damage is still refused.
    assert!(read(&with_document(&document(text))).is_err());
    assert!(old(r#"{ "text": "a\nb" }"#).is_err());
}

/// Everything that version 2 added.
fn sample_2() -> Document {
    use crate::doc::Inline;
    use crate::edit::{Action, State, apply};
    use crate::numfmt::NumberFormat;
    let numbers = NumberFormat {
        digits: Digits::Decimals(1),
        notation: Notation::Fixed,
    };
    let mut state = State::new(sample());
    for action in [
        Action::MoveToEnd {
            forward: true,
            extend: false,
        },
        Action::InsertBlock(BlockKind::from(
            "1{ply}:=0.005{in}".parse::<MathRow>().unwrap(),
        )),
        Action::InsertBlock(BlockKind::from(
            "t:=8{ply}={mm}".parse::<MathRow>().unwrap(),
        )),
        Action::SetBlockNumbers(Some(numbers)),
        Action::SetShowWork(true),
        Action::InsertBlock(BlockKind::default()),
        Action::Type("So ".into()),
        Action::SetInline(Inline::math("sigma=(F)/(A)").unwrap()),
        Action::Type(" and ".into()),
        Action::SetInline(Inline::value("t").unwrap()),
    ] {
        state = apply(&state, action);
    }
    state.doc
}

/// As for version 1.
#[test]
fn fil_02_a_file_of_version_2_still_opens() {
    let bytes = include_bytes!("../../../../tests/golden/files/v2.rmath");
    assert_eq!(read(bytes).unwrap(), sample_2());
    let document = |bytes: &[u8]| archive::read(bytes, 2).unwrap()[1].content.to_vec();
    assert_eq!(document(&write(&sample_2()).unwrap()), document(bytes));
}

/// Two red pixels, as a whole file.
#[rustfmt::skip]
const RED_PNG: [u8; 72] = [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 15, 73, 68, 65, 84, 120, 218, 99, 56, 97, 99, 115, 194, 198, 6, 0, 9, 223, 2, 129, 80, 143, 199, 195, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];

/// Everything that version 3 added.
fn sample_3() -> Document {
    use crate::design::{Design, MILLIMETER, Margins, Numbering, PageSetup, Paper, THEMES};
    use crate::doc::Inline;
    use crate::edit::{Action, State, apply};
    use crate::image::{Align, ImageData, ImageStyle};
    use crate::info::Info;
    let top = Action::MoveToEnd {
        forward: false,
        extend: false,
    };
    let margins = Margins {
        left: 21 * MILLIMETER,
        ..PageSetup::default().margins
    };
    let mut state = State::new(sample_2());
    for action in [
        Action::SetPage(PageSetup {
            paper: Paper::A4,
            is_landscape: true,
            margins,
        }),
        Action::SetTheme(THEMES[1].1),
        Action::SetNumbering(Numbering {
            equations: true,
            figures: false,
            sections: Some(1),
        }),
        Action::SetInfo(Box::new(Info {
            title: "Bracket".into(),
            number: "C-12".into(),
            revision: "B".into(),
            author: "A".into(),
            checker: "C".into(),
            date: "2026-12-30".into(),
            header: ["{title}".into(), String::new(), "{number}".into()],
            footer: [
                String::new(),
                "Page {page} of {pages}".into(),
                String::new(),
            ],
        })),
        top,
        Action::InsertBlock(BlockKind::Image {
            image: Arc::new(ImageData::new(RED_PNG.to_vec()).unwrap()),
            style: ImageStyle::new(100, Align::Left),
            caption: Text::default(),
        }),
        Action::SetImageStyle(ImageStyle {
            width: 40,
            align: Align::Right,
        }),
        Action::Type("The bracket".into()),
        Action::InsertBlock(BlockKind::from("a:=1".parse::<MathRow>().unwrap())),
        Action::InsertBlock(BlockKind::from("b:=2".parse::<MathRow>().unwrap())),
        Action::SetNumbered(false),
        Action::SetExcluded(true),
        Action::InsertBlock(BlockKind::default()),
        Action::TogglePageBreak,
        Action::Type("See ".into()),
    ] {
        state = apply(&state, action);
    }
    let first = |state: &State, found: fn(&BlockKind) -> bool| {
        let mut blocks = state.doc.blocks.iter();
        blocks.position(|block| found(&block.kind)).unwrap()
    };
    let equation = first(&state, |kind| kind.math().is_some());
    let target = Inline::Reference(state.doc.blocks[equation].id);
    state = apply(&state, Action::SetInline(target));
    let heading = first(&state, |kind| matches!(kind, BlockKind::Heading { .. }));
    state = apply(&state, Action::ToggleCollapsed(heading));
    let doc = state.doc;
    assert!(doc.design != Design::default());
    assert!(doc.blocks.iter().any(|block| block.is_collapsed));
    assert!(doc.blocks.iter().any(|block| block.is_excluded));
    assert!(doc.blocks.iter().any(|block| block.starts_page));
    doc
}

/// As for version 1.
#[test]
fn fil_02_a_file_of_version_3_still_opens() {
    let bytes = include_bytes!("../../../../tests/golden/files/v3.rmath");
    assert_eq!(read(bytes).unwrap(), sample_3());
    let document = |bytes: &[u8]| archive::read(bytes, 3).unwrap()[1].content.to_vec();
    assert_eq!(document(&write(&sample_3()).unwrap()), document(bytes));
}

#[test]
fn fil_02_a_file_with_an_equation_comment_still_opens() {
    let math = r#"{ "type": "math", "id": 1, "math": "x=", "comment": "Eq. 3-68" }"#;
    let doc = read(&with_document(&json(math))).unwrap();
    assert_eq!(doc.blocks[0].kind.math().unwrap().to_string(), "x=");
}

#[test]
fn fil_02_a_newer_version_is_refused_with_its_name() {
    let manifest = r#"{ "format": "radium-math", "schemaVersion": 4, "appVersion": "3.0\n!",
                        "new": [] }"#;
    let bytes = zip_of(&[(MANIFEST, manifest), ("new.bin", "")]);
    let app_version = "3.0".to_owned();
    assert_eq!(read(&bytes), Err(FileError::Newer { app_version }));
}

#[test]
fn fil_03_only_what_the_user_typed_is_saved() {
    let doc = Document::new(
        Settings::default(),
        [BlockKind::from("6*7=".parse::<MathRow>().unwrap())],
    );
    let bytes = write(&doc).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(r#""math": "6*7=""#) && !text.contains("42"));
}

#[test]
fn sec_10_other_files_are_refused() {
    let not_radium = [
        b"".to_vec(),
        b"hello".to_vec(),
        b"PK\x03\x04".to_vec(),
        zip_of(&[]),
        zip_of(&[("word/document.xml", "<x/>")]),
        zip_of(&[(MANIFEST, "{}")]),
        zip_of(&[(DOCUMENT, "{}"), (MANIFEST, GOOD_MANIFEST)]),
        zip_of(&[(MANIFEST, &GOOD_MANIFEST.replace("radium", "other"))]),
    ];
    for bytes in not_radium {
        assert_eq!(read(&bytes), Err(FileError::NotRadium));
    }
}

#[test]
fn sec_10_a_document_that_breaks_a_rule_is_refused() {
    assert!(
        read(&with_document(&json(
            r#"{ "type": "paragraph", "id": 1, "text": [] }"#
        )))
        .is_ok()
    );
    for blocks in [
        "",
        r#"{ "type": "script", "id": 1, "text": [] }"#,
        r#"{ "type": "paragraph", "id": 100, "text": [] }"#,
        r#"{ "type": "paragraph", "id": 1, "text": [], "extra": 1 }"#,
        r#"{ "type": "paragraph", "id": 1, "text": [] }, { "type": "math", "id": 1, "math": "" }"#,
        r#"{ "type": "paragraph", "id": 1, "text": [{ "text": "" }] }"#,
        r#"{ "type": "paragraph", "id": 1, "text": [{ "text": "a\nb" }] }"#,
        r#"{ "type": "paragraph", "id": 1, "text": [{ "text": "a" }, { "text": "b" }] }"#,
        r#"{ "type": "paragraph", "id": 1, "text": [{ "text": "a", "link": "file:///x" }] }"#,
        r#"{ "type": "heading", "id": 1, "level": 5, "text": [] }"#,
        r#"{ "type": "heading", "id": 1, "level": 0, "text": [] }"#,
        r#"{ "type": "math", "id": 1, "math": "1=",
             "numbers": { "digits": { "significant": 0 }, "notation": "auto" } }"#,
        r#"{ "type": "listItem", "id": 1, "ordered": true, "depth": 9, "text": [] }"#,
        r#"{ "type": "math", "id": 1, "math": "import('x')" }"#,
        r#"{ "type": "math", "id": 1, "math": "(" }"#,
    ] {
        let result = read(&with_document(&json(blocks)));
        assert!(matches!(result, Err(FileError::Damaged(_))), "{blocks}");
    }
    let good = json(r#"{ "type": "math", "id": 1, "math": "x=" }"#);
    for (old, new) in [
        ("\"si\"", "\"cgs\""),
        ("4 }", "0 }"),
        ("4 }", "18 }"),
        ("100", "18446744073709551615"),
        ("\"nextId\": 100,", ""),
    ] {
        let result = read(&with_document(&good.replace(old, new)));
        assert!(matches!(result, Err(FileError::Damaged(_))), "{new}");
    }
}

#[test]
fn sec_05_deep_json_and_math_are_refused() {
    let deep = "[".repeat(100_000);
    assert!(read(&with_document(&deep)).is_err());
    let math = "(".repeat(100_000);
    let block = format!(r#"{{ "type": "math", "id": 1, "math": "{math}" }}"#);
    assert!(read(&with_document(&json(&block))).is_err());
}

#[test]
fn sec_11_the_zip_has_a_fixed_layout() {
    let good = json(r#"{ "type": "math", "id": 1, "math": "x=" }"#);
    for name in [
        "../evil",
        "/etc/passwd",
        "C:\\x",
        "assets/x.png",
        "document.json/",
    ] {
        let bytes = zip_of(&[(MANIFEST, GOOD_MANIFEST), (DOCUMENT, &good), (name, "")]);
        assert!(matches!(read(&bytes), Err(FileError::Damaged(_))), "{name}");
    }
    let missing = zip_of(&[(MANIFEST, GOOD_MANIFEST)]);
    assert!(matches!(read(&missing), Err(FileError::Damaged(_))));
}

#[test]
fn sec_11_compressed_and_oversized_files_are_refused() {
    let bytes = with_document(&json(r#"{ "type": "math", "id": 1, "math": "x=" }"#));
    // Claims that the content is compressed. The method is 8 bytes into a local
    // header and 10 bytes into a central one.
    let mut compressed = bytes.clone();
    for at in 0..bytes.len() - 12 {
        match &bytes[at..at + 4] {
            b"PK\x03\x04" => compressed[at + 8] = 8,
            b"PK\x01\x02" => compressed[at + 10] = 8,
            _ => {}
        }
    }
    assert_ne!(compressed, bytes);
    assert!(read(&compressed).is_err());
    let long = " ".repeat(MAX_DOCUMENT_SIZE as usize + 1);
    assert_eq!(read(&with_document(&long)), Err(FileError::TooLarge));
    let long = vec![0; MAX_FILE_SIZE as usize + 1];
    assert_eq!(read(&long), Err(FileError::TooLarge));
}

#[test]
fn sec_10_a_file_with_a_changed_byte_is_refused() {
    let bytes = write(&sample()).unwrap();
    for at in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[at] ^= 0x20;
        assert!(read(&changed).is_err(), "byte {at}");
        assert!(read(&bytes[..at]).is_err());
    }
}

#[test]
fn sec_10_a_document_too_large_to_open_is_not_written() {
    use crate::doc::MAX_BLOCKS;
    let blocks = |count: usize| std::iter::repeat_n(BlockKind::default(), count);
    let most = Document::new(Default::default(), blocks(MAX_BLOCKS));
    assert_eq!(read(&write(&most).unwrap()), Ok(most));
    let more = Document::new(Default::default(), blocks(MAX_BLOCKS + 1));
    assert_eq!(write(&more), Err(FileError::TooLarge));
    // A paste cannot make one.
    let state = crate::edit::State::new(Document::default());
    let paste: Vec<_> = blocks(MAX_BLOCKS).collect();
    assert!(state.check_paste(&paste).is_err());
    assert_eq!(state.check_paste(&paste[1..]), Ok(()));
}

fn sample_with_images() -> Document {
    use crate::image::tests::png;
    use crate::image::{Align, ImageStyle};
    let image = |image, width, align, caption| BlockKind::Image {
        image,
        style: ImageStyle { width, align },
        caption: Text::plain(caption),
    };
    let svg = Arc::new(ImageData::new(b"<svg/>".to_vec()).unwrap());
    let kinds = [
        BlockKind::default(),
        image(png(b"a"), 50, Align::Left, "The bracket"),
        image(svg, 100, Align::Center, ""),
        // The same image again, but not the same memory.
        image(png(b"a"), 5, Align::Right, ""),
    ];
    Document::new(Settings::default(), kinds)
}

#[test]
fn sty_07_page_breaks_are_saved() {
    let docs = [sample_with_images(), sample()];
    let blocks = docs.iter().flat_map(|doc| &doc.blocks);
    let mut doc = Document::new(Settings::default(), blocks.map(|block| block.kind.clone()));
    for block in doc.blocks.iter_mut().skip(1) {
        Arc::make_mut(block).starts_page = true;
    }
    assert_eq!(read(&write(&doc).unwrap()), Ok(doc));
}

#[test]
fn sty_03_title_headers_and_footers_are_saved() {
    use crate::info::Info;
    let document = |doc: &Document| {
        let bytes = write(doc).unwrap();
        let content = archive::read(&bytes, 2).unwrap()[1].content.to_vec();
        String::from_utf8(content).unwrap()
    };
    let mut doc = sample();
    assert!(!document(&doc).contains("footer"));
    let info = Info {
        title: "Bracket".into(),
        number: "C-12".into(),
        revision: "B".into(),
        author: "A".into(),
        checker: "C".into(),
        date: "30 Dec".into(),
        header: ["{title}".into(), "".into(), "x".into()],
        footer: ["".into(), "{page}".into(), "".into()],
    };
    doc.info = Arc::new(info);
    let json = document(&doc);
    assert_eq!(read(&with_document(&json)).as_ref(), Ok(&doc));
    // Some builds before the end of M5 also saved this.
    assert!(!json.contains("titleBlock"));
    let old = json.replacen("\"title\":", "\"titleBlock\": true, \"title\":", 1);
    assert!(old.contains("titleBlock"));
    assert_eq!(read(&with_document(&old)), Ok(doc));
    for bad in ["Brac\\nket".into(), "a".repeat(201), " a".into()] {
        let result = read(&with_document(&json.replacen("Bracket", &bad, 1)));
        assert!(matches!(result, Err(FileError::Damaged(_))), "{bad}");
    }
}

#[test]
fn sty_04_numbers_references_and_flags_are_saved() {
    use crate::design::Numbering;
    use crate::doc::{Format, Inline};
    let document = |doc: &Document| {
        let bytes = write(doc).unwrap();
        let content = archive::read(&bytes, 2).unwrap()[1].content.to_vec();
        String::from_utf8(content).unwrap()
    };
    let mut doc = sample();
    assert!(!document(&doc).contains("umber\":") && !document(&doc).contains("numbering"));
    let math = doc
        .blocks
        .iter()
        .position(|b| b.kind.math().is_some())
        .unwrap();
    let target = doc.blocks[math].id;
    if let BlockKind::Math { style, .. } = &mut Arc::make_mut(&mut doc.blocks[math]).kind {
        style.is_unnumbered = true;
    }
    Arc::make_mut(&mut doc.blocks[math]).is_excluded = true;
    let heading = |block: &Arc<crate::doc::Block>| matches!(block.kind, BlockKind::Heading { .. });
    let heading = doc.blocks.iter().position(heading).unwrap();
    Arc::make_mut(&mut doc.blocks[heading]).is_collapsed = true;
    doc.design.numbering = Numbering {
        equations: true,
        figures: false,
        sections: Some(2),
    };
    let format = Format {
        inline: Some(Inline::Reference(target)),
        ..Format::default()
    };
    let block = doc.new_block(BlockKind::Paragraph(Text::with_format("\u{FFFC}", format)));
    doc.blocks.push(block);
    let json = document(&doc);
    assert_eq!(read(&with_document(&json)).as_ref(), Ok(&doc));
    let reference = format!("\"reference\": {}", target.0);
    assert!(json.contains(&reference) && json.contains("\"noNumber\": true"));
    for (old, new) in [
        (reference.as_str(), "\"reference\": 9999"),
        (reference.as_str(), "\"reference\": 1, \"value\": \"a\""),
        ("\"sections\": 2", "\"sections\": 0"),
        ("\"sections\": 2", "\"sections\": 5"),
    ] {
        let result = read(&with_document(&json.replacen(old, new, 1)));
        assert!(matches!(result, Err(FileError::Damaged(_))), "{new}");
    }
}

#[test]
fn sty_02_page_and_theme_are_saved() {
    use crate::design::{Design, MILLIMETER, Paper, THEMES};
    let document = |doc: &Document| {
        let bytes = write(doc).unwrap();
        let content = archive::read(&bytes, 2).unwrap()[1].content.to_vec();
        String::from_utf8(content).unwrap()
    };
    let mut doc = sample();
    // The usual ones are left out.
    let text = document(&doc);
    assert!(!text.contains("theme") && !text.contains("landscape"));
    let mut theme = THEMES[1].1;
    theme.headings[3].italic = true;
    let mut page = doc.design.page;
    page.paper = Paper::A4;
    page.is_landscape = true;
    page.margins.top = 21 * MILLIMETER;
    doc.design = Design {
        page,
        theme,
        ..Design::default()
    };
    assert_eq!(read(&write(&doc).unwrap()).as_ref(), Ok(&doc));
    let json = document(&doc);
    assert!(read(&with_document(&json)).is_ok());
    for (old, new) in [
        ("\"top\": 21000", "\"top\": 1"),
        ("\"top\": 21000", "\"top\": 4294967295"),
        ("\"textSize\": 22", "\"textSize\": 255"),
        ("\"lineSpacing\": 110", "\"lineSpacing\": 0"),
        ("#1f3a5f", "#1f3a5"),
        ("#1f3a5f", "#+f3a5f"),
        ("#1f3a5f", "red"),
        ("\"a4\"", "\"a5\""),
    ] {
        assert!(json.contains(old), "{old}");
        let result = read(&with_document(&json.replacen(old, new, 1)));
        assert!(matches!(result, Err(FileError::Damaged(_))), "{new}");
    }
}

#[test]
fn img_04_images_are_saved_once_in_the_file() {
    let doc = sample_with_images();
    let bytes = write(&doc).unwrap();
    let entries = archive::read(&bytes, MAX_ENTRIES).unwrap();
    let names: Vec<_> = entries.iter().map(|entry| entry.name).collect();
    assert_eq!(names, [MANIFEST, DOCUMENT, "assets/2.png", "assets/3.svg"]);
    let again = read(&bytes).unwrap();
    assert_eq!(again, doc);
    assert_eq!(write(&again).unwrap(), bytes);
}

#[test]
fn sec_10_images_that_do_not_fit_the_document_are_refused() {
    let block = |file: &str, width: u32| {
        json(&format!(
            r#"{{ "type": "image", "id": 7, "file": "{file}", "width": {width},
                  "align": "left", "caption": [] }}"#
        ))
    };
    let file = |json: &str, assets: &[(&str, &str)]| {
        let mut files = vec![(MANIFEST, GOOD_MANIFEST), (DOCUMENT, json)];
        files.extend(assets);
        read(&zip_of(&files))
    };
    let good = block("7.svg", 50);
    assert!(file(&good, &[("assets/7.svg", "<svg/>")]).is_ok());
    for (json, assets) in [
        (&good, &[][..]),
        (&good, &[("assets/7.svg", "<html/>")]),
        (&good, &[("7.svg", "<svg/>")]),
        (&good, &[("assets/../7.svg", "<svg/>")]),
        (
            &good,
            &[("assets/7.svg", "<svg/>"), ("assets/8.svg", "<svg />")],
        ),
        (
            &good,
            &[("assets/7.svg", "<svg/>"), ("assets/7.svg", "<svg/>")],
        ),
        (&block("8.svg", 50), &[("assets/8.svg", "<svg/>")]),
        (&block("7.png", 50), &[("assets/7.png", "<svg/>")]),
        (&block("7.svg", 4), &[("assets/7.svg", "<svg/>")]),
        (&block("7.svg", 101), &[("assets/7.svg", "<svg/>")]),
    ] {
        let result = file(json, assets);
        assert!(
            matches!(result, Err(FileError::Damaged(_))),
            "{json} {assets:?}"
        );
    }
}

#[test]
fn sec_11_too_many_images_are_neither_pasted_nor_written() {
    use crate::image::tests::png;
    use crate::image::{Align, ImageStyle};
    let images = |count: usize, size: usize| -> Vec<BlockKind> {
        let image = |i: usize| {
            let mut rest = vec![0; size];
            rest[..8].copy_from_slice(&i.to_le_bytes());
            BlockKind::Image {
                image: png(&rest),
                style: ImageStyle::new(50, Align::Left),
                caption: Text::default(),
            }
        };
        (0..count).map(image).collect()
    };
    let state = State::new(Document::default());
    let megabyte = 1024 * 1024;
    for (count, size, is_allowed) in [
        (MAX_IMAGES, 8, true),
        (MAX_IMAGES + 1, 8, false),
        (63, megabyte, true),
        (65, megabyte, false),
    ] {
        let images = images(count, size);
        assert_eq!(state.check_paste(&images).is_ok(), is_allowed);
        let doc = Document::new(Settings::default(), images);
        assert_eq!(write(&doc).is_ok(), is_allowed);
        // The same images again take no room.
        let kinds: Vec<_> = doc.blocks.iter().map(|block| block.kind.clone()).collect();
        assert_eq!(State::new(doc).check_paste(&kinds).is_ok(), is_allowed);
    }
}

proptest! {
    /// Every document that editing can make is saved without loss.
    #[test]
    fn fil_01_edited_documents_are_read_back(
        actions in prop::collection::vec(crate::edit::tests::any_action(), 0..40)
    ) {
        let mut history = History::new(State::new(sample()));
        for action in actions {
            history.act(action);
        }
        let doc = &history.state().doc;
        let bytes = write(doc).unwrap();
        let again = read(&bytes).unwrap();
        prop_assert_eq!(write(&again).unwrap(), bytes);
        let texts = |doc: &Document| doc.blocks.iter().map(|b| b.kind.text().map(Text::to_string))
            .collect::<Vec<_>>();
        prop_assert_eq!(texts(&again), texts(doc));
    }

    #[test]
    fn sec_10_any_bytes_are_read_or_refused(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        prop_assert!(read(&bytes).is_err());
    }
}
