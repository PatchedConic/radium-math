//! Runs the whole window without a screen: events go in, and the tests look at
//! the document and at what was drawn.

use eframe::egui::{
    Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, ViewportEvent,
    ViewportId, ViewportInfo, vec2,
};
use radium_core::doc::{BlockKind, Settings, Text};
use radium_core::edit::{Caret, Place, Selection};
use radium_core::image::Align;
use radium_core::math::{MathRow, Template};
use radium_core::numfmt::{Digits, Notation, NumberFormat};

use std::sync::Arc;

use super::*;

struct Window {
    context: egui::Context,
    app: RadiumApp,
    time: f64,
    /// How many images the last frame made.
    images: usize,
}

impl Window {
    /// `$` starts a math block.
    fn new(blocks: &[&str]) -> Window {
        let kinds = blocks.iter().map(|text| match text.strip_prefix('$') {
            Some(math) => BlockKind::from(math.parse::<MathRow>().unwrap()),
            None => BlockKind::Paragraph(Text::plain(text)),
        });
        let context = egui::Context::default();
        let mut app = RadiumApp::new(&context, None, Recovery::off());
        let document = Document::new(Settings::default(), kinds);
        app.session = Session::new(&document, Box::new(|_, _, _| panic!("no dialog expected")));
        app.history = History::new(State::new(document));
        let mut window = Window {
            context,
            app,
            time: 0.0,
            images: 0,
        };
        window.frame(vec![]);
        window.frame(vec![]);
        window
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.frame_with(events, vec![])
    }

    /// The user clicks the X of the window.
    fn close(&mut self) -> egui::FullOutput {
        self.frame_with(vec![], vec![ViewportEvent::Close])
    }

    fn frame_with(
        &mut self,
        events: Vec<Event>,
        window_events: Vec<ViewportEvent>,
    ) -> egui::FullOutput {
        let info = ViewportInfo {
            events: window_events,
            ..ViewportInfo::default()
        };
        self.time += 1.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 600.0))),
            time: Some(self.time),
            events,
            focused: true,
            viewports: [(ViewportId::ROOT, info)].into_iter().collect(),
            ..RawInput::default()
        };
        let app = &mut self.app;
        let mut output = self.context.run_ui(input, |ui| {
            app.keep_copy();
            app.show(ui, None);
        });
        // There is no screen to send pictures to.
        self.images = output.textures_delta.set.len();
        output.textures_delta.clear();
        output
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let held = |modifiers| Event::ModifiersChanged(modifiers);
        let events = vec![
            held(modifiers),
            event(true),
            event(false),
            held(Modifiers::NONE),
        ];
        self.frame(events);
    }

    fn text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        let button = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), button]);
    }

    /// A quick click. A frame lasts a second here, which is too long for one.
    fn click(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true), button(false)]);
    }

    fn lines(&self) -> Vec<String> {
        let doc = &self.app.history.state().doc;
        let line = |kind: &BlockKind| match kind.math() {
            Some(row) => format!("${row}"),
            None => kind.text().unwrap().to_string(),
        };
        doc.blocks.iter().map(|block| line(&block.kind)).collect()
    }

    /// Waits for the calculation.
    fn settle(&mut self) {
        while self.app.calculation.is_busy() {
            std::thread::sleep(std::time::Duration::from_millis(1));
            self.frame(vec![]);
        }
    }

    /// Gives these answers to the next file dialogs, `None` for cancel.
    fn answers(&mut self, paths: Vec<Option<PathBuf>>) {
        let mut paths = paths.into_iter();
        let picker = move |_, _: &egui::Context, _: Option<&eframe::Frame>| {
            let (sender, answer) = std::sync::mpsc::channel();
            sender
                .send(paths.next().expect("one dialog too many"))
                .unwrap();
            answer
        };
        self.app.session.set_picker(Box::new(picker));
    }

    fn is_modified(&self) -> bool {
        self.app.session.is_modified(&self.app.history.state().doc)
    }

    fn focus(&self) -> Caret {
        self.app.history.state().selection.focus.clone()
    }

    /// Where the caret is on screen.
    fn caret(&mut self) -> Rect {
        let output = self.frame(vec![]);
        output.platform_output.ime.expect("no caret").cursor_rect
    }
}

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = CTRL.plus(Modifiers::SHIFT);
const CTRL_ALT: Modifiers = CTRL.plus(Modifiers::ALT);
const SHIFT: Modifiers = Modifiers::SHIFT;

#[test]
fn edt_02_typing_and_keys_edit_the_document() {
    let mut window = Window::new(&[""]);
    window.text("Hello world");
    window.key(Modifiers::NONE, Key::Enter);
    window.text("x");
    assert_eq!(window.lines(), ["Hello world", "x"]);
    window.key(Modifiers::NONE, Key::Backspace);
    window.key(Modifiers::NONE, Key::Backspace);
    window.key(CTRL, Key::Backspace);
    assert_eq!(window.lines(), ["Hello "]);
    window.key(CTRL, Key::Z);
    assert_eq!(window.lines(), ["Hello world"]);
}

#[test]
fn edt_02_up_and_down_cross_blocks_and_keep_the_column() {
    let mut window = Window::new(&["abcdefghij", "a", "$x", "abcdefghij"]);
    window.key(Modifiers::NONE, Key::End);
    let column = window.caret().left();
    for block in 1..=3 {
        window.key(Modifiers::NONE, Key::ArrowDown);
        assert_eq!(window.focus().block, block);
    }
    assert!((window.caret().left() - column).abs() < 1.0);
    window.key(SHIFT, Key::ArrowUp);
    let selection = window.app.history.state().selection.clone();
    assert_eq!((selection.anchor.block, selection.focus.block), (3, 2));
}

#[test]
fn edt_02_a_click_places_the_caret_and_a_drag_selects() {
    let mut window = Window::new(&["abcdefghij", "klmnop"]);
    window.key(Modifiers::NONE, Key::End);
    let end = window.caret().center();
    window.key(CTRL, Key::End);
    let last = window.caret().center();
    window.button(end, true);
    assert_eq!(window.focus(), Caret::text(0, 10));
    window.frame(vec![Event::PointerMoved(last)]);
    window.button(last, false);
    let selection = window.app.history.state().selection.clone();
    assert_eq!(selection.anchor, Caret::text(0, 10));
    assert_eq!(selection.focus, Caret::text(1, 6));
    window.text("X");
    assert_eq!(window.lines(), ["abcdefghijX"]);
}

#[test]
fn edt_03_dragging_the_handle_moves_a_block() {
    let mut window = Window::new(&["one", "two", "three"]);
    let first = window.caret();
    window.key(CTRL, Key::End);
    let last = window.caret();
    // The handle is left of the text, which starts a few points after the edge.
    let handle = Pos2::new(first.left() - 25.0, first.center().y);
    let below = Pos2::new(handle.x, last.bottom() + 30.0);
    window.frame(vec![Event::PointerMoved(handle)]);
    window.button(handle, true);
    window.frame(vec![Event::PointerMoved(handle + vec2(0.0, 20.0))]);
    window.frame(vec![Event::PointerMoved(below)]);
    window.button(below, false);
    assert_eq!(window.lines(), ["two", "three", "one"]);
    window.key(CTRL, Key::Z);
    assert_eq!(window.lines(), ["one", "two", "three"]);
}

