//! Editing one paragraph (spike, M1-T2).
//!
//! `apply` takes a state and an action and returns the new state. It knows
//! nothing about the window or line breaks. Moves that depend on line breaks,
//! such as Up and End, are worked out from the layout and arrive as `Select`.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Text with one format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
}

/// Where a line wraps, one text position has two places on screen: the end of
/// one line and the start of the next. The side says which one is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    LineEnd,
    LineStart,
}

/// A position between two characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caret {
    /// Byte offset into the paragraph text.
    pub byte: usize,
    /// Matters only where a line wraps. Elsewhere it is `LineStart`.
    pub side: Side,
}

impl Caret {
    pub fn at(byte: usize) -> Self {
        Self {
            byte,
            side: Side::LineStart,
        }
    }
}

/// The text between two carets. Empty when they are at the same byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// Where the selection began. It stays put while the selection grows.
    pub anchor: Caret,
    /// The end that moves, where the caret is drawn.
    pub focus: Caret,
}

impl Selection {
    pub fn caret(at: Caret) -> Self {
        Self {
            anchor: at,
            focus: at,
        }
    }

    pub fn range(&self) -> Range<usize> {
        let (a, b) = (self.anchor.byte, self.focus.byte);
        a.min(b)..a.max(b)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// No run is empty, and neighbors differ in format.
    pub runs: Vec<Run>,
    pub selection: Selection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Replaces the selection with text.
    Insert(String),
    /// Backspace.
    DeleteBackward,
    /// The Delete key.
    DeleteForward,
    /// The left arrow. `extend` is true while Shift is held.
    MoveLeft { extend: bool },
    /// The right arrow.
    MoveRight { extend: bool },
    /// Sets the selection, from a click or a move that depends on line breaks.
    Select(Selection),
}

impl State {
    /// Starts with the caret before the first character.
    pub fn new(runs: Vec<Run>) -> Self {
        Self {
            runs: tidy(runs),
            selection: Selection::caret(Caret::at(0)),
        }
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

pub fn apply(state: &State, action: Action) -> State {
    let text = state.text();
    let selected = state.selection.range();
    let focus = state.selection.focus.byte;
    match action {
        Action::Insert(inserted) => replace(state, selected, &printable(&inserted)),
        Action::DeleteBackward if selected.is_empty() => {
            replace(state, before(&text, focus)..focus, "")
        }
        Action::DeleteForward if selected.is_empty() => {
            replace(state, focus..after(&text, focus), "")
        }
        Action::DeleteBackward | Action::DeleteForward => replace(state, selected, ""),
        // Without Shift, an arrow key first collapses the selection to its edge.
        Action::MoveLeft { extend: false } if !selected.is_empty() => {
            select(state, Selection::caret(Caret::at(selected.start)))
        }
        Action::MoveRight { extend: false } if !selected.is_empty() => {
            select(state, Selection::caret(Caret::at(selected.end)))
        }
        Action::MoveLeft { extend } => move_to(state, before(&text, focus), extend),
        Action::MoveRight { extend } => move_to(state, after(&text, focus), extend),
        Action::Select(selection) => {
            let valid = |caret: Caret| Caret {
                byte: boundary_at_or_after(&text, caret.byte),
                side: caret.side,
            };
            select(
                state,
                Selection {
                    anchor: valid(selection.anchor),
                    focus: valid(selection.focus),
                },
            )
        }
    }
}

/// The state as it should look while an input method is composing `preedit`,
/// and the bytes the preedit covers. The real state does not change until the
/// input method commits, so cancelling needs no undo.
pub fn with_preedit(state: &State, preedit: &str) -> (State, Range<usize>) {
    let start = state.selection.range().start;
    let preedit = printable(preedit);
    let shown = replace(state, state.selection.range(), &preedit);
    (shown, start..start + preedit.len())
}

/// Drops control characters, such as line breaks. A paragraph is one block.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn move_to(state: &State, byte: usize, extend: bool) -> State {
    let focus = Caret::at(byte);
    let anchor = if extend {
        state.selection.anchor
    } else {
        focus
    };
    select(state, Selection { anchor, focus })
}

fn select(state: &State, selection: Selection) -> State {
    State {
        runs: state.runs.clone(),
        selection,
    }
}

/// Replaces `range` with `inserted`, and puts the caret after it.
fn replace(state: &State, range: Range<usize>, inserted: &str) -> State {
    let mut runs = slice(&state.runs, 0..range.start);
    runs.push(Run {
        text: inserted.into(),
        bold: format_for(&state.runs, &range),
    });
    runs.extend(slice(&state.runs, range.end..usize::MAX));
    let mut state = State::new(runs);
    // Joining text can merge characters: an accent typed after a letter becomes
    // part of it. The caret then moves past the whole character.
    let byte = boundary_at_or_after(&state.text(), range.start + inserted.len());
    state.selection = Selection::caret(Caret::at(byte));
    state
}

/// New text takes the format of the first character it replaces. If it replaces
/// nothing, it takes the format of the character before it.
fn format_for(runs: &[Run], replaced: &Range<usize>) -> bool {
    let like = if replaced.is_empty() {
        replaced.start.saturating_sub(1)
    } else {
        replaced.start
    };
    let mut start = 0;
    for run in runs {
        let end = start + run.text.len();
        if (start..end).contains(&like) {
            return run.bold;
        }
        start = end;
    }
    false
}

/// The part of the runs inside `range`, a range of paragraph bytes.
fn slice(runs: &[Run], range: Range<usize>) -> Vec<Run> {
    let mut start = 0;
    let mut result = Vec::new();
    for run in runs {
        let end = start + run.text.len();
        let from = range.start.clamp(start, end) - start;
        let to = range.end.clamp(start, end) - start;
        if from < to {
            result.push(Run {
                text: run.text[from..to].into(),
                bold: run.bold,
            });
        }
        start = end;
    }
    result
}

/// Drops empty runs and joins neighbors with the same format.
fn tidy(runs: Vec<Run>) -> Vec<Run> {
    let mut result: Vec<Run> = Vec::new();
    for run in runs {
        match result.last_mut() {
            Some(last) if last.bold == run.bold => last.text.push_str(&run.text),
            Some(_) | None if run.text.is_empty() => {}
            Some(_) | None => result.push(run),
        }
    }
    result
}

/// Byte offsets between whole characters as a reader sees them, so never
/// between a letter and its accent.
pub fn boundaries(text: &str) -> impl DoubleEndedIterator<Item = usize> {
    text.grapheme_indices(true)
        .map(|(byte, _)| byte)
        .chain([text.len()])
}

fn before(text: &str, byte: usize) -> usize {
    boundaries(text).rfind(|&b| b < byte).unwrap_or(0)
}

fn after(text: &str, byte: usize) -> usize {
    boundary_at_or_after(text, byte + 1)
}

fn boundary_at_or_after(text: &str, byte: usize) -> usize {
    boundaries(text).find(|&b| b >= byte).unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, bold: bool) -> Run {
        Run {
            text: text.into(),
            bold,
        }
    }

