//! Edits inside a math block. The rules are in `math::entry`; here they meet the
//! document and the selection.

use super::{BlockKind, Caret, Place, State};
use crate::doc::{MAX_COMMENT, MathStyle};
use crate::info::one_line;
use crate::math::{
    MathEdit, MathNode, MathRow, Region, Symbol, Template, defined_symbol, parse_region,
    shows_result,
};
use crate::units::suggest;

impl State {
    /// The expression with the caret, or `None` in a text block.
    pub(super) fn math_edit(&self) -> Option<MathEdit> {
        match (self.focus_kind(), &self.selection.focus.place) {
            (BlockKind::Math { row, .. }, Place::Math(caret)) => Some(MathEdit {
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
        if let Some(old) = self.kind_mut(block).math_mut() {
            *old = row;
        }
        self.place_caret(Caret::math(block, caret));
        true
    }

    /// Inserts a structure at the caret, or in a new math block.
    pub(super) fn insert_template(&mut self, template: Template) {
        if self.math_edit().is_none() {
            self.insert_block(BlockKind::from(MathRow::default()));
        } else if !self.selection.is_empty() {
            self.delete_selection();
        }
        self.edit_math(|edit| edit.with_template(template));
    }

    /// The style of the block with the caret. `None` in a text block.
    pub fn math_style(&self) -> Option<&MathStyle> {
        self.focus_kind().math_style()
    }

    /// Sets the comment of the equation with the caret (STY-08).
    pub(super) fn set_comment(&mut self, new: &str) {
        let block = self.selection.focus.block;
        // Looks first, because `kind_mut` makes a new copy of a shared block.
        if self.focus_kind().comment().is_some()
            && let BlockKind::Math { comment, .. } = self.kind_mut(block)
        {
            *comment = one_line(new, MAX_COMMENT);
        }
    }

    /// Changes the style of every selected math block.
    pub(super) fn restyle_math(&mut self, change: impl Fn(&mut MathRow, &mut MathStyle)) {
        let (first, last) = self.selection.blocks();
        for block in first..=last {
            // Looks first, because `kind_mut` makes a new copy of a shared block.
            if self.doc.blocks[block].kind.math_style().is_some()
                && let BlockKind::Math { row, style, .. } = self.kind_mut(block)
            {
                change(row, style);
            }
        }
    }

    /// Work leads to a result, so a definition that does not show its value yet gets
    /// an = at its end.
    pub(super) fn set_show_work(&mut self, show: bool) {
        self.restyle_math(|row, style| {
            style.show_work = show;
            let defines_value =
                matches!(parse_region(row).region, Ok(Region::Definition { params, .. }) if params.is_empty());
            if show && defines_value && !shows_result(row) {
                row.0.push(MathNode::Char('='));
            }
        });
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