#[test]
fn plt_02_composed_text_is_added_when_it_is_committed() {
    let mut window = Window::new(&["ab"]);
    let preedit = |text: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: text.to_owned(),
            active_range_chars: None,
        })
    };
    window.frame(vec![preedit("にほ")]);
    assert_eq!(window.lines(), ["ab"]);
    // Keys belong to the input method while it composes.
    window.key(Modifiers::NONE, Key::Backspace);
    window.frame(vec![preedit("")]);
    assert_eq!(window.lines(), ["ab"]);
    window.frame(vec![preedit("にほ")]);
    window.frame(vec![
        preedit(""),
        Event::Ime(ImeEvent::Commit("日本".into())),
    ]);
    assert_eq!(window.lines(), ["日本ab"]);
}

#[test]
fn prf_02_only_blocks_near_the_window_are_kept() {
    let text = "A paragraph of some length. ".repeat(12);
    let mut window = Window::new(&vec![text.as_str(); 400]);
    assert!(window.app.canvas.kept_layouts() < 40);
    window.key(CTRL, Key::End);
    // The heights above were guesses, so the view settles over a few frames.
    for _ in 0..200 {
        window.frame(vec![]);
    }
    let caret = window.caret();
    assert!(caret.top() > 0.0 && caret.bottom() < 600.0, "{caret:?}");
    assert!(window.app.canvas.kept_layouts() < 40);
    window.key(Modifiers::NONE, Key::PageUp);
    assert!(window.focus().block < 399);
    assert!(matches!(window.focus().place, Place::Text(_)));
}

#[test]
fn unt_01_offered_units_stay_on_one_line() {
    use eframe::egui::Shape;
    let mut window = Window::new(&["$"]);
    // The first list has only narrow names, and egui remembers its width.
    for key in ["5", " ", "i", "*", "k"] {
        window.text(key);
        window.frame(vec![]);
    }
    let shapes = window.frame(vec![]).shapes;
    let lines = shapes.iter().find_map(|clipped| match &clipped.shape {
        Shape::Text(text) if text.galley.text() == "kPa" => Some(text.galley.rows.len()),
        _ => None,
    });
    assert_eq!(lines, Some(1));
}

#[test]
fn unt_01_units_are_offered_while_typing_one() {
    let mut window = Window::new(&["$"]);
    for key in ["5", " ", "m", "p"] {
        window.text(key);
    }
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(Modifiers::NONE, Key::Enter);
    assert_eq!(window.lines(), ["$5{MPa}"]);
    // Without a choice, Enter ends the block and keeps what was typed.
    window.key(Modifiers::NONE, Key::Enter);
    for key in ["5", " ", "k"] {
        window.text(key);
    }
    window.key(Modifiers::NONE, Key::Enter);
    assert_eq!(window.lines(), ["$5{MPa}", "$5{k}", "$"]);
    // Tab takes the first one. Escape closes the list, and Tab then leaves the unit.
    for key in ["5", " ", "l", "b"] {
        window.text(key);
    }
    window.key(Modifiers::NONE, Key::Tab);
    assert_eq!(window.lines()[2], "$5{lbm}");
    window.key(Modifiers::NONE, Key::Backspace);
    window.key(Modifiers::NONE, Key::Escape);
    window.key(Modifiers::NONE, Key::Tab);
    window.text("+");
    assert_eq!(window.lines()[2], "$5{lb}+");
}

#[test]
fn unt_09_a_unit_can_be_defined_and_is_then_offered() {
    let mut window = Window::new(&["$"]);
    for key in "1 ply:0.005 in".chars() {
        window.text(&key.to_string());
    }
    window.key(Modifiers::NONE, Key::Enter);
    for key in "8 pl".chars() {
        window.text(&key.to_string());
    }
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::ArrowRight);
    window.text("= in");
    assert_eq!(window.lines(), ["$1{ply}:=0.005{in}", "$8{ply}={in}"]);
    window.settle();
    let id = window.app.history.state().doc.blocks[1].id;
    match &window.app.calculation.outcomes()[&id] {
        Outcome::Value(shown) => assert_eq!(shown.to_string(), "0.04000{in}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn mth_03_typing_an_equation_shows_its_result() {
    let mut window = Window::new(&["$F:=2{kN}", "$"]);
    window.key(CTRL, Key::End);
    window.text("F/4");
    window.key(Modifiers::NONE, Key::ArrowRight);
    window.text("=");
    window.settle();
    let id = window.app.history.state().doc.blocks[1].id;
    match &window.app.calculation.outcomes()[&id] {
        Outcome::Value(shown) => assert_eq!(shown.to_string(), "500.0{N}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn mth_03_a_definition_ending_with_equals_shows_its_result() {
    let mut window = Window::new(&["$"]);
    window.key(CTRL, Key::End);
    window.text("F:2 kN");
    window.key(Modifiers::NONE, Key::ArrowRight);
    window.text("=");
    window.settle();
    assert_eq!(window.lines()[0], "$F:=2{kN}=");
    let id = window.app.history.state().doc.blocks[0].id;
    match &window.app.calculation.outcomes()[&id] {
        Outcome::Value(shown) => assert_eq!(shown.to_string(), "2000{N}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn unt_03_typing_a_unit_after_the_result_converts_it() {
    let mut window = Window::new(&["$F:=2{kN}=", "$F/2="]);
    let shown = |window: &mut Window| {
        window.settle();
        let id = window.app.history.state().doc.blocks[0].id;
        match &window.app.calculation.outcomes()[&id] {
            Outcome::Value(shown) => shown.to_string(),
            other => format!("{other:?}"),
        }
    };
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::End);
    assert_eq!(shown(&mut window), "2000{N}");
    window.text(" ");
    assert!(shown(&mut window).starts_with("Incomplete"));
    window.text("lbf");
    assert_eq!(window.lines()[0], "$F:=2{kN}={lbf}");
    assert_eq!(shown(&mut window), "449.6{lbf}");
    window.text("*s");
    assert_eq!(window.lines()[0], "$F:=2{kN}={lbf*s}");
    let error = shown(&mut window);
    assert!(error.contains("cannot be shown in"), "{error}");
    // The value itself does not change.
    let below = window.app.history.state().doc.blocks[1].id;
    match &window.app.calculation.outcomes()[&below] {
        Outcome::Value(shown) => assert_eq!(shown.to_string(), "1000{N}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn edt_04_cut_and_paste_keep_every_format() {
    use eframe::egui::OutputCommand;
    let mut window = Window::new(&["one", "$x/2", "two"]);
    window.key(CTRL, Key::A);
    window.key(CTRL, Key::U);
    let output = window.frame(vec![Event::Cut]);
    let commands = output.platform_output.commands;
    let [OutputCommand::CopyText(text)] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(text, "<u>one</u>\n\n$$x/2$$\n\n<u>two</u>");
    assert_eq!(window.lines(), [""]);
    // Windows changes the line ends.
    let text = text.replace('\n', "\r\n");
    window.frame(vec![Event::Paste(text)]);
    assert_eq!(window.lines(), ["one", "$x/2", "two"]);
}

#[test]
fn edt_04_text_that_does_not_fit_gives_a_message() {
    let mut window = Window::new(&["$x"]);
    window.frame(vec![Event::Paste("not math".into())]);
    assert_eq!(window.lines(), ["$x"]);
    assert!(window.app.canvas.notice().is_some());
    window.text("y");
    assert_eq!(window.app.canvas.notice(), None);
}

/// Whether the app has told the window to close, or not to.
fn closes(output: &egui::FullOutput) -> Option<bool> {
    let commands = &output.viewport_output[&ViewportId::ROOT].commands;
    commands.iter().rev().find_map(|command| match command {
        ViewportCommand::Close => Some(true),
        ViewportCommand::CancelClose => Some(false),
        _ => None,
    })
}

#[test]
fn edt_01_a_document_is_saved_and_opened_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.rmath");
    let mut window = Window::new(&["one"]);
    assert!(!window.is_modified());
    window.text("X");
    assert!(window.is_modified());
    window.answers(vec![Some(folder.path().join("a")), Some(path.clone())]);
    window.key(CTRL, Key::S);
    window.frame(vec![]);
    assert!(!window.is_modified());
    // The second time there is no dialog.
    window.text("Y");
    window.key(CTRL, Key::S);
    assert!(!window.is_modified());
    window.key(CTRL, Key::N);
    assert_eq!(window.lines(), [""]);
    window.key(CTRL, Key::O);
    window.frame(vec![]);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["XYone"]);
    assert_eq!(window.app.canvas.notice(), None);
    window.text("Z");
    assert_eq!(window.lines(), ["ZXYone"]);
}

#[test]
fn edt_01_unsaved_changes_are_not_lost_without_asking() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.rmath");
    let mut window = Window::new(&["one"]);
    window.text("X");
    // Escape keeps the document, and typing goes on.
    window.key(CTRL, Key::N);
    window.frame(vec![]);
    window.text("not for the document");
    window.key(Modifiers::NONE, Key::Escape);
    window.frame(vec![]);
    window.text("Y");
    assert_eq!(window.lines(), ["XYone"]);
    // The first button saves. A cancelled dialog stops everything.
    window.answers(vec![None, Some(path.clone())]);
    window.key(CTRL, Key::N);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["XYone"]);
    let notice = window.app.canvas.notice().unwrap();
    assert!(notice.contains("No file dialog appeared"), "{notice}");
    window.key(CTRL, Key::N);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    window.frame(vec![]);
    assert_eq!(window.lines(), [""]);
    assert!(crate::files::open(&path).is_ok());
    // The second one does not save.
    window.text("Z");
    window.key(CTRL, Key::N);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert_eq!(window.lines(), [""]);
}

#[test]
fn edt_01_changes_can_be_given_up_to_open_another_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.rmath");
    let other = BlockKind::Paragraph(Text::plain("other"));
    crate::files::save(&Document::new(Settings::default(), [other]), &path).unwrap();
    let mut window = Window::new(&["one"]);
    window.text("X");
    // Opens the file dialog after the answer "Don't save".
    let give_up = |window: &mut Window| {
        window.key(CTRL, Key::O);
        window.frame(vec![]);
        window.key(Modifiers::NONE, Key::Tab);
        window.key(Modifiers::NONE, Key::Enter);
    };
    // Cancelling the file dialog keeps the changes.
    window.answers(vec![None]);
    give_up(&mut window);
    window.frame(vec![]);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["Xone"]);
    assert!(window.is_modified());
    // So do further changes while it is open.
    let (sender, answer) = std::sync::mpsc::channel();
    let mut answer = Some(answer);
    let picker = move |_, _: &egui::Context, _: Option<&eframe::Frame>| answer.take().unwrap();
    window.app.session.set_picker(Box::new(picker));
    give_up(&mut window);
    window.frame(vec![]);
    window.frame(vec![]);
    window.text("Y");
    assert_eq!(window.lines(), ["XYone"]);
    sender.send(Some(path.clone())).unwrap();
    window.frame(vec![]);
    assert_eq!(window.lines(), ["XYone"]);
    let notice = window.app.canvas.notice().unwrap();
    assert!(notice.contains("changed meanwhile"), "{notice}");
    // Otherwise the chosen file replaces the document.
    window.answers(vec![Some(path)]);
    give_up(&mut window);
    window.frame(vec![]);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["other"]);
    assert!(!window.is_modified());
}

