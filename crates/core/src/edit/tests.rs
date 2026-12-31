use super::*;
use crate::design::{Margins, Numbering, Paper, THEMES};
use crate::doc::{Format, Inline, MAX_COMMENT, OBJECT, Settings};
use crate::image::{Align, tests::png};
use crate::math::MathRow;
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
/// `!` is an image with a caption, and anything else is a paragraph.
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
    } else if let Some(caption) = line.strip_prefix('!') {
        BlockKind::Image {
            image: png(b""),
            style: ImageStyle::new(50, Align::Center),
            caption: Text::plain(caption),
        }
    } else if let Some(math) = line.strip_prefix('$') {
        BlockKind::from(math.parse::<MathRow>().unwrap())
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
            BlockKind::Math { row, .. } => format!("${row}"),
            BlockKind::Image { caption, .. } => format!("!{caption}"),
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
fn edt_02_a_word_or_a_block_is_selected() {
    let select = |state: State, action| {
        let selection = apply(&state, action).selection;
        (selection.anchor, selection.focus)
    };
    let text = |byte| at(&["$x", "one two."], t(1, byte));
    assert_eq!(select(text(5), Action::SelectWord), (t(1, 4), t(1, 7)));
    assert_eq!(select(text(8), Action::SelectWord), (t(1, 7), t(1, 8)));
    assert_eq!(select(text(5), Action::SelectBlock), (t(1, 0), t(1, 8)));
    let empty = at(&[""], t(0, 0));
    assert_eq!(select(empty, Action::SelectWord), (t(0, 0), t(0, 0)));
    // In math, everything in the same part.
    let step = Step {
        index: 0,
        part: crate::math::Part::Den,
    };
    let den = |index| {
        let path = vec![step];
        Caret::math(0, MathCaret { path, index })
    };
    let math = at(&["$a/(b+c)"], den(1));
    assert_eq!(select(math, Action::SelectWord), (den(0), den(3)));
}

#[test]
fn plt_02_a_preedit_shows_without_changing_the_state() {
    let original = state(&["abc"], t(0, 1), t(0, 2));
    let (shown, range) = with_preedit(&original, "に");
    assert_eq!(lines(&shown), ["aにc"]);
    assert_eq!(range, 1..4);
    assert_eq!(lines(&original), ["abc"]);
    let math = at(&["$x"], m(0, 1));
    assert_eq!(with_preedit(&math, "に"), (math, 0..0));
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

fn formats(state: &State, block: usize) -> Vec<(String, Format)> {
    let runs = state.doc.blocks[block].kind.text().unwrap().runs();
    let pairs = runs
        .iter()
        .map(|run| (run.text.clone(), run.format.clone()));
    pairs.collect()
}

fn with(marks: &[Mark]) -> Format {
    let mut format = Format::default();
    marks.iter().for_each(|mark| mark.set(&mut format, true));
    format
}

const ALL_MARKS: [Mark; 6] = [
    Mark::Bold,
    Mark::Italic,
    Mark::Underline,
    Mark::Code,
    Mark::Subscript,
    Mark::Superscript,
];

#[test]
fn txt_01_marks_switch_on_and_off_over_blocks() {
    for mark in ALL_MARKS {
        let start = state(&["abcd", "$x", "ef"], t(0, 2), t(2, 1));
        assert!(!start.has_mark(mark));
        let on = apply(&start, Action::ToggleMark(mark));
        assert!(on.has_mark(mark));
        assert_eq!(on.selection, start.selection);
        let first = [("ab".into(), with(&[])), ("cd".into(), with(&[mark]))];
        assert_eq!(formats(&on, 0), first);
        let last = [("e".into(), with(&[mark])), ("f".into(), with(&[]))];
        assert_eq!(formats(&on, 2), last);
        // Partly marked text becomes marked first.
        let more = Selection {
            anchor: t(0, 0),
            focus: t(0, 4),
        };
        let more = apply(&on, Action::Select(more));
        assert!(!more.has_mark(mark));
        let all = apply(&more, Action::ToggleMark(mark));
        assert_eq!(formats(&all, 0), [("abcd".into(), with(&[mark]))]);
        let off = apply(&all, Action::ToggleMark(mark));
        assert_eq!(formats(&off, 0), [("abcd".into(), with(&[]))]);
    }
    // Text cannot be raised and lowered at once.
    assert_eq!(
        with(&[Mark::Subscript, Mark::Superscript]),
        with(&[Mark::Superscript])
    );
}

#[test]
fn txt_01_a_mark_without_selection_is_for_the_next_text() {
    let start = at(&["ab"], t(0, 2));
    let bold = apply(&start, Action::ToggleMark(Mark::Bold));
    assert!(bold.has_mark(Mark::Bold));
    let both = apply(&bold, Action::ToggleMark(Mark::Italic));
    let typed_text = apply(&apply(&both, typed("c")), typed("d"));
    let expected = [
        ("ab".into(), with(&[])),
        ("cd".into(), with(&[Mark::Bold, Mark::Italic])),
    ];
    assert_eq!(formats(&typed_text, 0), expected);
    // Moving the caret forgets it.
    let moved = apply(&apply(&bold, LEFT), RIGHT);
    assert!(!moved.has_mark(Mark::Bold));
    assert!(!at(&["$x"], m(0, 0)).has_mark(Mark::Bold));
}

#[test]
fn txt_01_links_are_set_changed_and_removed() {
    let set = |state: &State, address: Option<&str>| {
        apply(state, Action::SetLink(address.map(str::to_owned)))
    };
    let start = state(&["see here now"], t(0, 4), t(0, 8));
    let linked = set(&start, Some("https://a"));
    assert_eq!(formats(&linked, 0)[1].1.link.as_deref(), Some("https://a"));
    // Part of it in bold is still one link, found from both ends and inside.
    let part = Selection {
        anchor: t(0, 5),
        focus: t(0, 6),
    };
    let part = apply(&linked, Action::Select(part));
    let part = apply(&part, Action::ToggleMark(Mark::Bold));
    let caret = |byte| apply(&part, Action::Select(Selection::caret(t(0, byte))));
    for (byte, inside) in [(3, false), (4, true), (6, true), (8, true), (9, false)] {
        assert_eq!(caret(byte).link().is_some(), inside, "{byte}");
    }
    let changed = set(&caret(6), Some("mailto:b@c"));
    assert_eq!(formats(&changed, 0).len(), 5);
    assert_eq!(changed.link(), Some("mailto:b@c"));
    let removed = set(&changed, None);
    assert!(formats(&removed, 0).iter().all(|(_, f)| f.link.is_none()));
    // With nothing to link, the address becomes the text.
    let inserted = set(&at(&["ab"], t(0, 1)), Some("https://a"));
    assert_eq!(lines(&inserted), ["ahttps://ab"]);
    assert_eq!(inserted.selection.focus, t(0, 10));
    assert_eq!(at(&["$x"], m(0, 0)).link(), None);
}

#[test]
fn sec_09_a_link_to_anything_else_is_refused() {
    let start = state(&["here"], t(0, 0), t(0, 4));
    let link = Action::SetLink(Some("file:///etc/passwd".into()));
    assert_eq!(apply(&start, link), start);
}

#[test]
fn txt_01_blocks_change_kind_and_back() {
    let start = || state(&["a", "$x", "- b"], t(0, 0), t(2, 1));
    let heading = Action::SetTextKind(TextKind::Heading(1));
    let headings = apply(&start(), heading.clone());
    assert_eq!(lines(&headings), ["# a", "$x", "# b"]);
    assert_eq!(headings.selection, start().selection);
    assert_eq!(lines(&apply(&headings, heading)), ["a", "$x", "b"]);
    let numbered = Action::SetTextKind(TextKind::List { ordered: true });
    assert_eq!(lines(&apply(&start(), numbered)), ["1. a", "$x", "1. b"]);
    let paragraph = Action::SetTextKind(TextKind::Paragraph);
    assert_eq!(lines(&apply(&headings, paragraph)), ["a", "$x", "b"]);
    // Only levels 1 to 4 exist.
    let deep = apply(&start(), Action::SetTextKind(TextKind::Heading(9)));
    let kind = TextKind::of(&deep.doc.blocks[0].kind);
    assert_eq!(kind, Some(TextKind::Heading(4)));
}

#[test]
fn txt_02_list_items_nest_one_level_at_a_time() {
    let depths = |state: &State| -> Vec<u8> {
        let blocks = state.doc.blocks.iter();
        blocks
            .map(|block| match block.kind {
                BlockKind::ListItem { depth, .. } => depth,
                _ => 99,
            })
            .collect()
    };
    let deeper = Action::Indent { deeper: true };
    let out = Action::Indent { deeper: false };
    let list = ["- a", "- b", "- c", "text"];
    // The first item of a list has nothing to go under.
    let mut state = state(&list, t(0, 0), t(3, 0));
    state = apply(&state, deeper.clone());
    assert_eq!(depths(&state), [0, 1, 1, 99]);
    state = apply(&state, Action::Select(Selection::caret(t(2, 1))));
    state = apply(&apply(&state, deeper.clone()), deeper);
    assert_eq!(depths(&state), [0, 1, 2, 99]);
    // Another kind of list keeps the depth.
    let numbered = Action::SetTextKind(TextKind::List { ordered: true });
    assert_eq!(depths(&apply(&state, numbered)), [0, 1, 2, 99]);
    // Enter on an empty item goes out level by level.
    state = apply(&state, BACKSPACE);
    for expected in [1, 0, 99] {
        state = apply(&state, Action::Enter);
        assert_eq!(depths(&state)[2], expected);
    }
    assert_eq!(depths(&apply(&state, out)), [0, 1, 99, 99]);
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

pub(crate) fn any_action() -> impl Strategy<Value = Action> {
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
        "\t",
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
        1 => prop::sample::select(vec!["$", "$a/b^2", "# h", "- i", "!", "!cap"])
            .prop_map(|line| Action::InsertBlock(kind(line))),
        1 => Just(Action::DeleteBlocks),
        1 => Just(Action::SelectWord),
        1 => Just(Action::SelectBlock),
        1 => any::<bool>().prop_map(|down| Action::MoveBlocks { down }),
        1 => (0..9usize).prop_map(|to| Action::MoveBlocksTo { to }),
        1 => prop::sample::select(ALL_MARKS.to_vec()).prop_map(Action::ToggleMark),
        1 => prop::sample::select(vec![Inline::math("a/b"), Inline::value("MS")])
            .prop_map(|inline| Action::SetInline(inline.unwrap())),
        1 => prop::sample::select(vec![None, Some("https://a".to_owned())])
            .prop_map(Action::SetLink),
        1 => prop::sample::select(vec![
            TextKind::Paragraph, TextKind::Heading(2), TextKind::List { ordered: true },
        ]).prop_map(Action::SetTextKind),
        1 => any::<bool>().prop_map(|deeper| Action::Indent { deeper }),
        1 => any::<bool>().prop_map(|forward| Action::NextSlot { forward }),
        1 => any::<bool>().prop_map(|forward| Action::Tab { forward }),
        1 => prop::sample::select(vec!["a", "# h\n- i", "$$x$$", "b\n$$y$$\nc", "$$/$$", ""])
            .prop_map(|text| Action::Paste(crate::markdown::read(text))),
        1 => prop::sample::select(vec![vec!["!cap"], vec!["!", "a"], vec!["a", "!b", "c"]])
            .prop_map(|lines| Action::Paste(lines.into_iter().map(kind).collect())),
        1 => (0..200u8).prop_map(|width| {
            Action::SetImageStyle(ImageStyle { width, align: Align::Right })
        }),
        1 => prop::sample::select(vec![Template::Fraction, Template::Sum, Template::Unit])
            .prop_map(Action::InsertTemplate),
        1 => prop::sample::select(vec![UnitSystem::Si, UnitSystem::UsCustomary])
            .prop_map(Action::SetUnits),
        1 => (1..5u64).prop_map(|id| Action::SetInline(Inline::Reference(BlockId(id)))),
        // The second target does not exist.
        1 => prop::sample::select(vec![1, 500]).prop_map(|id| {
            let inline = Some(Inline::Reference(BlockId(id)));
            let text = Text::with_format("\u{FFFC}", Format { inline, ..Format::default() });
            Action::Paste(vec![BlockKind::Paragraph(text)])
        }),
        1 => any::<bool>().prop_map(Action::SetNumbered),
        2 => (0..7usize).prop_map(Action::ToggleCollapsed),
        1 => any::<bool>().prop_map(Action::SetExcluded),
        1 => prop::sample::select(vec!["", " Eq.\n3-68 "])
            .prop_map(|text| Action::SetComment(text.into())),
        1 => any::<(bool, bool, Option<u8>)>().prop_map(|(equations, figures, sections)| {
            Action::SetNumbering(Numbering { equations, figures, sections })
        }),
        2 => Just(Action::TogglePageBreak),
        1 => prop::sample::select(THEMES.to_vec())
            .prop_map(|(_, theme)| Action::SetTheme(theme)),
        1 => any::<(bool, u32)>().prop_map(|(is_landscape, left)| {
            let margins = Margins { left, ..PageSetup::default().margins };
            Action::SetPage(PageSetup { paper: Paper::A4, is_landscape, margins })
        }),
    ]
}

#[test]
fn sty_02_page_and_theme_are_steps_to_undo() {
    let mut history = History::new(at(&["a"], t(0, 1)));
    let (_, theme) = THEMES[1];
    history.act(Action::SetTheme(theme));
    let page = PageSetup {
        is_landscape: true,
        ..PageSetup::default()
    };
    history.act(Action::SetPage(page));
    let design = history.state().doc.design;
    assert_eq!((design.theme, design.page), (theme, page));
    history.undo();
    assert_eq!(history.state().doc.design.page, PageSetup::default());
    history.undo();
    assert_eq!(history.state().doc.design, Design::default());
}

/// The blocks as `lines` gives them, with `|` for a page break above.
fn paged(state: &State) -> Vec<String> {
    let blocks = lines(state).into_iter().zip(&state.doc.blocks);
    let mark = |starts_page| if starts_page { "|" } else { "" };
    blocks
        .map(|(line, block)| format!("{}{line}", mark(block.starts_page)))
        .collect()
}

#[test]
fn sty_07_a_page_break_splits_text_and_moves_whole_blocks() {
    for (blocks, caret, expected) in [
        (&["ab", "c"][..], t(0, 1), &["a", "|b", "c"][..]),
        (&["ab", "c"], t(1, 0), &["ab", "|c"]),
        (&["ab"], t(0, 2), &["ab", "|"]),
        // Above the first block it leaves an empty page.
        (&["ab"], t(0, 0), &["", "|ab"]),
        (&["$x"], m(0, 0), &["", "|$x"]),
        (&["a", "$x"], m(1, 0), &["a", "|$x"]),
        (&["a", "!b"], t(1, 0), &["a", "|!b"]),
        (&["a", "# bc"], t(1, 1), &["a", "# b", "|c"]),
        (&["a", "- "], t(1, 0), &["a", "|- "]),
    ] {
        let after = apply(&at(blocks, caret), Action::TogglePageBreak);
        assert_eq!(paged(&after), expected);
        assert!(after.is_at_page_break());
        // The same command takes it away again.
        let without = apply(&after, Action::TogglePageBreak);
        assert_eq!(lines(&without), lines(&after));
        assert!(without.doc.blocks.iter().all(|block| !block.starts_page));
        // And so does Backspace, before it changes anything else.
        assert_eq!(apply(&after, BACKSPACE), without);
    }
}

#[test]
fn sty_07_page_breaks_stay_where_they_are_in_other_edits() {
    let broken = |blocks: &[&str], block: usize| {
        let mut state = at(blocks, t(0, 0));
        state.selection = Selection::caret(state.start_of(block));
        apply(&state, Action::TogglePageBreak)
    };
    let go =
        |state: &State, anchor, focus| apply(state, Action::Select(Selection { anchor, focus }));
    let state = broken(&["ab", "# cd", "ef"], 1);
    // Delete at the end of the page removes only the break.
    let end = go(&state, t(0, 2), t(0, 2));
    assert_eq!(paged(&apply(&end, DELETE)), ["ab", "# cd", "ef"]);
    // Enter makes room below the break.
    let entered = apply(&state, Action::Enter);
    assert_eq!(paged(&entered), ["ab", "|", "# cd", "ef"]);
    let across = go(&state, t(0, 1), t(1, 1));
    assert_eq!(paged(&apply(&across, BACKSPACE)), ["ad", "ef"]);
    let below = go(&state, t(1, 1), t(2, 1));
    assert_eq!(paged(&apply(&below, BACKSPACE)), ["ab", "|# cf"]);
    let moved = apply(&state, Action::MoveBlocks { down: true });
    assert_eq!(paged(&moved), ["ab", "ef", "|# cd"]);
    // An empty paragraph below the break gives it to what takes its place.
    let state = broken(&["ab", "", "cd"], 1);
    assert_eq!(paged(&apply(&state, DELETE)), ["ab", "|cd"]);
    let paste = Action::Paste(vec![kind("# x"), kind("y")]);
    assert_eq!(paged(&apply(&state, paste)), ["ab", "|# x", "y", "cd"]);
    let insert = Action::InsertBlock(kind("$x"));
    assert_eq!(paged(&apply(&state, insert)), ["ab", "|$x", "cd"]);
    let state = broken(&["ab", "", "$x"], 1);
    assert_eq!(paged(&apply(&state, DELETE)), ["ab", "|$x"]);
}

#[test]
fn img_02_a_caption_is_edited_like_text() {
    check(at(&["!ab"], t(0, 1)), typed("x"), &["!axb"], t(0, 2));
    check(at(&["!ab"], t(0, 1)), Action::Enter, &["!a", "b"], t(1, 0));
    check(at(&["!"], t(0, 0)), Action::Enter, &["!", ""], t(1, 0));
    // At the start of a caption, Enter makes room above.
    check(at(&["!ab"], t(0, 0)), Action::Enter, &["", "!ab"], t(1, 0));
    let paste = Action::Paste(vec![kind("x")]);
    check(at(&["!ab"], t(0, 1)), paste, &["!axb"], t(0, 2));
    let bold = apply(
        &state(&["!ab"], t(0, 0), t(0, 2)),
        Action::ToggleMark(Mark::Bold),
    );
    assert!(bold.has_mark(Mark::Bold));
    // An image cannot become a heading.
    let heading = Action::SetTextKind(TextKind::Heading(1));
    check(at(&["!ab"], t(0, 1)), heading, &["!ab"], t(0, 1));
    check(at(&["!#"], t(0, 1)), typed(" "), &["!# "], t(0, 2));
}

#[test]
fn img_02_captions_do_not_join_other_text() {
    check(at(&["!a", "b"], t(1, 0)), BACKSPACE, &["!a", "b"], t(0, 1));
    check(at(&["!a", ""], t(1, 0)), BACKSPACE, &["!a"], t(0, 1));
    check(at(&["!a", "b"], t(0, 1)), DELETE, &["!a", "b"], t(1, 0));
    check(at(&["a", "!b"], t(0, 1)), DELETE, &["a", "!b"], t(1, 0));
    check(at(&["", "!b"], t(0, 0)), DELETE, &["!b"], t(0, 0));
    check(at(&["a", "!b"], t(1, 0)), BACKSPACE, &["a", "!b"], t(0, 1));
    // Without a caption, Backspace deletes the image.
    check(at(&["a", "!"], t(1, 0)), BACKSPACE, &["a", ""], t(1, 0));
}

#[test]
fn edt_02_a_selection_deletes_the_images_in_it() {
    let lines = ["ab", "!cd", "ef"];
    let deleted = |anchor, focus, expected: &[&str], caret| {
        check(state(&lines, anchor, focus), DELETE, expected, caret);
    };
    deleted(t(0, 1), t(2, 1), &["af"], t(0, 1));
    deleted(t(0, 1), t(1, 1), &["ad", "ef"], t(0, 1));
    // From the middle of a caption, the image stays, and its caption stays alone.
    deleted(t(1, 1), t(2, 1), &["ab", "!c", "f"], t(1, 1));
    deleted(t(1, 1), t(2, 2), &["ab", "!c"], t(1, 1));
    // From its start, the image goes too.
    deleted(t(1, 0), t(2, 1), &["ab", "f"], t(1, 0));
    let all = state(&["!a", "!b"], t(0, 0), t(1, 1));
    check(all, DELETE, &[""], t(0, 0));
    let math = state(&["$x", "!ab"], m(0, 0), t(1, 1));
    check(math, DELETE, &["b"], t(0, 0));
    let images = state(&["!ab", "!cd"], t(0, 1), t(1, 1));
    check(images, DELETE, &["!a", "d"], t(0, 1));
}

#[test]
fn edt_04_images_are_copied_and_pasted() {
    let copied = |state: &State| {
        let clip = state.copied().unwrap();
        let doc = Document::new(Settings::default(), clip.blocks);
        (lines(&State::new(doc)), clip.text)
    };
    let text = |lines: &[&str]| {
        lines
            .iter()
            .map(|&line| line.to_owned())
            .collect::<Vec<_>>()
    };
    // With nothing selected, the image at the caret.
    let image = at(&["!ab"], t(0, 1));
    assert!(image.can_copy() && !at(&["ab"], t(0, 1)).can_copy());
    assert_eq!(copied(&image), (text(&["!ab"]), "![ab]()".into()));
    // Selected letters of a caption are only text.
    let letters = state(&["!ab"], t(0, 0), t(0, 2));
    assert_eq!(copied(&letters), (text(&["ab"]), "ab".into()));
    let across = state(&["!ab", "cd", "!ef"], t(0, 0), t(2, 1));
    assert_eq!(copied(&across).0, text(&["!ab", "cd", "!e"]));
    let across = state(&["!ab", "cd"], t(0, 1), t(1, 1));
    assert_eq!(copied(&across).0, text(&["b", "c"]));

    let paste = |lines: &[&str]| Action::Paste(lines.iter().map(|line| kind(line)).collect());
    check(
        at(&["ab"], t(0, 1)),
        paste(&["!x"]),
        &["a", "!x", "b"],
        t(1, 1),
    );
    check(at(&[""], t(0, 0)), paste(&["!x"]), &["!x"], t(0, 1));
    let expected = ["!a", "x", "yb"];
    check(
        at(&["!ab"], t(0, 1)),
        paste(&["x", "y"]),
        &expected,
        t(2, 1),
    );
}

#[test]
fn img_03_size_and_place_apply_to_the_selected_images() {
    let before = state(&["!a", "b", "!c"], t(0, 0), t(2, 0));
    let style = ImageStyle {
        width: 1,
        align: Align::Right,
    };
    let after = apply(&before, Action::SetImageStyle(style));
    let styles: Vec<_> = after.doc.blocks.iter().map(|b| b.kind.image()).collect();
    let expected = ImageStyle::new(5, Align::Right);
    assert_eq!(styles[0].unwrap().1, &expected);
    assert_eq!(styles[2].unwrap().1, &expected);
    assert_eq!(expected.width, 5);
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
                prop_assert!(!state.doc.hidden()[caret.block]);
            }
            let blocks = state.doc.blocks.iter().map(|block| (**block).clone()).collect();
            let saved = Document::from_saved(
                state.doc.settings, state.doc.design, state.doc.info.clone(), blocks, state.doc.next_id());
            prop_assert_eq!(saved.as_ref(), Some(&state.doc));
        }
        while history.can_undo() {
            history.undo();
        }
        prop_assert_eq!(&history.state().doc, &first.doc);
    }
}

