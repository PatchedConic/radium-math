//! Edits one paragraph: typing, mouse, arrow keys and input methods (spike,
//! M1-T2).
//!
//! An input method (IME) turns several keystrokes into one character. While it
//! is composing it sends unfinished text, the preedit, and at the end it sends
//! the final text, the commit. The preedit is only drawn. It enters the
//! paragraph when it is committed.

use std::ops::Range;

use eframe::egui::{
    self, Color32, ColorImage, Event, EventFilter, IMEPurpose, Id, ImeEvent, Key, Modifiers, Rect,
    Sense, Stroke, TextureHandle, TextureOptions, output::IMEOutput, pos2, vec2,
};
use radium_core::edit::{Action, Caret, Run, Selection, State, apply, with_preedit};
use radium_layout::{Direction, ParagraphLayout, Point, PositionMap, layout_paragraph};

/// Screen units per Typst point, so that 11 pt text is easy to read.
pub const ZOOM: f32 = 1.6;
const SELECTION_COLOR: Color32 = Color32::from_rgba_premultiplied(20, 60, 110, 90);

/// Unfinished text from the input method.
struct Preedit {
    text: String,
    /// The part being worked on, counted in characters.
    active: Option<Range<usize>>,
}

/// Everything a layout depends on. A layout is reused while this is unchanged.
#[derive(Clone, PartialEq)]
struct LayoutKey {
    runs: Vec<Run>,
    width: f64,
    pixels_per_point: f32,
}

struct Cached {
    key: LayoutKey,
    layout: ParagraphLayout,
    /// Made when the layout is first drawn.
    texture: Option<TextureHandle>,
}

pub struct Editor {
    state: State,
    preedit: Option<Preedit>,
    /// The column that Up and Down aim for, kept while crossing short lines.
    goal_x: Option<f64>,
    width: f32,
    /// Set where the width must not follow the window. In Typst points.
    fixed_width: Option<f64>,
    pixels_per_point: f32,
    /// Set when the caret has moved and should be scrolled into view.
    reveal: bool,
    cached: Option<Cached>,
}

impl Editor {
    pub fn new(runs: Vec<Run>) -> Self {
        Self {
            fixed_width: None,
            reveal: false,
            state: State::new(runs),
            preedit: None,
            goal_x: None,
            width: 400.0,
            pixels_per_point: 1.0,
            cached: None,
        }
    }

    /// An editor whose lines are `width` Typst points long, borders included.
    pub fn with_width(runs: Vec<Run>, width: f64) -> Self {
        Self {
            fixed_width: Some(width),
            ..Self::new(runs)
        }
    }

    pub fn runs(&self) -> &[Run] {
        &self.state.runs
    }

    pub fn place_caret(&mut self, byte: usize) {
        self.go_to(Caret::at(byte), false);
    }

    /// Frees the layout and its image. They are made again when next shown.
    pub fn forget_layout(&mut self) {
        self.cached = None;
    }

    /// What to draw: the state with any preedit in place, the bytes the preedit
    /// covers, and the caret.
    fn displayed(&self) -> (State, Range<usize>, Caret) {
        let Some(preedit) = &self.preedit else {
            let focus = self.state.selection.focus;
            return (self.state.clone(), 0..0, focus);
        };
        let (shown, range) = with_preedit(&self.state, &preedit.text);
        // The caret goes after the part being worked on, or after the whole
        // preedit if the input method does not say.
        let end = preedit.active.as_ref().map(|active| active.end);
        let offset = end.and_then(|end| preedit.text.char_indices().nth(end));
        let caret = offset.map_or(shown.selection.focus, |(byte, _)| {
            Caret::at(range.start + byte)
        });
        (shown, range, caret)
    }