    fn state(runs: &[(&str, bool)], anchor: usize, focus: usize) -> State {
        let runs = runs.iter().map(|&(text, bold)| run(text, bold)).collect();
        State {
            selection: Selection {
                anchor: Caret::at(anchor),
                focus: Caret::at(focus),
            },
            ..State::new(runs)
        }
    }

    fn insert(state: &State, text: &str) -> State {
        apply(state, Action::Insert(text.into()))
    }

    #[test]
    fn plt_02_typing_takes_the_format_before_the_caret() {
        let runs = [("ab", false), ("cd", true)];
        // At the join, the character before is plain.
        assert_eq!(
            insert(&state(&runs, 2, 2), "x"),
            state(&[("abx", false), ("cd", true)], 3, 3)
        );
        assert_eq!(
            insert(&state(&runs, 4, 4), "x"),
            state(&[("ab", false), ("cdx", true)], 5, 5)
        );
        assert_eq!(
            insert(&state(&[("cd", true)], 0, 0), "x"),
            state(&[("xcd", true)], 1, 1)
        );
        assert_eq!(insert(&state(&[], 0, 0), "x"), state(&[("x", false)], 1, 1));
    }

    #[test]
    fn plt_02_typing_replaces_a_selection_across_runs() {
        let runs = [("ab", false), ("cd", true), ("ef", false)];
        // The same result whichever way the selection was made.
        for (anchor, focus) in [(1, 5), (5, 1)] {
            assert_eq!(
                insert(&state(&runs, anchor, focus), "X"),
                state(&[("aXf", false)], 2, 2)
            );
        }
        // Replaced bold text stays bold.
        assert_eq!(
            insert(&state(&runs, 2, 4), "X"),
            state(&[("ab", false), ("X", true), ("ef", false)], 3, 3)
        );
    }