#[test]
fn sty_04_a_reference_stands_beside_math_and_is_changed_by_another() {
    let start = at(&["ab", "$x", "$y"], t(0, 1));
    let ids: Vec<_> = start.doc.blocks.iter().map(|block| block.id).collect();
    let set = |state: &State, inline| apply(state, Action::SetInline(inline));
    let math = set(&start, Inline::math("z").unwrap());
    let both = set(&math, Inline::Reference(ids[1]));
    assert_eq!(lines(&both)[0], format!("a{OBJECT}{OBJECT}b"));
    assert_eq!(
        both.doc.blocks[0].kind.references().collect::<Vec<_>>(),
        [ids[1]]
    );
    // The caret is after the reference.
    let changed = apply(
        &both,
        Action::Move {
            forward: true,
            word: false,
            extend: false,
        },
    );
    let changed = apply(&changed, LEFT);
    let changed = set(&changed, Inline::Reference(ids[2]));
    assert_eq!(lines(&changed)[0], lines(&both)[0]);
    assert_eq!(
        changed.doc.blocks[0].kind.references().collect::<Vec<_>>(),
        [ids[2]]
    );
    // A block that is not there cannot be chosen.
    assert_eq!(set(&start, Inline::Reference(BlockId(99))), start);
}

#[test]
fn sty_04_a_copied_reference_never_leads_to_a_new_block() {
    let start = at(&["a", "$x"], t(0, 1));
    let format = Format {
        inline: Some(Inline::Reference(BlockId(7))),
        ..Format::default()
    };
    let text = Text::with_format("\u{FFFC}", format);
    let mut state = apply(&start, Action::Paste(vec![BlockKind::Paragraph(text)]));
    for _ in 0..8 {
        state = apply(&state, Action::Enter);
    }
    assert!(state.doc.blocks.iter().all(|block| block.id != BlockId(7)));
    assert_eq!(crate::numbering::broken_references(&state.doc), 1);
}