    /// The layout of what is displayed now, made again only if it has changed.
    fn layout(&mut self) -> Result<&mut Cached, String> {
        let width = f64::from(self.width / ZOOM);
        let width = self.fixed_width.unwrap_or(width);
        let key = LayoutKey {
            runs: self.displayed().0.runs,
            width,
            pixels_per_point: self.pixels_per_point,
        };
        let cached = match self.cached.take() {
            Some(cached) if cached.key == key => cached,
            Some(_) | None => Cached {
                layout: layout_paragraph(
                    &key.runs,
                    key.width,
                    f64::from(ZOOM * key.pixels_per_point),
                )?,
                key,
                texture: None,
            },
        };
        Ok(self.cached.insert(cached))
    }

    fn positions(&mut self) -> Result<&PositionMap, String> {
        Ok(&self.layout()?.layout.positions)
    }

    fn act(&mut self, action: Action) {
        self.state = apply(&self.state, action);
        self.goal_x = None;
        self.reveal = true;
    }

    /// Moves the caret. With `extend`, the selection grows to it instead.
    fn go_to(&mut self, focus: Caret, extend: bool) {
        let anchor = if extend {
            self.state.selection.anchor
        } else {
            focus
        };
        self.act(Action::Select(Selection { anchor, focus }));
    }

    fn on_event(&mut self, event: &Event) -> Result<(), String> {
        match event {
            Event::Ime(event) => self.on_ime(event),
            // While composing, the keys belong to the input method.
            Event::Text(text) if self.preedit.is_none() => self.act(Action::Insert(text.clone())),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if self.preedit.is_none() => self.on_key(*key, *modifiers)?,
            _ => {}
        }
        Ok(())
    }

    fn on_ime(&mut self, event: &ImeEvent) {
        match event {
            ImeEvent::Preedit {
                text,
                active_range_chars,
            } => {
                // An empty preedit means that composing ended or was cancelled.
                self.preedit = (!text.is_empty()).then(|| Preedit {
                    text: text.clone(),
                    active: active_range_chars.clone(),
                });
            }
            ImeEvent::Commit(text) => {
                self.preedit = None;
                // Some systems send an empty commit, which must not delete the
                // selection.
                if !text.is_empty() {
                    self.act(Action::Insert(text.clone()));
                }
            }
            // The rest are deprecated, or are not sent on the desktop.
            _ => {}
        }
    }

    fn on_key(&mut self, key: Key, modifiers: Modifiers) -> Result<(), String> {
        // Shortcuts are not part of this task.
        if modifiers.ctrl || modifiers.alt || modifiers.command {
            return Ok(());
        }
        let extend = modifiers.shift;
        let focus = self.state.selection.focus;
        match key {
            Key::Backspace => self.act(Action::DeleteBackward),
            Key::Delete => self.act(Action::DeleteForward),
            Key::ArrowLeft => self.act(Action::MoveLeft { extend }),
            Key::ArrowRight => self.act(Action::MoveRight { extend }),
            Key::Home => {
                let target = self.positions()?.line_start(focus);
                self.go_to(target, extend);
            }
            Key::End => {
                let target = self.positions()?.line_end(focus);
                self.go_to(target, extend);
            }
            Key::ArrowUp => self.go_vertically(Direction::Up, extend)?,
            Key::ArrowDown => self.go_vertically(Direction::Down, extend)?,
            _ => {}
        }
        Ok(())
    }

    fn go_vertically(&mut self, direction: Direction, extend: bool) -> Result<(), String> {
        let focus = self.state.selection.focus;
        let goal_x = self.goal_x;
        let positions = self.positions()?;
        let x = goal_x
            .or_else(|| positions.caret_rect(focus).map(|rect| rect.x))
            .unwrap_or(0.0);
        let target = positions.vertical(focus, x, direction);
        self.go_to(target, extend);
        self.goal_x = Some(x);
        Ok(())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, id: Id) -> Result<(), String> {
        self.width = ui.available_width().max(80.0);
        self.pixels_per_point = ui.ctx().pixels_per_point();

        if ui.memory(|memory| memory.has_focus(id)) {
            // Otherwise egui would use the arrow keys to move the focus.
            let filter = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            for event in ui.input(|input| input.filtered_events(&filter)) {
                self.on_event(&event)?;
            }
        } else {
            self.preedit = None;
        }

        let pixels_per_point = self.pixels_per_point;
        let image = &self.layout()?.layout.image;
        let size = vec2(image.width as f32, image.height as f32) / pixels_per_point;
        let (_, area) = ui.allocate_space(size);
        self.on_pointer(ui, id, area)?;
        self.draw(ui, id, area)
    }