#[test]
fn edt_01_closing_the_window_asks_about_changes() {
    let mut window = Window::new(&["one"]);
    assert_eq!(closes(&window.close()), None);
    window.text("X");
    assert_eq!(closes(&window.close()), Some(false));
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::Enter);
    assert_eq!(closes(&window.frame(vec![])), Some(true));
}

#[test]
fn edt_01_the_tutorial_can_be_edited_but_is_not_kept() {
    let mut window = Window::new(&["one"]);
    let output = window.frame(vec![]);
    let button = find_text(&output, "Tutorial").expect("no button");
    // The window of the tests is 960 wide.
    assert!(button.right() > 940.0, "{button:?}");
    window.click(button.center());
    window.frame(vec![]);
    let original = window.lines();
    assert_eq!(original[0], "Radium Notebook");
    window.text("X");
    assert_eq!(window.lines()[0], "XRadium Notebook");
    assert!(!window.is_modified());
    // Neither the button nor closing the window asks, and the changes are gone.
    window.key(Modifiers::NONE, Key::F1);
    assert_eq!(window.lines(), original);
    window.text("X");
    assert_eq!(closes(&window.close()), None);
    // A copy that the user saves is a document like any other.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.rmath");
    window.answers(vec![Some(path.clone())]);
    window.key(CTRL, Key::S);
    window.frame(vec![]);
    assert!(crate::files::open(&path).is_ok());
    window.text("Y");
    assert!(window.is_modified());
}

#[test]
fn edt_01_the_tutorial_does_not_replace_unsaved_work() {
    let mut window = Window::new(&["one"]);
    window.text("X");
    window.key(Modifiers::NONE, Key::F1);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["Xone"]);
    window.key(Modifiers::NONE, Key::Escape);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["Xone"]);
    // The second button is "Don't save".
    window.key(Modifiers::NONE, Key::F1);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert_eq!(window.lines()[0], "Radium Notebook");
}

#[test]
fn rel_01_a_problem_with_a_file_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let taken = folder.path().join("a.rmath");
    std::fs::write(&taken, "not a document").unwrap();
    let mut window = Window::new(&["one"]);
    window.answers(vec![
        Some(taken.clone()),
        Some(folder.path().join("a")),
        Some(folder.path().join("missing/b.rmath")),
    ]);
    for (key, message) in [
        (Key::O, "was not opened"),
        (Key::S, "already exists"),
        (Key::S, "was not saved"),
    ] {
        window.key(CTRL, key);
        window.frame(vec![]);
        let notice = window.app.canvas.notice().unwrap();
        assert!(notice.contains(message), "{notice}");
        assert_eq!(window.lines(), ["one"]);
    }
    assert_eq!(std::fs::read(&taken).unwrap(), b"not a document");
}

#[test]
fn edt_01_there_is_one_file_dialog_at_a_time() {
    let mut window = Window::new(&["one"]);
    let mut senders = Vec::new();
    let (keep, kept) = std::sync::mpsc::channel();
    let picker = move |_, _: &egui::Context, _: Option<&eframe::Frame>| {
        let (sender, answer) = std::sync::mpsc::channel();
        keep.send(sender).unwrap();
        answer
    };
    window.app.session.set_picker(Box::new(picker));
    window.key(CTRL, Key::S);
    // The document can still be edited.
    window.text("X");
    window.key(CTRL, Key::S);
    let notice = window.app.canvas.notice().unwrap();
    assert!(notice.contains("already open"), "{notice}");
    senders.extend(kept.try_iter());
    assert_eq!(senders.len(), 1);
    // A dialog that ends without an answer counts as cancelled.
    senders.clear();
    window.frame(vec![]);
    assert_eq!(window.lines(), ["Xone"]);
    window.key(CTRL, Key::S);
    window.frame(vec![]);
    assert_eq!(kept.try_iter().count(), 1);
}