/// The lines that are not hidden.
fn shown(state: &State) -> Vec<String> {
    let lines = lines(state).into_iter().zip(state.doc.hidden());
    let lines = lines.filter(|(_, is_hidden)| !is_hidden);
    lines.map(|(line, _)| line).collect()
}

#[test]
fn sty_05_a_collapsed_heading_hides_its_section() {
    // `# ` is heading 1. The third one is made deeper.
    let mut start = at(&["a", "# b", "c", "# d", "e", "# f", "g"], t(4, 1));
    if let BlockKind::Heading { level, .. } = start.kind_mut(3) {
        *level = 2;
    }
    let toggle = |state: &State, block| apply(state, Action::ToggleCollapsed(block));
    let deep = toggle(&start, 3);
    assert_eq!(shown(&deep), ["a", "# b", "c", "# d", "# f", "g"]);
    // The caret does not stay in it.
    assert_eq!(deep.selection, Selection::caret(t(3, 1)));
    let both = toggle(&deep, 1);
    assert_eq!(shown(&both), ["a", "# b", "# f", "g"]);
    // The section inside is as it was.
    assert_eq!(shown(&toggle(&both, 1)), shown(&deep));
    // Text has no section, and one with nothing in it cannot be collapsed.
    assert_eq!(toggle(&start, 0), start);
    let empty = at(&["# a", "# b"], t(0, 0));
    assert_eq!(toggle(&toggle(&empty, 0), 1), empty);
    assert_eq!(toggle(&start, 99), start);
}