    fn on_pointer(&mut self, ui: &egui::Ui, id: Id, area: Rect) -> Result<(), String> {
        let response = ui.interact(area, id, Sense::click_and_drag());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        if !response.is_pointer_button_down_on() {
            return Ok(());
        }
        let Some(position) = response.interact_pointer_pos() else {
            return Ok(());
        };
        let (pressed, shift) =
            ui.input(|input| (input.pointer.primary_pressed(), input.modifiers.shift));
        if pressed {
            response.request_focus();
            if self.preedit.take().is_some() {
                ui.memory_mut(|memory| memory.interrupt_ime());
            }
        }
        let point = Point {
            x: f64::from((position.x - area.min.x) / ZOOM),
            y: f64::from((position.y - area.min.y) / ZOOM),
        };
        let target = self.positions()?.hit(point);
        // A press places the caret. Holding the button and moving selects.
        if pressed || target != self.state.selection.focus {
            self.go_to(target, shift || !pressed);
        }
        Ok(())
    }

    fn draw(&mut self, ui: &egui::Ui, id: Id, area: Rect) -> Result<(), String> {
        let (shown, preedit, caret) = self.displayed();
        let reveal = std::mem::take(&mut self.reveal);
        let cached = self.layout()?;
        let limit = ui.input(|input| input.max_texture_side);
        if cached.layout.image.height.max(cached.layout.image.width) > limit {
            return Err("this block is too large to draw".into());
        }
        let texture = cached.texture.get_or_insert_with(|| {
            let image = &cached.layout.image;
            let size = [image.width, image.height];
            let image = ColorImage::from_rgba_premultiplied(size, &image.rgba);
            ui.ctx()
                .load_texture("paragraph", image, TextureOptions::LINEAR)
        });
        let positions = &cached.layout.positions;
        let on_screen = |x: f64, y: f64| area.min + vec2(x as f32, y as f32) * ZOOM;

        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let painter = ui.painter();
        painter.image(texture.id(), area, whole, Color32::WHITE);
        for part in positions.areas(shown.selection.range()) {
            let rect = Rect::from_min_max(
                on_screen(part.left, part.top),
                on_screen(part.right, part.bottom),
            );
            painter.rect_filled(rect, 0.0, SELECTION_COLOR);
        }
        for part in positions.areas(preedit) {
            let ends = [
                on_screen(part.left, part.bottom),
                on_screen(part.right, part.bottom),
            ];
            painter.line_segment(ends, Stroke::new(1.0, Color32::BLACK));
        }

        // An input method may put its caret inside a character. Then use the end
        // of the preedit.
        let rect = positions
            .caret_rect(caret)
            .or_else(|| positions.caret_rect(shown.selection.focus));
        if let Some(rect) = rect.filter(|_| ui.memory(|memory| memory.has_focus(id))) {
            let height = (rect.bottom - rect.top) as f32 * ZOOM;
            let bar = Rect::from_min_size(on_screen(rect.x, rect.top), vec2(1.5, height));
            painter.rect_filled(bar, 0.0, Color32::BLUE);
            if reveal {
                ui.scroll_to_rect(bar, None);
            }
            // Turns the input method on, and puts its suggestions by the caret.
            ui.output_mut(|output| {
                output.ime = Some(IMEOutput {
                    purpose: IMEPurpose::Normal,
                    rect: area,
                    cursor_rect: bar,
                    should_interrupt_composition: false,
                });
            });
        }
        Ok(())
    }
}

/// The editor with a choice of sample paragraphs.
pub struct Demo {
    selected: usize,
    editor: Editor,
    needs_focus: bool,
}

const SAMPLES: [&str; 4] = ["Mixed", "Trailing spaces", "Empty", "Japanese"];

