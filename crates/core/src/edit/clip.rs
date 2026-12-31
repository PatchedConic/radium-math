//! Copy and paste (EDT-04). What is copied is a list of blocks; `markdown` turns
//! it into text for the clipboard, and back.

use std::sync::Arc;

use super::{BlockKind, Caret, Covered, MathEdit, Place, State, Text};
use crate::doc::MAX_BLOCKS;
use crate::image::{MAX_IMAGE_BYTES, MAX_IMAGES, add_distinct};
use crate::markdown;
use crate::math::MathRow;
use crate::numbering::{self, References};

/// More text than this is not pasted: about 1,000 pages.
pub const MAX_PASTE: usize = 4 * 1024 * 1024;

/// Copied blocks, and the same as text for other programs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub blocks: Vec<BlockKind>,
    pub text: String,
}

impl Clip {
    /// True if it only means the same in the document it comes from.
    pub fn has_references(&self) -> bool {
        self.blocks
            .iter()
            .any(|kind| kind.references().next().is_some())
    }
}

impl State {
    /// True if `copied` gives something.
    pub fn can_copy(&self) -> bool {
        !self.selection.is_empty() || self.focus_kind().image().is_some()
    }

    /// The selected content, or the image at the caret. `None` if there is neither.
    pub fn copied(&self) -> Option<Clip> {
        let (first, last) = self.selection.blocks();
        let mut blocks = Vec::new();
        if self.selection.is_empty() && self.focus_kind().image().is_some() {
            blocks.push(self.focus_kind().clone());
        }
        for block in first..=last {
            let kind = &self.doc.blocks[block].kind;
            match (self.selection.within(block), kind) {
                (Covered::Whole, _) => blocks.push(kind.clone()),
                (Covered::Math(path, nodes), BlockKind::Math { row, .. }) => {
                    let nodes = row.at(&path).and_then(|row| row.0.get(nodes));
                    blocks.push(BlockKind::from(MathRow(nodes.unwrap_or_default().to_vec())));
                }
                // The image stands before its caption. A part of the caption alone is
                // only text.
                (
                    Covered::Text(range),
                    BlockKind::Image {
                        image,
                        style,
                        caption,
                    },
                ) if first < last && range.start == 0 => {
                    blocks.push(BlockKind::Image {
                        image: image.clone(),
                        style: *style,
                        caption: caption.slice(range),
                    });
                }
                (Covered::Text(range), BlockKind::Image { caption, .. }) => {
                    blocks.push(BlockKind::Paragraph(caption.slice(range)));
                }
                (Covered::Text(range), _) => {
                    let text = kind.text()?;
                    // Only a block that is copied whole stays a heading or an item.
                    blocks.push(if range.start == 0 && range.end >= text.len() {
                        kind.clone()
                    } else {
                        BlockKind::Paragraph(text.slice(range))
                    });
                }
                (Covered::Nothing | Covered::Math(..), _) => {}
            }
        }
        let numbers = numbering::numbers(&self.doc);
        let mut references: References = numbers.into_iter().flat_map(|n| n.references).collect();
        references.sort();
        references.dedup();
        let mut words = blocks.clone();
        for text in words.iter_mut().filter_map(BlockKind::text_mut) {
            if text.references().next().is_some() {
                *text = numbering::spelled_out(text, &references);
            }
        }
        // Within one block, other programs get exactly the selected characters.
        let text = match words.as_slice() {
            [] => return None,
            [BlockKind::Paragraph(text)] if text.is_plain() => text.to_string(),
            [BlockKind::Math { row, .. }] if first == last => row.to_string(),
            blocks => markdown::write(blocks),
        };
        Some(Clip { blocks, text })
    }

    /// Reads text from another program for pasting at the caret.
    pub fn read_clip(&self, text: &str) -> Result<Vec<BlockKind>, String> {
        if text.len() > MAX_PASTE {
            let limit = MAX_PASTE / (1024 * 1024);
            return Err(format!(
                "The text is too long to paste: the limit is {limit} MB."
            ));
        }
        let mut blocks = markdown::read(text);
        // In math, a single line must be math.
        if self.math_edit().is_some()
            && let [BlockKind::Paragraph(_)] | [] = blocks.as_slice()
        {
            let row: MathRow = text
                .trim()
                .parse()
                .map_err(|error| format!("This text cannot be pasted into math. {error}"))?;
            blocks = vec![BlockKind::from(row)];
        }
        Ok(blocks)
    }