#[test]
fn sty_05_the_caret_goes_past_a_collapsed_section_or_opens_it() {
    let closed = |caret: Caret| {
        let start = at(&["# a", "bc", "# d", "e"], caret);
        apply(&start, Action::ToggleCollapsed(0))
    };
    let above = closed(t(0, 1));
    assert_eq!(apply(&above, RIGHT).selection, Selection::caret(t(2, 0)));
    assert_eq!(
        apply(&closed(t(2, 0)), LEFT).selection,
        Selection::caret(t(0, 1))
    );
    // Whatever would act on the hidden text shows it first.
    let all = ["# a", "bc", "# d", "e"];
    let deleted = apply(&above, DELETE);
    assert_eq!(
        (shown(&deleted), deleted.selection),
        (all.map(String::from).to_vec(), above.selection.clone())
    );
    let jumped = apply(&above, Action::Select(Selection::caret(t(1, 1))));
    assert_eq!(shown(&jumped), all);
    assert_eq!(
        shown(&apply(&above, Action::Enter)),
        ["# a", "", "bc", "# d", "e"]
    );
    assert_eq!(
        shown(&apply(
            &closed(t(2, 0)),
            Action::SetTextKind(TextKind::Heading(1))
        )),
        ["# a", "bc", "d", "e"]
    );
    let plain = apply(&closed(t(0, 0)), BACKSPACE);
    assert_eq!(shown(&plain), ["a", "bc", "# d", "e"]);
    assert!(!plain.doc.blocks[0].is_collapsed);
}

