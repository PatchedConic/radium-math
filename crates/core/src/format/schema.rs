//! Version 1 of `document.json`. These structs are separate from the document
//! model, so that the model can change while the file format stays.

use serde::{Deserialize, Serialize};

use super::{FileError, damaged};
use crate::calc::UnitSystem;
use crate::doc::{self, BlockId, BlockKind, MAX_HEADING_LEVEL, MAX_LIST_DEPTH, is_link_address};
use crate::numfmt::{self, NumberFormat};

/// More than this does not open: about 5,000 pages.
const MAX_BLOCKS: usize = 100_000;

/// Beyond this, JSON numbers are not exact in every program.
const MAX_ID: u64 = 1 << 53;

/// More digits than an `f64` has.
const MAX_DIGITS: u8 = 17;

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
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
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
    /// In the text syntax of `math::text`.
    Math {
        id: u64,
        math: String,
    },
}

/// Marks that are off are left out.
#[derive(Serialize, Deserialize)]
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
}

#[derive(Serialize, Deserialize)]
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
        let settings = Settings {
            units: match units {
                UnitSystem::Si => Units::Si,
                UnitSystem::UsCustomary => Units::UsCustomary,
            },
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
        };
        Document {
            settings,
            next_id: doc.next_id(),
            blocks: doc.blocks.iter().map(|block| write_block(block)).collect(),
        }
    }
}

fn write_block(block: &doc::Block) -> Block {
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
        BlockKind::Math(row) => Block::Math {
            id,
            math: row.to_string(),
        },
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
    };
    text.runs().iter().map(run).collect()
}

impl TryFrom<Document> for doc::Document {
    type Error = FileError;

    /// Checks every rule of the document model (SEC-10).
    fn try_from(file: Document) -> Result<doc::Document, FileError> {
        let Settings {
            units,
            digits,
            notation,
        } = file.settings;
        let digits = match digits {
            Digits::Significant(count @ 1..=MAX_DIGITS) => numfmt::Digits::Significant(count),
            Digits::Decimals(count @ 0..=MAX_DIGITS) => numfmt::Digits::Decimals(count),
            Digits::Significant(_) | Digits::Decimals(_) => {
                return damaged("its number of digits is not valid");
            }
        };
        let notation = match notation {
            Notation::Auto => numfmt::Notation::Auto,
            Notation::Fixed => numfmt::Notation::Fixed,
            Notation::Scientific => numfmt::Notation::Scientific,
            Notation::Engineering => numfmt::Notation::Engineering,
        };
        let settings = doc::Settings {
            units: match units {
                Units::Si => UnitSystem::Si,
                Units::UsCustomary => UnitSystem::UsCustomary,
            },
            numbers: NumberFormat { digits, notation },
        };
        if file.blocks.len() > MAX_BLOCKS {
            return Err(FileError::TooLarge);
        }
        let blocks = file.blocks.into_iter().map(read_block);
        let blocks = blocks.collect::<Result<_, _>>()?;
        let doc = if file.next_id <= MAX_ID {
            doc::Document::from_saved(settings, blocks, file.next_id)
        } else {
            None
        };
        doc.ok_or_else(|| FileError::Damaged("it has no blocks, or their IDs are not valid".into()))
    }
}

fn read_block(block: Block) -> Result<doc::Block, FileError> {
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
        Block::Math { id, math } => match math.parse() {
            Ok(row) => (id, BlockKind::Math(row)),
            Err(error) => return damaged(format!("the math in block {id} is not valid ({error})")),
        },
    };
    let id = BlockId(id);
    Ok(doc::Block { id, kind })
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
