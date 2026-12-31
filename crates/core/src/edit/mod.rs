//! Editing (plan Section 13.2). [`apply`] takes a state and an action and returns
//! the new state. It knows nothing about the window or line breaks: moves that
//! depend on line breaks, such as Up and End, are worked out from the layout and
//! arrive as [`Action::Select`].

mod blocks;
mod clip;
mod folds;
mod format;
mod history;
mod math;
mod shortcut;
mod text;

use std::ops::Range;
use std::sync::Arc;

pub use clip::{Clip, MAX_PASTE};
pub use format::{Mark, TextKind};
pub use history::History;
pub use text::boundaries;

use crate::calc::UnitSystem;
use crate::design::{Design, Numbering, PageSetup, Theme};
use crate::doc::{BlockId, BlockKind, Document, Format, Inline, Text};
use crate::image::ImageStyle;
use crate::info::Info;
use crate::math::caret::between;
use crate::math::{MathCaret, MathEdit, Step, Template};
use crate::numfmt::NumberFormat;

/// Where a line wraps, one text position has two places on screen: the end of
/// one line and the start of the next. The side says which one is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    LineEnd,
    LineStart,
}

/// A position between two characters of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextCaret {
    /// Byte offset into the text of the block.
    pub byte: usize,
    /// Matters only where a line wraps. Elsewhere it is `LineStart`.
    pub side: Side,
}

impl TextCaret {
    pub fn at(byte: usize) -> TextCaret {
        TextCaret {
            byte,
            side: Side::LineStart,
        }
    }
}

/// A place inside a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Text(TextCaret),
    Math(MathCaret),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caret {
    /// The block's position in the document.
    pub block: usize,
    pub place: Place,
}

impl Caret {
    pub fn text(block: usize, byte: usize) -> Caret {
        Caret {
            block,
            place: Place::Text(TextCaret::at(byte)),
        }
    }

    pub fn math(block: usize, caret: MathCaret) -> Caret {
        Caret {
            block,
            place: Place::Math(caret),
        }
    }
}

/// What lies between two carets. Empty when they are at the same position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// Where the selection began. It stays put while the selection grows.
    pub anchor: Caret,
    /// The end that moves, where the caret is drawn.
    pub focus: Caret,
}

impl Selection {
    pub fn caret(at: Caret) -> Selection {
        Selection {
            anchor: at.clone(),
            focus: at,
        }
    }

    /// The blocks it touches, first to last.
    pub fn blocks(&self) -> (usize, usize) {
        let (a, b) = (self.anchor.block, self.focus.block);
        (a.min(b), a.max(b))
    }

    pub fn is_empty(&self) -> bool {
        self.anchor.block == self.focus.block
            && match (&self.anchor.place, &self.focus.place) {
                (Place::Text(a), Place::Text(b)) => a.byte == b.byte,
                (a, b) => a == b,
            }
    }

    /// The part of one block that is selected.
    pub fn within(&self, block: usize) -> Covered {
        let (first, last) = self.blocks();
        if self.is_empty() || !(first..=last).contains(&block) {
            return Covered::Nothing;
        }
        if first == last {
            return match (&self.anchor.place, &self.focus.place) {
                (Place::Text(a), Place::Text(b)) => {
                    Covered::Text(a.byte.min(b.byte)..a.byte.max(b.byte))
                }
                (Place::Math(a), Place::Math(b)) => {
                    let (path, nodes) = between(a, b);
                    Covered::Math(path, nodes)
                }
                (Place::Text(_), Place::Math(_)) | (Place::Math(_), Place::Text(_)) => {
                    Covered::Nothing
                }
            };
        }
        // Of several blocks, a math block is always covered whole.
        let upper = if self.anchor.block == first {
            &self.anchor
        } else {
            &self.focus
        };
        let lower = if self.anchor.block == first {
            &self.focus
        } else {
            &self.anchor
        };
        match (&upper.place, &lower.place) {
            (Place::Text(from), _) if block == first => Covered::Text(from.byte..usize::MAX),
            (_, Place::Text(to)) if block == last => Covered::Text(0..to.byte),
            _ => Covered::Whole,
        }
    }
}

