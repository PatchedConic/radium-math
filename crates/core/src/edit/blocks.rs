//! Edits that join, split, insert, delete and move blocks (EDT-02).

use std::sync::Arc;

use super::{Caret, Covered, Place, State, text};
use crate::doc::{BlockKind, Text};
use crate::image::ImageStyle;
use crate::math::{MathCaret, MathEdit, MathRow};

/// The text of a block, if it can join the text of a neighbor. A caption stays with
/// its image.
fn flowing(kind: &BlockKind) -> Option<&Text> {
    kind.text().filter(|_| kind.image().is_none())
}

impl State {
    pub(super) fn delete_selection(&mut self) {
        let (first, last) = self.selection.blocks();
        // The break above the first block is outside the selection. Those between are
        // inside it.
        let starts_page = self.doc.blocks[first].starts_page;
        self.set_page_break(last, false);
        self.delete_selected(first, last);
        self.set_page_break(first, starts_page);
    }

    fn delete_selected(&mut self, first: usize, last: usize) {
        if first == last {
            match self.selection.within(first) {
                Covered::Text(range) => {
                    let start = range.start;
                    self.edit_text(first, |text| text.replace(range, Text::default()));
                    let caret = self.valid(Caret::text(first, start));
                    self.place_caret(caret);
                }
                Covered::Math(path, nodes) => {
                    let index = nodes.start;
                    let row = self.kind_mut(first).math_mut();
                    if let Some(row) = row.and_then(|row| row.at_mut(&path)) {
                        row.0.drain(nodes);
                    }
                    self.place_caret(Caret::math(first, MathCaret { path, index }));
                }
                Covered::Whole | Covered::Nothing => {}
            }
            return;
        }
        // What is left of the first and last block. Nothing is left of math, nor of
        // an image selected from the start of its caption.
        let is_image = |block: usize| self.doc.blocks[block].kind.image().is_some();
        let left = |block: usize| {
            let kind = &self.doc.blocks[block].kind;
            let text = kind.text()?;
            if block == first
                && is_image(first)
                && matches!(self.selection.within(first), Covered::Text(range) if range.start == 0)
            {
                return None;
            }
            match self.selection.within(block) {
                Covered::Text(range) => Some(text.replace(range, Text::default())),
                Covered::Nothing | Covered::Math(..) | Covered::Whole => None,
            }
        };
        match (left(first), left(last)) {
            // The rest of a text does not become a caption.
            (Some(head), Some(tail)) if is_image(first) && !tail.is_empty() => {
                let caret = Caret::text(first, head.len());
                self.edit_text(first, |_| head);
                self.keep_tail(last, tail);
                self.doc.blocks.drain(first + 1..last);
                self.place_caret(caret);
            }
            (Some(head), tail) => {
                let caret = Caret::text(first, head.len());
                let joined = head.replace(head.len()..head.len(), tail.unwrap_or_default());
                self.edit_text(first, |_| joined);
                self.doc.blocks.drain(first + 1..=last);
                let caret = self.valid(caret);
                self.place_caret(caret);
            }
            (None, Some(tail)) => {
                self.keep_tail(last, tail);
                self.doc.blocks.drain(first..last);
                self.place_caret(Caret::text(first, 0));
            }
            (None, None) => {
                let empty = self.doc.new_block(BlockKind::default());
                self.doc.blocks.splice(first..=last, [empty]);
                self.place_caret(Caret::text(first, 0));
            }
        }
    }

    /// Leaves only this text of a block. An image above it is gone.
    fn keep_tail(&mut self, block: usize, tail: Text) {
        if self.doc.blocks[block].kind.image().is_some() {
            *self.kind_mut(block) = BlockKind::Paragraph(tail);
        } else {
            self.edit_text(block, |_| tail);
        }
    }

    /// Deletes the character or word beside the caret, or joins two blocks.
    pub(super) fn delete_next(&mut self, forward: bool, word: bool) {
        let block = self.selection.focus.block;
        if !forward && self.is_at_page_break() {
            return self.set_page_break(block, false);
        }
        match &self.selection.focus.place {
            Place::Text(at) => {
                let byte = at.byte;
                let text = self.doc.blocks[block].kind.text();
                let text = text.map(Text::to_string).unwrap_or_default();
                match text::step(&text, byte, forward, word) {
                    Some(to) => {
                        let range = byte.min(to)..byte.max(to);
                        let start = range.start;
                        self.edit_text(block, |text| text.replace(range, Text::default()));
                        // What is left can join into one character.
                        let caret = self.valid(Caret::text(block, start));
                        self.place_caret(caret);
                    }
                    None if !forward && self.make_plainer(block) => {}
                    None if forward => self.join(block, block + 1, forward),
                    None if block > 0 => self.join(block - 1, block, forward),
                    None => {}
                }
            }
            Place::Math(_) => {
                let delete = |edit: &MathEdit| {
                    if forward {
                        edit.deleted_after(word)
                    } else {
                        edit.deleted_before(word)
                    }
                };
                if !self.edit_math(delete) {
                    self.leave_math(block, forward);
                }
            }
        }
    }