#[test]
fn edt_05_work_is_restored_after_a_crash() {
    let folder = tempfile::tempdir().unwrap();
    let start = || Recovery::new(Some(folder.path()), std::time::Duration::ZERO);
    let mut window = Window::new(&["one"]);
    window.app.recovery = start();
    window.text("X");
    // The window goes away without the question about changes.
    window.app.close();
    drop(window);

    let mut window = Window::new(&["new"]);
    window.app.recovery = start();
    window.frame(vec![]);
    window.text("not for the document");
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert_eq!(window.lines(), ["Xone"]);
    assert!(window.is_modified());
    window.text("Y");
    assert_eq!(window.lines(), ["YXone"]);
    // The user gives it up, so nothing is left.
    window.close();
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::Enter);
    window.app.close();
    drop(window);
    assert!(!start().is_asking());
}

#[test]
fn txt_01_a_link_is_set_shown_opened_and_removed() {
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut window = Window::new(&["one two"]);
    let log = opened.clone();
    window.app.open_link = Box::new(move |address| {
        log.borrow_mut().push(address.to_owned());
        Err("no browser".into())
    });
    // Without a link there is nothing to open.
    window.key(CTRL_SHIFT, Key::O);
    window.key(Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowRight);
    window.key(CTRL, Key::K);
    window.frame(vec![]);
    window.text("example.com");
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    let link = |window: &Window| window.app.history.state().link().map(str::to_owned);
    assert_eq!(link(&window).as_deref(), Some("https://example.com"));
    assert_eq!(window.lines(), ["one two"]);
    assert!(opened.borrow().is_empty());
    window.key(CTRL_SHIFT, Key::O);
    assert_eq!(*opened.borrow(), ["https://example.com"]);
    assert_eq!(window.app.canvas.notice(), Some("no browser"));
    // Escape changes nothing. "Remove link" is the second button.
    window.key(CTRL, Key::K);
    window.frame(vec![]);
    window.text("x");
    window.key(Modifiers::NONE, Key::Escape);
    window.frame(vec![]);
    assert_eq!(link(&window).as_deref(), Some("https://example.com"));
    window.key(CTRL, Key::K);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::Tab);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert_eq!(link(&window), None);
    window.key(CTRL, Key::Z);
    assert_eq!(link(&window).as_deref(), Some("https://example.com"));
}

#[test]
fn edt_06_what_the_menu_says_to_type_gives_the_same() {
    for entry in crate::commands::entries() {
        let Some(typed) = entry.typed else { continue };
        let is_unit = entry.command == Command::InsertTemplate(Template::Unit);
        let typed = if is_unit { " " } else { typed };
        let mut by_menu = Window::new(&["$5"]);
        let mut by_keys = Window::new(&["$5"]);
        for window in [&mut by_menu, &mut by_keys] {
            window.key(Modifiers::NONE, Key::End);
            if !is_unit {
                window.text("+");
            }
        }
        by_menu.app.run(entry.command);
        by_menu.frame(vec![]);
        for letter in typed.chars() {
            by_keys.text(&letter.to_string());
        }
        assert_eq!(by_menu.lines(), by_keys.lines(), "{}", entry.name);
        assert_eq!(by_menu.focus(), by_keys.focus(), "{}", entry.name);
        assert_ne!(by_menu.lines(), ["5+"], "{}", entry.name);
    }
}

#[test]
fn unt_04_the_unit_system_changes_the_results() {
    let mut window = Window::new(&["$1{ft}="]);
    window.settle();
    let shown = |window: &Window| format!("{:?}", window.app.calculation.outcomes());
    let si = shown(&window);
    window.key(CTRL | Modifiers::ALT, Key::U);
    window.settle();
    assert_ne!(shown(&window), si);
    assert!(window.is_modified());
}

#[test]
fn edt_01_a_new_file_can_be_named_at_the_start() {
    let mut window = Window::new(&["one"]);
    let app = &mut window.app;
    app.session.open_path("new.rmath".into(), &mut app.history);
    let path = app.session.path().unwrap();
    // Saving needs its folder, which "new.rmath" alone does not tell.
    assert!(path.is_absolute() && path.ends_with("new.rmath"));
}

/// Run it in a release build, because a debug build is many times slower:
/// `cargo test --release -p radium-app prf_03 -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, only useful in a release build"]
fn prf_03_a_keystroke_takes_less_than_50_ms_in_50_pages() {
    let words = "The bolt carries the full load of the bracket. ".repeat(9);
    let mut blocks = vec!["$x_0:=1{kN}".to_owned()];
    for page in 0..50 {
        blocks.push(words.clone());
        for i in 1..=4 {
            let number = page * 4 + i;
            blocks.push(format!("$x_{number}:=x_{}*1.01+sqrt(4)*1{{N}}", number - 1));
            blocks.push(words.clone());
        }
    }
    let blocks: Vec<&str> = blocks.iter().map(String::as_str).collect();
    // The first block, on which all results depend, and text in the middle.
    for (name, block) in [("definition", 0), ("text", blocks.len() / 2 + 1)] {
        let mut window = Window::new(&blocks);
        // A footer that is different on every page.
        let info = radium_core::info::Info {
            footer: ["{page}".into(), "a".into(), "Page {page} of {pages}".into()],
            ..Default::default()
        };
        window.app.history.act(Action::SetInfo(Box::new(info)));
        let end = window.app.history.state().end_of(block);
        let action = Action::Select(Selection::caret(end));
        window.app.canvas.act(&mut window.app.history, action);
        window.frame(vec![]);
        window.settle();
        let before = window.lines()[block].len();
        let mut times: Vec<f64> = (0..100)
            .map(|i| {
                let typed = if block == 0 { "+0" } else { "a " };
                let start = std::time::Instant::now();
                let output = window.frame(vec![Event::Text(typed[i % 2..=i % 2].into())]);
                // The block has a new image.
                assert!(window.images > 0);
                window
                    .context
                    .tessellate(output.shapes, output.pixels_per_point);
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        assert_eq!(window.lines()[block].len(), before + 100);
        times.sort_by(f64::total_cmp);
        let (median, longest) = (times[50], times[99]);
        println!("{name}: median {median:.1} ms, longest {longest:.1} ms");
        window.turn_pages();
        window.text("1");
        let start = std::time::Instant::now();
        window.turn_pages();
        let pages = window.app.pages.paged().unwrap().pages.len();
        let time = start.elapsed().as_secs_f64() * 1000.0;
        println!("{name}: {pages} pages follow after {time:.0} ms");
        assert!(longest < 50.0);
    }
}

#[test]
fn mth_11_the_number_format_of_some_math_is_its_own() {
    let mut window = Window::new(&["$2/3=", "$2/3="]);
    let shown = |window: &mut Window| {
        window.settle();
        let blocks = &window.app.history.state().doc.blocks;
        let outcomes = window.app.calculation.outcomes();
        let texts = blocks.iter().map(|block| match &outcomes[&block.id] {
            Outcome::Value(shown) => shown.to_string(),
            other => format!("{other:?}"),
        });
        texts.collect::<Vec<_>>()
    };
    // From the keyboard alone: the dialog opens on its button.
    window.key(CTRL_SHIFT, Key::F);
    assert!(window.app.is_asking());
    let decimals = NumberFormat {
        digits: Digits::Decimals(2),
        notation: Notation::Fixed,
    };
    window.app.number_dialog = Some(NumberDialog::for_block(Some(decimals), decimals));
    window.frame(vec![]);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert!(!window.app.is_asking());
    assert_eq!(shown(&mut window), ["0.67", "0.6667"]);
    // A change for the document leaves it alone.
    window.key(CTRL.plus(Modifiers::ALT), Key::F);
    window.app.number_dialog = Some(NumberDialog::for_document(NumberFormat {
        digits: Digits::Significant(6),
        ..decimals
    }));
    window.frame(vec![]);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert_eq!(shown(&mut window), ["0.67", "0.666667"]);
    // Escape changes nothing, and Undo takes back one step.
    window.key(CTRL_SHIFT, Key::F);
    assert!(window.app.is_asking());
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Escape);
    window.frame(vec![]);
    assert!(!window.app.is_asking());
    window.key(CTRL, Key::Z);
    window.key(CTRL, Key::Z);
    assert_eq!(shown(&mut window), ["0.6667", "0.6667"]);
}

#[test]
fn mth_10_the_work_of_some_math_can_be_shown() {
    let mut window = Window::new(&["$b:=a*3", "$a:=2{m}"]);
    window.app.history.act(Action::MoveBlocks { down: true });
    let work = |window: &mut Window| {
        window.settle();
        let state = window.app.history.state();
        let block = state.doc.blocks.last().unwrap();
        match &window.app.calculation.outcomes()[&block.id] {
            Outcome::Value(shown) => shown.work.as_ref().map(ToString::to_string),
            _ => None,
        }
    };
    assert_eq!(work(&mut window), None);
    window.key(CTRL.plus(Modifiers::ALT), Key::W);
    assert_eq!(work(&mut window).as_deref(), Some("2{m}*3"));
    window.key(CTRL.plus(Modifiers::ALT), Key::W);
    assert_eq!(work(&mut window), None);
}

/// Where a text is on screen.
fn find_text(output: &egui::FullOutput, text: &str) -> Option<Rect> {
    use eframe::egui::Shape;
    output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            Shape::Text(shape) if shape.galley.text() == text => Some(shape.visual_bounding_rect()),
            _ => None,
        })
}

