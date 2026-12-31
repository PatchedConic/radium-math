//! Steps through text by characters and words.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::{Covered, Place, State};
use crate::doc::Format;

/// Byte offsets between whole characters as a reader sees them, so never
/// between a letter and its accent.
pub fn boundaries(text: &str) -> impl DoubleEndedIterator<Item = usize> {
    text.grapheme_indices(true)
        .map(|(byte, _)| byte)
        .chain([text.len()])
}

pub fn boundary_at_or_after(text: &str, byte: usize) -> usize {
    boundaries(text).find(|&b| b >= byte).unwrap_or(text.len())
}

/// The word, space or punctuation at or just before a byte.
pub fn word_at(text: &str, byte: usize) -> Range<usize> {
    let mut words = text.split_word_bound_indices();
    let word =
        words.find(|(start, word)| byte < start + word.len() || start + word.len() == text.len());
    word.map_or(byte..byte, |(start, word)| start..start + word.len())
}

/// The next place in a direction, by character or by word. `None` at the end.
pub fn step(text: &str, byte: usize, forward: bool, word: bool) -> Option<usize> {
    if (forward && byte >= text.len()) || (!forward && byte == 0) {
        return None;
    }
    let words = || {
        let words = text.split_word_bound_indices();
        words.filter(|(_, word)| word.chars().any(char::is_alphanumeric))
    };
    Some(match (forward, word) {
        (true, false) => boundary_at_or_after(text, byte + 1),
        (false, false) => boundaries(text).rfind(|&b| b < byte).unwrap_or(0),
        (true, true) => {
            let mut ends = words().map(|(start, word)| start + word.len());
            ends.find(|&end| end > byte).unwrap_or(text.len())
        }
        (false, true) => {
            let mut starts = words().map(|(start, _)| start);
            starts.rfind(|&start| start < byte).unwrap_or(0)
        }
    })
}

impl State {
    /// Typed text takes the format of the first character it replaces, or
    /// otherwise of the character before the caret. A link grows only when typing
    /// inside it, not at its end.
    pub(super) fn format_for_typing(&self) -> Format {
        if let Some(format) = &self.typing {
            return format.clone();
        }
        let (first, _) = self.selection.blocks();
        let Some(text) = self.doc.blocks[first].kind.text() else {
            return Format::default();
        };
        let (like, next) = match (self.selection.within(first), &self.selection.focus.place) {
            (Covered::Text(range), _) if range.start < text.len() => (range.start, range.end),
            (_, Place::Text(at)) => (at.byte.saturating_sub(1), at.byte),
            _ => return Format::default(),
        };
        let mut format = text.format_at(like).cloned().unwrap_or_default();
        format.inline = None;
        let link_after = text.format_at(next).and_then(|next| next.link.as_ref());
        if format.link.as_ref() != link_after || next == 0 {
            format.link = None;
        }
        format
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edt_06_word_steps_stop_at_words() {
        let text = "One, two-3 (four)";
        let walk = |forward: bool, from: usize| {
            let mut stops = vec![from];
            while let Some(next) = step(text, stops[stops.len() - 1], forward, true) {
                stops.push(next);
            }
            stops
        };
        assert_eq!(walk(true, 0), [0, 3, 8, 10, 16, 17]);
        assert_eq!(walk(false, 17), [17, 12, 9, 5, 0]);
        assert_eq!(step("", 0, true, true), None);
        assert_eq!(step("", 0, false, false), None);
    }
}
