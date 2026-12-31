//! Collapsed sections, and blocks that are left out of the export (STY-05).

use std::sync::Arc;

use super::{Selection, State};
use crate::doc::BlockKind;

impl State {
    /// The next block after or before one that is not hidden in a collapsed section.
    pub fn next_shown(&self, block: usize, forward: bool) -> Option<usize> {
        let hidden = self.doc.hidden();
        if forward {
            (block + 1..hidden.len()).find(|next| !hidden[*next])
        } else {
            (0..block).rev().find(|next| !hidden[*next])
        }
    }

    /// The selected blocks, with what the last of them hides.
    pub(super) fn whole_blocks(&self) -> (usize, usize) {
        let (first, last) = self.selection.blocks();
        let next = self.next_shown(last, true);
        (first, next.unwrap_or(self.doc.blocks.len()) - 1)
    }

    /// The heading of the section with the caret, which can be the block itself.
    pub fn section(&self) -> Option<usize> {
        let is_heading = |block: &usize| self.level(*block).is_some();
        (0..=self.selection.focus.block).rev().find(is_heading)
    }

    fn level(&self, block: usize) -> Option<u8> {
        match self.doc.blocks.get(block)?.kind {
            BlockKind::Heading { level, .. } => Some(level),
            BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Math { .. }
            | BlockKind::Image { .. } => None,
        }
    }

    /// Hides or shows what is below a heading, up to the next one that is not deeper.
    pub(super) fn toggle_collapsed(&mut self, heading: usize) {
        let Some(level) = self.level(heading) else {
            return;
        };
        let is_collapsed = self.doc.blocks[heading].is_collapsed;
        let is_empty = match self.doc.blocks.get(heading + 1) {
            Some(_) => self.level(heading + 1).is_some_and(|next| next <= level),
            None => true,
        };
        if is_empty && !is_collapsed {
            return;
        }
        self.set_collapsed(heading, !is_collapsed);
        // The caret does not stay in what is hidden.
        let hidden = self.doc.hidden();
        let Selection { anchor, focus } = &self.selection;
        if hidden[anchor.block] || hidden[focus.block] {
            self.place_caret(self.end_of(heading));
        }
    }

    /// Opens every section that hides an end of the selection, so that the user always
    /// sees where they are. Only headings stay collapsed.
    pub(super) fn open_folds(&mut self) {
        for block in 0..self.doc.blocks.len() {
            if self.doc.blocks[block].is_collapsed && self.level(block).is_none() {
                self.set_collapsed(block, false);
            }
        }
        for block in [self.selection.anchor.block, self.selection.focus.block] {
            // One section can hide another.
            while self.doc.hidden()[block] {
                let Some(heading) = self.next_shown(block, false) else {
                    return;
                };
                self.set_collapsed(heading, false);
            }
        }
    }

    fn set_collapsed(&mut self, block: usize, is_collapsed: bool) {
        Arc::make_mut(&mut self.doc.blocks[block]).is_collapsed = is_collapsed;
    }

    /// Whether the block with the caret is left out of the export.
    pub fn is_excluded(&self) -> bool {
        self.doc.blocks[self.selection.focus.block].is_excluded
    }

    pub(super) fn set_excluded(&mut self, is_excluded: bool) {
        let (first, last) = self.whole_blocks();
        for block in &mut self.doc.blocks[first..=last] {
            // Looks first, because `make_mut` makes a new copy of a shared block.
            if block.is_excluded != is_excluded {
                Arc::make_mut(block).is_excluded = is_excluded;
            }
        }
    }
}