    /// Backspace at the start of a heading or list item first makes it a
    /// paragraph, and so does an image without a caption. False if there is nothing
    /// to change.
    fn make_plainer(&mut self, block: usize) -> bool {
        let kind = self.kind_mut(block);
        match kind {
            BlockKind::Heading { text, .. } | BlockKind::ListItem { text, .. } => {
                *kind = BlockKind::Paragraph(std::mem::take(text));
                true
            }
            BlockKind::Image { caption, .. } if caption.is_empty() => {
                *kind = BlockKind::default();
                true
            }
            BlockKind::Paragraph(_) | BlockKind::Math { .. } | BlockKind::Image { .. } => false,
        }
    }

    /// Backspace or Delete at the edge of a math block. An empty one is replaced
    /// by a paragraph. Otherwise only the caret moves on.
    fn leave_math(&mut self, block: usize, forward: bool) {
        if self.doc.blocks[block].kind.is_empty() {
            *self.kind_mut(block) = BlockKind::default();
            self.place_caret(Caret::text(block, 0));
        } else if let Some(caret) = self.next_caret(forward, false) {
            self.place_caret(caret);
        }
    }

    /// Joins two neighboring blocks. Text joins text. Beside math or an image, an
    /// empty text block is removed, and otherwise only the caret crosses over.
    fn join(&mut self, upper: usize, lower: usize, forward: bool) {
        if lower >= self.doc.blocks.len() {
            return;
        }
        // Delete first shows what it would join.
        if self.doc.blocks[upper].is_collapsed && self.doc.hidden()[lower] {
            return self.toggle_collapsed(upper);
        }
        // The page break between them goes first.
        if self.doc.blocks[lower].starts_page {
            return self.set_page_break(lower, false);
        }
        let starts_page = self.doc.blocks[upper].starts_page;
        let text = |block: usize| flowing(&self.doc.blocks[block].kind).cloned();
        match (text(upper), text(lower)) {
            (Some(text), Some(_)) if text.is_empty() => {
                self.doc.blocks.remove(upper);
                self.set_page_break(upper, starts_page);
                self.place_caret(Caret::text(upper, 0));
            }
            (Some(text), Some(added)) => {
                let end = text.len();
                self.edit_text(upper, |text| text.replace(end..end, added));
                self.doc.blocks.remove(lower);
                let caret = self.valid(Caret::text(upper, end));
                self.place_caret(caret);
            }
            (upper_text, lower_text) => {
                let is_empty = |text: Option<Text>| text.is_some_and(|text| text.is_empty());
                let (math, text) = if forward {
                    (lower, upper)
                } else {
                    (upper, lower)
                };
                let text_is_empty = is_empty(if forward { upper_text } else { lower_text });
                if text_is_empty {
                    self.doc.blocks.remove(text);
                    if text == upper {
                        self.set_page_break(upper, starts_page);
                    }
                }
                let math = if text_is_empty && text < math {
                    math - 1
                } else {
                    math
                };
                let caret = if forward {
                    self.start_of(math)
                } else {
                    self.end_of(math)
                };
                self.place_caret(caret);
            }
        }
    }

