//! Document model (plan Section 12): plain data, and only what the user typed
//! (FIL-03).

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::calc::UnitSystem;
use crate::design::Design;
use crate::image::{ImageData, ImageStyle, add_distinct};
use crate::info::Info;
use crate::math::{MathRow, plain_name};
use crate::numfmt::NumberFormat;

/// A block's permanent number (FIL-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub settings: Settings,
    pub design: Design,
    /// Shared, like the blocks.
    pub info: Arc<Info>,
    /// Never empty, so that the caret always has a place. Blocks are shared, so
    /// a copy of the document for undo copies only pointers.
    pub blocks: Vec<Arc<Block>>,
    /// Every ID so far is below this, including those of deleted blocks.
    next_id: u64,
}

/// Defaults for the results of the whole document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// For results with no unit of their own (UNT-04).
    pub units: UnitSystem,
    pub numbers: NumberFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: BlockId,
    /// Whether there is a page break above it. The first block does not need one.
    pub starts_page: bool,
    /// Hides what is below a heading, but only in the editor (STY-05).
    pub is_collapsed: bool,
    /// Is calculated, but is not on the pages (STY-05).
    pub is_excluded: bool,
    pub kind: BlockKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Heading {
        /// 1 to `MAX_HEADING_LEVEL`.
        level: u8,
        text: Text,
    },
    Paragraph(Text),
    /// Lists are flat: each item is a block that knows how deep it is.
    ListItem {
        ordered: bool,
        /// 0 for the outermost list, up to `MAX_LIST_DEPTH`.
        depth: u8,
        text: Text,
    },
    Math {
        row: MathRow,
        style: MathStyle,
        /// A reference or remark, on one line. Empty if there is none (STY-08).
        comment: String,
    },
    Image {
        /// Shared, so that copies and undo steps cost no memory.
        image: Arc<ImageData>,
        style: ImageStyle,
        /// Empty if it has none (IMG-02).
        caption: Text,
    },
}

/// How a math block shows its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MathStyle {
    /// Instead of the format of the document (MTH-11).
    pub numbers: Option<NumberFormat>,
    /// Whether to show the expression with values in place of names (MTH-10).
    pub show_work: bool,
    /// Has no number, even if the document numbers its equations (STY-04).
    pub is_unnumbered: bool,
}

impl From<MathRow> for BlockKind {
    fn from(row: MathRow) -> BlockKind {
        let style = MathStyle::default();
        BlockKind::Math {
            row,
            style,
            comment: String::new(),
        }
    }
}

/// The most characters in the comment of an equation.
pub const MAX_COMMENT: usize = 500;

/// A document with more blocks is not saved or opened: about 5,000 pages.
pub const MAX_BLOCKS: usize = 100_000;

pub const MAX_HEADING_LEVEL: u8 = 4;
pub const MAX_LIST_DEPTH: u8 = 8;

