use super::*;
use crate::doc::{Format, Settings};
use proptest::prelude::*;

const BACKSPACE: Action = Action::Delete {
    forward: false,
    word: false,
};
const DELETE: Action = Action::Delete {
    forward: true,
    word: false,
};
const LEFT: Action = Action::Move {
    forward: false,
    word: false,
    extend: false,
};
const RIGHT: Action = Action::Move {
    forward: true,
    word: false,
    extend: false,
};

/// Reads a block: `# ` is a heading, `- ` and `1. ` are list items, `$` is math,
/// and anything else is a paragraph.
fn kind(line: &str) -> BlockKind {
    let item = |ordered, text| BlockKind::ListItem {
        ordered,
        depth: 0,
        text: Text::plain(text),
    };
    if let Some(text) = line.strip_prefix("# ") {
        let text = Text::plain(text);
        BlockKind::Heading { level: 1, text }
    } else if let Some(text) = line.strip_prefix("- ") {
        item(false, text)
    } else if let Some(text) = line.strip_prefix("1. ") {
        item(true, text)
    } else if let Some(math) = line.strip_prefix('$') {
        BlockKind::Math(math.parse().unwrap())
    } else {
        BlockKind::Paragraph(Text::plain(line))
    }
}

/// A document with the selection between two carets.
fn state(lines: &[&str], anchor: Caret, focus: Caret) -> State {
    let doc = Document::new(Settings::default(), lines.iter().map(|line| kind(line)));
    let state = State::new(doc);
    apply(&state, Action::Select(Selection { anchor, focus }))
}

fn at(lines: &[&str], caret: Caret) -> State {
    state(lines, caret.clone(), caret)
}

fn t(block: usize, byte: usize) -> Caret {
    Caret::text(block, byte)
}

fn m(block: usize, index: usize) -> Caret {
    let path = Vec::new();
    Caret::math(block, MathCaret { path, index })
}

fn lines(state: &State) -> Vec<String> {
    let blocks = state.doc.blocks.iter();
    blocks
        .map(|block| match &block.kind {
            BlockKind::Heading { text, .. } => format!("# {text}"),
            BlockKind::Paragraph(text) => text.to_string(),
            BlockKind::ListItem {
                ordered: false,
                text,
                ..
            } => format!("- {text}"),
            BlockKind::ListItem { text, .. } => format!("1. {text}"),
            BlockKind::Math(row) => format!("${row}"),
        })
        .collect()
}

#[track_caller]
fn check(state: State, action: Action, expected: &[&str], caret: Caret) {
    let after = apply(&state, action);
    assert_eq!(lines(&after), expected);
    assert_eq!(after.selection, Selection::caret(caret));
}

fn typed(text: &str) -> Action {
    Action::Type(text.into())
}

#[test]
fn edt_02_typing_replaces_the_selection() {
    check(at(&["ac"], t(0, 1)), typed("b"), &["abc"], t(0, 2));
    // The same result whichever way the selection was made.
    for (anchor, focus) in [(t(0, 1), t(2, 2)), (t(2, 2), t(0, 1))] {
        let state = state(&["# one", "$x", "- two"], anchor, focus);
        check(state, typed("X"), &["# oXo"], t(0, 2));
    }
    // Control characters such as line breaks are not text.
    check(at(&[""], t(0, 0)), typed("a\r\nb"), &["ab"], t(0, 2));
    // A typed accent joins the letter before it.
    check(
        at(&["eb"], t(0, 1)),
        typed("\u{301}"),
        &["e\u{301}b"],
        t(0, 3),
    );
}

#[test]
fn edt_02_a_selection_that_ends_in_math_covers_all_of_it() {
    let doc = ["one", "$x+y", "two", "$z"];
    for (from, to, left, caret) in [
        (t(0, 1), m(1, 1), &["o", "two", "$z"][..], t(0, 1)),
        (m(1, 2), t(2, 1), &["one", "wo", "$z"], t(1, 0)),
        (m(1, 3), m(3, 0), &["one", ""], t(1, 0)),
        (t(0, 0), m(3, 1), &[""], t(0, 0)),
        (m(1, 1), m(1, 3), &["one", "$x", "two", "$z"], m(1, 1)),
    ] {
        check(state(&doc, from, to), BACKSPACE, left, caret);
    }
}

