//! Version 3 of `document.json`, which also reads versions 1 and 2. These structs are
//! separate from the document model, so that the model can change while the file
//! format stays.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{FileError, assets, damaged};
use crate::calc::UnitSystem;
use crate::doc::{
    self, BlockId, BlockKind, Inline, MAX_BLOCKS, MAX_HEADING_LEVEL, MAX_LIST_DEPTH, MathStyle,
    OBJECT, is_link_address,
};
use crate::image::{self, ImageData, ImageStyle, MIN_IMAGE_WIDTH};
use crate::math::{MathRow, plain_name};
use crate::numfmt::{self, MAX_DIGITS, NumberFormat};

/// Beyond this, JSON numbers are not exact in every program.
const MAX_ID: u64 = 1 << 53;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    settings: Settings,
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
        level: u8,
        text: Vec<Run>,
    },
    Paragraph {
        id: u64,
        text: Vec<Run>,
    },
    ListItem {
        id: u64,
        ordered: bool,
        depth: u8,
        text: Vec<Run>,
    },
    /// The math is in the text syntax of `math::text`.
    Math {
        id: u64,
        math: String,
        /// Left out when the format of the document applies. Since version 2.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        numbers: Option<Numbers>,
        /// Since version 2.
        #[serde(default, skip_serializing_if = "is_off")]
        show_work: bool,
    },
    /// Since version 3.
    Image {
        id: u64,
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
            next_id: doc.next_id(),
            blocks: {
                let files = assets(doc);
                let write = |block: &Arc<doc::Block>| write_block(block, &files);
                doc.blocks.iter().map(write).collect()
            },
        }
    }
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
    match &block.kind {
        BlockKind::Heading { level, text } => Block::Heading {
            id,
            level: *level,
            text: write_text(text),
        },
        BlockKind::Paragraph(text) => Block::Paragraph {
            id,
            text: write_text(text),
        },
        BlockKind::ListItem {
            ordered,
            depth,
            text,
        } => Block::ListItem {
            id,
            ordered: *ordered,
            depth: *depth,
            text: write_text(text),
        },
        BlockKind::Math { row, style } => Block::Math {
            id,
            math: row.to_string(),
            numbers: style.numbers.map(write_numbers),
            show_work: style.show_work,
        },
        BlockKind::Image {
            image,
            style,
            caption,
        } => {
            let file = files.iter().find(|(_, other)| *other == image);
            Block::Image {
                id,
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
            Some(Inline::Value(_)) | None => None,
        },
        value: match &format.inline {
            Some(Inline::Value(name)) => Some(name.to_string()),
            Some(Inline::Math(_)) | None => None,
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
        if file.blocks.len() > MAX_BLOCKS {
            return Err(FileError::TooLarge);
        }
        let read = |block| read_block(block, images);
        let blocks = file.blocks.into_iter().map(read);
        let blocks = blocks.collect::<Result<_, _>>()?;
        let doc = if file.next_id <= MAX_ID {
            doc::Document::from_saved(settings, blocks, file.next_id)
        } else {
            None
        };
        doc.ok_or_else(|| FileError::Damaged("it has no blocks, or their IDs are not valid".into()))
    }
}

fn read_block(block: Block, images: &[(&str, Arc<ImageData>)]) -> Result<doc::Block, FileError> {
    let (id, kind) = match block {
        Block::Heading { id, level, text } => {
            if !(1..=MAX_HEADING_LEVEL).contains(&level) {
                return damaged(format!("the level of heading {id} is not valid"));
            }
            let text = read_text(id, text)?;
            (id, BlockKind::Heading { level, text })
        }
        Block::Paragraph { id, text } => (id, BlockKind::Paragraph(read_text(id, text)?)),
        Block::ListItem {
            id,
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
            (id, kind)
        }
        Block::Math {
            id,
            math,
            numbers,
            show_work,
        } => {
            let row: MathRow = math.parse().map_err(|error| {
                FileError::Damaged(format!("the math in block {id} is not valid ({error})"))
            })?;
            let numbers = numbers.map(read_numbers).transpose()?;
            let style = MathStyle { numbers, show_work };
            (id, BlockKind::Math { row, style })
        }
        Block::Image {
            id,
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
            (id, kind)
        }
    };
    let id = BlockId(id);
    Ok(doc::Block { id, kind })
}

fn read_inline(
    id: u64,
    math: Option<String>,
    value: Option<String>,
) -> Result<Option<Inline>, FileError> {
    let read = |text: &str| {
        text.parse::<MathRow>().map_err(|error| {
            let problem = format!("the math in the text of block {id} is not valid ({error})");
            FileError::Damaged(problem)
        })
    };
    Ok(match (math, value) {
        (None, None) => None,
        (Some(math), None) => Some(Inline::Math(read(&math)?)),
        (None, Some(name)) => {
            let row = read(&name)?;
            if plain_name(&row).is_none() {
                return damaged(format!("a live value in block {id} has no valid name"));
            }
            Some(Inline::Value(row))
        }
        (Some(_), Some(_)) => {
            return damaged(format!("the text of block {id} is both math and a value"));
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
            inline: read_inline(id, run.math, run.value)?,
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