impl BlockKind {
    /// The text that can be edited in it: for an image, its caption.
    pub fn text(&self) -> Option<&Text> {
        match self {
            BlockKind::Heading { text, .. }
            | BlockKind::Paragraph(text)
            | BlockKind::ListItem { text, .. }
            | BlockKind::Image { caption: text, .. } => Some(text),
            BlockKind::Math { .. } => None,
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut Text> {
        match self {
            BlockKind::Heading { text, .. }
            | BlockKind::Paragraph(text)
            | BlockKind::ListItem { text, .. }
            | BlockKind::Image { caption: text, .. } => Some(text),
            BlockKind::Math { .. } => None,
        }
    }

    pub fn math(&self) -> Option<&MathRow> {
        match self {
            BlockKind::Math { row, .. } => Some(row),
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Image { .. } => None,
        }
    }

    pub fn math_mut(&mut self) -> Option<&mut MathRow> {
        match self {
            BlockKind::Math { row, .. } => Some(row),
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Image { .. } => None,
        }
    }

    pub fn math_style(&self) -> Option<&MathStyle> {
        match self {
            BlockKind::Math { style, .. } => Some(style),
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Image { .. } => None,
        }
    }

    pub fn image(&self) -> Option<(&Arc<ImageData>, &ImageStyle)> {
        match self {
            BlockKind::Image { image, style, .. } => Some((image, style)),
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Math { .. } => None,
        }
    }

    /// The comment of an equation, which can be empty (STY-08).
    pub fn comment(&self) -> Option<&str> {
        match self {
            BlockKind::Math { comment, .. } => Some(comment),
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Image { .. } => None,
        }
    }

    /// The blocks that its text refers to.
    pub fn references(&self) -> impl Iterator<Item = BlockId> {
        self.text().into_iter().flat_map(Text::references)
    }

    /// True if nothing is lost without this block. An image never is empty.
    pub fn is_empty(&self) -> bool {
        match self {
            BlockKind::Heading { text, .. }
            | BlockKind::Paragraph(text)
            | BlockKind::ListItem { text, .. } => text.is_empty(),
            BlockKind::Math { row, .. } => row.0.is_empty(),
            BlockKind::Image { .. } => false,
        }
    }
}

impl Default for BlockKind {
    fn default() -> BlockKind {
        BlockKind::Paragraph(Text::default())
    }
}

impl Default for Document {
    /// One empty paragraph.
    fn default() -> Document {
        Document::new(Settings::default(), [BlockKind::default()])
    }
}

impl Document {
    pub fn new(settings: Settings, kinds: impl IntoIterator<Item = BlockKind>) -> Document {
        let mut doc = Document {
            settings,
            design: Design::default(),
            info: Arc::default(),
            blocks: Vec::new(),
            next_id: 1,
        };
        for kind in kinds {
            let block = doc.new_block(kind);
            doc.blocks.push(block);
        }
        doc.fill_if_empty();
        doc
    }

    /// Rebuilds a saved document. `None` if it breaks a rule of the model: no
    /// blocks, or an ID that is repeated or not below `next_id`. This also holds for the
    /// IDs in references, so that no later block becomes their target by accident.
    pub fn from_saved(
        settings: Settings,
        design: Design,
        info: Arc<Info>,
        blocks: Vec<Block>,
        next_id: u64,
    ) -> Option<Document> {
        let mut seen = std::collections::HashSet::new();
        let valid = blocks
            .iter()
            .all(|block| block.id.0 < next_id && seen.insert(block.id));
        let mut kinds = blocks.iter().map(|block| &block.kind);
        let valid = valid && kinds.all(|kind| kind.references().all(|id| id.0 < next_id));
        (valid && !blocks.is_empty()).then(|| Document {
            settings,
            design,
            info,
            blocks: blocks.into_iter().map(Arc::new).collect(),
            next_id,
        })
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Makes sure that no later block gets the ID of a target that is gone.
    pub fn reserve_targets(&mut self, kind: &BlockKind) {
        for id in kind.references() {
            self.next_id = self.next_id.max(id.0.saturating_add(1));
        }
    }

    /// A block with a new ID, not yet in the document.
    pub fn new_block(&mut self, kind: BlockKind) -> Arc<Block> {
        let id = BlockId(self.next_id);
        self.next_id += 1;
        Arc::new(Block {
            id,
            starts_page: false,
            is_collapsed: false,
            is_excluded: false,
            kind,
        })
    }

    /// Keeps the rule that a document has at least one block.
    pub fn fill_if_empty(&mut self) {
        if self.blocks.is_empty() {
            let block = self.new_block(BlockKind::default());
            self.blocks.push(block);
        }
    }

    pub fn index_of(&self, id: BlockId) -> Option<usize> {
        self.blocks.iter().position(|block| block.id == id)
    }

    /// Every different image, with the first block that shows it.
    pub fn images(&self) -> Vec<(BlockId, &Arc<ImageData>)> {
        let mut images = Vec::new();
        let mut blocks = Vec::new();
        for block in &self.blocks {
            if let Some((image, _)) = block.kind.image() {
                add_distinct(&mut images, image);
                if images.len() > blocks.len() {
                    blocks.push(block.id);
                }
            }
        }
        blocks.into_iter().zip(images).collect()
    }

    /// Whether a collapsed heading above hides each block. A section ends at the next
    /// heading that is not deeper.
    pub fn hidden(&self) -> Vec<bool> {
        let mut closed: Option<u8> = None;
        let hidden = self.blocks.iter().map(|block| {
            if let BlockKind::Heading { level, .. } = block.kind {
                closed = closed.filter(|closed| level > *closed);
                if closed.is_none() && block.is_collapsed {
                    closed = Some(level);
                    return false;
                }
            }
            closed.is_some()
        });
        hidden.collect()
    }

    /// The number of each numbered list item, and `None` for other blocks. A
    /// list ends at the first block that is not an item. Deeper items do not end
    /// it, but shallower ones do, and so does a bullet at the same depth. Blocks that are
    /// left out of the export do not count, so that no number is missing there.
    pub fn list_numbers(&self) -> Vec<Option<u32>> {
        let mut counts: Vec<u32> = Vec::new();
        let numbers = self.blocks.iter().map(|block| match &block.kind {
            _ if block.is_excluded => None,
            BlockKind::ListItem { ordered, depth, .. } => {
                counts.resize(usize::from(*depth) + 1, 0);
                let count = counts.last_mut()?;
                *count = if *ordered { *count + 1 } else { 0 };
                ordered.then_some(*count)
            }
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::Math { .. }
            | BlockKind::Image { .. } => {
                counts.clear();
                None
            }
        });
        numbers.collect()
    }
}

/// Math inside a line of text. In the text it is one character, `OBJECT`, so that
/// the caret, Delete and copying treat it like a letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Math that is only shown and not calculated (TXT-03).
    Math(MathRow),
    /// The value that a name has here (TXT-04). The row is always a plain name.
    Value(MathRow),
    /// The number of another block (STY-04). The block can be gone.
    Reference(BlockId),
}

/// Unicode's own character for something that is not a letter.
pub const OBJECT: char = '\u{FFFC}';

impl Inline {
    /// Math from typed text such as `sigma=F/A`. `None` if it is not valid.
    pub fn math(typed: &str) -> Option<Inline> {
        let row = typed.parse::<MathRow>().ok()?.with_greek();
        (!row.0.is_empty()).then_some(Inline::Math(row))
    }

    /// A live value from a typed name. `None` if it is not a name.
    pub fn value(typed: &str) -> Option<Inline> {
        let row = typed.parse::<MathRow>().ok()?.with_greek();
        plain_name(&row).is_some().then_some(Inline::Value(row))
    }
}

/// How a run of text looks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Format {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub code: bool,
    pub script: Option<TextScript>,
    /// The address of a link. Always one that `is_link_address` accepts.
    pub link: Option<String>,
    /// Drawn in place of every character of the run, which are all `OBJECT`.
    pub inline: Option<Inline>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextScript {
    Sub,
    Super,
}

/// Longer addresses are refused.
const MAX_ADDRESS: usize = 2000;

/// True for an address that a link may hold: http, https or mailto, and only
/// characters allowed in addresses. Nothing else ever reaches the browser
/// (SEC-09).
pub fn is_link_address(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    let rest = ["http://", "https://", "mailto:"]
        .iter()
        .find_map(|scheme| lower.strip_prefix(scheme));
    // The characters of RFC 3986, the standard for addresses.
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c);
    address.len() <= MAX_ADDRESS
        && rest.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphanumeric()))
        && address.chars().all(allowed)
}

