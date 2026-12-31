//! Edits that change how text looks (TXT-01, TXT-02).

use std::ops::Range;

use super::{Caret, Covered, Place, State};
use crate::doc::{
    BlockKind, Format, Inline, MAX_HEADING_LEVEL, MAX_LIST_DEPTH, OBJECT, Text, TextScript,
    is_link_address,
};

/// Something about text that is either on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Code,
    Subscript,
    Superscript,
}

impl Mark {
    pub fn is_on(self, format: &Format) -> bool {
        match self {
            Mark::Bold => format.bold,
            Mark::Italic => format.italic,
            Mark::Underline => format.underline,
            Mark::Code => format.code,
            Mark::Subscript => format.script == Some(TextScript::Sub),
            Mark::Superscript => format.script == Some(TextScript::Super),
        }
    }

    pub fn set(self, format: &mut Format, on: bool) {
        match self {
            Mark::Bold => format.bold = on,
            Mark::Italic => format.italic = on,
            Mark::Underline => format.underline = on,
            Mark::Code => format.code = on,
            Mark::Subscript => format.script = on.then_some(TextScript::Sub),
            Mark::Superscript => format.script = on.then_some(TextScript::Super),
        }
    }
}

/// The kinds of block that are text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Paragraph,
    Heading(u8),
    List { ordered: bool },
}

impl TextKind {
    /// `None` for math and images.
    pub fn of(kind: &BlockKind) -> Option<TextKind> {
        match kind {
            BlockKind::Paragraph(_) => Some(TextKind::Paragraph),
            BlockKind::Heading { level, .. } => Some(TextKind::Heading(*level)),
            BlockKind::ListItem { ordered, .. } => Some(TextKind::List { ordered: *ordered }),
            BlockKind::Math { .. } | BlockKind::Image { .. } => None,
        }
    }
}

impl State {
    /// The selected text of each block, without blocks that have none.
    fn selected_text(&self) -> Vec<(usize, Range<usize>)> {
        let (first, last) = self.selection.blocks();
        let part = |block: usize| {
            let length = self.doc.blocks[block].kind.text()?.len();
            let range = match self.selection.within(block) {
                Covered::Text(range) => range.start..range.end.min(length),
                Covered::Whole => 0..length,
                Covered::Nothing | Covered::Math(..) => return None,
            };
            (!range.is_empty()).then_some((block, range))
        };
        (first..=last).filter_map(part).collect()
    }

    /// True if all selected text has the mark. With nothing selected, it is
    /// about the text typed next.
    pub fn has_mark(&self, mark: Mark) -> bool {
        let parts = self.selected_text();
        if parts.is_empty() {
            return mark.is_on(&self.format_for_typing());
        }
        parts.into_iter().all(|(block, range)| {
            let text = self.doc.blocks[block].kind.text();
            let selected = text.map(|text| text.slice(range)).unwrap_or_default();
            selected.runs().iter().all(|run| mark.is_on(&run.format))
        })
    }

    pub(super) fn toggle_mark(&mut self, mark: Mark) {
        let on = !self.has_mark(mark);
        let parts = self.selected_text();
        if parts.is_empty() {
            let mut format = self.format_for_typing();
            mark.set(&mut format, on);
            self.typing = Some(format);
        }
        for (block, range) in parts {
            self.edit_text(block, |text| {
                text.reformat(range, |format| mark.set(format, on))
            });
        }
    }

    /// The link around the caret, or `None` if there is none.
    pub fn link(&self) -> Option<&str> {
        let (block, range) = self.link_range()?;
        let format = self.doc.blocks[block].kind.text()?.format_at(range.start)?;
        format.link.as_deref()
    }

    /// Where the link around the caret begins and ends, whatever other formats
    /// it has.
    fn link_range(&self) -> Option<(usize, Range<usize>)> {
        let Caret { block, place } = &self.selection.focus;
        let Place::Text(at) = place else { return None };
        let text = self.doc.blocks[*block].kind.text()?;
        let mut found: Option<(&str, Range<usize>)> = None;
        let mut start = 0;
        for run in text.runs() {
            let end = start + run.text.len();
            match (&mut found, &run.format.link) {
                (Some((same, range)), Some(link)) if *same == link => range.end = end,
                // The links before and at the caret are enough.
                (Some((_, range)), _) if range.end >= at.byte => break,
                (_, Some(link)) => found = Some((link, start..end)),
                (_, None) => found = None,
            }
            start = end;
        }
        let (_, range) = found.filter(|(_, r)| r.start <= at.byte && at.byte <= r.end)?;
        Some((*block, range))
    }

    /// Links the selected text, or changes the link around the caret. With
    /// neither, the address itself is inserted as linked text. `None` removes
    /// the link. An address that is not allowed changes nothing (SEC-09).
    pub(super) fn set_link(&mut self, address: Option<String>) {
        if address.as_deref().is_some_and(|a| !is_link_address(a)) {
            return;
        }
        let mut parts = self.selected_text();
        if parts.is_empty() {
            parts.extend(self.link_range());
        }
        if parts.is_empty()
            && let (Some(address), Place::Text(at)) = (&address, &self.selection.focus.place)
        {
            let (block, byte) = (self.selection.focus.block, at.byte);
            let format = Format {
                link: Some(address.clone()),
                ..self.format_for_typing()
            };
            let inserted = Text::with_format(address, format);
            let end = byte + inserted.len();
            self.edit_text(block, |text| text.replace(byte..byte, inserted));
            let caret = self.valid(Caret::text(block, end));
            return self.place_caret(caret);
        }
        for (block, range) in parts {
            self.edit_text(block, |text| {
                text.reformat(range, |format| format.link.clone_from(&address))
            });
        }
    }