#[test]
fn sty_05_a_collapsed_section_is_moved_and_deleted_as_one() {
    let start = at(&["x", "# a", "b", "# c", "d", "# e"], t(1, 1));
    let closed = apply(&start, Action::ToggleCollapsed(1));
    let closed = apply(&closed, Action::ToggleCollapsed(3));
    let down = apply(&closed, Action::MoveBlocks { down: true });
    assert_eq!(lines(&down), ["x", "# c", "d", "# a", "b", "# e"]);
    assert_eq!(shown(&down), ["x", "# c", "# a", "# e"]);
    assert_eq!(apply(&down, Action::MoveBlocks { down: false }), closed);
    // Dropped between a heading and what it hides, it goes below both.
    let dropped = apply(&closed, Action::MoveBlocksTo { to: 4 });
    assert_eq!(lines(&dropped), lines(&down));
    let deleted = apply(&closed, Action::DeleteBlocks);
    assert_eq!(lines(&deleted), ["x", "# c", "d", "# e"]);
    assert_eq!(shown(&deleted), ["x", "# c", "# e"]);
    let excluded = apply(&closed, Action::SetExcluded(true));
    let left_out = |state: &State| {
        let blocks = state.doc.blocks.iter();
        blocks.map(|block| block.is_excluded).collect::<Vec<_>>()
    };
    assert_eq!(
        left_out(&excluded),
        [false, true, true, false, false, false]
    );
    assert_eq!(apply(&excluded, Action::SetExcluded(false)), closed);
}

#[test]
fn sty_05_the_rest_of_an_excluded_text_stays_excluded() {
    let start = apply(&at(&["abcd", "e"], t(0, 2)), Action::SetExcluded(true));
    let kinds = || vec![kind("x"), kind("$y"), kind("z")];
    for (action, expected) in [
        (Action::Enter, vec![true, true, false]),
        (Action::Paste(kinds()), vec![true, true, true, false]),
    ] {
        let after = apply(&start, action);
        let blocks = after.doc.blocks.iter();
        assert_eq!(blocks.map(|b| b.is_excluded).collect::<Vec<_>>(), expected);
    }
}

#[test]
fn sty_05_an_excluded_block_leaves_no_gap_in_the_numbers() {
    let start = at(&["$a", "$b", "$c", "1. x", "1. y", "1. z"], m(1, 0));
    let mut state = apply(&start, Action::SetExcluded(true));
    state = apply(&state, Action::Select(Selection::caret(t(4, 0))));
    state = apply(&state, Action::SetExcluded(true));
    state.doc.design.numbering.equations = true;
    let numbers = crate::numbering::numbers(&state.doc).into_iter();
    let own: Vec<_> = numbers.map(|n| n.own.unwrap_or_default()).collect();
    assert_eq!(own, ["(1)", "", "(2)", "1.", "", "2."]);
}