    #[test]
    fn plt_02_delete_keys_remove_whole_characters() {
        let text = [("ae\u{301}b", false)]; // e with a separate accent, 3 bytes
        let removed = state(&[("ab", false)], 1, 1);
        assert_eq!(apply(&state(&text, 4, 4), Action::DeleteBackward), removed);
        assert_eq!(apply(&state(&text, 1, 1), Action::DeleteForward), removed);
    }

    #[test]
    fn plt_02_delete_keys_at_the_ends_do_nothing() {
        let start = state(&[("ab", false)], 0, 0);
        assert_eq!(apply(&start, Action::DeleteBackward), start);
        let end = state(&[("ab", false)], 2, 2);
        assert_eq!(apply(&end, Action::DeleteForward), end);
    }

    #[test]
    fn plt_02_deleting_everything_leaves_an_empty_paragraph() {
        let all = state(&[("ab", false), ("cd", true)], 0, 4);
        assert_eq!(apply(&all, Action::DeleteBackward), state(&[], 0, 0));
    }

    #[test]
    fn plt_02_arrows_step_over_whole_characters() {
        let text = [("ae\u{301}b", false)];
        let right = |s: &State| apply(s, Action::MoveRight { extend: false });
        let left = |s: &State| apply(s, Action::MoveLeft { extend: false });
        assert_eq!(right(&state(&text, 1, 1)), state(&text, 4, 4));
        assert_eq!(left(&state(&text, 4, 4)), state(&text, 1, 1));
        assert_eq!(left(&state(&text, 0, 0)), state(&text, 0, 0));
        assert_eq!(right(&state(&text, 5, 5)), state(&text, 5, 5));
        // A selection collapses to the side of the key.
        assert_eq!(left(&state(&text, 5, 1)), state(&text, 1, 1));
        assert_eq!(right(&state(&text, 5, 1)), state(&text, 5, 5));
        // Shift keeps the anchor.
        assert_eq!(
            apply(&state(&text, 1, 4), Action::MoveRight { extend: true }),
            state(&text, 1, 5)
        );
    }

    #[test]
    fn plt_02_a_typed_accent_joins_the_letter_before_it() {
        let joined = insert(&state(&[("eb", false)], 1, 1), "\u{301}");
        assert_eq!(joined, state(&[("e\u{301}b", false)], 3, 3));
    }

    #[test]
    fn plt_02_line_breaks_are_not_inserted() {
        assert_eq!(
            insert(&state(&[], 0, 0), "a\r\nb"),
            state(&[("ab", false)], 2, 2)
        );
    }

    #[test]
    fn plt_02_a_preedit_shows_without_changing_the_state() {
        let original = state(&[("ab", false)], 1, 2);
        let (shown, range) = with_preedit(&original, "に");
        assert_eq!(shown.text(), "aに");
        assert_eq!(range, 1..4);
        assert_eq!(original.text(), "ab");
    }

    #[test]
    fn plt_02_random_edits_keep_the_caret_valid() {
        // Pieces that join with their neighbors in different ways.
        let pieces = [
            "a",
            " ",
            "e\u{301}",
            "\u{301}",
            "日本",
            "👩\u{200D}",
            "🔧",
            "fi",
            "🇯",
            "\n",
            "",
        ];
        // A small fixed random sequence, so that a failure can be repeated.
        let mut seed: u64 = 1;
        let mut random = move |limit: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % limit
        };
        let mut state = state(&[("start ", false), ("bold", true)], 0, 0);
        for step in 0..5_000 {
            let length = state.text().len();
            let extend = random(2) == 0;
            let action = match random(8) {
                0..=2 => Action::Insert(pieces[random(pieces.len())].into()),
                3 => Action::DeleteBackward,
                4 => Action::DeleteForward,
                5 => Action::MoveLeft { extend },
                6 => Action::MoveRight { extend },
                // Deliberately includes bytes that are not valid positions.
                _ => Action::Select(Selection {
                    anchor: Caret::at(random(length + 3)),
                    focus: Caret::at(random(length + 3)),
                }),
            };
            state = apply(&state, action.clone());
            let valid: Vec<usize> = boundaries(&state.text()).collect();
            for caret in [state.selection.anchor, state.selection.focus] {
                assert!(valid.contains(&caret.byte), "step {step}: {action:?}");
            }
            assert_eq!(
                state.runs,
                tidy(state.runs.clone()),
                "step {step}: {action:?}"
            );
            assert!(state.runs.iter().all(|run| !run.text.is_empty()));
        }
    }
}