    pub(super) fn enter(&mut self) {
        if !self.selection.is_empty() {
            self.delete_selection();
        }
        self.edit_math(MathEdit::name_ended);
        let block = self.selection.focus.block;
        let kind = self.doc.blocks[block].kind.clone();
        let at_start = self.selection.focus == self.start_of(block);
        let new = match (&kind, &self.selection.focus.place) {
            // A second Enter ends a list level by level.
            (BlockKind::ListItem { depth: 1.., .. }, _) if kind.is_empty() => {
                return self.indent(false);
            }
            // It also ends a series of equations.
            (BlockKind::ListItem { .. } | BlockKind::Math { .. }, _) if kind.is_empty() => {
                *self.kind_mut(block) = BlockKind::default();
                return self.place_caret(Caret::text(block, 0));
            }
            // At the very start, it makes room above.
            (BlockKind::Heading { .. } | BlockKind::Math { .. }, _)
                if at_start && !kind.is_empty() =>
            {
                self.insert_above(block);
                self.selection.focus.block += 1;
                return self.place_caret(self.selection.focus.clone());
            }
            (BlockKind::Image { caption, .. }, _) if at_start && !caption.is_empty() => {
                self.insert_above(block);
                return self.place_caret(self.start_of(block + 1));
            }
            (BlockKind::Math { .. }, _) => BlockKind::from(MathRow::default()),
            (_, Place::Text(at)) => {
                let byte = at.byte;
                let tail = kind.text().map(|text| text.slice(byte..usize::MAX));
                let tail = tail.unwrap_or_default();
                self.edit_text(block, |text| text.slice(0..byte));
                match kind {
                    BlockKind::ListItem { ordered, depth, .. } => BlockKind::ListItem {
                        ordered,
                        depth,
                        text: tail,
                    },
                    BlockKind::Heading { .. }
                    | BlockKind::Paragraph(_)
                    | BlockKind::Math { .. }
                    | BlockKind::Image { .. } => BlockKind::Paragraph(tail),
                }
            }
            (_, Place::Math(_)) => return,
        };
        let mut new = self.doc.new_block(new);
        // Half of a text is not left out alone.
        Arc::make_mut(&mut new).is_excluded = self.doc.blocks[block].is_excluded;
        self.doc.blocks.insert(block + 1, new);
        self.place_caret(self.start_of(block + 1));
    }

    /// Inserts an empty paragraph above a block, on the same page.
    fn insert_above(&mut self, block: usize) {
        let above = self.doc.new_block(BlockKind::default());
        let starts_page = self.doc.blocks[block].starts_page;
        self.set_page_break(block, false);
        self.doc.blocks.insert(block, above);
        self.set_page_break(block, starts_page);
    }

    /// In the middle of a text, a break also splits it.
    pub(super) fn toggle_page_break(&mut self) {
        if !self.selection.is_empty() {
            self.delete_selection();
        }
        let block = self.selection.focus.block;
        let at_start = self.selection.focus == self.start_of(block);
        if block == 0 || !at_start {
            self.enter();
        }
        let below = self.selection.focus.block;
        if below > 0 {
            let has_break = self.doc.blocks[below].starts_page;
            self.set_page_break(below, !has_break);
        }
    }

    pub(super) fn insert_block(&mut self, kind: BlockKind) {
        let block = self.selection.focus.block;
        let is_empty_paragraph = matches!(
            self.focus_kind(), BlockKind::Paragraph(text) if text.is_empty()
        );
        let at = if is_empty_paragraph {
            *self.kind_mut(block) = kind;
            block
        } else {
            let new = self.doc.new_block(kind);
            self.doc.blocks.insert(block + 1, new);
            block + 1
        };
        self.place_caret(self.end_of(at));
    }

    pub(super) fn restyle_images(&mut self, new: ImageStyle) {
        let (first, last) = self.selection.blocks();
        for block in first..=last {
            // Looks first, because `kind_mut` makes a new copy of a shared block.
            if self.doc.blocks[block].kind.image().is_some()
                && let BlockKind::Image { style, .. } = self.kind_mut(block)
            {
                *style = ImageStyle::new(new.width, new.align);
            }
        }
    }

    pub(super) fn delete_blocks(&mut self) {
        let (first, last) = self.whole_blocks();
        self.doc.blocks.drain(first..=last);
        self.doc.fill_if_empty();
        let caret = if first < self.doc.blocks.len() {
            self.start_of(first)
        } else {
            let shown = self.next_shown(first, false);
            self.end_of(shown.unwrap_or(first - 1))
        };
        self.place_caret(caret);
    }

    pub(super) fn move_blocks(&mut self, down: bool) {
        let (first, last) = self.whole_blocks();
        if down {
            // Before the block after the next one.
            self.move_blocks_to(last + 2);
        } else if let Some(above) = self.next_shown(first, false) {
            self.move_blocks_to(above);
        }
    }

    pub(super) fn move_blocks_to(&mut self, to: usize) {
        let (first, last) = self.whole_blocks();
        // Not between a collapsed heading and what it hides.
        let hidden = self.doc.hidden();
        let shown = (to..hidden.len()).find(|to| !hidden[*to]);
        let to = shown.unwrap_or(hidden.len());
        if (first..=last + 1).contains(&to) {
            return;
        }
        let id = |caret: &Caret| self.doc.blocks[caret.block].id;
        let ids = [id(&self.selection.anchor), id(&self.selection.focus)];
        let moved: Vec<_> = self.doc.blocks.drain(first..=last).collect();
        let to = if to > last { to - moved.len() } else { to };
        self.doc.blocks.splice(to..to, moved);
        let [anchor, focus] = self.find_blocks(ids);
        self.selection.anchor.block = anchor;
        self.selection.focus.block = focus;
    }
}