#[test]
fn edt_02_selected_parts_of_each_block() {
    let state = state(&["one", "$x", "two", "tail"], t(2, 1), t(0, 2));
    let parts: Vec<_> = (0..4).map(|i| state.selection.within(i)).collect();
    let expected = [
        Covered::Text(2..usize::MAX),
        Covered::Whole,
        Covered::Text(0..1),
        Covered::Nothing,
    ];
    assert_eq!(parts, expected);
}

#[test]
fn edt_02_enter_splits_and_ends_blocks() {
    let enter = |lines: &[&str], caret, expected: &[&str], after| {
        check(at(lines, caret), Action::Enter, expected, after);
    };
    enter(&["abcd"], t(0, 2), &["ab", "cd"], t(1, 0));
    enter(&["# abcd"], t(0, 2), &["# ab", "cd"], t(1, 0));
    enter(&["# ab"], t(0, 0), &["", "# ab"], t(1, 0));
    enter(&["1. abcd"], t(0, 2), &["1. ab", "1. cd"], t(1, 0));
    enter(&["- a", "- "], t(1, 0), &["- a", ""], t(1, 0));
    enter(&["$x"], m(0, 1), &["$x", "$"], m(1, 0));
    enter(&["$x", "$"], m(1, 0), &["$x", ""], t(1, 0));
    enter(&["$x"], m(0, 0), &["", "$x"], m(1, 0));
    let selected = state(&["abcd", "ef"], t(0, 1), t(1, 1));
    check(selected, Action::Enter, &["a", "f"], t(1, 0));
}

#[test]
fn edt_02_backspace_at_the_start_joins_blocks() {
    let back = |lines: &[&str], caret, expected: &[&str], after| {
        check(at(lines, caret), BACKSPACE, expected, after);
    };
    back(&["ab", "cd"], t(1, 0), &["abcd"], t(0, 2));
    back(&["ab", "# cd"], t(1, 0), &["ab", "cd"], t(1, 0));
    back(&["- ab", "- cd"], t(1, 0), &["- ab", "cd"], t(1, 0));
    // An empty block gives way instead of changing the other one.
    back(&["# ", "cd"], t(1, 0), &["cd"], t(0, 0));
    back(&["$x", ""], t(1, 0), &["$x"], m(0, 1));
    back(&["$x", "ab"], t(1, 0), &["$x", "ab"], m(0, 1));
    back(&["ab", "$"], m(1, 0), &["ab", ""], t(1, 0));
    back(&["ab", "$x"], m(1, 0), &["ab", "$x"], t(0, 2));
    back(&["ab"], t(0, 0), &["ab"], t(0, 0));
}

#[test]
fn edt_02_delete_at_the_end_joins_blocks() {
    let delete = |lines: &[&str], caret, expected: &[&str], after| {
        check(at(lines, caret), DELETE, expected, after);
    };
    delete(&["ab", "- cd"], t(0, 2), &["abcd"], t(0, 2));
    delete(&["", "# cd"], t(0, 0), &["# cd"], t(0, 0));
    delete(&["", "$x"], t(0, 0), &["$x"], m(0, 0));
    delete(&["ab", "$x"], t(0, 2), &["ab", "$x"], m(1, 0));
    delete(&["$x", "ab"], m(0, 1), &["$x", "ab"], t(1, 0));
    delete(&["ab"], t(0, 2), &["ab"], t(0, 2));
    // Whole characters, and whole words.
    delete(&["ae\u{301}b"], t(0, 1), &["ab"], t(0, 1));
    let word = |forward| Action::Delete {
        forward,
        word: true,
    };
    check(at(&["one two"], t(0, 7)), word(false), &["one "], t(0, 4));
    check(at(&["one two"], t(0, 0)), word(true), &[" two"], t(0, 0));
}

#[test]
fn edt_02_arrows_cross_blocks() {
    let doc = ["ab", "$x", "c"];
    check(at(&doc, t(0, 2)), RIGHT, &doc, m(1, 0));
    check(at(&doc, m(1, 1)), RIGHT, &doc, t(2, 0));
    check(at(&doc, t(2, 0)), LEFT, &doc, m(1, 1));
    check(at(&doc, t(2, 1)), RIGHT, &doc, t(2, 1));
    check(at(&doc, t(0, 0)), LEFT, &doc, t(0, 0));
    // A selection collapses to the side of the key.
    let selected = || state(&doc, t(2, 1), t(0, 1));
    check(selected(), LEFT, &doc, t(0, 1));
    check(selected(), RIGHT, &doc, t(2, 1));
    check(state(&doc, m(1, 1), m(1, 0)), RIGHT, &doc, m(1, 1));
    check(state(&doc, m(1, 1), t(2, 1)), LEFT, &doc, m(1, 0));
    // Shift keeps the anchor.
    let extend = Action::Move {
        forward: true,
        word: false,
        extend: true,
    };
    let after = apply(&at(&doc, t(0, 2)), extend);
    assert_eq!(after.selection.anchor, t(0, 2));
    assert_eq!(after.selection.focus, m(1, 0));
}