#[test]
fn mth_14_the_list_of_checks_shows_each_and_leads_to_it() {
    let mut window = Window::new(&["$a:=2", "text", "$a<1", "$a<3", "$zz>0"]);
    window.settle();
    let hidden = window.frame(vec![]);
    assert!(find_text(&hidden, "Checks").is_none());
    window.key(CTRL.plus(Modifiers::ALT), Key::K);
    window.frame(vec![]);
    let output = window.frame(vec![]);
    let summary = "1 fail, 1 with an error, 1 pass of 3";
    assert!(find_text(&output, summary).is_some());
    let place = find_text(&output, "a<3").expect("not in the list").center();
    window.click(place);
    assert_eq!(window.focus().block, 3);
    // The document has the keyboard again. A change shows at once.
    window.frame(vec![]);
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::End);
    window.text("0");
    window.settle();
    window.frame(vec![]);
    let output = window.frame(vec![]);
    assert_eq!(window.lines()[0], "$a:=20");
    let summary = "2 fail, 1 with an error of 3";
    assert!(find_text(&output, summary).is_some());
}

#[test]
fn mth_05_a_name_defined_again_is_marked() {
    let mut window = Window::new(&["$a:=2", "$b:=3"]);
    assert!(find_text(&window.frame(vec![]), "redefined").is_none());
    let mut window = Window::new(&["$a:=2", "$a:=3"]);
    let output = window.frame(vec![]);
    let mark = find_text(&output, "redefined").expect("no mark");
    assert!(mark.top() > window.caret().bottom());
}

#[test]
fn edt_06_typing_goes_on_after_a_click_on_a_button() {
    let mut window = Window::new(&["a"]);
    let output = window.frame(vec![]);
    let math = find_text(&output, "Math").expect("no button").center();
    window.click(math);
    window.frame(vec![]);
    window.text("x");
    assert_eq!(window.lines(), ["a", "$x"]);
}

#[test]
fn txt_04_a_live_value_follows_the_calculation() {
    let mut window = Window::new(&["$MS:=2", "", "$MS:=5"]);
    window.app.canvas.go_to_block(&mut window.app.history, 1);
    window.frame(vec![]);
    for key in "is {MS}".chars() {
        window.text(&key.to_string());
    }
    let live = |window: &mut Window| {
        window.settle();
        let block = window.app.history.state().doc.blocks[1].id;
        match &window.app.calculation.outcomes()[&block] {
            Outcome::Live(values) => values[0].1.clone().map(|value| value.to_string()),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(live(&mut window), Ok("2".to_owned()));
    // The bar below the document says what it is.
    let output = window.frame(vec![]);
    assert!(find_text(&output, "{MS}, the value of MS: 2").is_some());
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::End);
    window.text("5");
    assert_eq!(live(&mut window), Ok("25".to_owned()));
    window.key(Modifiers::NONE, Key::Backspace);
    window.key(Modifiers::NONE, Key::Backspace);
    assert_eq!(
        live(&mut window),
        Err("The definition of MS has an error.".to_owned())
    );
}

#[test]
fn txt_03_math_in_text_can_be_written_in_a_dialog() {
    let mut window = Window::new(&["ab"]);
    window.key(Modifiers::NONE, Key::End);
    let written = |window: &Window| window.app.history.state().inline().cloned();
    window.key(CTRL_SHIFT, Key::M);
    assert!(window.app.is_asking());
    window.frame(vec![]);
    window.text("sigma=F/A");
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert!(!window.app.is_asking());
    assert_eq!(written(&window), Inline::math("σ=F/A"));
    // Typing goes on in the text.
    window.frame(vec![]);
    window.text("c");
    assert_eq!(window.lines(), ["ab\u{FFFC}c"]);
    // Escape changes nothing.
    window.key(Modifiers::NONE, Key::ArrowLeft);
    window.key(CTRL_SHIFT, Key::M);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Escape);
    window.frame(vec![]);
    assert!(!window.app.is_asking());
    assert_eq!(written(&window), Inline::math("σ=F/A"));
}

/// Wayland answers every move of the caret on screen with an empty preedit.
/// Scrolling moves the caret, so that answer must not scroll back to it.
#[test]
fn plt_02_an_empty_preedit_does_not_stop_scrolling() {
    let mut window = Window::new(&["Some text"; 100]);
    window.click(Pos2::new(480.0, 400.0));
    let before = window.caret().top();
    for _ in 0..10 {
        window.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -100.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: Modifiers::NONE,
        }]);
        window.frame(vec![Event::Ime(ImeEvent::Preedit {
            text: String::new(),
            active_range_chars: None,
        })]);
        window.frame(vec![]);
    }
    let moved = before - window.caret().top();
    assert!(moved > 900.0, "scrolled by {moved}");
}

#[test]
fn edt_06_tab_works_in_text_and_can_be_undone() {
    let mut window = Window::new(&["ab"]);
    let start = window.caret().left();
    window.key(Modifiers::NONE, Key::Tab);
    assert_eq!(window.lines(), ["\tab"]);
    assert!(window.caret().left() > start + 10.0);
    window.key(CTRL, Key::Z);
    assert_eq!(window.lines(), ["ab"]);
    window.key(Modifiers::NONE, Key::End);
    let end = window.caret().left();
    window.key(Modifiers::NONE, Key::Tab);
    assert!(window.caret().left() > end + 10.0);
    window.key(SHIFT, Key::Tab);
    assert_eq!(window.lines(), ["ab"]);
}

