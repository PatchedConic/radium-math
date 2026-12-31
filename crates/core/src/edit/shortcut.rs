//! Markdown typed in text turns into formatting (TXT-05), `$…$` into math and `{…}`
//! into a live value (TXT-03, TXT-04). The change is a step of
//! its own to undo, so that one Undo brings back what was typed.

use std::ops::Range;

use super::{BlockKind, Caret, Mark, Place, State, Text, TextKind};
use crate::doc::{Format, Inline, OBJECT, is_link_address};

/// The state after `typed` has completed a piece of Markdown before the caret.
/// `None` if it has not.
pub(super) fn converted(state: &State, typed: &str) -> Option<State> {
    let block = state.selection.focus.block;
    let Place::Text(at) = state.selection.focus.place else {
        return None;
    };
    let text = state.doc.blocks[block].kind.text()?;
    let before = text.slice(0..at.byte);
    // In code, every character stands for itself.
    if before.runs().last()?.format.code {
        return None;
    }
    let written = before.to_string();
    match typed {
        " " => state.with_kind(block, &written),
        "`" => state.with_mark(block, &written, "`", Mark::Code),
        "*" => state
            .with_mark(block, &written, "**", Mark::Bold)
            .or_else(|| state.with_mark(block, &written, "*", Mark::Italic)),
        ")" => state.with_link(block, &written),
        "$" => state.with_inline(block, &written, "$", "$", math_between_signs),
        "}" => state.with_inline(block, &written, "{", "}", Inline::value),
        _ => None,
    }
}

/// Math between two dollar signs. In "from $5 to $6" and "$5-$6" they are only
/// dollar signs.
fn math_between_signs(typed: &str) -> Option<Inline> {
    let is_open = typed.starts_with(' ') || typed.ends_with([' ', '+', '-', '*', '/', ',']);
    if is_open { None } else { Inline::math(typed) }
}

/// The kind of block that begins with this.
fn kind_for(prefix: &str) -> Option<TextKind> {
    if let Some(number) = prefix.strip_suffix('.') {
        let is_number = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
        return is_number.then_some(TextKind::List { ordered: true });
    }
    match prefix {
        "#" => Some(TextKind::Heading(1)),
        "##" => Some(TextKind::Heading(2)),
        "###" => Some(TextKind::Heading(3)),
        "####" => Some(TextKind::Heading(4)),
        "-" | "*" => Some(TextKind::List { ordered: false }),
        _ => None,
    }
}

impl State {
    /// `# `, `- ` and `1. ` at the start of a paragraph.
    fn with_kind(&self, block: usize, written: &str) -> Option<State> {
        let kind = kind_for(written.strip_suffix(' ')?)?;
        let BlockKind::Paragraph(_) = self.doc.blocks[block].kind else {
            return None;
        };
        let mut state = self.clone();
        state.edit_text(block, |text| {
            text.replace(0..written.len(), Text::default())
        });
        state.place_caret(Caret::text(block, 0));
        state.set_text_kind(kind);
        Some(state)
    }

    /// Text between two `sign`s, the second of which ends `written`.
    fn with_mark(&self, block: usize, written: &str, sign: &str, mark: Mark) -> Option<State> {
        let inside = written.strip_suffix(sign)?;
        let open = inside.rfind(sign)?;
        let content = &inside[open + sign.len()..];
        let before = inside[..open].chars().next_back();
        // In 2*3*4 the signs are not Markdown, and neither are those in `a * b*`.
        let opens = before.is_none_or(|c| !c.is_alphanumeric() && !sign.starts_with(c));
        let is_content = !content.is_empty()
            && !content.starts_with(char::is_whitespace)
            && !content.ends_with(char::is_whitespace)
            && !content.contains(sign);
        if !opens || !is_content {
            return None;
        }
        let content = open + sign.len()..inside.len();
        self.reformatted(block, open..written.len(), content, |format| {
            mark.set(format, true);
        })
    }

    /// `[text](address)`
    fn with_link(&self, block: usize, written: &str) -> Option<State> {
        let inside = written.strip_suffix(')')?;
        let middle = inside.rfind("](")?;
        let address = &inside[middle + 2..];
        let open = inside[..middle].rfind('[')?;
        if open + 1 == middle || !is_link_address(address) {
            return None;
        }
        let link = Some(address.to_owned());
        self.reformatted(block, open..written.len(), open + 1..middle, |format| {
            format.link.clone_from(&link);
        })
    }

    /// Math or a value between `open` and `close`, which ends `written`.
    fn with_inline(
        &self,
        block: usize,
        written: &str,
        open: &str,
        close: &str,
        read: fn(&str) -> Option<Inline>,
    ) -> Option<State> {
        let inside = written.strip_suffix(close)?;
        let start = inside.rfind(open)?;
        let inline = read(&inside[start + open.len()..])?;
        let old_format = self.doc.blocks[block].kind.text()?.format_at(start)?;
        // Signs inside code stand for themselves.
        if old_format.code {
            return None;
        }
        let old_format = old_format.clone();
        let format = Format {
            inline: Some(inline),
            ..old_format.clone()
        };
        let object = Text::with_format(&OBJECT.to_string(), format);
        let end = start + object.len();
        let mut state = self.clone();
        state.edit_text(block, |text| text.replace(start..written.len(), object));
        let caret = state.valid(Caret::text(block, end));
        state.place_caret(caret);
        state.typing = Some(old_format);
        Some(state)
    }

    /// Replaces `whole` by its part `content` in a new format. Text typed next has
    /// the format from before.
    fn reformatted(
        &self,
        block: usize,
        whole: Range<usize>,
        content: Range<usize>,
        change: impl Fn(&mut Format),
    ) -> Option<State> {
        let mut state = self.clone();
        let text = self.doc.blocks[block].kind.text()?;
        let old_format = text.format_at(whole.start)?.clone();
        // Signs inside code are not Markdown.
        if old_format.code {
            return None;
        }
        let content = text.slice(content);
        let content = content.reformat(0..content.len(), change);
        let end = whole.start + content.len();
        state.edit_text(block, |text| text.replace(whole, content));
        let caret = state.valid(Caret::text(block, end));
        state.place_caret(caret);
        state.typing = Some(old_format);
        Some(state)
    }
}
