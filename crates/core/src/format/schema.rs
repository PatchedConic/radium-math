//! Version 3 of `document.json`, which also reads versions 1 and 2. These structs are
//! separate from the document model, so that the model can change while the file
//! format stays.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{FileError, assets, damaged};
use crate::calc::UnitSystem;
use crate::design::{self, Color, Design, FontFamily, Margins, PageSetup};
use crate::doc::{
    self, BlockId, BlockKind, Inline, MAX_BLOCKS, MAX_COMMENT, MAX_HEADING_LEVEL, MAX_LIST_DEPTH,
    MathStyle, OBJECT, is_link_address,
};
use crate::image::{self, ImageData, ImageStyle, MIN_IMAGE_WIDTH};
use crate::info;
use crate::math::{MathRow, plain_name};
use crate::numfmt::{self, MAX_DIGITS, NumberFormat};

/// Beyond this, JSON numbers are not exact in every program.
const MAX_ID: u64 = 1 << 53;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    settings: Settings,
    /// Left out for the usual page. Since version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<Page>,
    /// Left out for the standard theme. Since version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    theme: Option<Theme>,
    /// Left out for the usual numbering. Since version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    numbering: Option<Numbering>,
    /// Left out if there is nothing in it. Since version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    info: Option<Info>,
    next_id: u64,
    blocks: Vec<Block>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    units: Units,
    digits: Digits,
    notation: Notation,
}

/// The margins are in micrometers.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    paper: Paper,
    landscape: bool,
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Paper {
    Letter,
    A4,
}

/// Sizes are in half points.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Theme {
    text_font: Font,
    text_size: u8,
    line_spacing: u8,
    heading_font: Font,
    heading_color: String,
    headings: [HeadingStyle; 4],
    link_color: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Font {
    Serif,
    Sans,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeadingStyle {
    size: u8,
    bold: bool,
    italic: bool,
}

/// `sections` is the heading level that the numbers begin at.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Numbering {
    equations: bool,
    figures: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sections: Option<u8>,
}

