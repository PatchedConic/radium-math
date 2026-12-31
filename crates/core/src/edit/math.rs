//! Edits inside a math block. The rules are in `math::entry`; here they meet the
//! document and the selection.

use super::{BlockKind, Caret, Place, State};
use crate::math::{MathEdit, MathRow, Symbol, Template, defined_symbol};
use crate::units::suggest;

impl State {
    /// The expression with the caret, or `None` in a text block.
    pub(super) fn math_edit(&self) -> Option<MathEdit> {
        match (self.focus_kind(), &self.selection.focus.place) {
            (BlockKind::Math(row), Place::Math(caret)) => Some(MathEdit {
                row: row.clone(),
                caret: caret.clone(),
            }),
            _ => None,
        }
    }

    /// Changes the expression with the caret. False if there is none, or if the
    /// change does not apply.
    pub(super) fn edit_math(&mut self, change: impl FnOnce(&MathEdit) -> Option<MathEdit>) -> bool {
        let Some(MathEdit { row, caret }) = self.math_edit().and_then(|edit| change(&edit)) else {
            return false;
        };
        let block = self.selection.focus.block;
        *self.kind_mut(block) = BlockKind::Math(row);
        self.place_caret(Caret::math(block, caret));
        true
    }

    /// Inserts a structure at the caret, or in a new math block.
    pub(super) fn insert_template(&mut self, template: Template) {
        if self.math_edit().is_none() {
            self.insert_block(BlockKind::Math(MathRow::default()));
        } else if !self.selection.is_empty() {
            self.delete_selection();
        }
        self.edit_math(|edit| edit.with_template(template));
    }

    /// The letters of the unit being typed. `None` anywhere else, or with a
    /// selection.
    pub fn unit_word(&self) -> Option<String> {
        if !self.selection.is_empty() {
            return None;
        }
        self.math_edit()?.unit_word()
    }

    /// Units to offer for the letters being typed, among them those defined in the
    /// blocks above (UNT-09).
    pub fn suggested_units(&self) -> Vec<String> {
        let Some(typed) = self.unit_word() else {
            return Vec::new();
        };
        let mut defined = Vec::new();
        for block in &self.doc.blocks[..self.selection.focus.block] {
            if let Some(Symbol::Unit(symbol)) = block.kind.math().and_then(defined_symbol)
                && !defined.contains(&symbol)
            {
                defined.push(symbol);
            }
        }
        suggest(&typed, &defined)
    }
}