    /// The inline math or live value at the caret: the selected one, or else the one
    /// before or after the caret.
    pub fn inline(&self) -> Option<&Inline> {
        let (block, range) = self.inline_range()?;
        let format = self.doc.blocks[block].kind.text()?.format_at(range.start)?;
        format.inline.as_ref()
    }

    fn inline_range(&self) -> Option<(usize, Range<usize>)> {
        let Caret { block, place } = &self.selection.focus;
        let Place::Text(at) = place else { return None };
        let text = self.doc.blocks[*block].kind.text()?;
        let length = OBJECT.len_utf8();
        let starts = match self.selection.within(*block) {
            Covered::Text(range) if range.len() == length => vec![range.start],
            Covered::Nothing => {
                let before = at.byte.checked_sub(length);
                before.into_iter().chain([at.byte]).collect()
            }
            Covered::Text(_) | Covered::Math(..) | Covered::Whole => return None,
        };
        let written = text.to_string();
        let is_inline = |start: &usize| {
            let rest = written.get(*start..);
            rest.is_some_and(|rest| rest.starts_with(OBJECT))
        };
        let start = starts.into_iter().find(is_inline)?;
        Some((*block, start..start + length))
    }

    pub(super) fn set_inline(&mut self, inline: Inline) {
        // A reference is not changed into math beside it, nor the other way around.
        let is_reference = |inline: &Inline| matches!(inline, Inline::Reference(_));
        let same_sort = |old: &Inline| is_reference(old) == is_reference(&inline);
        let old = self
            .inline_range()
            .filter(|_| self.inline().is_some_and(same_sort));
        if let Inline::Reference(id) = inline
            && self.doc.index_of(id).is_none()
        {
            return;
        }
        if let Some((block, range)) = old {
            self.edit_text(block, |text| {
                text.reformat(range, |format| format.inline = Some(inline.clone()))
            });
            return;
        }
        let format = Format {
            inline: Some(inline),
            ..self.format_for_typing()
        };
        if !self.selection.is_empty() {
            self.delete_selection();
        }
        let Caret { block, place } = self.selection.focus.clone();
        if let Place::Text(at) = place {
            let inserted = Text::with_format(&OBJECT.to_string(), format);
            let end = at.byte + inserted.len();
            self.edit_text(block, |text| text.replace(at.byte..at.byte, inserted));
            let caret = self.valid(Caret::text(block, end));
            self.place_caret(caret);
        }
    }

    /// Makes the selected blocks this kind. If they all are already, they become
    /// paragraphs. Math and images do not change.
    pub(super) fn set_text_kind(&mut self, kind: TextKind) {
        let (first, last) = self.selection.blocks();
        let kinds = (first..=last).filter_map(|i| TextKind::of(&self.doc.blocks[i].kind));
        let new = if kinds.into_iter().all(|old| old == kind) {
            TextKind::Paragraph
        } else {
            kind
        };
        for block in first..=last {
            // An image has a caption, but cannot become text.
            if TextKind::of(&self.doc.blocks[block].kind).is_none() {
                continue;
            }
            let kind = self.kind_mut(block);
            let old_depth = match kind {
                BlockKind::ListItem { depth, .. } => *depth,
                BlockKind::Heading { .. }
                | BlockKind::Paragraph(_)
                | BlockKind::Math { .. }
                | BlockKind::Image { .. } => 0,
            };
            let Some(text) = kind.text_mut().map(std::mem::take) else {
                continue;
            };
            *kind = match new {
                TextKind::Paragraph => BlockKind::Paragraph(text),
                TextKind::Heading(level) => BlockKind::Heading {
                    level: level.clamp(1, MAX_HEADING_LEVEL),
                    text,
                },
                TextKind::List { ordered } => BlockKind::ListItem {
                    ordered,
                    depth: old_depth,
                    text,
                },
            };
        }
    }

    /// Moves the selected list items one level in or out. An item goes at most
    /// one level deeper than the item above it.
    pub(super) fn indent(&mut self, deeper: bool) {
        let (first, last) = self.selection.blocks();
        for block in first..=last {
            let above = block
                .checked_sub(1)
                .map(|above| &self.doc.blocks[above].kind);
            let deepest = match above {
                Some(BlockKind::ListItem { depth, .. }) => MAX_LIST_DEPTH.min(depth + 1),
                _ => 0,
            };
            if let BlockKind::ListItem { depth, .. } = self.kind_mut(block) {
                *depth = if deeper {
                    // An item that is already deeper stays where it is.
                    (*depth + 1).min(deepest.max(*depth))
                } else {
                    depth.saturating_sub(1)
                };
            }
        }
    }
}