#[test]
fn edt_06_tab_still_indents_list_items_and_moves_in_math() {
    let mut window = Window::new(&["", "$"]);
    window.text("-");
    window.text(" ");
    window.text("one");
    window.key(Modifiers::NONE, Key::Enter);
    window.text("two");
    let depth = |window: &Window| match window.app.history.state().focus_kind() {
        BlockKind::ListItem { depth, .. } => *depth,
        other => panic!("{other:?}"),
    };
    window.key(Modifiers::NONE, Key::Tab);
    assert_eq!(depth(&window), 1);
    window.key(SHIFT, Key::Tab);
    assert_eq!(depth(&window), 0);
    assert_eq!(window.lines(), ["one", "two", "$"]);
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.text("a/b");
    window.key(Modifiers::NONE, Key::Tab);
    window.text("+c");
    assert_eq!(window.lines(), ["one", "two", "$a/b+c"]);
}

/// A dropped file. egui's own kinds of it belong to a window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the app reads the file itself".into())
    }
}

#[test]
fn sty_02_a_theme_is_chosen_in_a_dialog_and_nothing_is_calculated_again() {
    use radium_core::design::{THEMES, Theme};
    let mut window = Window::new(&["one", "$a:=2", "$a+1="]);
    window.settle();
    let before = window.caret();
    window.key(CTRL_SHIFT, Key::T);
    window.frame(vec![]);
    let output = window.frame(vec![]);
    let modern = find_text(&output, "Modern").unwrap();
    window.click(modern.center());
    let output = window.frame(vec![]);
    window.click(find_text(&output, "Set").unwrap().center());
    assert!(!window.app.is_asking());
    let doc = &window.app.history.state().doc;
    assert_eq!(doc.design.theme, THEMES[1].1);
    assert!(!window.app.calculation.is_outdated(doc));
    assert!(window.is_modified());
    window.frame(vec![]);
    window.key(CTRL, Key::Z);
    assert_eq!(
        window.app.history.state().doc.design.theme,
        Theme::default()
    );
    assert_eq!(window.caret(), before);
}

#[test]
fn sty_01_the_text_on_screen_is_as_wide_as_on_the_page() {
    use radium_core::design::{PageSetup, Paper};
    let mut window = Window::new(&[&"word ".repeat(60)]);
    let mut widths = |page: PageSetup| {
        window
            .app
            .canvas
            .act(&mut window.app.history, Action::SetPage(page));
        window.key(CTRL, Key::Home);
        window.key(Modifiers::NONE, Key::End);
        let Place::Text(caret) = window.focus().place else {
            panic!("not in text");
        };
        // The end of a wide line is scrolled into view.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 600.0));
        (0..5).for_each(|_| drop(window.frame(vec![])));
        assert!(screen.contains_rect(window.caret()));
        caret.byte
    };
    let mut page = PageSetup::default();
    let letter = widths(page);
    page.paper = Paper::A4;
    let narrower = widths(page);
    page.is_landscape = true;
    let landscape = widths(page);
    assert!(
        narrower < letter && letter < landscape,
        "{narrower} {letter} {landscape}"
    );
}

#[test]
fn sty_01_margins_are_set_in_a_dialog() {
    use radium_core::design::{PageSetup, Paper};
    let mut window = Window::new(&["one"]);
    window.key(CTRL_SHIFT, Key::P);
    window.frame(vec![]);
    let output = window.frame(vec![]);
    window.click(find_text(&output, "A4 (210 × 297 mm)").unwrap().center());
    let output = window.frame(vec![]);
    window.click(find_text(&output, "Set").unwrap().center());
    let page = window.app.history.state().doc.design.page;
    // Only the paper has changed.
    let expected = PageSetup {
        paper: Paper::A4,
        ..PageSetup::default()
    };
    assert_eq!(page, expected);
}

#[test]
fn sty_04_equations_get_numbers_and_references() {
    let mut window = Window::new(&["see ", "$a:=1", "$b:=2"]);
    window.key(CTRL_SHIFT, Key::N);
    window.frame(vec![]);
    let output = window.frame(vec![]);
    window.click(find_text(&output, "Number the equations").unwrap().center());
    let output = window.frame(vec![]);
    window.click(find_text(&output, "Set").unwrap().center());
    assert!(window.app.history.state().doc.design.numbering.equations);
    // The second equation is chosen with the keyboard.
    window.frame(vec![]);
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::End);
    window.key(CTRL_SHIFT, Key::R);
    for _ in 0..3 {
        window.frame(vec![]);
    }
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Enter);
    window.frame(vec![]);
    assert!(!window.app.is_asking());
    let shown = |window: &Window| {
        let numbers = radium_core::numbering::numbers(&window.app.history.state().doc);
        numbers[0].references[0].1.clone()
    };
    assert_eq!(shown(&window).as_deref(), Some("Equation (2)"));
    let output = window.frame(vec![]);
    assert!(find_text(&output, "Equation (2): b:=2").is_some());
    // The first one loses its number.
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(CTRL_ALT, Key::E);
    assert_eq!(shown(&window).as_deref(), Some("Equation (1)"));
    window.key(CTRL_ALT, Key::E);
    assert_eq!(shown(&window).as_deref(), Some("Equation (2)"));
}

#[test]
fn sty_05_a_section_is_collapsed_with_the_keyboard_or_the_mouse() {
    let mut window = Window::new(&["a", "b", "c", "d"]);
    for (edge, up) in [(Key::Home, 0), (Key::End, 1)] {
        window.key(CTRL, edge);
        (0..up).for_each(|_| window.key(Modifiers::NONE, Key::ArrowUp));
        let heading = Action::SetTextKind(TextKind::Heading(1));
        window.app.canvas.act(&mut window.app.history, heading);
    }
    let hidden = |window: &Window| window.app.history.state().doc.hidden();
    let is_told = |window: &mut Window| {
        let output = window.frame(vec![]);
        find_text(&output, "1 block hidden").is_some()
    };
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(CTRL_ALT, Key::H);
    assert_eq!(hidden(&window), [false, true, false, false]);
    assert!(is_told(&mut window));
    // The arrow keys go past it, and typing is in the right block.
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(Modifiers::NONE, Key::End);
    window.text("X");
    window.key(Modifiers::NONE, Key::ArrowUp);
    window.text("Y");
    let typed = window.lines();
    assert_eq!(typed[2], "cX");
    assert!(typed[0].contains('Y'), "{typed:?}");
    // Below the caret of the second heading and at the left edge of its text.
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(Modifiers::NONE, Key::Home);
    let caret = window.caret();
    let triangle = Pos2::new(caret.left() - 10.0, caret.center().y);
    window.click(triangle);
    assert_eq!(hidden(&window), [false, true, false, true]);
    // A click far below the last heading does not open it.
    window.click(triangle + vec2(60.0, 200.0));
    assert_eq!(hidden(&window), [false, true, false, true]);
    window.key(CTRL_ALT, Key::H);
    assert_eq!(hidden(&window), [false, true, false, false]);
}