#[test]
fn sty_08_an_equation_has_a_comment() {
    let start = at(&["a", "$x", "$y"], m(1, 1));
    let comment = |state: &State, block: usize| {
        let comment = state.doc.blocks[block].kind.comment();
        comment.map(str::to_owned)
    };
    let set = |state: &State, text: &str| apply(state, Action::SetComment(text.into()));
    let after = set(&start, " Shigley's,\nEq. 3-68 ");
    assert_eq!(comment(&after, 1).as_deref(), Some("Shigley's,Eq. 3-68"));
    assert_eq!(comment(&after, 2).as_deref(), Some(""));
    let long = set(&start, &"é".repeat(2 * MAX_COMMENT));
    assert_eq!(comment(&long, 1).unwrap().chars().count(), MAX_COMMENT);
    // It stays when the math changes, and goes along with a copy of the block.
    let typed = apply(&after, typed("+1"));
    assert_eq!(comment(&typed, 1), comment(&after, 1));
    let clip = apply(&after, Action::SelectAll).copied().unwrap();
    let pasted = apply(&after, Action::Paste(clip.blocks));
    let comments = pasted
        .doc
        .blocks
        .iter()
        .filter_map(|block| block.kind.comment());
    assert_eq!(comments.filter(|comment| !comment.is_empty()).count(), 2);
    assert_eq!(set(&after, " "), start);
    // Text has none.
    let text = at(&["a", "$x"], t(0, 0));
    assert_eq!(set(&text, "b"), text);
}

#[test]
fn edt_04_a_copied_reference_is_words_elsewhere() {
    let mut start = at(&["see ", "$x"], t(0, 4));
    start.doc.design.numbering.equations = true;
    let id = start.doc.blocks[1].id;
    let state = apply(&start, Action::SetInline(Inline::Reference(id)));
    let clip = apply(&state, Action::SelectBlock).copied().unwrap();
    assert_eq!(clip.text, "see Equation (1)");
    assert!(clip.has_references());
    assert_eq!(clip.blocks, [state.doc.blocks[0].kind.clone()]);
}

#[test]
fn mth_01_typing_in_math_builds_structures() {
    let start = at(&["$"], m(0, 0));
    let stress = apply(&start, typed("sigma_max:=F/A"));
    assert_eq!(lines(&stress), ["$σ_max:=F/A"]);
    // Right leaves the denominator, and Tab does too.
    for action in [RIGHT, Action::NextSlot { forward: true }] {
        let after = apply(&apply(&stress, action), typed("+3 k"));
        assert_eq!(lines(&after), ["$σ_max:=F/A+3{k}"]);
        assert_eq!(after.unit_word().as_deref(), Some("k"));
        let after = apply(&after, Action::CompleteUnit("kN".into()));
        assert_eq!(lines(&after), ["$σ_max:=F/A+3{kN}"]);
    }
    // Typing replaces a selection, also of a whole structure.
    let selected = state(&["$a+b/c"], m(0, 2), m(0, 3));
    assert_eq!(lines(&apply(&selected, typed("d"))), ["$a+d"]);
}

#[test]
fn mth_01_right_and_enter_end_a_greek_name() {
    let state = at(&["$2*pi"], m(0, 4));
    check(state.clone(), RIGHT, &["$2*π"], m(0, 3));
    check(state, Action::Enter, &["$2*π", "$"], m(1, 0));
}

#[test]
fn edt_06_a_structure_can_be_inserted_anywhere() {
    let insert = Action::InsertTemplate(Template::SquareRoot);
    let state = apply(&at(&["ab"], t(0, 1)), insert.clone());
    assert_eq!(lines(&apply(&state, typed("x"))), ["ab", "$√(x)"]);
    let state = apply(&at(&["$2*"], m(0, 2)), insert);
    assert_eq!(lines(&apply(&state, typed("x"))), ["$2*√(x)"]);
}

#[test]
fn edt_03_math_edits_can_be_undone() {
    let mut history = History::new(at(&["$"], m(0, 0)));
    history.act(typed("x"));
    history.act(typed("/"));
    history.act(typed("2"));
    history.act(BACKSPACE);
    assert_eq!(lines(history.state()), ["$x/()"]);
    history.undo();
    assert_eq!(lines(history.state()), ["$x/2"]);
    history.undo();
    assert_eq!(lines(history.state()), ["$"]);
    history.redo();
    assert_eq!(lines(history.state()), ["$x/2"]);
}

#[test]
fn mth_01_undo_takes_back_an_equals_that_went_to_the_end() {
    let step = Step {
        index: 0,
        part: crate::math::Part::Den,
    };
    let caret = MathCaret {
        path: vec![step],
        index: 1,
    };
    let start = at(&["$F/A"], Caret::math(0, caret));
    let mut history = History::new(start.clone());
    history.act(typed("="));
    assert_eq!(*history.state(), at(&["$F/A="], m(0, 2)));
    history.undo();
    assert_eq!(*history.state(), start);
}

/// Types one character at a time.
fn type_keys(history: &mut History, text: &str) {
    for c in text.chars() {
        history.act(typed(&c.to_string()));
    }
}

#[test]
fn txt_05_typed_prefixes_change_the_block() {
    for (keys, expected) in [
        ("# a", "# a"),
        ("- a", "- a"),
        ("* a", "- a"),
        ("1. a", "1. a"),
        ("12. a", "1. a"),
        ("##### a", "##### a"),
        ("a - b", "a - b"),
        ("-a", "-a"),
    ] {
        let mut history = History::new(at(&[""], t(0, 0)));
        type_keys(&mut history, keys);
        assert_eq!(lines(history.state()), [expected], "{keys}");
    }
    let mut history = History::new(at(&[""], t(0, 0)));
    type_keys(&mut history, "### ");
    assert_eq!(
        TextKind::of(history.state().focus_kind()),
        Some(TextKind::Heading(3))
    );
    // One Undo brings back what was typed, and typing goes on from there.
    history.undo();
    assert_eq!(lines(history.state()), ["### "]);
    type_keys(&mut history, "a");
    assert_eq!(lines(history.state()), ["### a"]);
    // Only in a paragraph.
    let mut history = History::new(at(&["# "], t(0, 0)));
    type_keys(&mut history, "- a");
    assert_eq!(lines(history.state()), ["# - a"]);
}