/// The selected part of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Covered {
    Nothing,
    /// Bytes of its text. The end can lie beyond the text.
    Text(Range<usize>),
    /// Nodes of the math row that the path leads to.
    Math(Vec<Step>, Range<usize>),
    Whole,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub doc: Document,
    pub selection: Selection,
    /// The format for the next typed text, if a mark was switched with nothing
    /// selected. Any other action forgets it.
    typing: Option<Format>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Typed text, which replaces the selection.
    Type(String),
    /// Puts blocks in place of the selection.
    Paste(Vec<BlockKind>),
    /// The Enter key: ends the block and starts the next.
    Enter,
    /// Backspace, or the Delete key if `forward`.
    Delete {
        forward: bool,
        word: bool,
    },
    /// The Left and Right keys. `extend` is true while Shift is held.
    Move {
        forward: bool,
        word: bool,
        extend: bool,
    },
    /// To the start or end of the document.
    MoveToEnd {
        forward: bool,
        extend: bool,
    },
    /// Sets the selection, from a click or a move that depends on line breaks.
    Select(Selection),
    SelectAll,
    /// Selects the word at the caret, or in math everything in its row.
    SelectWord,
    /// Selects the content of the block with the caret.
    SelectBlock,
    ToggleMark(Mark),
    /// Links the selection to an address, or removes the link.
    SetLink(Option<String>),
    /// Changes the inline math, live value or reference at the caret, or inserts this
    /// one (TXT-03, TXT-04, STY-04).
    SetInline(Inline),
    /// Sets the units for results that have none of their own (UNT-04).
    SetUnits(UnitSystem),
    /// Sets the number format for results that have none of their own (MTH-11).
    SetNumbers(NumberFormat),
    /// Sets the paper and margins (STY-01).
    SetPage(PageSetup),
    /// Restyles the whole document (STY-02).
    SetTheme(Theme),
    /// Sets what is numbered (STY-04, IMG-02).
    SetNumbering(Numbering),
    /// Gives the selected math blocks a number, or takes it away (STY-04).
    SetNumbered(bool),
    /// Sets the comment of the equation with the caret. Empty removes it (STY-08).
    SetComment(String),
    /// Sets the title and other metadata, headers and footers (STY-03).
    SetInfo(Box<Info>),
    /// Sets the number format for the selected math blocks. `None` goes back to the document's.
    SetBlockNumbers(Option<NumberFormat>),
    /// Shows or hides the work of the selected math blocks (MTH-10).
    SetShowWork(bool),
    /// Sets the size and place of the selected images (IMG-03).
    SetImageStyle(ImageStyle),
    /// Changes the kind of the selected blocks, or back to paragraphs.
    SetTextKind(TextKind),
    /// Moves list items one level in or out.
    Indent {
        deeper: bool,
    },
    /// Inserts a structure into math, or into a new math block.
    InsertTemplate(Template),
    /// Replaces the letters of the unit being typed by a suggested one.
    CompleteUnit(String),
    /// The Tab key in a paragraph or heading: types a tab, or removes the one before
    /// the caret. Changes nothing if several blocks are selected.
    Tab {
        forward: bool,
    },
    /// The Tab key in math: to the next or previous empty part, or out of the
    /// structure around the caret.
    NextSlot {
        forward: bool,
    },
    /// Puts a new block after the current one, or in place of an empty paragraph.
    InsertBlock(BlockKind),
    /// Starts a new page at the caret, or takes the page break there away (STY-07).
    TogglePageBreak,
    /// Hides or shows the section below this heading (STY-05).
    ToggleCollapsed(usize),
    /// Leaves the selected blocks out of the export, or not (STY-05).
    SetExcluded(bool),
    /// Deletes every block that the selection touches.
    DeleteBlocks,
    /// Moves those blocks past the next or previous one.
    MoveBlocks {
        down: bool,
    },
    /// Moves them to lie before the block now at `to`, or to the end.
    MoveBlocksTo {
        to: usize,
    },
}