#[test]
fn sty_05_an_excluded_block_is_calculated_but_not_exported() {
    let mut window = Window::new(&["one", "$x:=2", "$x="]);
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::ArrowDown);
    window.key(CTRL_ALT, Key::L);
    window.settle();
    window.key(CTRL_SHIFT, Key::E);
    window.turn_pages();
    (0..2).for_each(|_| drop(window.frame(vec![])));
    let output = window.frame(vec![]);
    let text = "The document has 1 block that is left out.";
    assert!(find_text(&output, text).is_some());
    let paged = window.app.pages.paged().unwrap();
    assert_eq!(paged.blocks.len(), 2);
    window.key(Modifiers::NONE, Key::Escape);
    (0..3).for_each(|_| drop(window.frame(vec![])));
    // The same key takes it back.
    window.key(CTRL_ALT, Key::L);
    assert!(!window.app.history.state().is_excluded());
}

#[test]
fn sty_08_a_comment_is_written_in_a_dialog() {
    let mut window = Window::new(&["$a:=1"]);
    let comment = |window: &Window| {
        let comment = window.app.history.state().doc.blocks[0].kind.comment();
        comment.map(str::to_owned).unwrap()
    };
    let write = |window: &mut Window, text: &str| {
        window.key(CTRL_ALT, Key::M);
        window.frame(vec![]);
        assert!(window.app.is_asking());
        window.key(CTRL, Key::A);
        window.text(text);
    };
    write(&mut window, "Shigley's, Eq. 3-68");
    window.key(Modifiers::NONE, Key::Enter);
    (0..3).for_each(|_| drop(window.frame(vec![])));
    assert_eq!(comment(&window), "Shigley's, Eq. 3-68");
    // Escape changes nothing, and typing goes to the equation again.
    write(&mut window, "other");
    window.key(Modifiers::NONE, Key::Escape);
    (0..3).for_each(|_| drop(window.frame(vec![])));
    assert_eq!(comment(&window), "Shigley's, Eq. 3-68");
    window.key(Modifiers::NONE, Key::End);
    window.text("0");
    assert_eq!(window.lines(), ["$a:=10"]);
}

#[test]
fn sty_03_title_and_headers_are_set_in_a_dialog() {
    let mut window = Window::new(&["one"]);
    window.key(CTRL_SHIFT, Key::H);
    window.frame(vec![]);
    // The caret starts in the title.
    window.text("Bracket");
    window.key(Modifiers::NONE, Key::Tab);
    window.text("C-12");
    let output = window.frame(vec![]);
    window.click(
        find_text(&output, "Usual header and footer")
            .unwrap()
            .center(),
    );
    window.frame(vec![]);
    // There is room to read what is in the fields, and all of them are on the screen.
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 600.0));
    let area = |name| {
        let id = crate::info_dialog::field_id(name);
        window.context.read_response(id).unwrap().rect
    };
    for name in ["Title", "Document number", "Checked by", "Date"] {
        let area = area(name);
        assert!(
            area.width() >= 400.0 && screen.contains_rect(area),
            "{name}: {area}"
        );
    }
    let parts = ["Footer left", "Footer middle", "Footer right"].map(area);
    for part in parts {
        assert!(
            part.width() >= 170.0 && screen.contains_rect(part),
            "{part}"
        );
    }
    assert!(parts[0].right() < parts[1].left() && parts[1].right() < parts[2].left());
    let output = window.frame(vec![]);
    window.click(find_text(&output, "Set").unwrap().center());
    assert!(!window.app.is_asking());
    let info = &window.app.history.state().doc.info;
    assert_eq!((&*info.title, &*info.number), ("Bracket", "C-12"));
    assert_eq!(info.footer[2], "Page {page} of {pages}");
    assert!(window.is_modified());
    assert_eq!(window.lines(), ["one"]);
    window.turn_pages();
    window.key(CTRL, Key::Z);
    assert!(window.app.history.state().doc.info.title.is_empty());
    // Enter in a field sets it too, and Escape changes nothing.
    for (key, expected) in [(Key::Escape, ""), (Key::Enter, "New")] {
        window.key(CTRL_SHIFT, Key::H);
        window.frame(vec![]);
        window.text("New");
        window.key(Modifiers::NONE, key);
        window.frame(vec![]);
        assert!(!window.app.is_asking());
        assert_eq!(window.app.history.state().doc.info.title, expected);
    }
}

impl Window {
    /// Waits for the pages.
    fn turn_pages(&mut self) {
        self.frame(vec![]);
        while !self.app.pages.is_current() {
            assert!(!self.app.pages.has_failed());
            std::thread::sleep(std::time::Duration::from_millis(1));
            self.frame(vec![]);
        }
    }
}

#[test]
fn sty_07_page_ends_are_marked_while_editing() {
    let mut window = Window::new(&["one", "two", "three"]);
    window.turn_pages();
    let output = window.frame(vec![]);
    assert_eq!(find_text(&output, "page 2"), None);
    // In the middle of a word.
    window.key(CTRL, Key::Home);
    window.key(Modifiers::NONE, Key::ArrowRight);
    window.key(CTRL, Key::Enter);
    assert_eq!(window.lines(), ["o", "ne", "two", "three"]);
    window.turn_pages();
    let caret = window.caret();
    let output = window.frame(vec![]);
    let mark = find_text(&output, "page 2").unwrap();
    assert!((mark.top() - caret.top()).abs() < 20.0, "{mark} {caret}");
    window.key(Modifiers::NONE, Key::Backspace);
    window.turn_pages();
    let output = window.frame(vec![]);
    assert_eq!(find_text(&output, "page 2"), None);

    // A long paragraph is marked between two of its lines.
    let mut window = Window::new(&[&"word ".repeat(1500)]);
    window.turn_pages();
    let paged = Arc::clone(window.app.pages.paged().unwrap());
    let (page, _, y) = paged.starts().next().unwrap();
    assert!(page == 1 && y > 600.0, "{y}");
    (0..3).for_each(|_| window.key(Modifiers::NONE, Key::PageDown));
    window.frame(vec![]);
    let output = window.frame(vec![]);
    assert!(find_text(&output, "page 2").is_some());
}

#[test]
fn sty_07_the_preview_shows_the_pages_and_changes_nothing() {
    let mut window = Window::new(&["one", "$1+1=", "three"]);
    window.settle();
    window.key(CTRL, Key::End);
    window.key(CTRL, Key::Enter);
    window.turn_pages();
    let before = window.lines();
    // It begins at the page with the caret.
    window.key(CTRL, Key::P);
    window.frame(vec![]);
    let output = window.frame(vec![]);
    assert!(find_text(&output, "Page 2 of 2").is_some());
    window.key(Modifiers::NONE, Key::Home);
    let output = window.frame(vec![]);
    assert!(find_text(&output, "Page 1 of 2").is_some());
    // Typing and commands for the text do nothing here.
    window.text("x");
    window.key(Modifiers::NONE, Key::Backspace);
    window.key(CTRL, Key::A);
    window.key(CTRL, Key::M);
    assert_eq!(window.lines(), before);
    // Undo does, and is seen at once.
    window.key(CTRL, Key::Z);
    window.turn_pages();
    window.frame(vec![]);
    let output = window.frame(vec![]);
    assert!(find_text(&output, "Page 1 of 1").is_some());
    window.key(CTRL, Key::Y);
    window.key(Modifiers::NONE, Key::Escape);
    assert!(window.app.preview.is_none());
    window.frame(vec![]);
    window.text("x");
    assert_eq!(window.lines().last().unwrap(), "x");
}