/// Text with one format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub format: Format,
}

/// Formatted text on one line: no run is empty, neighbors differ in format, there
/// are no control characters except tabs, so no line breaks either, and `OBJECT`
/// stands exactly where there is something inline.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Text(Vec<Run>);

impl Text {
    pub fn new(runs: impl IntoIterator<Item = Run>) -> Text {
        let mut result: Vec<Run> = Vec::new();
        for mut run in runs {
            let is_inline = run.format.inline.is_some();
            run.text
                .retain(|c| (c == '\t' || !c.is_control()) && (c == OBJECT) == is_inline);
            match result.last_mut() {
                Some(last) if last.format == run.format => last.text.push_str(&run.text),
                Some(_) | None if run.text.is_empty() => {}
                Some(_) | None => result.push(run),
            }
        }
        Text(result)
    }

    pub fn with_format(text: &str, format: Format) -> Text {
        let text = text.to_owned();
        Text::new([Run { text, format }])
    }

    pub fn plain(text: &str) -> Text {
        Text::with_format(text, Format::default())
    }

    pub fn runs(&self) -> &[Run] {
        &self.0
    }

    /// In bytes, like every position in a text.
    pub fn len(&self) -> usize {
        self.0.iter().map(|run| run.text.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// True without any format.
    pub fn is_plain(&self) -> bool {
        self.0.iter().all(|run| run.format == Format::default())
    }

    /// The part of the text inside a range of bytes.
    pub fn slice(&self, range: Range<usize>) -> Text {
        let mut start = 0;
        let mut result = Vec::new();
        for run in &self.0 {
            let end = start + run.text.len();
            let from = range.start.clamp(start, end) - start;
            let to = range.end.clamp(start, end) - start;
            if from < to {
                result.push(Run {
                    text: run.text[from..to].to_owned(),
                    format: run.format.clone(),
                });
            }
            start = end;
        }
        Text(result)
    }

    /// This text with `range` replaced by `inserted`.
    pub fn replace(&self, range: Range<usize>, inserted: Text) -> Text {
        let before = self.slice(0..range.start);
        let after = self.slice(range.end..usize::MAX);
        Text::new(
            [before, inserted, after]
                .into_iter()
                .flat_map(|text| text.0),
        )
    }

    /// The names whose values stand in this text (TXT-04).
    pub fn live_names(&self) -> impl Iterator<Item = &MathRow> {
        self.0.iter().filter_map(|run| match &run.format.inline {
            Some(Inline::Value(name)) => Some(name),
            Some(Inline::Math(_) | Inline::Reference(_)) | None => None,
        })
    }

    /// The blocks that this text refers to.
    pub fn references(&self) -> impl Iterator<Item = BlockId> {
        self.0.iter().filter_map(|run| match run.format.inline {
            Some(Inline::Reference(id)) => Some(id),
            Some(Inline::Math(_) | Inline::Value(_)) | None => None,
        })
    }

    /// The format of the character that starts at or covers this byte.
    pub fn format_at(&self, byte: usize) -> Option<&Format> {
        let mut end = 0;
        let run = self.0.iter().find(|run| {
            end += run.text.len();
            byte < end
        })?;
        Some(&run.format)
    }

    /// Changes the format of every run inside `range`.
    pub fn reformat(&self, range: Range<usize>, change: impl Fn(&mut Format)) -> Text {
        let mut inside = self.slice(range.clone());
        for run in &mut inside.0 {
            change(&mut run.format);
        }
        self.replace(range, inside)
    }
}

/// The text without its format.
impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|run| f.write_str(&run.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold() -> Format {
        Format {
            bold: true,
            ..Format::default()
        }
    }

    fn mixed() -> Text {
        Text::plain("ab").replace(2..2, Text::with_format("cd", bold()))
    }

    #[test]
    fn txt_01_text_joins_equal_runs_and_drops_empty_ones() {
        let run = |text: &str, format| Run {
            text: text.into(),
            format,
        };
        let text = Text::new([
            run("a", bold()),
            run("", Format::default()),
            run("b\n\u{7}", bold()),
            run("\r", Format::default()),
        ]);
        assert_eq!(text, Text::with_format("ab", bold()));
        assert_eq!(text.len(), 2);
        assert!(Text::plain("\n").is_empty());
    }

    #[test]
    fn txt_01_replace_keeps_the_format_around_it() {
        assert_eq!(mixed().runs().len(), 2);
        let text = mixed().replace(1..3, Text::plain("x"));
        assert_eq!(text.to_string(), "axd");
        assert_eq!(text.format_at(1), Some(&Format::default()));
        assert_eq!(text.format_at(2), Some(&bold()));
        assert_eq!(text.format_at(3), None);
        assert_eq!(mixed().slice(1..3).to_string(), "bc");
        let all_bold = mixed().reformat(0..2, |format| format.bold = true);
        assert_eq!(all_bold, Text::with_format("abcd", bold()));
    }

    #[test]
    fn txt_03_inline_math_is_one_character() {
        let math = Format {
            inline: Inline::math("sigma_max=F/A"),
            ..Format::default()
        };
        let Some(Inline::Math(row)) = &math.inline else {
            panic!("no math");
        };
        assert_eq!(row.to_string(), "σ_max=F/A");
        // Letters cannot have it, and nothing else can have its character.
        assert!(Text::with_format("ab", math.clone()).is_empty());
        assert_eq!(Text::plain("a\u{FFFC}b"), Text::plain("ab"));
        let text = Text::with_format("\u{FFFC}", math);
        assert_eq!(text.len(), OBJECT.len_utf8());
        assert_eq!(text.live_names().count(), 0);
        for wrong in ["", "a b", "\\frac{1}{2}", "x)"] {
            assert_eq!(Inline::math(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn txt_04_a_live_value_is_a_plain_name() {
        for name in ["MS", "sigma_max", "x_(a,b)"] {
            assert!(matches!(Inline::value(name), Some(Inline::Value(_))));
        }
        for wrong in ["", "2", "a+b", "x^2", "a_1^2", "f(x)", "a b"] {
            assert_eq!(Inline::value(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn sec_09_only_web_and_mail_addresses_are_links() {
        for good in [
            "https://example.com/a?b=c#d",
            "HTTP://example.com",
            "mailto:a@example.com",
        ] {
            assert!(is_link_address(good), "{good}");
        }
        let long = format!("https://a/{}", "a".repeat(MAX_ADDRESS));
        for bad in [
            "",
            "example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https://-flag",
            "https://a b",
            "https://a\"b",
            "https://a\nb",
            "https://a|b",
            " https://a",
            &long,
        ] {
            assert!(!is_link_address(bad), "{bad}");
        }
    }

    #[test]
    fn txt_02_numbered_items_count_within_their_list() {
        let item = |ordered, depth| BlockKind::ListItem {
            ordered,
            depth,
            text: Text::default(),
        };
        let kinds = [
            item(true, 0),
            item(true, 1),
            item(true, 1),
            item(true, 0),
            item(true, 1),
            item(false, 1),
            item(true, 1),
            item(true, 0),
            BlockKind::default(),
            item(true, 0),
            item(false, 0),
            item(true, 0),
        ];
        let numbers = Document::new(Settings::default(), kinds).list_numbers();
        let expected = [1, 1, 2, 2, 1, 0, 1, 3, 0, 1, 0, 1];
        let expected: Vec<_> = expected.map(|n| (n > 0).then_some(n)).into();
        assert_eq!(numbers, expected);
    }

    #[test]
    fn fil_04_ids_are_unique_and_never_reused() {
        let mut doc = Document::new(Settings::default(), []);
        assert_eq!(doc.blocks.len(), 1);
        let first = doc.blocks[0].id;
        doc.blocks.clear();
        doc.fill_if_empty();
        assert_ne!(doc.blocks[0].id, first);

        let block = |id| Block {
            id: BlockId(id),
            starts_page: false,
            is_collapsed: false,
            is_excluded: false,
            kind: BlockKind::default(),
        };
        let saved = |ids: &[u64], next| {
            let blocks = ids.iter().copied().map(block).collect();
            Document::from_saved(
                Settings::default(),
                Design::default(),
                Arc::default(),
                blocks,
                next,
            )
        };
        assert_eq!(saved(&[2, 1], 3).unwrap().next_id(), 3);
        assert_eq!(saved(&[], 3), None);
        assert_eq!(saved(&[1, 1], 3), None);
        assert_eq!(saved(&[3], 3), None);
    }
}