/// Carries out one action. An action that does not apply changes nothing.
pub fn apply(state: &State, action: Action) -> State {
    let mut state = state.clone();
    if !matches!(action, Action::Type(_) | Action::ToggleMark(_)) {
        state.typing = None;
    }
    match action {
        Action::Type(text) => state.type_text(&text),
        Action::Paste(kinds) => state.paste(kinds),
        Action::Enter => state.enter(),
        Action::Delete { forward, word } => {
            if state.selection.is_empty() {
                state.delete_next(forward, word);
            } else {
                state.delete_selection();
            }
        }
        Action::Move {
            forward,
            word,
            extend,
        } => state.move_caret(forward, word, extend),
        Action::MoveToEnd { forward, extend } => {
            let target = if forward {
                state.end_of(state.doc.blocks.len() - 1)
            } else {
                state.start_of(0)
            };
            state.go_to(target, extend);
        }
        Action::Select(selection) => {
            state.selection = Selection {
                anchor: state.valid(selection.anchor),
                focus: state.valid(selection.focus),
            };
        }
        Action::SelectAll => {
            state.selection = Selection {
                anchor: state.start_of(0),
                focus: state.end_of(state.doc.blocks.len() - 1),
            };
        }
        Action::SelectWord => state.select_word(),
        Action::SelectBlock => {
            let block = state.selection.focus.block;
            state.selection = Selection {
                anchor: state.start_of(block),
                focus: state.end_of(block),
            };
        }
        Action::ToggleMark(mark) => state.toggle_mark(mark),
        Action::SetLink(address) => state.set_link(address),
        Action::SetInline(inline) => state.set_inline(inline),
        Action::SetUnits(units) => state.doc.settings.units = units,
        Action::SetNumbers(numbers) => state.doc.settings.numbers = numbers,
        Action::SetPage(page) => {
            state.doc.design = Design {
                page,
                ..state.doc.design
            }
            .clamped();
        }
        Action::SetTheme(theme) => {
            state.doc.design = Design {
                theme,
                ..state.doc.design
            }
            .clamped();
        }
        Action::SetNumbering(numbering) => {
            state.doc.design = Design {
                numbering,
                ..state.doc.design
            }
            .clamped();
        }
        Action::SetNumbered(on) => state.restyle_math(|_, style| style.is_unnumbered = !on),
        Action::SetComment(comment) => state.set_comment(&comment),
        Action::SetInfo(info) => state.doc.info = Arc::new((*info).cleaned()),
        Action::SetBlockNumbers(numbers) => state.restyle_math(|_, style| style.numbers = numbers),
        Action::SetShowWork(show) => state.set_show_work(show),
        Action::SetImageStyle(style) => state.restyle_images(style),
        Action::SetTextKind(kind) => state.set_text_kind(kind),
        Action::Indent { deeper } => state.indent(deeper),
        Action::InsertBlock(kind) => state.insert_block(kind),
        Action::InsertTemplate(template) => state.insert_template(template),
        Action::CompleteUnit(symbol) => {
            state.edit_math(|edit| edit.with_unit_word(&symbol));
        }
        Action::Tab { forward } => state.tab(forward),
        Action::NextSlot { forward } => {
            state.edit_math(|edit| edit.next_slot(forward));
        }
        Action::TogglePageBreak => state.toggle_page_break(),
        Action::ToggleCollapsed(heading) => state.toggle_collapsed(heading),
        Action::SetExcluded(is_excluded) => state.set_excluded(is_excluded),
        Action::DeleteBlocks => state.delete_blocks(),
        Action::MoveBlocks { down } => state.move_blocks(down),
        Action::MoveBlocksTo { to } => state.move_blocks_to(to),
    }
    state.open_folds();
    state
}

/// The state as it should look while an input method is composing `preedit`, and
/// the bytes the preedit covers. The real state does not change until the input
/// method commits, so cancelling needs no undo. Math shows no preedit.
pub fn with_preedit(state: &State, preedit: &str) -> (State, Range<usize>) {
    let mut shown = state.clone();
    if !shown.selection.is_empty() {
        shown.delete_selection();
    }
    let Place::Text(start) = shown.selection.focus.place else {
        return (state.clone(), 0..0);
    };
    shown.typing = Some(state.format_for_typing());
    shown.type_text(preedit);
    let end = match shown.selection.focus.place {
        Place::Text(end) => end.byte,
        Place::Math(_) => start.byte,
    };
    (shown, start.byte..end)
}