#[test]
fn edt_02_whole_document_moves_and_selection() {
    let doc = ["ab", "$x"];
    let to_end = |forward| Action::MoveToEnd {
        forward,
        extend: false,
    };
    check(at(&doc, t(0, 1)), to_end(true), &doc, m(1, 1));
    check(at(&doc, m(1, 1)), to_end(false), &doc, t(0, 0));
    let all = apply(&at(&doc, t(0, 1)), Action::SelectAll);
    check(all, BACKSPACE, &[""], t(0, 0));
}

#[test]
fn edt_02_blocks_are_inserted_after_the_caret_or_in_an_empty_paragraph() {
    let insert = Action::InsertBlock(kind("$"));
    check(
        at(&["ab", "c"], t(0, 1)),
        insert.clone(),
        &["ab", "$", "c"],
        m(1, 0),
    );
    check(at(&["ab", ""], t(1, 0)), insert, &["ab", "$"], m(1, 0));
}

#[test]
fn edt_02_blocks_are_deleted_and_moved_whole() {
    let doc = ["a", "b", "$c", "d"];
    let two = || state(&doc, t(1, 1), m(2, 1));
    check(two(), Action::DeleteBlocks, &["a", "d"], t(1, 0));
    check(at(&["a"], t(0, 1)), Action::DeleteBlocks, &[""], t(0, 0));
    check(
        at(&["a", "b"], t(1, 1)),
        Action::DeleteBlocks,
        &["a"],
        t(0, 1),
    );

    let moved = |action| {
        let after = apply(&two(), action);
        (lines(&after), after.selection.blocks())
    };
    let down = moved(Action::MoveBlocks { down: true });
    assert_eq!(
        down,
        (
            vec!["a".into(), "d".into(), "b".into(), "$c".into()],
            (2, 3)
        )
    );
    let up = moved(Action::MoveBlocks { down: false });
    assert_eq!(
        up,
        (
            vec!["b".into(), "$c".into(), "a".into(), "d".into()],
            (0, 1)
        )
    );
    assert_eq!(moved(Action::MoveBlocksTo { to: 0 }), up);
    assert_eq!(moved(Action::MoveBlocksTo { to: 99 }), down);
    // Dropping them on themselves changes nothing.
    for to in 1..=3 {
        assert_eq!(moved(Action::MoveBlocksTo { to }).1, (1, 2));
    }
    let last = at(&doc, t(3, 0));
    assert_eq!(apply(&last, Action::MoveBlocks { down: true }), last);
}

#[test]
fn txt_01_typing_takes_the_format_before_the_caret() {
    let bold = Format {
        bold: true,
        ..Format::default()
    };
    let link = Format {
        link: Some("https://a".into()),
        ..Format::default()
    };
    let text = [("ab", &Format::default()), ("cd", &bold), ("ef", &link)];
    let text = Text::new(text.map(|(text, format)| crate::doc::Run {
        text: text.into(),
        format: format.clone(),
    }));
    let doc = Document::new(Settings::default(), [BlockKind::Paragraph(text)]);
    let state = State::new(doc);
    let format_after = |anchor, focus, byte| {
        let selection = Selection {
            anchor: t(0, anchor),
            focus: t(0, focus),
        };
        let state = apply(&apply(&state, Action::Select(selection)), typed("X"));
        let text = state.focus_kind().text().unwrap();
        text.format_at(byte).unwrap().clone()
    };
    assert_eq!(format_after(2, 2, 2), Format::default());
    assert_eq!(format_after(4, 4, 4), bold);
    // Replaced text gives its format, whichever way it was selected.
    assert_eq!(format_after(2, 4, 2), bold);
    assert_eq!(format_after(4, 2, 2), bold);
    // A link grows only from inside.
    assert_eq!(format_after(5, 5, 5), link);
    assert_eq!(format_after(6, 6, 6), Format::default());
}