fn sample(index: usize) -> Vec<Run> {
    let run = |text: &str, bold| Run {
        text: text.into(),
        bold,
    };
    match index {
        0 => vec![
            run("The bracket carries the full thrust load, so its ", false),
            run("bending stress must stay below the yield strength", true),
            run(
                " of the material. Resize the window to rewrap this office café text, \
                 then type, click, drag and use the arrow keys.",
                false,
            ),
        ],
        1 => vec![run("Five spaces follow.     ", false)],
        2 => Vec::new(),
        _ => vec![run("曲げ応力 bending stress は降伏強さより小さい。", false)],
    }
}

impl Demo {
    pub fn new() -> Self {
        Self {
            selected: 0,
            editor: Editor::new(sample(0)),
            needs_focus: true,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let id = Id::unique("editor");
        // Done in the frame after a button click, because egui takes the focus
        // from the editor in the frame where something else is clicked.
        if self.needs_focus {
            ui.memory_mut(|memory| memory.request_focus(id));
            self.needs_focus = false;
        }
        ui.horizontal(|ui| {
            for (index, name) in SAMPLES.iter().enumerate() {
                if ui.selectable_label(self.selected == index, *name).clicked() {
                    *self = Self {
                        selected: index,
                        editor: Editor::new(sample(index)),
                        needs_focus: true,
                    };
                    ui.ctx().request_repaint();
                }
            }
        });
        if let Err(message) = self.editor.show(ui, id) {
            ui.colored_label(Color32::RED, message);
        }
        let Selection { anchor, focus } = self.editor.state.selection;
        ui.label(format!(
            "Caret: byte {}, {:?}. Selected: {} bytes. Composing: {}.",
            focus.byte,
            focus.side,
            anchor.byte.abs_diff(focus.byte),
            self.editor.preedit.is_some(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, FullOutput, PointerButton, Pos2, RawInput};

    /// Runs the editor inside egui, but with no window.
    struct Harness {
        context: Context,
        editor: Editor,
    }

    impl Harness {
        fn new(text: &str) -> Self {
            let run = Run {
                text: text.into(),
                bold: false,
            };
            let mut harness = Self {
                context: Context::default(),
                editor: Editor::new(vec![run]),
            };
            harness
                .context
                .memory_mut(|memory| memory.request_focus(Id::unique("test")));
            // egui needs a frame to learn where the editor is.
            harness.frame(vec![]);
            harness
        }

        fn frame(&mut self, events: Vec<Event>) -> FullOutput {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 400.0))),
                events,
                ..RawInput::default()
            };
            let editor = &mut self.editor;
            let mut output = self.context.run_ui(input, |ui| {
                editor.show(ui, Id::unique("test")).unwrap();
            });
            // There is no window to draw them, and egui insists they be handled.
            output.textures_delta.clear();
            output
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
        }

        fn preedit(&mut self, text: &str) -> FullOutput {
            self.frame(vec![Event::Ime(ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: None,
            })])
        }

        fn commit(&mut self, text: &str) {
            // Systems clear the preedit just before they commit.
            self.preedit("");
            self.frame(vec![Event::Ime(ImeEvent::Commit(text.into()))]);
        }

        fn select(&mut self, range: Range<usize>) {
            let (anchor, focus) = (Caret::at(range.start), Caret::at(range.end));
            self.editor.act(Action::Select(Selection { anchor, focus }));
        }

        /// The middle of a caret position, on screen.
        fn point(&mut self, byte: usize) -> Pos2 {
            let rect = self
                .editor
                .positions()
                .unwrap()
                .caret_rect(Caret::at(byte))
                .unwrap();
            let middle = (rect.top + rect.bottom) / 2.0;
            pos2(rect.x as f32, middle as f32) * ZOOM
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }

        fn text(&self) -> String {
            self.editor.state.text()
        }
    }

    #[test]
    fn edt_typing_goes_in_at_the_caret() {
        let mut harness = Harness::new("ac");
        harness.key(Key::ArrowRight, Modifiers::NONE);
        harness.frame(vec![Event::Text("b".into()), Event::Text("é".into())]);
        assert_eq!(harness.text(), "abéc");
        harness.key(Key::Backspace, Modifiers::NONE);
        assert_eq!(harness.text(), "abc");
    }

    #[test]
    fn edt_click_places_and_drag_selects() {
        let mut harness = Harness::new("click and drag here");
        let (from, to) = (harness.point(6), harness.point(14));
        harness.button(from, true);
        assert_eq!(harness.editor.state.selection.range(), 6..6);
        harness.frame(vec![Event::PointerMoved(to)]);
        harness.button(to, false);
        assert_eq!(harness.editor.state.selection.range(), 6..14);
        // Moving with the button up changes nothing.
        harness.frame(vec![Event::PointerMoved(from)]);
        assert_eq!(harness.editor.state.selection.range(), 6..14);
    }

    #[test]
    fn edt_shift_arrows_extend_and_keep_the_column() {
        let text = "a line of text that is long enough to wrap onto several lines of the page";
        let mut harness = Harness::new(text);
        for _ in 0..5 {
            harness.key(Key::ArrowRight, Modifiers::NONE);
        }
        harness.key(Key::ArrowDown, Modifiers::SHIFT);
        let down = harness.editor.state.selection;
        assert_eq!(down.anchor.byte, 5);
        assert!(down.focus.byte > 20, "{down:?}");
        harness.key(Key::ArrowUp, Modifiers::SHIFT);
        assert_eq!(harness.editor.state.selection.range(), 5..5);
        harness.key(Key::End, Modifiers::NONE);
        let end = harness.editor.state.selection.focus;
        harness.key(Key::End, Modifiers::NONE);
        assert_eq!(harness.editor.state.selection.focus, end);
        harness.key(Key::Home, Modifiers::NONE);
        assert_eq!(harness.editor.state.selection.focus.byte, 0);
    }

    #[test]
    fn edt_ime_commit_inserts_once() {
        let mut harness = Harness::new("ab");
        harness.key(Key::ArrowRight, Modifiers::NONE);
        harness.preedit("に");
        harness.preedit("にほん");
        assert_eq!(harness.text(), "ab", "a preedit must not change the text");
        assert_eq!(harness.editor.displayed().0.text(), "aにほんb");
        // Enter and the arrows choose a suggestion. They must not reach the text.
        harness.key(Key::Backspace, Modifiers::NONE);
        harness.commit("日本");
        assert_eq!(harness.text(), "a日本b");
        assert_eq!(harness.editor.state.selection.range(), 7..7);
    }

    #[test]
    fn edt_ime_cancel_restores_the_selection() {
        let mut harness = Harness::new("abcd");
        harness.select(1..3);
        harness.preedit("に");
        assert_eq!(harness.editor.displayed().0.text(), "aにd");
        harness.preedit("");
        assert_eq!(harness.text(), "abcd");
        assert_eq!(harness.editor.state.selection.range(), 1..3);
        // Some systems end with an empty commit.
        harness.commit("");
        assert_eq!(harness.text(), "abcd");
    }

    #[test]
    fn edt_ime_commit_replaces_the_selection() {
        let mut harness = Harness::new("abcd");
        harness.select(1..3);
        harness.preedit("に");
        harness.commit("日");
        assert_eq!(harness.text(), "a日d");
    }

    #[test]
    fn edt_ime_suggestions_follow_the_caret() {
        let mut harness = Harness::new("ab");
        let before = harness.frame(vec![]).platform_output.ime.unwrap();
        let after = harness.preedit("にほん").platform_output.ime.unwrap();
        assert!(after.cursor_rect.min.x > before.cursor_rect.min.x + 10.0);
    }

    #[test]
    fn edt_click_while_composing_discards_the_preedit() {
        let mut harness = Harness::new("some text");
        harness.preedit("に");
        let target = harness.point(9);
        harness.button(target, true);
        assert!(harness.editor.preedit.is_none());
        assert_eq!(harness.text(), "some text");
    }
}