#[test]
fn exp_01_the_document_is_exported_to_a_pdf_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut window = Window::new(&["one", "$1+1="]);
    let path = folder.path().join("report.pdf");
    // The extension is added, and an older file is replaced only if it was chosen.
    window.answers(vec![
        Some(folder.path().join("report")),
        Some(folder.path().join("report")),
        Some(path.clone()),
    ]);
    let export = |window: &mut Window| {
        window.key(CTRL_SHIFT, Key::E);
        window.turn_pages();
        (0..4).for_each(|_| drop(window.frame(vec![])));
        window.app.canvas.notice().map(str::to_owned).unwrap()
    };
    assert_eq!(export(&mut window), "1 page was exported to report.pdf.");
    let first = std::fs::read(&path).unwrap();
    assert!(first.starts_with(b"%PDF"));
    // The document itself is not saved by this.
    window.text("X");
    assert!(window.is_modified());
    assert!(export(&mut window).contains("report.pdf already exists"));
    assert_eq!(std::fs::read(&path).unwrap(), first);
    assert_eq!(export(&mut window), "1 page was exported to report.pdf.");
    assert_ne!(std::fs::read(&path).unwrap(), first);
    assert!(window.is_modified());
}

#[test]
fn exp_01_problems_are_told_before_an_export() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.pdf");
    let mut window = Window::new(&["$1<2", "$2<1", "$x="]);
    window.answers(vec![Some(path.clone())]);
    let text = "The document has 1 error or unfinished calculation and 1 failed check.";
    for (key, is_written) in [(Key::Escape, false), (Key::Enter, true)] {
        window.key(CTRL_SHIFT, Key::E);
        window.turn_pages();
        (0..2).for_each(|_| drop(window.frame(vec![])));
        let output = window.frame(vec![]);
        assert!(find_text(&output, text).is_some());
        window.key(Modifiers::NONE, key);
        (0..4).for_each(|_| drop(window.frame(vec![])));
        assert!(!window.app.is_asking());
        assert_eq!(path.exists(), is_written);
    }
}

fn square() -> Event {
    let image = egui::ColorImage::filled([312, 312], egui::Color32::RED);
    Event::PasteImage(std::sync::Arc::new(image))
}

impl Window {
    /// The width and side of the image in a block.
    fn image(&self, block: usize) -> (u8, Align) {
        let kind = &self.app.history.state().doc.blocks[block].kind;
        let (_, style) = kind.image().expect("not an image");
        (style.width, style.align)
    }
}

#[test]
fn img_01_images_come_from_the_dialog_the_clipboard_and_dropped_files() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.svg");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="312" height="50"/>"#;
    std::fs::write(&path, svg).unwrap();
    let mut window = Window::new(&["one"]);
    window.answers(vec![Some(path.clone()), None]);
    window.key(CTRL_SHIFT, Key::I);
    window.frame(vec![]);
    window.text("from a file");
    assert_eq!(window.lines(), ["one", "from a file"]);
    assert_eq!(window.image(1), (50, Align::Center));

    window.frame(vec![square()]);
    window.text("pasted");
    assert_eq!(window.lines(), ["one", "from a file", "pasted"]);
    assert_eq!(window.image(2), (50, Align::Center));

    let not_image = folder.path().join("b.png");
    std::fs::write(&not_image, "text").unwrap();
    let mut drop = |path: &PathBuf| {
        let input = RawInput {
            dropped_files: vec![std::sync::Arc::new(Dropped(path.clone()))],
            focused: true,
            ..RawInput::default()
        };
        let app = &mut window.app;
        let mut output = window.context.run_ui(input, |ui| app.show(ui, None));
        output.textures_delta.clear();
        app.canvas.notice().map(str::to_owned)
    };
    assert_eq!(drop(&path), None);
    let message = drop(&not_image).unwrap();
    assert!(
        message.starts_with("b.png was not inserted. Only PNG"),
        "{message}"
    );
    assert_eq!(window.lines().len(), 4);

    // The images are saved in the document (IMG-04).
    let saved = folder.path().join("c.rmath");
    std::fs::remove_file(&path).unwrap();
    window.answers(vec![Some(saved.clone())]);
    window.key(CTRL, Key::S);
    window.frame(vec![]);
    let doc = files::open(&saved).unwrap();
    assert_eq!(doc, window.app.history.state().doc);
    assert_eq!(doc.images().len(), 2);
}

#[test]
fn edt_04_an_image_is_cut_and_pasted_with_its_caption() {
    let mut window = Window::new(&["one"]);
    window.frame(vec![square()]);
    window.text("cap");
    let output = window.frame(vec![Event::Cut]);
    let commands = output.platform_output.commands;
    let [egui::OutputCommand::CopyText(text)] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(window.lines(), ["one"]);
    window.frame(vec![Event::Paste(text.clone())]);
    assert_eq!(window.lines(), ["one", "cap"]);
    assert_eq!(window.image(1).0, 50);
}

#[test]
fn img_03_an_image_is_resized_in_the_dialog_and_by_its_corner() {
    let mut window = Window::new(&["one"]);
    window.frame(vec![square()]);
    window.key(CTRL.plus(Modifiers::ALT), Key::I);
    assert!(window.app.is_asking());
    window.frame(vec![]);
    window.key(Modifiers::NONE, Key::Enter);
    assert!(!window.app.is_asking());
    assert_eq!(window.image(1), (50, Align::Center));

    // The image has the shape of a square, so its corner is known from the caption,
    // which is centered below it.
    let zoom = 1.6;
    let side = 234.0 * zoom;
    window.frame(vec![]);
    let caption = window.caret();
    let corner = egui::pos2(caption.center().x + side / 2.0, caption.top() - 8.0);
    window.button(corner, true);
    let to = corner - vec2(side / 4.0, 0.0);
    window.frame(vec![Event::PointerMoved(corner - vec2(20.0, 0.0))]);
    window.frame(vec![Event::PointerMoved(to)]);
    // Nothing changes before the button is released.
    assert_eq!(window.image(1).0, 50);
    window.button(to, false);
    let (width, _) = window.image(1);
    assert!((23..=27).contains(&width), "{width}");
    window.key(CTRL, Key::Z);
    assert_eq!(window.image(1).0, 50);
    window.text("x");
    assert_eq!(window.lines(), ["one", "x"]);
}

/// As `prf_03_a_keystroke_takes_less_than_50_ms_in_50_pages`, and run like it.
#[test]
#[ignore = "a measurement, only useful in a release build"]
fn prf_03_a_keystroke_in_the_caption_of_a_photo_takes_less_than_50_ms() {
    // 12 million pixels that do not compress well, like a photo.
    let mut noise: u32 = 1;
    let mut pixel = || {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        egui::Color32::from_gray((noise >> 24) as u8)
    };
    let pixels = (0..4000 * 3000).map(|_| pixel()).collect();
    let photo = egui::ColorImage::new([4000, 3000], pixels);
    let mut window = Window::new(&["one"]);
    let start = std::time::Instant::now();
    window.frame(vec![Event::PasteImage(std::sync::Arc::new(photo))]);
    println!("paste: {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    window.turn_pages();
    let start = std::time::Instant::now();
    let pdf = window.app.pages.paged().unwrap().pages.pdf().unwrap();
    let time = start.elapsed().as_secs_f64() * 1000.0;
    println!("PDF: {time:.0} ms, {} MB", pdf.len() / 1_000_000);
    let mut times: Vec<f64> = (0..50)
        .map(|_| {
            let start = std::time::Instant::now();
            window.text("a");
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!(
        "caption: median {:.1} ms, longest {:.1} ms",
        times[25], times[49]
    );
    assert!(times[49] < 50.0);
}