#[test]
fn txt_05_typed_marks_change_the_format() {
    let written = |keys: &str| {
        let mut history = History::new(at(&[""], t(0, 0)));
        type_keys(&mut history, keys);
        let blocks = &history.state().doc.blocks;
        let text = blocks[0].kind.text().unwrap();
        let runs = text.runs().iter().map(|run| {
            let marks = ALL_MARKS.iter().filter(|mark| mark.is_on(&run.format));
            let marks: Vec<_> = marks.map(|mark| format!("{mark:?}")).collect();
            let link = run.format.link.clone().unwrap_or_default();
            format!("{}{link}:{}", marks.join("+"), run.text)
        });
        runs.collect::<Vec<_>>().join("|")
    };
    assert_eq!(written("a **b c** d"), ":a |Bold:b c|: d");
    assert_eq!(written("a *b* c"), ":a |Italic:b|: c");
    assert_eq!(
        written("*a **b** c* d"),
        "Italic:a |Bold+Italic:b|Italic: c|: d"
    );
    assert_eq!(written("`a*b*` c"), "Code:a*b*|: c");
    assert_eq!(written("[a](https://b.c) d"), "https://b.c:a|: d");
    // Not Markdown.
    for keys in [
        "2*3*4",
        "a * b*",
        "**",
        "****",
        "* a*b",
        "[a](ftp://b)",
        "[](https://b.c)",
        "f(x)",
    ] {
        let expected = keys.strip_prefix("* ").unwrap_or(keys);
        assert_eq!(written(keys), format!(":{expected}"), "{keys}");
    }
}

#[test]
fn edt_04_copied_blocks_are_pasted_unchanged() {
    let doc = ["# one", "two", "$x/2", "- three"];
    let whole = apply(&at(&doc, t(0, 0)), Action::SelectAll);
    let clip = whole.copied().unwrap();
    assert_eq!(clip.text, "# one\n\ntwo\n\n$$x/2$$\n\n- three");
    let paste = |state: &State, clip: &Clip| {
        let read = state.read_clip(&clip.text).unwrap();
        assert_eq!(read, clip.blocks);
        lines(&apply(state, Action::Paste(read)))
    };
    assert_eq!(paste(&at(&[""], t(0, 0)), &clip), doc);
    assert_eq!(paste(&whole, &clip), doc);
    // In the middle of text, the first and last join what is there.
    let middle = paste(&at(&["ab"], t(0, 1)), &clip);
    assert_eq!(middle, ["aone", "two", "$x/2", "- threeb"]);
    // Parts of blocks are paragraphs.
    let clip = state(&doc, t(0, 1), t(1, 1)).copied().unwrap();
    assert_eq!(clip.text, "ne\n\nt");
    assert_eq!(at(&doc, t(0, 1)).copied(), None);
}

#[test]
fn edt_04_text_is_pasted_at_the_caret() {
    let paste = |state: State, text: &str, expected: &[&str], caret| {
        let read = state.read_clip(text).unwrap();
        check(state, Action::Paste(read), expected, caret);
    };
    paste(at(&["ab"], t(0, 1)), "X", &["aXb"], t(0, 2));
    paste(at(&["# "], t(0, 0)), "X", &["# X"], t(0, 1));
    paste(at(&["ab"], t(0, 1)), "X\n\nY", &["aX", "Yb"], t(1, 1));
    paste(at(&["ab"], t(0, 1)), "$$x$$", &["a", "$x", "b"], m(1, 1));
    paste(at(&["", "c"], t(0, 0)), "$$x$$", &["$x", "c"], m(0, 1));
    paste(
        state(&["ab", "cd"], t(0, 1), t(1, 1)),
        "X",
        &["aXd"],
        t(0, 2),
    );
    paste(at(&["ab"], t(0, 1)), "", &["ab"], t(0, 1));
    // Other programs get plain text as it is, without backslashes.
    let clip = state(&["a*b*c"], t(0, 0), t(0, 4)).copied().unwrap();
    assert_eq!(clip.text, "a*b*");
}

#[test]
fn edt_04_math_is_pasted_into_math() {
    let paste = |state: State, text: &str, expected: &[&str], caret| {
        let read = state.read_clip(text).unwrap();
        check(state, Action::Paste(read), expected, caret);
    };
    let clip = state(&["$a+b/c"], m(0, 2), m(0, 3)).copied().unwrap();
    assert_eq!(clip.text, "b/c");
    paste(at(&["$x="], m(0, 0)), &clip.text, &["$b/(c)x="], m(0, 1));
    paste(at(&["$x="], m(0, 1)), "$$+1$$", &["$x+1="], m(0, 3));
    paste(at(&["$x="], m(0, 2)), "a\n\nb", &["$x=", "a", "b"], t(2, 1));
    paste(at(&["$"], m(0, 0)), "a\n\nb", &["a", "b"], t(1, 1));
    let error = at(&["$x="], m(0, 0)).read_clip("not math").unwrap_err();
    assert!(error.contains("cannot be pasted into math"), "{error}");
}

#[test]
fn sec_05_a_paste_cannot_pass_the_limits() {
    let start = at(&["$x"], m(0, 1));
    let long = "1".repeat(crate::math::tree::MAX_NODES);
    let read = start.read_clip(&long).unwrap();
    assert_eq!(apply(&start, Action::Paste(read)), start);
    assert!(start.read_clip(&"a".repeat(MAX_PASTE + 1)).is_err());
}

#[test]
fn unt_04_the_unit_system_can_be_set_and_undone() {
    let mut history = History::new(at(&["a"], t(0, 0)));
    history.act(Action::SetUnits(UnitSystem::UsCustomary));
    assert_eq!(history.state().doc.settings.units, UnitSystem::UsCustomary);
    // Setting it again is not a step of its own.
    history.act(Action::SetUnits(UnitSystem::UsCustomary));
    history.undo();
    assert_eq!(history.state().doc.settings.units, UnitSystem::Si);
    assert!(!history.can_undo());
}