impl State {
    /// Starts with the caret at the top.
    pub fn new(doc: Document) -> State {
        let mut state = State {
            doc,
            selection: Selection::caret(Caret::text(0, 0)),
            typing: None,
        };
        state.selection = Selection::caret(state.start_of(0));
        state
    }

    /// The block with the caret.
    pub fn focus_kind(&self) -> &BlockKind {
        &self.doc.blocks[self.selection.focus.block].kind
    }

    pub fn start_of(&self, block: usize) -> Caret {
        match &self.doc.blocks[block].kind {
            BlockKind::Heading { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Image { .. } => Caret::text(block, 0),
            BlockKind::Math { .. } => Caret::math(block, MathCaret::default()),
        }
    }

    pub fn end_of(&self, block: usize) -> Caret {
        match &self.doc.blocks[block].kind {
            BlockKind::Heading { text, .. }
            | BlockKind::Paragraph(text)
            | BlockKind::ListItem { text, .. }
            | BlockKind::Image { caption: text, .. } => Caret::text(block, text.len()),
            BlockKind::Math { row, .. } => Caret::math(block, row.end()),
        }
    }

    /// The nearest caret that exists.
    fn valid(&self, caret: Caret) -> Caret {
        let block = caret.block.min(self.doc.blocks.len() - 1);
        let place = match (&self.doc.blocks[block].kind, caret.place) {
            (
                BlockKind::Heading { text, .. }
                | BlockKind::Paragraph(text)
                | BlockKind::ListItem { text, .. }
                | BlockKind::Image { caption: text, .. },
                Place::Text(at),
            ) => Place::Text(TextCaret {
                byte: text::boundary_at_or_after(&text.to_string(), at.byte),
                side: at.side,
            }),
            (BlockKind::Math { row, .. }, Place::Math(at)) if row.holds(&at) => Place::Math(at),
            _ => return self.start_of(block),
        };
        Caret { block, place }
    }

    fn kind_mut(&mut self, block: usize) -> &mut BlockKind {
        &mut Arc::make_mut(&mut self.doc.blocks[block]).kind
    }

    /// Puts a page break above a block, or takes it away.
    fn set_page_break(&mut self, block: usize, starts_page: bool) {
        // Looks first, because `make_mut` makes a new copy of a shared block.
        if self.doc.blocks[block].starts_page != starts_page {
            Arc::make_mut(&mut self.doc.blocks[block]).starts_page = starts_page;
        }
    }

    /// True if the caret is right below a page break.
    pub fn is_at_page_break(&self) -> bool {
        let block = self.selection.focus.block;
        self.selection.is_empty()
            && self.doc.blocks[block].starts_page
            && self.selection.focus == self.start_of(block)
    }

    /// Changes the text of a block that has one.
    fn edit_text(&mut self, block: usize, change: impl FnOnce(&Text) -> Text) {
        if let Some(text) = self.kind_mut(block).text_mut() {
            *text = change(text);
        }
    }

    fn place_caret(&mut self, caret: Caret) {
        self.selection = Selection::caret(caret);
    }

    /// Moves the caret. With `extend`, the selection grows to it instead.
    fn go_to(&mut self, focus: Caret, extend: bool) {
        if extend {
            self.selection.focus = focus;
        } else {
            self.place_caret(focus);
        }
    }

    fn move_caret(&mut self, forward: bool, word: bool, extend: bool) {
        // Without Shift, an arrow key first collapses the selection to its edge.
        if !extend && !self.selection.is_empty() {
            let edge = self.edge(forward);
            return self.place_caret(edge);
        }
        // Leaving a row also ends the name before the caret, and so does Right at
        // the end of the expression.
        let row_ends = |edit: &MathEdit| {
            let row = edit.row.at(&edit.caret.path);
            row.is_some_and(|row| row.0.len() == edit.caret.index)
        };
        if forward && !extend && self.math_edit().is_some_and(|edit| row_ends(&edit)) {
            self.edit_math(MathEdit::name_ended);
        }
        if let Some(target) = self.next_caret(forward, word) {
            self.go_to(target, extend);
        }
    }

    fn select_word(&mut self) {
        let block = self.selection.focus.block;
        let range = match (&self.doc.blocks[block].kind, &self.selection.focus.place) {
            (BlockKind::Math { row, .. }, Place::Math(at)) => {
                let path = at.path.clone();
                let end = row.at(&path).map_or(0, |row| row.0.len());
                let caret = |index| {
                    let path = path.clone();
                    Caret::math(block, MathCaret { path, index })
                };
                Some((caret(0), caret(end)))
            }
            (kind, Place::Text(at)) => {
                let text = kind.text().map(Text::to_string).unwrap_or_default();
                let word = text::word_at(&text, at.byte);
                Some((Caret::text(block, word.start), Caret::text(block, word.end)))
            }
            (_, Place::Math(_)) => None,
        };
        if let Some((anchor, focus)) = range {
            self.selection = Selection { anchor, focus };
        }
    }

    /// The end or start of the selection.
    fn edge(&self, forward: bool) -> Caret {
        let (first, last) = self.selection.blocks();
        let block = if forward { last } else { first };
        match self.selection.within(block) {
            Covered::Text(range) => {
                let end = range.end.min(self.end_byte(block));
                Caret::text(block, if forward { end } else { range.start })
            }
            Covered::Math(path, nodes) => {
                let index = if forward { nodes.end } else { nodes.start };
                Caret::math(block, MathCaret { path, index })
            }
            Covered::Whole if forward => self.end_of(block),
            Covered::Whole => self.start_of(block),
            Covered::Nothing => self.selection.focus.clone(),
        }
    }

    fn end_byte(&self, block: usize) -> usize {
        self.doc.blocks[block].kind.text().map_or(0, Text::len)
    }

    /// The caret position after or before the caret, in this block or the next.
    fn next_caret(&self, forward: bool, word: bool) -> Option<Caret> {
        let Caret { block, place } = &self.selection.focus;
        let block = *block;
        let inside = match (&self.doc.blocks[block].kind, place) {
            (BlockKind::Math { row, .. }, Place::Math(at)) => {
                let next = row.neighbor(at, forward);
                next.map(|at| Caret::math(block, at))
            }
            (kind, Place::Text(at)) => {
                let text = kind.text()?.to_string();
                let next = text::step(&text, at.byte, forward, word);
                next.map(|byte| Caret::text(block, byte))
            }
            (_, Place::Math(_)) => None,
        };
        inside.or_else(|| {
            if forward {
                Some(self.start_of(self.next_shown(block, true)?))
            } else {
                Some(self.end_of(self.next_shown(block, false)?))
            }
        })
    }

    /// The Tab key in a paragraph or heading, as in `Action::Tab`.
    fn tab(&mut self, forward: bool) {
        let (first, last) = self.selection.blocks();
        let Place::Text(at) = self.selection.focus.place else {
            return;
        };
        // Typing would replace all of the selected blocks.
        if first != last {
            return;
        }
        if forward {
            return self.type_text("\t");
        }
        let text = self.focus_kind().text().map(Text::to_string);
        let before = text.as_deref().and_then(|text| text.get(..at.byte));
        if self.selection.is_empty() && before.is_some_and(|before| before.ends_with('\t')) {
            self.delete_next(false, false);
        }
    }

    /// Replaces the selection with typed text.
    fn type_text(&mut self, typed: &str) {
        let format = self.format_for_typing();
        self.typing = None;
        if !self.selection.is_empty() {
            self.delete_selection();
        }
        if self.math_edit().is_some() {
            for c in typed.chars() {
                self.edit_math(|edit| edit.typed(c));
            }
        } else {
            self.insert_text(Text::with_format(typed, format));
        }
    }

    /// Puts text at the caret, and the caret after it.
    fn insert_text(&mut self, inserted: Text) {
        let Place::Text(at) = self.selection.focus.place else {
            return;
        };
        let block = self.selection.focus.block;
        let end = at.byte + inserted.len();
        self.edit_text(block, |text| text.replace(at.byte..at.byte, inserted));
        // Joining text can merge characters: an accent typed after a letter
        // becomes part of it. The caret then moves past the whole character.
        let caret = self.valid(Caret::text(block, end));
        self.place_caret(caret);
    }

    /// Finds blocks again after they have moved.
    fn find_blocks(&self, ids: [BlockId; 2]) -> [usize; 2] {
        ids.map(|id| self.doc.index_of(id).unwrap_or(0))
    }
}

#[cfg(test)]
pub(crate) mod tests;