#[test]
fn edt_03_undo_restores_each_kind_of_edit() {
    let start = at(&["one", "$x"], t(0, 3));
    let mut history = History::new(start.clone());
    let actions = [
        typed("!"),
        Action::Enter,
        Action::InsertBlock(kind("$y")),
        Action::MoveBlocks { down: true },
        Action::DeleteBlocks,
        Action::SelectAll,
        BACKSPACE,
    ];
    let mut states = vec![start.clone()];
    for action in actions {
        let before = history.state().doc.clone();
        history.act(action);
        if history.state().doc != before {
            states.push(history.state().clone());
        } else if let Some(last) = states.last_mut() {
            *last = history.state().clone();
        }
    }
    assert_eq!(states.len(), 7);
    for expected in states.iter().rev().skip(1) {
        history.undo();
        assert_eq!(history.state(), expected);
    }
    assert!(!history.can_undo());
    history.undo();
    assert_eq!(history.state(), &start);
    for expected in &states[1..] {
        history.redo();
        assert_eq!(history.state().doc, expected.doc);
    }
    assert!(!history.can_redo());
}

#[test]
fn edt_03_typing_is_undone_word_by_word() {
    let mut history = History::new(State::new(Document::default()));
    for c in "two words".chars() {
        history.act(typed(&c.to_string()));
    }
    history.act(BACKSPACE);
    history.act(BACKSPACE);
    let mut seen = Vec::new();
    while history.can_undo() {
        history.undo();
        seen.extend(lines(history.state()));
    }
    assert_eq!(seen, ["two words", "two ", ""]);
    history.redo();
    assert_eq!(lines(history.state()), ["two "]);
    // A new edit drops what could be redone. Moving the caret does not.
    history.act(LEFT);
    assert!(history.can_redo());
    history.act(typed("x"));
    assert!(!history.can_redo());
    assert_eq!(lines(history.state()), ["twox "]);
}

fn any_caret() -> impl Strategy<Value = Caret> {
    let step = (
        0..4usize,
        prop::sample::select(vec![crate::math::Part::Num, crate::math::Part::Sup]),
    );
    let path = prop::collection::vec(step, 0..2);
    let math = (path, 0..5usize).prop_map(|(path, index)| {
        let path = path.into_iter().map(|(index, part)| Step { index, part });
        Place::Math(MathCaret {
            path: path.collect(),
            index,
        })
    });
    let text = (0..9usize).prop_map(|byte| Place::Text(TextCaret::at(byte)));
    (0..7usize, prop_oneof![text, math]).prop_map(|(block, place)| Caret { block, place })
}

pub(super) fn any_action() -> impl Strategy<Value = Action> {
    // Text that joins with its neighbors in different ways.
    let text = prop::sample::select(vec![
        "a",
        " ",
        "e\u{301}",
        "\u{301}",
        "👩\u{200D}",
        "🔧",
        "🇯",
        "\n",
        "",
        "/",
        "^",
    ]);
    let flags = any::<(bool, bool, bool)>();
    prop_oneof![
        4 => text.prop_map(typed),
        2 => Just(Action::Enter),
        3 => flags.prop_map(|(forward, word, _)| Action::Delete { forward, word }),
        3 => flags.prop_map(|(forward, word, extend)| Action::Move { forward, word, extend }),
        // Deliberately includes places that do not exist.
        4 => (any_caret(), any_caret())
            .prop_map(|(anchor, focus)| Action::Select(Selection { anchor, focus })),
        1 => prop::sample::select(vec!["$", "$a/b^2", "# h", "- i"])
            .prop_map(|line| Action::InsertBlock(kind(line))),
        1 => Just(Action::DeleteBlocks),
        1 => any::<bool>().prop_map(|down| Action::MoveBlocks { down }),
        1 => (0..9usize).prop_map(|to| Action::MoveBlocksTo { to }),
    ]
}

proptest! {
    #[test]
    fn plt_02_random_edits_keep_the_state_valid(actions in prop::collection::vec(any_action(), 0..60)) {
        let first = at(&["start here", "$x^2+a/b", "- item"], t(0, 2));
        let mut history = History::new(first.clone());
        for action in actions {
            history.act(action);
            let state = history.state();
            for caret in [&state.selection.anchor, &state.selection.focus] {
                prop_assert_eq!(&state.valid(caret.clone()), caret);
            }
            let blocks = state.doc.blocks.iter().map(|block| (**block).clone()).collect();
            let saved = Document::from_saved(state.doc.settings, blocks, state.doc.next_id());
            prop_assert_eq!(saved.as_ref(), Some(&state.doc));
        }
        while history.can_undo() {
            history.undo();
        }
        prop_assert_eq!(&history.state().doc, &first.doc);
    }
}