    /// Refuses blocks that would make the document too large to save.
    pub fn check_paste(&self, blocks: &[BlockKind]) -> Result<(), String> {
        if self.doc.blocks.len() + blocks.len() > MAX_BLOCKS {
            return Err(format!(
                "This is too much to paste: a document can have at most {MAX_BLOCKS} blocks."
            ));
        }
        let mut images: Vec<_> = self.doc.images().into_iter().map(|(_, i)| i).collect();
        for (image, _) in blocks.iter().filter_map(BlockKind::image) {
            add_distinct(&mut images, image);
        }
        let bytes: usize = images.iter().map(|image| image.bytes().len()).sum();
        if images.len() > MAX_IMAGES || bytes > MAX_IMAGE_BYTES {
            let limit = MAX_IMAGE_BYTES / (1024 * 1024);
            return Err(format!(
                "This does not fit: a document can have at most {MAX_IMAGES} images of \
                 {limit} MB together."
            ));
        }
        Ok(())
    }

    /// Replaces the selection by blocks. The first and last join the text around
    /// the caret.
    pub(super) fn paste(&mut self, kinds: Vec<BlockKind>) {
        if kinds.is_empty() {
            return;
        }
        // An undone step can have taken a target away.
        for kind in &kinds {
            self.doc.reserve_targets(kind);
        }
        if !self.selection.is_empty() {
            self.delete_selection();
        }
        let block = self.selection.focus.block;
        if let (Some(_), [BlockKind::Math { row, .. }]) = (self.math_edit(), kinds.as_slice()) {
            self.edit_math(|edit| edit.with_nodes(row));
            return;
        }
        let kind = self.doc.blocks[block].kind.clone();
        if let (Some(_), [BlockKind::Paragraph(text)]) = (kind.image(), kinds.as_slice()) {
            return self.insert_text(text.clone());
        }
        // The text before and after the caret. Math is not split.
        let (head, tail) = match (&kind, &self.selection.focus.place) {
            (BlockKind::Math { .. }, _) => (kind.clone(), None),
            (_, Place::Text(at)) => {
                let mut head = kind.clone();
                let text = kind.text().cloned().unwrap_or_default();
                if let Some(head) = head.text_mut() {
                    *head = text.slice(0..at.byte);
                }
                (head, Some(text.slice(at.byte..usize::MAX)))
            }
            (_, Place::Math(_)) => return,
        };
        let mut new: Vec<BlockKind> = Vec::new();
        if !head.is_empty() {
            new.push(head);
        } else if let ([BlockKind::Paragraph(_), ..], Some(_)) = (kinds.as_slice(), &tail) {
            // Plain text takes the kind of the block it is pasted into.
            new.push(head);
        }
        for (index, kind) in kinds.into_iter().enumerate() {
            let joined = index == 0 && join(&mut new, &kind);
            if !joined {
                new.push(kind);
            }
        }
        // The caret goes after what was pasted.
        let last = block + new.len() - 1;
        let end = match new.last() {
            Some(BlockKind::Math { row, .. }) => Caret::math(last, row.end()),
            Some(kind) => Caret::text(last, kind.text().map_or(0, Text::len)),
            None => return,
        };
        if let Some(tail) = tail.filter(|tail| !tail.is_empty()) {
            let tail = BlockKind::Paragraph(tail);
            if !join(&mut new, &tail) {
                new.push(tail);
            }
        }
        // The first block keeps its ID.
        let mut new = new.into_iter();
        if let Some(first) = new.next() {
            *self.kind_mut(block) = first;
        }
        let is_excluded = self.doc.blocks[block].is_excluded;
        let add = |kind| {
            let mut added = self.doc.new_block(kind);
            // Half of a text is not left out alone.
            Arc::make_mut(&mut added).is_excluded = is_excluded;
            added
        };
        let rest: Vec<_> = new.map(add).collect();
        self.doc.blocks.splice(block + 1..block + 1, rest);
        let caret = self.valid(end);
        self.place_caret(caret);
    }
}

/// Adds the text of `next` to the last block. False if either has no text, or is an
/// image, whose caption stays with it.
fn join(blocks: &mut [BlockKind], next: &BlockKind) -> bool {
    let is_image = |kind: &BlockKind| kind.image().is_some();
    if blocks.last().is_some_and(is_image) || is_image(next) {
        return false;
    }
    let last = blocks.last_mut().and_then(BlockKind::text_mut);
    let (Some(last), Some(next)) = (last, next.text()) else {
        return false;
    };
    *last = last.replace(last.len()..last.len(), next.clone());
    true
}

impl MathEdit {
    /// Inserts nodes at the caret. `None` beyond the size limits.
    fn with_nodes(&self, nodes: &MathRow) -> Option<MathEdit> {
        let mut edit = self.clone();
        let at = edit.caret.index;
        let row = edit.row.at_mut(&edit.caret.path)?;
        row.0.splice(at..at, nodes.0.iter().cloned());
        edit.caret.index += nodes.0.len();
        edit.row.check_limits().is_ok().then_some(edit)
    }
}