#[test]
fn mth_11_math_keeps_its_number_format_while_it_is_edited() {
    let numbers = crate::numfmt::NumberFormat {
        digits: crate::numfmt::Digits::Decimals(2),
        notation: crate::numfmt::Notation::Fixed,
    };
    let doc = Document::new(
        Default::default(),
        [
            BlockKind::from("2=".parse::<MathRow>().unwrap()),
            BlockKind::default(),
            BlockKind::from("3=".parse::<MathRow>().unwrap()),
        ],
    );
    let own = |state: &State| {
        let blocks = state.doc.blocks.iter();
        let styles = blocks.map(|block| block.kind.math_style().and_then(|style| style.numbers));
        styles.collect::<Vec<_>>()
    };
    let one = apply(&State::new(doc), Action::SetBlockNumbers(Some(numbers)));
    assert_eq!(own(&one), [Some(numbers), None, None]);
    let typed = apply(&one, Action::Type("1".into()));
    assert_eq!(own(&typed), own(&one));
    let all = apply(&typed, Action::SelectAll);
    let all = apply(&all, Action::SetBlockNumbers(Some(numbers)));
    assert_eq!(own(&all), [Some(numbers), None, Some(numbers)]);
    let none = apply(&all, Action::SetBlockNumbers(None));
    assert_eq!(own(&none), [None; 3]);
}

#[test]
fn mth_10_showing_work_adds_the_equals_sign_it_needs() {
    for (text, expected) in [
        ("σ:=F/A", "σ:=F/A="),
        ("σ:=F/A={MPa}", "σ:=F/A={MPa}"),
        ("F/A=", "F/A="),
        ("a<b", "a<b"),
        ("f(x):=x", "f(x):=x"),
        ("1{ply}:=0.005{in}", "1{ply}:=0.005{in}"),
        ("a+", "a+"),
    ] {
        let kind = BlockKind::from(text.parse::<MathRow>().unwrap());
        let before = State::new(Document::new(Default::default(), [kind]));
        let after = apply(&before, Action::SetShowWork(true));
        let BlockKind::Math { row, style, .. } = &after.doc.blocks[0].kind else {
            panic!("not math");
        };
        assert_eq!(row.to_string(), expected);
        assert!(style.show_work);
        // Hiding it leaves the text alone.
        let hidden = apply(&after, Action::SetShowWork(false));
        assert!(!hidden.math_style().unwrap().show_work);
        let row = hidden.doc.blocks[0].kind.math().map(MathRow::to_string);
        assert_eq!(row.as_deref(), Some(expected));
    }
}

/// The text of the first block, with what stands in it in brackets.
fn with_inline(state: &State) -> String {
    let text = state.doc.blocks[0].kind.text().unwrap();
    let run = |run: &crate::doc::Run| match &run.format.inline {
        Some(Inline::Math(row)) => format!("[{row}]").repeat(run.text.chars().count()),
        Some(Inline::Value(name)) => format!("<{name}>").repeat(run.text.chars().count()),
        Some(Inline::Reference(id)) => format!("#{}", id.0),
        None => run.text.clone(),
    };
    text.runs().iter().map(run).collect()
}

#[test]
fn txt_03_dollar_signs_and_braces_make_inline_math_and_values() {
    for (keys, expected) in [
        ("so $sigma=F/A$ is", "so [σ=F/A] is"),
        ("MS is {MS}.", "MS is <MS>."),
        ("{sigma_max}{sigma_max}", "<σ_max><σ_max>"),
        ("$a$$b$", "[a][b]"),
        // Ordinary text.
        ("from $5 to $6", "from $5 to $6"),
        ("$5-$6", "$5-$6"),
        ("$$", "$$"),
        ("{a b} {2}", "{a b} {2}"),
        ("x}", "x}"),
    ] {
        let mut history = History::new(at(&[""], t(0, 0)));
        for key in keys.chars() {
            history.act(typed(&key.to_string()));
        }
        assert_eq!(with_inline(history.state()), expected);
    }
    // One Undo brings back what was typed.
    let mut history = History::new(at(&[""], t(0, 0)));
    for key in "{MS}".chars() {
        history.act(typed(&key.to_string()));
    }
    history.undo();
    assert_eq!(with_inline(history.state()), "{MS}");
}

#[test]
fn txt_03_inline_math_is_edited_like_one_letter() {
    let inline = |text: &str| Action::SetInline(Inline::math(text).unwrap());
    let start = apply(&at(&["ab"], t(0, 1)), inline("x"));
    assert_eq!(with_inline(&start), "a[x]b");
    assert_eq!(start.selection.focus, t(0, 1 + OBJECT.len_utf8()));
    // Typing beside it gives letters.
    assert_eq!(with_inline(&apply(&start, typed("c"))), "a[x]cb");
    // At the caret, before or after it, it is changed and not doubled.
    let changed = apply(&start, inline("y"));
    assert_eq!(with_inline(&changed), "a[y]b");
    let back = Action::Move {
        forward: false,
        word: false,
        extend: false,
    };
    let before = apply(&start, back.clone());
    assert_eq!(before.selection.focus, t(0, 1));
    assert_eq!(before.inline(), Inline::math("x").as_ref());
    assert_eq!(apply(&before, back).inline(), None);
    // Marks apply to it too, and Backspace removes it whole.
    let bold = apply(
        &apply(&start, Action::SelectAll),
        Action::ToggleMark(Mark::Bold),
    );
    assert_eq!(
        bold.doc.blocks[0].kind.text().unwrap().live_names().count(),
        0
    );
    assert_eq!(with_inline(&bold), "a[x]b");
    let delete = Action::Delete {
        forward: false,
        word: false,
    };
    assert_eq!(with_inline(&apply(&start, delete)), "ab");
    // Math has none inside.
    let math = at(&["$x"], m(0, 1));
    assert_eq!(apply(&math, inline("y")), math);
}

#[test]
fn edt_06_tab_types_a_tab_and_shift_tab_removes_it() {
    let tab = Action::Tab { forward: true };
    let back = Action::Tab { forward: false };
    for (before, after) in [("ab", "a\tb"), ("# ab", "# a\tb")] {
        let start = at(&[before], t(0, 1));
        check(start.clone(), tab.clone(), &[after], t(0, 2));
        check(at(&[after], t(0, 2)), back.clone(), &[before], t(0, 1));
        // Only a tab right before the caret is removed.
        check(start, back.clone(), &[before], t(0, 1));
    }
    // It replaces selected text, but not whole blocks.
    let selected = state(&["abc"], t(0, 1), t(0, 2));
    assert_eq!(lines(&apply(&selected, tab.clone())), ["a\tc"]);
    let blocks = state(&["abc", "def"], t(0, 1), t(1, 2));
    for action in [tab, back] {
        assert_eq!(apply(&blocks, action), blocks);
    }
}