/// Empty texts are left out. `header` and `footer` have a left, middle and right part.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Info {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    number: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    revision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    checker: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    date: String,
    header: [String; 3],
    footer: [String; 3],
    /// Not used yet (STY-06). It was in the files of some builds before M5 ended, which
    /// must still open.
    #[serde(default, rename = "titleBlock", skip_serializing)]
    _title_block: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Units {
    Si,
    UsCustomary,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Digits {
    Significant(u8),
    Decimals(u8),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Notation {
    Auto,
    Fixed,
    Scientific,
    Engineering,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Numbers {
    digits: Digits,
    notation: Notation,
}

/// `page_break` puts a block at the top of a page, and `excluded` leaves it out of the
/// export. Since version 3.
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Block {
    Heading {
        id: u64,
        #[serde(default, skip_serializing_if = "is_off")]
        page_break: bool,
        #[serde(default, skip_serializing_if = "is_off")]
        excluded: bool,
        /// Since version 3.
        #[serde(default, skip_serializing_if = "is_off")]
        collapsed: bool,
        level: u8,
        text: Vec<Run>,
    },
    Paragraph {
        id: u64,
        #[serde(default, skip_serializing_if = "is_off")]
        page_break: bool,
        #[serde(default, skip_serializing_if = "is_off")]
        excluded: bool,
        text: Vec<Run>,
    },
    ListItem {
        id: u64,
        #[serde(default, skip_serializing_if = "is_off")]
        page_break: bool,
        #[serde(default, skip_serializing_if = "is_off")]
        excluded: bool,
        ordered: bool,
        depth: u8,
        text: Vec<Run>,
    },
    /// The math is in the text syntax of `math::text`.
    Math {
        id: u64,
        #[serde(default, skip_serializing_if = "is_off")]
        page_break: bool,
        #[serde(default, skip_serializing_if = "is_off")]
        excluded: bool,
        math: String,
        /// Left out when the format of the document applies. Since version 2.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        numbers: Option<Numbers>,
        /// Since version 2.
        #[serde(default, skip_serializing_if = "is_off")]
        show_work: bool,
        /// Since version 3.
        #[serde(default, skip_serializing_if = "is_off")]
        no_number: bool,
        /// Since version 3.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        comment: String,
    },
    /// Since version 3.
    Image {
        id: u64,
        #[serde(default, skip_serializing_if = "is_off")]
        page_break: bool,
        #[serde(default, skip_serializing_if = "is_off")]
        excluded: bool,
        /// The name of its file in `assets`.
        file: String,
        /// In percent of the width of the text.
        width: u8,
        align: Align,
        caption: Vec<Run>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Align {
    Left,
    Center,
    Right,
}

/// Marks that are off are left out.
#[derive(PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    text: String,
    #[serde(default, skip_serializing_if = "is_off")]
    bold: bool,
    #[serde(default, skip_serializing_if = "is_off")]
    italic: bool,
    #[serde(default, skip_serializing_if = "is_off")]
    underline: bool,
    #[serde(default, skip_serializing_if = "is_off")]
    code: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    script: Option<Script>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    /// Inline math, for a text of U+FFFC characters. Since version 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    math: Option<String>,
    /// The name of a live value, in the same way. Since version 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    /// The ID of a block that is referred to, in the same way. Since version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reference: Option<u64>,
}

#[derive(PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Script {
    Sub,
    Super,
}

fn is_off(mark: &bool) -> bool {
    !mark
}

impl From<&doc::Document> for Document {
    fn from(doc: &doc::Document) -> Document {
        let doc::Settings { units, numbers } = doc.settings;
        let Design {
            page,
            theme,
            numbering,
        } = doc.design;
        let Numbers { digits, notation } = write_numbers(numbers);
        let settings = Settings {
            units: match units {
                UnitSystem::Si => Units::Si,
                UnitSystem::UsCustomary => Units::UsCustomary,
            },
            digits,
            notation,
        };
        Document {
            settings,
            page: (page != PageSetup::default()).then(|| write_page(page)),
            theme: (theme != design::Theme::default()).then(|| write_theme(theme)),
            numbering: (numbering != design::Numbering::default()).then_some(Numbering {
                equations: numbering.equations,
                figures: numbering.figures,
                sections: numbering.sections,
            }),
            info: (*doc.info != info::Info::default()).then(|| write_info(&doc.info)),
            next_id: doc.next_id(),
            blocks: {
                let files = assets(doc);
                let write = |block: &Arc<doc::Block>| write_block(block, &files);
                doc.blocks.iter().map(write).collect()
            },
        }
    }
}

fn write_page(page: PageSetup) -> Page {
    let Margins {
        left,
        right,
        top,
        bottom,
    } = page.margins;
    Page {
        paper: match page.paper {
            design::Paper::Letter => Paper::Letter,
            design::Paper::A4 => Paper::A4,
        },
        landscape: page.is_landscape,
        left,
        right,
        top,
        bottom,
    }
}

fn read_page(page: Page) -> PageSetup {
    PageSetup {
        paper: match page.paper {
            Paper::Letter => design::Paper::Letter,
            Paper::A4 => design::Paper::A4,
        },
        is_landscape: page.landscape,
        margins: Margins {
            left: page.left,
            right: page.right,
            top: page.top,
            bottom: page.bottom,
        },
    }
}

fn read_numbering(numbering: Numbering) -> design::Numbering {
    design::Numbering {
        equations: numbering.equations,
        figures: numbering.figures,
        sections: numbering.sections,
    }
}

fn write_info(info: &info::Info) -> Info {
    let info::Info {
        title,
        number,
        revision,
        author,
        checker,
        date,
        header,
        footer,
    } = info.clone();
    Info {
        title,
        number,
        revision,
        author,
        checker,
        date,
        header,
        footer,
        _title_block: false,
    }
}

fn read_info(info: Info) -> info::Info {
    let Info {
        title,
        number,
        revision,
        author,
        checker,
        date,
        header,
        footer,
        _title_block: _,
    } = info;
    info::Info {
        title,
        number,
        revision,
        author,
        checker,
        date,
        header,
        footer,
    }
}

fn write_theme(theme: design::Theme) -> Theme {
    let font = |font| match font {
        FontFamily::Serif => Font::Serif,
        FontFamily::Sans => Font::Sans,
    };
    let color = |Color([red, green, blue])| format!("#{red:02x}{green:02x}{blue:02x}");
    Theme {
        text_font: font(theme.text_font),
        text_size: theme.text_size,
        line_spacing: theme.line_spacing,
        heading_font: font(theme.heading_font),
        heading_color: color(theme.heading_color),
        headings: theme.headings.map(|heading| HeadingStyle {
            size: heading.size,
            bold: heading.bold,
            italic: heading.italic,
        }),
        link_color: color(theme.link_color),
    }
}

fn read_theme(theme: Theme) -> Result<design::Theme, FileError> {
    let font = |font| match font {
        Font::Serif => FontFamily::Serif,
        Font::Sans => FontFamily::Sans,
    };
    Ok(design::Theme {
        text_font: font(theme.text_font),
        text_size: theme.text_size,
        line_spacing: theme.line_spacing,
        heading_font: font(theme.heading_font),
        heading_color: read_color(&theme.heading_color)?,
        headings: theme.headings.map(|heading| design::HeadingStyle {
            size: heading.size,
            bold: heading.bold,
            italic: heading.italic,
        }),
        link_color: read_color(&theme.link_color)?,
    })
}

/// A color such as `#1a4fa0`.
fn read_color(text: &str) -> Result<Color, FileError> {
    let digits = text.strip_prefix('#').filter(|digits| {
        let is_digit = |c: char| matches!(c, '0'..='9' | 'a'..='f');
        digits.len() == 6 && digits.chars().all(is_digit)
    });
    let number = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
    let Some(number) = number else {
        return damaged("a color of its theme is not valid");
    };
    let [_, red, green, blue] = number.to_be_bytes();
    Ok(Color([red, green, blue]))
}

fn write_numbers(numbers: NumberFormat) -> Numbers {
    Numbers {
        digits: match numbers.digits {
            numfmt::Digits::Significant(count) => Digits::Significant(count),
            numfmt::Digits::Decimals(count) => Digits::Decimals(count),
        },
        notation: match numbers.notation {
            numfmt::Notation::Auto => Notation::Auto,
            numfmt::Notation::Fixed => Notation::Fixed,
            numfmt::Notation::Scientific => Notation::Scientific,
            numfmt::Notation::Engineering => Notation::Engineering,
        },
    }
}

fn read_numbers(numbers: Numbers) -> Result<NumberFormat, FileError> {
    let digits = match numbers.digits {
        Digits::Significant(count @ 1..=MAX_DIGITS) => numfmt::Digits::Significant(count),
        Digits::Decimals(count @ 0..=MAX_DIGITS) => numfmt::Digits::Decimals(count),
        Digits::Significant(_) | Digits::Decimals(_) => {
            return damaged("its number of digits is not valid");
        }
    };
    let notation = match numbers.notation {
        Notation::Auto => numfmt::Notation::Auto,
        Notation::Fixed => numfmt::Notation::Fixed,
        Notation::Scientific => numfmt::Notation::Scientific,
        Notation::Engineering => numfmt::Notation::Engineering,
    };
    Ok(NumberFormat { digits, notation })
}

fn write_block(block: &doc::Block, files: &[(String, &Arc<ImageData>)]) -> Block {
    let id = block.id.0;
    let page_break = block.starts_page;
    let excluded = block.is_excluded;
    match &block.kind {
        BlockKind::Heading { level, text } => Block::Heading {
            id,
            page_break,
            excluded,
            collapsed: block.is_collapsed,
            level: *level,
            text: write_text(text),
        },
        BlockKind::Paragraph(text) => Block::Paragraph {
            id,
            page_break,
            excluded,
            text: write_text(text),
        },
        BlockKind::ListItem {
            ordered,
            depth,
            text,
        } => Block::ListItem {
            id,
            page_break,
            excluded,
            ordered: *ordered,
            depth: *depth,
            text: write_text(text),
        },
        BlockKind::Math {
            row,
            style,
            comment,
        } => Block::Math {
            id,
            page_break,
            excluded,
            math: row.to_string(),
            numbers: style.numbers.map(write_numbers),
            show_work: style.show_work,
            no_number: style.is_unnumbered,
            comment: comment.clone(),
        },
        BlockKind::Image {
            image,
            style,
            caption,
        } => {
            let file = files.iter().find(|(_, other)| *other == image);
            Block::Image {
                id,
                page_break,
                excluded,
                file: file.map(|(name, _)| name.clone()).unwrap_or_default(),
                width: style.width,
                align: match style.align {
                    image::Align::Left => Align::Left,
                    image::Align::Center => Align::Center,
                    image::Align::Right => Align::Right,
                },
                caption: write_text(caption),
            }
        }
    }
}

fn write_text(text: &doc::Text) -> Vec<Run> {
    let run = |doc::Run { text, format }: &doc::Run| Run {
        text: text.clone(),
        bold: format.bold,
        italic: format.italic,
        underline: format.underline,
        code: format.code,
        script: format.script.map(|script| match script {
            doc::TextScript::Sub => Script::Sub,
            doc::TextScript::Super => Script::Super,
        }),
        link: format.link.clone(),
        math: match &format.inline {
            Some(Inline::Math(row)) => Some(row.to_string()),
            Some(Inline::Value(_) | Inline::Reference(_)) | None => None,
        },
        value: match &format.inline {
            Some(Inline::Value(name)) => Some(name.to_string()),
            Some(Inline::Math(_) | Inline::Reference(_)) | None => None,
        },
        reference: match &format.inline {
            Some(Inline::Reference(id)) => Some(id.0),
            Some(Inline::Math(_) | Inline::Value(_)) | None => None,
        },
    };
    text.runs().iter().map(run).collect()
}

impl Document {
    /// The same document as one of version 2. In version 1, U+FFFC was a character
    /// like any other, for example in text pasted from other programs. Now it stands
    /// for inline math, so it is removed.
    pub fn upgraded_from_1(mut self) -> Document {
        for block in &mut self.blocks {
            match block {
                Block::Heading { text, .. }
                | Block::Paragraph { text, .. }
                | Block::ListItem { text, .. } => remove_objects(text),
                // Version 1 has no images.
                Block::Math { .. } | Block::Image { .. } => {}
            }
        }
        self
    }
}

fn remove_objects(runs: &mut Vec<Run>) {
    // Any other text stays as it is, so that a damaged file is still refused.
    if !runs.iter().any(|run| run.text.contains(OBJECT)) {
        return;
    }
    for run in runs.iter_mut() {
        run.text.retain(|c| c != OBJECT);
    }
    runs.retain(|run| !run.text.is_empty());
    // Two runs that are neighbors only now can have the same format.
    runs.dedup_by(|run, before| {
        let text = std::mem::take(&mut run.text);
        let text_before = std::mem::take(&mut before.text);
        let is_same = run == before;
        before.text = text_before;
        if is_same {
            before.text.push_str(&text);
        } else {
            run.text = text;
        }
        is_same
    });
}

impl Document {
    /// Checks every rule of the document model (SEC-10). `images` are the files in
    /// `assets`, with their names.
    pub fn read(self, images: &[(&str, Arc<ImageData>)]) -> Result<doc::Document, FileError> {
        let file = self;
        let Settings {
            units,
            digits,
            notation,
        } = file.settings;
        let settings = doc::Settings {
            units: match units {
                Units::Si => UnitSystem::Si,
                Units::UsCustomary => UnitSystem::UsCustomary,
            },
            numbers: read_numbers(Numbers { digits, notation })?,
        };
        let design = Design {
            page: file.page.map(read_page).unwrap_or_default(),
            theme: file.theme.map(read_theme).transpose()?.unwrap_or_default(),
            numbering: file.numbering.map(read_numbering).unwrap_or_default(),
        };
        if design.clamped() != design {
            return damaged("a number of its page, theme or numbering is not valid");
        }
        let info = file.info.map(read_info).unwrap_or_default();
        if info.clone().cleaned() != info {
            return damaged("its title, header or footer is not valid");
        }
        if file.blocks.len() > MAX_BLOCKS {
            return Err(FileError::TooLarge);
        }
        let read = |block| read_block(block, images);
        let blocks = file.blocks.into_iter().map(read);
        let blocks = blocks.collect::<Result<_, _>>()?;
        let doc = if file.next_id <= MAX_ID {
            doc::Document::from_saved(settings, design, Arc::new(info), blocks, file.next_id)
        } else {
            None
        };
        doc.ok_or_else(|| {
            FileError::Damaged(
                "it has no blocks, or the ID of a block or reference is not valid".into(),
            )
        })
    }
}

fn read_block(block: Block, images: &[(&str, Arc<ImageData>)]) -> Result<doc::Block, FileError> {
    let mut is_collapsed = false;
    let (id, starts_page, is_excluded, kind) = match block {
        Block::Heading {
            id,
            page_break,
            excluded,
            collapsed,
            level,
            text,
        } => {
            if !(1..=MAX_HEADING_LEVEL).contains(&level) {
                return damaged(format!("the level of heading {id} is not valid"));
            }
            let text = read_text(id, text)?;
            is_collapsed = collapsed;
            (id, page_break, excluded, BlockKind::Heading { level, text })
        }
        Block::Paragraph {
            id,
            page_break,
            excluded,
            text,
        } => (
            id,
            page_break,
            excluded,
            BlockKind::Paragraph(read_text(id, text)?),
        ),
        Block::ListItem {
            id,
            page_break,
            excluded,
            ordered,
            depth,
            text,
        } => {
            if depth > MAX_LIST_DEPTH {
                return damaged(format!("list item {id} is nested too deep"));
            }
            let text = read_text(id, text)?;
            let kind = BlockKind::ListItem {
                ordered,
                depth,
                text,
            };
            (id, page_break, excluded, kind)
        }
        Block::Math {
            id,
            page_break,
            excluded,
            math,
            numbers,
            show_work,
            no_number,
            comment,
        } => {
            if info::one_line(&comment, MAX_COMMENT) != comment {
                return damaged(format!("the comment of block {id} is not valid"));
            }
            let row: MathRow = math.parse().map_err(|error| {
                FileError::Damaged(format!("the math in block {id} is not valid ({error})"))
            })?;
            let numbers = numbers.map(read_numbers).transpose()?;
            let style = MathStyle {
                numbers,
                show_work,
                is_unnumbered: no_number,
            };
            let kind = BlockKind::Math {
                row,
                style,
                comment,
            };
            (id, page_break, excluded, kind)
        }
        Block::Image {
            id,
            page_break,
            excluded,
            file,
            width,
            align,
            caption,
        } => {
            let Some((_, image)) = images.iter().find(|(name, _)| *name == file) else {
                return damaged(format!("the image of block {id} is missing"));
            };
            if !(MIN_IMAGE_WIDTH..=100).contains(&width) {
                return damaged(format!("the width of image {id} is not valid"));
            }
            let align = match align {
                Align::Left => image::Align::Left,
                Align::Center => image::Align::Center,
                Align::Right => image::Align::Right,
            };
            let kind = BlockKind::Image {
                image: Arc::clone(image),
                style: ImageStyle { width, align },
                caption: read_text(id, caption)?,
            };
            (id, page_break, excluded, kind)
        }
    };
    let id = BlockId(id);
    Ok(doc::Block {
        id,
        starts_page,
        is_collapsed,
        is_excluded,
        kind,
    })
}

fn read_inline(
    id: u64,
    math: Option<String>,
    value: Option<String>,
    reference: Option<u64>,
) -> Result<Option<Inline>, FileError> {
    let read = |text: &str| {
        text.parse::<MathRow>().map_err(|error| {
            let problem = format!("the math in the text of block {id} is not valid ({error})");
            FileError::Damaged(problem)
        })
    };
    Ok(match (math, value, reference) {
        (None, None, None) => None,
        (None, None, Some(id)) => Some(Inline::Reference(BlockId(id))),
        (Some(math), None, None) => Some(Inline::Math(read(&math)?)),
        (None, Some(name), None) => {
            let row = read(&name)?;
            if plain_name(&row).is_none() {
                return damaged(format!("a live value in block {id} has no valid name"));
            }
            Some(Inline::Value(row))
        }
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) | (_, Some(_), Some(_)) => {
            return damaged(format!(
                "the text of block {id} has two meanings in one place"
            ));
        }
    })
}

fn read_text(id: u64, runs: Vec<Run>) -> Result<doc::Text, FileError> {
    let mut read = Vec::new();
    for run in runs {
        if run
            .link
            .as_deref()
            .is_some_and(|link| !is_link_address(link))
        {
            return damaged(format!("a link in block {id} is not allowed"));
        }
        let format = doc::Format {
            bold: run.bold,
            italic: run.italic,
            underline: run.underline,
            code: run.code,
            script: run.script.map(|script| match script {
                Script::Sub => doc::TextScript::Sub,
                Script::Super => doc::TextScript::Super,
            }),
            link: run.link,
            inline: read_inline(id, run.math, run.value, run.reference)?,
        };
        let text = run.text;
        read.push(doc::Run { text, format });
    }
    let text = doc::Text::new(read.iter().cloned());
    // Text::new repairs what breaks the rules, such as control characters. This
    // app never writes such text.
    if text.runs() != read {
        return damaged(format!("the text of block {id} is not valid"));
    }
    Ok(text)
}
