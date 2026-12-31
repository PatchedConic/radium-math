//! The document on screen: draws the blocks, the caret and the selection, and
//! turns keys and the mouse into actions (plan Section 13.4).
//!
//! Only blocks near the visible area are laid out. Lengths inside a block are in
//! Typst points (1/72 inch), and `ZOOM` turns them into egui's screen units.
//! Heights on the page are in screen units, counted from the top of the document.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Event, EventFilter, FontId, IMEPurpose, Id, ImeEvent,
    Key, Modifiers, Pos2, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, output::IMEOutput,
    pos2, vec2,
};
use radium_core::calc::Outcome;
use radium_core::calc::notes::redefined;
use radium_core::design::Design;
use radium_core::doc::{Block, BlockId, BlockKind, Text};
use radium_core::edit::{
    Action, Caret, Clip, Covered, History, Selection, State, TextKind, with_preedit,
};
use radium_core::image::{Align, ImageStyle};
use radium_core::math::MathRow;
use radium_core::numbering::{Numbers, numbers};
use radium_layout::{
    BlockContent, BlockLayout, Direction, MARGIN, Point, Positions, block_width, image_from_pixels,
    layout_block,
};

use crate::calc_thread::Outcomes;
use crate::commands::{self, Command};
use crate::page_thread::Paged;
use crate::strip::Strip;
use crate::unit_menu::{KeyResult, UnitMenu};

/// Screen units per Typst point, so that 11 pt text is easy to read.
pub const ZOOM: f32 = 1.6;

/// The width of the text blocks on screen.
fn text_width(design: &Design) -> f32 {
    block_width(&design.page) as f32 * ZOOM
}

/// The strip left of the text that holds the handles for moving blocks.
const GUTTER: f32 = 32.0;
const HANDLE_WIDTH: f32 = 16.0;

/// The side of the square for resizing an image.
const CORNER: f32 = 8.0;

/// Blank paper above the first block and below the last.
const TOP_SPACE: f32 = 24.0;
const BOTTOM_SPACE: f32 = 200.0;

/// Blocks this far outside the window are laid out too, so that a short scroll
/// finds them ready.
const NEAR: f32 = 600.0;

/// How long one frame may spend on measuring blocks that are out of sight.
const MEASURING_TIME: Duration = Duration::from_millis(6);

const REVEAL_FRAMES: u8 = 10;

/// The height of a block that could not be laid out.
const FAILED_HEIGHT: f32 = 40.0;

pub const DESK_COLOR: Color32 = Color32::from_gray(228);
pub const PAPER_COLOR: Color32 = Color32::WHITE;
const SELECTION_COLOR: Color32 = Color32::from_rgba_premultiplied(20, 60, 110, 90);
const CARET_COLOR: Color32 = Color32::from_rgb(20, 60, 200);
const HANDLE_COLOR: Color32 = Color32::from_gray(150);
/// Over a block that is left out of the export, so that it looks faded.
const EXCLUDED_COLOR: Color32 = Color32::from_rgba_premultiplied(150, 150, 150, 150);
const MATH_FRAME_COLOR: Color32 = Color32::from_gray(205);
/// The mark on a name that is defined again (MTH-05). It is small enough to stay
/// above the math, in the margin of its block.
const REDEFINED_COLOR: Color32 = Color32::from_rgb(150, 90, 0);
/// The room left for the number of an equation.
const NUMBER_WIDTH: f32 = 60.0;
const REDEFINED_SIZE: f32 = 9.0;
pub const ERROR_COLOR: Color32 = Color32::from_rgb(176, 28, 28);
/// The line where a page ends: dashed, or whole at a page break of the author.
const PAGE_END_COLOR: Color32 = Color32::from_gray(150);
const PAGE_NUMBER_SIZE: f32 = 9.0;

/// Unfinished text from the input method.
#[derive(PartialEq)]
struct Preedit {
    text: String,
    /// The part being worked on, counted in characters.
    active: Option<Range<usize>>,
}

/// Everything a layout depends on. A layout is reused while this is unchanged.
#[derive(PartialEq)]
struct Source {
    block: Arc<Block>,
    numbers: Numbers,
    outcome: Outcome,
    design: Design,
    pixels_per_point: f32,
}

struct Cached {
    source: Source,
    /// The error text of a block that could not be laid out.
    layout: Result<BlockLayout, String>,
    strip: Strip,
}

impl Cached {
    fn new(source: Source) -> Cached {
        let content = BlockContent {
            kind: &source.block.kind,
            number: source.numbers.own.as_deref(),
            references: &source.numbers.references,
            outcome: &source.outcome,
            design: &source.design,
        };
        let scale = f64::from(ZOOM * source.pixels_per_point);
        Cached {
            layout: layout_block(content, scale),
            source,
            strip: Strip::default(),
        }
    }

    fn height(&self) -> f32 {
        match &self.layout {
            Ok(layout) => layout.picture.height() as f32 / self.source.pixels_per_point,
            Err(_) => FAILED_HEIGHT,
        }
    }

    fn positions(&self) -> Option<&Positions> {
        self.layout.as_ref().ok().map(|layout| &layout.positions)
    }
}

/// What is to be drawn.
struct View<'a> {
    state: &'a State,
    numbers: Vec<Numbers>,
    outcomes: &'a Outcomes,
    pixels_per_point: f32,
}

impl View<'_> {
    fn source(&self, block: usize) -> Source {
        let block_ref = &self.state.doc.blocks[block];
        let outcome = self.outcomes.get(&block_ref.id).cloned();
        Source {
            block: Arc::clone(block_ref),
            numbers: self.numbers[block].clone(),
            outcome: outcome.unwrap_or(Outcome::Nothing),
            design: self.state.doc.design,
            pixels_per_point: self.pixels_per_point,
        }
    }
}

/// Blocks being dragged by the handle of one of them.
struct Drag {
    handle: BlockId,
    /// The block they would go before.
    to: usize,
}

pub struct Canvas {
    /// The blocks near the visible area.
    layouts: HashMap<BlockId, Cached>,
    /// The height of every block that has been laid out before.
    heights: HashMap<BlockId, f32>,
    /// The design that the heights are for.
    design: Design,
    /// The top of each block, and the bottom of the last.
    tops: Vec<f32>,
    /// Which blocks are in a collapsed section. They have no height.
    hidden: Vec<bool>,
    /// The height of the visible area.
    window_height: f32,
    preedit: Option<Preedit>,
    /// The column that Up and Down aim for, kept while crossing short lines.
    goal_x: Option<f64>,
    /// For how many more frames to scroll towards the caret. One is not always
    /// enough: blocks laid out on the way can push the caret away again.
    reveal: u8,
    /// Where the next frame must scroll to.
    scroll_to: Option<f32>,
    drag: Option<Drag>,
    /// The width of the image being resized with the mouse, in percent.
    resize: Option<u8>,
    wants_focus: bool,
    unit_menu: UnitMenu,
    /// What was copied last. Text is only its form for other programs, which loses
    /// some detail.
    clip: Option<Clip>,
    /// Text to put on the clipboard in this frame.
    to_clipboard: Option<String>,
    /// A message to the user, until the next action.
    notice: Option<String>,
    /// Commands from the keyboard that the canvas cannot carry out itself.
    requests: Vec<Command>,
}

impl Canvas {
    pub fn new() -> Canvas {
        Canvas {
            layouts: HashMap::new(),
            heights: HashMap::new(),
            design: Design::default(),
            tops: Vec::new(),
            hidden: Vec::new(),
            window_height: 0.0,
            preedit: None,
            goal_x: None,
            reveal: 0,
            scroll_to: None,
            drag: None,
            resize: None,
            wants_focus: true,
            unit_menu: UnitMenu::default(),
            clip: None,
            to_clipboard: None,
            notice: None,
            requests: Vec::new(),
        }
    }

    /// Forgets everything about the document, to show another one.
    pub fn reset(&mut self) {
        // A reference would lead to some other block there.
        let clip = self.clip.take().filter(|clip| !clip.has_references());
        *self = Canvas {
            clip,
            scroll_to: Some(0.0),
            ..Canvas::new()
        };
    }

    pub fn id() -> Id {
        Id::unique("canvas")
    }

    #[cfg(test)]
    pub fn kept_layouts(&self) -> usize {
        self.layouts.len()
    }

    /// Gives the canvas the keyboard in the next frame.
    pub fn take_focus(&mut self) {
        self.wants_focus = true;
    }

    /// Gives up the keyboard, for a question in front of the document.
    pub fn leave_focus(&mut self, ui: &egui::Ui) {
        self.wants_focus = false;
        self.preedit = None;
        ui.memory_mut(|memory| memory.surrender_focus(Self::id()));
    }

    /// Commands that were asked for since the last call.
    pub fn take_requests(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.requests)
    }

    pub fn notify(&mut self, message: String) {
        self.notice = Some(message);
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    fn copy(&mut self, state: &State) {
        if let Some(clip) = state.copied() {
            self.to_clipboard = Some(clip.text.clone());
            self.clip = Some(clip);
        }
    }

    fn cut(&mut self, history: &mut History) {
        self.copy(history.state());
        if !history.state().selection.is_empty() {
            let (forward, word) = (true, false);
            self.act(history, Action::Delete { forward, word });
        } else if history.state().can_copy() {
            // The image at the caret.
            self.act(history, Action::DeleteBlocks);
        }
    }

    /// Puts an image after the block with the caret, or shows why there is none.
    pub fn insert_image(&mut self, history: &mut History, image: Result<BlockKind, String>) {
        let checked = image.and_then(|image| {
            let state = history.state();
            state.check_paste(std::slice::from_ref(&image))?;
            Ok(image)
        });
        match checked {
            Ok(image) => self.act(history, Action::InsertBlock(image)),
            Err(message) => self.notify(message),
        }
    }

    fn paste_image(&mut self, history: &mut History, image: &ColorImage) {
        let pixels = image.pixels().iter();
        let rgba: Vec<u8> = pixels.flat_map(Color32::to_srgba_unmultiplied).collect();
        let [width, height] = image.resolution();
        let image = image_from_pixels(width, height, &rgba, &history.state().doc.design);
        self.insert_image(history, image);
    }

    fn paste(&mut self, history: &mut History, text: &str) {
        // Windows changes the line ends.
        let text = text.replace("\r\n", "\n");
        // If this is what was copied here, nothing is lost.
        let own = self.clip.as_ref().filter(|clip| clip.text == text);
        let blocks = match own {
            Some(clip) => Ok(clip.blocks.clone()),
            None => history.state().read_clip(&text),
        };
        let checked = blocks.and_then(|blocks| {
            history.state().check_paste(&blocks)?;
            Ok(blocks)
        });
        match checked {
            Ok(blocks) => self.act(history, Action::Paste(blocks)),
            Err(message) => self.notify(message),
        }
    }

    pub fn act(&mut self, history: &mut History, action: Action) {
        let was_typing = matches!(action, Action::Type(_) | Action::Delete { .. });
        history.act(action);
        self.unit_menu.update(was_typing, history.state());
        self.notice = None;
        self.goal_x = None;
        self.reveal = REVEAL_FRAMES;
    }

    /// Undoes or redoes a step.
    fn travel(&mut self, history: &mut History, step: fn(&mut History)) {
        step(history);
        self.unit_menu.update(false, history.state());
        self.goal_x = None;
        self.reveal = REVEAL_FRAMES;
    }

    /// Carries out a command that edits the document or moves the caret. False if
    /// it is another kind of command.
    pub fn run(&mut self, history: &mut History, command: Command) -> bool {
        let action = match command {
            Command::Undo => {
                self.travel(history, History::undo);
                return true;
            }
            Command::Redo => {
                self.travel(history, History::redo);
                return true;
            }
            Command::Copy => {
                self.copy(history.state());
                return true;
            }
            Command::Cut => {
                self.cut(history);
                return true;
            }
            // Only the window can do these.
            Command::Paste
            | Command::EditLink
            | Command::EditInline
            | Command::EditReference
            | Command::Numbering
            | Command::EditComment
            | Command::OpenLink
            | Command::InsertImage
            | Command::ImageStyle
            | Command::Numbers
            | Command::PageSetup
            | Command::Info
            | Command::Preview
            | Command::Export
            | Command::Theme
            | Command::Checks
            | Command::BlockNumbers
            | Command::New
            | Command::Open
            | Command::Save
            | Command::SaveAs
            | Command::Tutorial
            | Command::Quit => return false,
            Command::SelectAll => Action::SelectAll,
            Command::Mark(mark) => Action::ToggleMark(mark),
            Command::Kind(kind) => Action::SetTextKind(kind),
            Command::Indent { deeper } => Action::Indent { deeper },
            Command::InsertMath => Action::InsertBlock(BlockKind::from(MathRow::default())),
            Command::InsertTemplate(template) => Action::InsertTemplate(template),
            Command::Units(units) => Action::SetUnits(units),
            Command::ShowWork => {
                let style = history.state().math_style();
                Action::SetShowWork(!style.is_some_and(|style| style.show_work))
            }
            Command::NumberEquation => {
                let style = history.state().math_style();
                Action::SetNumbered(style.is_some_and(|style| style.is_unnumbered))
            }
            Command::MoveBlocks { down } => Action::MoveBlocks { down },
            Command::PageBreak => Action::TogglePageBreak,
            Command::Collapse => match history.state().section() {
                Some(heading) => Action::ToggleCollapsed(heading),
                None => return true,
            },
            Command::Exclude => Action::SetExcluded(!history.state().is_excluded()),
            Command::DeleteBlocks => Action::DeleteBlocks,
        };
        self.act(history, action);
        true
    }

    /// What to draw: the state with any preedit in place, the bytes the preedit
    /// covers, and the caret.
    fn displayed(&self, state: &State) -> (State, Range<usize>, Caret) {
        let Some(preedit) = &self.preedit else {
            return (state.clone(), 0..0, state.selection.focus.clone());
        };
        let (shown, range) = with_preedit(state, &preedit.text);
        // The caret goes after the part being worked on, or after the whole
        // preedit if the input method does not say.
        let end = preedit.active.as_ref().map(|active| active.end);
        let offset = end.and_then(|end| preedit.text.char_indices().nth(end));
        let focus = shown.selection.focus.clone();
        let caret = match offset {
            Some((byte, _)) if !range.is_empty() => Caret::text(focus.block, range.start + byte),
            Some(_) | None => focus,
        };
        (shown, range, caret)
    }

    /// The layout of a block, made again only if something it depends on has
    /// changed.
    fn layout(&mut self, view: &View, block: usize) -> &mut Cached {
        let source = view.source(block);
        let id = source.block.id;
        let cached = match self.layouts.remove(&id) {
            Some(cached) if cached.source == source => cached,
            Some(_) | None => Cached::new(source),
        };
        self.heights.insert(id, cached.height());
        self.layouts.entry(id).or_insert(cached)
    }

    fn update_tops(&mut self, state: &State) {
        let mut top = TOP_SPACE;
        self.tops.clear();
        self.hidden = state.doc.hidden();
        for (block, is_hidden) in state.doc.blocks.iter().zip(&self.hidden) {
            self.tops.push(top);
            if *is_hidden {
                continue;
            }
            let height = self.heights.get(&block.id).copied();
            top += height.unwrap_or_else(|| guess_height(&block.kind));
        }
        self.tops.push(top);
    }

    /// The block at a height. Above the first and below the last, those count.
    fn block_at(&self, y: f32) -> usize {
        let last = self.tops.len().saturating_sub(2);
        let tops = &self.tops[..=last];
        let mut block = tops.partition_point(|top| *top <= y).saturating_sub(1);
        // A collapsed section at the end of the document.
        while block > 0 && self.hidden[block] {
            block -= 1;
        }
        block
    }

    /// The caret position nearest to a place on the page. `x` is in points from
    /// the left of the text.
    fn hit(&mut self, view: &View, x: f64, y: f32) -> Caret {
        let block = self.block_at(y);
        let y = f64::from((y - self.tops[block]) / ZOOM);
        match self.layout(view, block).positions() {
            Some(positions) => Caret {
                block,
                place: positions.hit(Point { x, y }),
            },
            None => view.state.start_of(block),
        }
    }

    fn go_to(&mut self, history: &mut History, focus: Caret, extend: bool) {
        let anchor = if extend {
            history.state().selection.anchor.clone()
        } else {
            focus.clone()
        };
        self.act(history, Action::Select(Selection { anchor, focus }));
    }

    /// Puts the caret at the start of a block and scrolls to it.
    pub fn go_to_block(&mut self, history: &mut History, block: usize) {
        let start = history.state().start_of(block);
        self.go_to(history, start, false);
        self.take_focus();
    }

    /// Turns the keyboard input of this frame into actions, if the canvas has the
    /// focus.
    pub fn handle_input(&mut self, ui: &egui::Ui, history: &mut History, outcomes: &Outcomes) {
        if self.wants_focus {
            let layer = ui.layer_id();
            // For one more frame after a question is answered, egui gives nothing
            // behind it the keyboard.
            self.wants_focus = !ui.memory(|memory| memory.allows_interaction(layer));
            if self.wants_focus {
                ui.ctx().request_repaint();
                return;
            }
            ui.memory_mut(|memory| memory.request_focus(Self::id()));
            // A quick click on a button can begin and end in one frame. egui then
            // takes the focus away again, because the click was not on the canvas.
            self.wants_focus = ui.input(|input| input.pointer.any_pressed());
            // egui accepts the filter below only one frame later. Until then, an arrow
            // key would move the focus to a button.
            ui.ctx().request_repaint();
        }
        if !ui.memory(|memory| memory.has_focus(Self::id())) {
            self.preedit = None;
            return;
        }
        // Otherwise egui would use these keys to move the focus. Escape closes the
        // list of units, or else leaves the document. Then Tab goes through the
        // buttons.
        let mut filter = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: self.unit_menu.is_open(),
        };
        let pixels_per_point = ui.ctx().pixels_per_point();
        for event in ui.input(|input| input.filtered_events(&filter)) {
            self.on_event(&event, history, outcomes, pixels_per_point);
        }
        // egui reads this at the start of the next frame.
        filter.escape = self.unit_menu.is_open();
        ui.memory_mut(|memory| memory.set_focus_lock_filter(Self::id(), filter));
    }

    fn on_event(
        &mut self,
        event: &Event,
        history: &mut History,
        outcomes: &Outcomes,
        pixels_per_point: f32,
    ) {
        match event {
            Event::Ime(event) => self.on_ime(event, history),
            // While composing, the keys belong to the input method.
            _ if self.preedit.is_some() => {}
            Event::Copy => self.copy(history.state()),
            Event::Cut => self.cut(history),
            Event::Paste(text) => self.paste(history, text),
            Event::PasteImage(image) => self.paste_image(history, image),
            Event::Text(text) => self.act(history, Action::Type(text.clone())),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if let Some(command) = commands::for_key(*modifiers, *key) {
                    if !self.run(history, command) {
                        self.requests.push(command);
                    }
                } else {
                    self.on_key(*key, *modifiers, history, outcomes, pixels_per_point);
                }
            }
            _ => {}
        }
    }

    fn on_ime(&mut self, event: &ImeEvent, history: &mut History) {
        match event {
            ImeEvent::Preedit {
                text,
                active_range_chars,
            } => {
                // An empty preedit means that composing ended or was cancelled.
                let preedit = (!text.is_empty()).then(|| Preedit {
                    text: text.clone(),
                    active: active_range_chars.clone(),
                });
                // Wayland repeats the preedit, even an empty one, whenever the
                // caret moves on screen. Scrolling moves it too, and must not
                // lead back to the caret.
                if preedit != self.preedit {
                    self.preedit = preedit;
                    self.reveal = REVEAL_FRAMES;
                }
            }
            ImeEvent::Commit(text) => {
                self.preedit = None;
                // Some systems send an empty commit, which must not delete the
                // selection.
                if !text.is_empty() {
                    self.act(history, Action::Type(text.clone()));
                }
            }
            // The rest are deprecated, or are not sent on the desktop.
            _ => {}
        }
    }

    fn on_key(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        history: &mut History,
        outcomes: &Outcomes,
        pixels_per_point: f32,
    ) {
        if modifiers.is_none() {
            match self.unit_menu.on_key(key) {
                KeyResult::Ignored => {}
                KeyResult::Used => return,
                KeyResult::Act(action) => return self.act(history, action),
            }
        }
        let extend = modifiers.shift;
        // Macs use Option for words.
        let word = modifiers.command || (cfg!(target_os = "macos") && modifiers.alt);
        if modifiers.alt && !word {
            return;
        }
        let action = match key {
            Key::Enter => Action::Enter,
            Key::Tab => match TextKind::of(history.state().focus_kind()) {
                Some(TextKind::List { .. }) => Action::Indent { deeper: !extend },
                Some(TextKind::Paragraph | TextKind::Heading(_)) => {
                    Action::Tab { forward: !extend }
                }
                None => Action::NextSlot { forward: !extend },
            },
            Key::Backspace | Key::Delete => {
                let forward = key == Key::Delete;
                Action::Delete { forward, word }
            }
            Key::ArrowLeft | Key::ArrowRight => {
                let forward = key == Key::ArrowRight;
                Action::Move {
                    forward,
                    word,
                    extend,
                }
            }
            Key::Home | Key::End if modifiers.command => {
                let forward = key == Key::End;
                Action::MoveToEnd { forward, extend }
            }
            Key::Home | Key::End | Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
                let state = history.state().clone();
                let view = View {
                    numbers: numbers(&state.doc),
                    state: &state,
                    outcomes,
                    pixels_per_point,
                };
                return self.on_line_key(key, extend, history, &view);
            }
            _ => return,
        };
        self.act(history, action);
    }

    /// The keys whose effect depends on the layout.
    fn on_line_key(&mut self, key: Key, extend: bool, history: &mut History, view: &View) {
        let Caret { block, place } = view.state.selection.focus.clone();
        let goal_x = self.goal_x;
        let Some(positions) = self.layout(view, block).positions() else {
            return;
        };
        if let Key::Home | Key::End = key {
            let place = positions.line_edge(&place, key == Key::End);
            return self.go_to(history, Caret { block, place }, extend);
        }
        let Some(rect) = positions.caret_rect(&place) else {
            return;
        };
        let x = goal_x.unwrap_or(rect.x);
        let direction = match key {
            Key::ArrowUp | Key::PageUp => Direction::Up,
            _ => Direction::Down,
        };
        let target = if let Key::PageUp | Key::PageDown = key {
            self.update_tops(view.state);
            let distance = 0.9 * self.window_height;
            let y = self.tops[block] + rect.top as f32 * ZOOM;
            let y = match direction {
                Direction::Up => y - distance,
                Direction::Down => y + distance,
            };
            Some(self.hit(view, x, y))
        } else {
            let within = positions.vertical(&place, x, direction);
            within
                .map(|place| Caret { block, place })
                .or_else(|| self.next_block(view, block, x, direction))
        };
        if let Some(target) = target {
            self.go_to(history, target, extend);
            self.goal_x = Some(x);
        }
    }

    /// The nearest caret on the first line below a block or the last line above it.
    fn next_block(
        &mut self,
        view: &View,
        block: usize,
        x: f64,
        direction: Direction,
    ) -> Option<Caret> {
        let next = view
            .state
            .next_shown(block, matches!(direction, Direction::Down))?;
        let cached = self.layout(view, next);
        let y = match direction {
            Direction::Up => f64::from(cached.height() / ZOOM),
            Direction::Down => 0.0,
        };
        let Some(positions) = cached.positions() else {
            return Some(view.state.start_of(next));
        };
        let place = positions.hit(Point { x, y });
        Some(Caret { block: next, place })
    }

    /// `paged` is the document on pages, perhaps in a slightly older state.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        history: &mut History,
        outcomes: &Outcomes,
        paged: Option<&Paged>,
    ) {
        if let Some(text) = self.to_clipboard.take() {
            ui.ctx().copy_text(text);
        }
        ui.painter().rect_filled(ui.max_rect(), 0.0, DESK_COLOR);
        self.window_height = ui.available_height();
        let mut area = ScrollArea::both().auto_shrink(false).animated(false);
        if let Some(offset) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let output = area.show_viewport(ui, |ui, window| {
            self.show_page(ui, window, history, outcomes, paged)
        });
        // Blocks above the window turned out taller or shorter than expected. Scroll
        // by the difference, so that what is visible stays in place.
        let shift = output.inner;
        if shift != 0.0 {
            self.scroll_to = Some(output.state.unclamped_offset().y + shift);
            ui.ctx().request_repaint();
        }
    }

    /// Draws the visible part. Returns how far the first visible block has moved.
    fn show_page(
        &mut self,
        ui: &mut egui::Ui,
        window: Rect,
        history: &mut History,
        outcomes: &Outcomes,
        paged: Option<&Paged>,
    ) -> f32 {
        let (shown, preedit, caret) = self.displayed(history.state());
        let view = View {
            state: &shown,
            numbers: numbers(&shown.doc),
            outcomes,
            pixels_per_point: ui.ctx().pixels_per_point(),
        };
        let design = shown.doc.design;
        if self.design != design {
            self.design = design;
            self.heights.clear();
        }
        self.update_tops(&shown);
        let first = self.block_at(window.top());
        let old_top = self.tops[first];
        self.measure_some(ui, &view);
        let visible = self.lay_out_visible(&view, window, first);
        let shift = self.tops[first] - old_top;

        let bottom = self.tops.last().copied().unwrap_or_default() + BOTTOM_SPACE;
        let content = ui.max_rect();
        // If the page became shorter, egui would scroll up to its new end, and
        // `shift` would then be counted twice.
        let end = if shift == 0.0 { 0.0 } else { window.bottom() };
        let page_height = bottom.max(window.height()).max(end);
        ui.set_min_height(page_height);
        // A wide page can be scrolled sideways.
        let text_width = text_width(&design);
        let page_width = (text_width + 2.0 * GUTTER).max(content.width());
        ui.set_min_width(page_width);
        let left = content.left() + (page_width - text_width) / 2.0;
        // Whole pixels, so that the pictures of the blocks are sharp.
        let snap = |x: f32| (x * view.pixels_per_point).round() / view.pixels_per_point;
        let origin = pos2(snap(left), content.top() - shift);

        let paper = Rect::from_min_size(
            pos2(origin.x - GUTTER, content.top()),
            vec2(text_width + 2.0 * GUTTER, page_height),
        );
        ui.painter().rect_filled(paper, 0.0, PAPER_COLOR);
        let whole = Rect::from_min_size(content.min, vec2(page_width, page_height));
        let response = ui.interact(whole, Self::id(), Sense::click_and_drag());

        let top_of = |tops: &[f32], block: usize| snap(origin.y + tops[block]);
        let blocks = shown.doc.blocks.iter();
        let redefined = redefined(blocks.map(|block| block.kind.math()));
        for &block in &visible {
            let corner = pos2(origin.x, top_of(&self.tops, block));
            self.show_block(ui, &view, block, corner);
            self.show_marks(ui, &view, block, corner);
            if redefined[block] {
                // Beside the number of the equation.
                let is_numbered = view.numbers[block].own.is_some();
                let edge = if is_numbered { NUMBER_WIDTH } else { 4.0 };
                let right = corner + vec2(text_width - edge, 0.0);
                let align = egui::Align2::RIGHT_TOP;
                let font = FontId::proportional(REDEFINED_SIZE);
                ui.painter()
                    .text(right, align, "redefined", font, REDEFINED_COLOR);
            }
        }
        self.show_page_ends(ui, &shown, paged, &visible, origin);
        if visible.contains(&caret.block) {
            let corner = pos2(origin.x, top_of(&self.tops, caret.block));
            let bar = self.show_caret(ui, &view, &caret, preedit, corner);
            if let Some(action) = bar.and_then(|bar| self.unit_menu.show(ui, bar)) {
                self.act(history, action);
                self.take_focus();
            }
        }
        self.on_pointer(ui, &response, &view, history, origin);
        if visible.contains(&caret.block) {
            let corner = pos2(origin.x, top_of(&self.tops, caret.block));
            self.show_corner(ui, &view, caret.block, history, corner);
        }
        for block in visible {
            self.show_handle(ui, &shown, block, history, origin);
            self.show_triangle(ui, &shown, block, history, origin);
        }
        self.finish_drag(ui, history, origin);
        shift
    }

    /// Shows that a block is left out of the export, or that it hides others (STY-05).
    fn show_marks(&self, ui: &egui::Ui, view: &View, block: usize, corner: Pos2) {
        let painter = ui.painter();
        let height = self.tops[block + 1] - self.tops[block];
        let width = text_width(&self.design);
        if view.state.doc.blocks[block].is_excluded {
            let whole = Rect::from_min_size(corner, vec2(width, height));
            painter.rect_filled(whole, 0.0, EXCLUDED_COLOR);
            let edge = Stroke::new(2.0, PAGE_END_COLOR);
            painter.vline(whole.right(), whole.y_range(), edge);
        }
        if view.state.doc.blocks[block].is_collapsed {
            let hidden = self.hidden[block + 1..].iter();
            let count = hidden.take_while(|is_hidden| **is_hidden).count();
            let text = match count {
                1 => "1 block hidden".to_owned(),
                _ => format!("{count} blocks hidden"),
            };
            let at = corner + vec2(width - 4.0, height / 2.0);
            let font = FontId::proportional(REDEFINED_SIZE);
            painter.text(at, egui::Align2::RIGHT_CENTER, text, font, REDEFINED_COLOR);
        }
    }

    /// The triangle beside a heading. A click hides or shows its section.
    fn show_triangle(
        &mut self,
        ui: &egui::Ui,
        state: &State,
        block: usize,
        history: &mut History,
        origin: Pos2,
    ) {
        let Block {
            id,
            is_collapsed,
            ref kind,
            ..
        } = *state.doc.blocks[block];
        let (top, bottom) = (self.tops[block], self.tops[block + 1]);
        let band = Rect::from_min_max(
            pos2(origin.x - GUTTER, origin.y + top),
            pos2(origin.x + text_width(&self.design), origin.y + bottom),
        );
        let is_shown = is_collapsed || ui.rect_contains_pointer(band);
        if !matches!(kind, BlockKind::Heading { .. }) || !is_shown {
            return;
        }
        let center = pos2(origin.x, band.center().y);
        let corners = if is_collapsed {
            [vec2(-3.0, -5.0), vec2(4.0, 0.0), vec2(-3.0, 5.0)]
        } else {
            [vec2(-5.0, -3.0), vec2(5.0, -3.0), vec2(0.0, 4.0)]
        };
        let corners = corners.map(|corner| center + corner).to_vec();
        let shape = egui::Shape::convex_polygon(corners, HANDLE_COLOR, Stroke::NONE);
        ui.painter().add(shape);
        let area = Rect::from_center_size(center, vec2(HANDLE_WIDTH, 24.0));
        let response = ui.interact(area, Id::unique(("collapse", id)), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            self.act(history, Action::ToggleCollapsed(block));
            self.take_focus();
        }
    }

    /// Marks where pages end (STY-07): with a dashed line, or with a whole one at a page
    /// break of the author.
    fn show_page_ends(
        &self,
        ui: &egui::Ui,
        state: &State,
        paged: Option<&Paged>,
        visible: &[usize],
        origin: Pos2,
    ) {
        let left = origin.x - GUTTER;
        let right = origin.x + text_width(&self.design) + GUTTER;
        let stroke = Stroke::new(1.0, PAGE_END_COLOR);
        let painter = ui.painter();
        for &block in visible {
            let Block {
                id, starts_page, ..
            } = *state.doc.blocks[block];
            let (top, bottom) = (self.tops[block], self.tops[block + 1]);
            // Between two rows of pixels a thin line would be blurred.
            let line = |y: f32| {
                let y = ui.painter().round_to_pixel_center(origin.y + y);
                [pos2(left, y), pos2(right, y)]
            };
            // This one does not wait for the pages.
            let has_break = starts_page && block > 0;
            if has_break {
                painter.line_segment(line(top), stroke);
            }
            let starts = paged.into_iter().flat_map(Paged::starts);
            for (page, _, y) in starts.filter(|(_, at, _)| *at == id) {
                let line = line((top + y as f32 * ZOOM).min(bottom));
                if !(has_break && y == 0.0) {
                    painter.extend(egui::Shape::dashed_line(&line, stroke, 6.0, 4.0));
                }
                let at = line[1] + vec2(-3.0, 1.0);
                let font = FontId::proportional(PAGE_NUMBER_SIZE);
                let align = egui::Align2::RIGHT_TOP;
                let text = format!("page {}", page + 1);
                painter.text(at, align, text, font, PAGE_END_COLOR);
            }
        }
    }

    /// Lays out some of the blocks that have never been laid out, so that the
    /// scroll bar soon knows the length of the document.
    fn measure_some(&mut self, ui: &egui::Ui, view: &View) {
        let start = Instant::now();
        for (index, block) in view.state.doc.blocks.iter().enumerate() {
            if self.hidden[index] || self.heights.contains_key(&block.id) {
                continue;
            }
            if start.elapsed() > MEASURING_TIME {
                ui.ctx().request_repaint();
                break;
            }
            let height = Cached::new(view.source(index)).height();
            self.heights.insert(block.id, height);
        }
        self.update_tops(view.state);
    }

    /// Lays out the blocks near the window, and the one with the caret. Forgets
    /// the others.
    fn lay_out_visible(&mut self, view: &View, window: Rect, first: usize) -> Vec<usize> {
        let mut visible = Vec::new();
        // Real heights can bring other blocks into view, so look again until
        // nothing changes. Usually that is the second time.
        for _ in 0..5 {
            // The first visible block stays in place, so measure from it.
            let shift = self.tops[first] - window.top();
            let above = self.block_at(self.tops[first] - shift.max(0.0) - NEAR);
            let below = self.block_at(window.bottom() + shift.max(0.0) + NEAR);
            let mut blocks: Vec<usize> = (above..=below).filter(|b| !self.hidden[*b]).collect();
            let focus = view.state.selection.focus.block;
            if !blocks.contains(&focus) {
                blocks.push(focus);
            }
            if blocks == visible {
                break;
            }
            for &block in &blocks {
                self.layout(view, block);
            }
            self.update_tops(view.state);
            visible = blocks;
        }
        let ids: Vec<BlockId> = visible
            .iter()
            .map(|block| view.state.doc.blocks[*block].id)
            .collect();
        self.layouts.retain(|id, _| ids.contains(id));
        visible
    }

    /// Draws a block with its selected part. `corner` is its top left on screen.
    fn show_block(&mut self, ui: &egui::Ui, view: &View, block: usize, corner: Pos2) {
        let covered = view.state.selection.within(block);
        let is_math = view.state.doc.blocks[block].kind.math().is_some();
        let has_caret = view.state.selection.focus.block == block;
        let text_width = text_width(&view.state.doc.design);
        let cached = self.layout(view, block);
        let pixels_per_point = view.pixels_per_point;
        let result = match &cached.layout {
            Ok(layout) => {
                let picture = &layout.picture;
                let size = vec2(picture.width() as f32, picture.height() as f32);
                let area = Rect::from_min_size(corner, size / pixels_per_point);
                cached.strip.paint(ui, picture, area)
            }
            Err(message) => Err(message.clone()),
        };
        if let Err(message) = result {
            let message = format!("This block cannot be shown: {message}. It can still be edited.");
            let at = corner + vec2(10.0, 10.0);
            let font = FontId::proportional(14.0);
            let align = egui::Align2::LEFT_TOP;
            ui.painter().text(at, align, message, font, ERROR_COLOR);
        }
        let painter = ui.painter();
        let whole = Rect::from_min_size(corner, vec2(text_width, cached.height()));
        if covered == Covered::Whole {
            painter.rect_filled(whole, 0.0, SELECTION_COLOR);
        }
        let areas = cached.positions().map(|p| p.areas(&covered));
        for area in areas.unwrap_or_default() {
            let rect = Rect::from_min_max(
                corner + vec2(area.left as f32, area.top as f32) * ZOOM,
                corner + vec2(area.right as f32, area.bottom as f32) * ZOOM,
            );
            painter.rect_filled(rect, 0.0, SELECTION_COLOR);
        }
        if is_math && has_caret {
            let stroke = Stroke::new(1.0, MATH_FRAME_COLOR);
            painter.rect_stroke(whole, 3.0, stroke, StrokeKind::Inside);
        }
    }

    /// Draws the caret. Returns where it is, if the canvas has the focus.
    fn show_caret(
        &mut self,
        ui: &egui::Ui,
        view: &View,
        caret: &Caret,
        preedit: Range<usize>,
        corner: Pos2,
    ) -> Option<Rect> {
        let focus = view.state.selection.focus.place.clone();
        let cached = self.layout(view, caret.block);
        let place = |x: f64, y: f64| corner + vec2(x as f32, y as f32) * ZOOM;
        let height = cached.height();
        let bar = match cached.positions() {
            Some(positions) => {
                let areas = positions.areas(&Covered::Text(preedit));
                for area in areas {
                    let ends = [
                        place(area.left, area.bottom),
                        place(area.right, area.bottom),
                    ];
                    ui.painter()
                        .line_segment(ends, Stroke::new(1.0, Color32::BLACK));
                }
                // An input method may put its caret inside a character. Then use
                // the end of the preedit.
                let rect = positions
                    .caret_rect(&caret.place)
                    .or_else(|| positions.caret_rect(&focus));
                let rect = rect?;
                let height = (rect.bottom - rect.top) as f32 * ZOOM;
                Rect::from_min_size(place(rect.x, rect.top), vec2(1.5, height))
            }
            None => Rect::from_min_size(corner, vec2(1.5, height)),
        };
        if self.reveal > 0 {
            let wanted = bar.expand(12.0);
            let window = ui.clip_rect();
            if window.contains_rect(wanted) {
                self.reveal = 0;
            } else {
                self.reveal -= 1;
                ui.scroll_to_rect(wanted, None);
                ui.ctx().request_repaint();
            }
        }
        if !ui.memory(|memory| memory.has_focus(Self::id())) {
            return None;
        }
        ui.painter().rect_filled(bar, 0.0, CARET_COLOR);
        // Turns the input method on, and puts its suggestions by the caret.
        ui.output_mut(|output| {
            output.ime = Some(IMEOutput {
                purpose: IMEPurpose::Normal,
                rect: bar,
                cursor_rect: bar,
                should_interrupt_composition: false,
            });
        });
        Some(bar)
    }

    fn on_pointer(
        &mut self,
        ui: &egui::Ui,
        response: &Response,
        view: &View,
        history: &mut History,
        origin: Pos2,
    ) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        if response.double_clicked() || response.triple_clicked() {
            let action = if response.triple_clicked() {
                Action::SelectBlock
            } else {
                Action::SelectWord
            };
            return self.act(history, action);
        }
        let Some(position) = response.interact_pointer_pos() else {
            return;
        };
        if !response.is_pointer_button_down_on() || !ui.input(|input| input.pointer.primary_down())
        {
            return;
        }
        let (pressed, shift) =
            ui.input(|input| (input.pointer.primary_pressed(), input.modifiers.shift));
        if pressed {
            response.request_focus();
            if self.preedit.take().is_some() {
                // The layout on screen still has the preedit in it, so wait for
                // the next click.
                ui.memory_mut(|memory| memory.interrupt_ime());
                return;
            }
        }
        let x = f64::from((position.x - origin.x) / ZOOM);
        let target = self.hit(view, x, position.y - origin.y);
        // A press places the caret. Holding the button and moving selects.
        if pressed || target != history.state().selection.focus {
            self.go_to(history, target, shift || !pressed);
        }
    }

    /// Frames the image at the caret, and lets the mouse drag its corner to resize it
    /// (IMG-03). The document changes when the button is released, so that this is
    /// one step to undo.
    fn show_corner(
        &mut self,
        ui: &egui::Ui,
        view: &View,
        block: usize,
        history: &mut History,
        origin: Pos2,
    ) {
        let kind = &view.state.doc.blocks[block].kind;
        let Some((_, &ImageStyle { align, .. })) = kind.image() else {
            self.resize = None;
            return;
        };
        let layout = self.layout(view, block).layout.as_ref();
        let Some(area) = layout.ok().and_then(|layout| layout.image) else {
            return;
        };
        let place = |x: f64, y: f64| origin + vec2(x as f32, y as f32) * ZOOM;
        let image = Rect::from_min_max(place(area.left, area.top), place(area.right, area.bottom));
        // The corner that moves, and the frame for an image of some width. The other
        // side stays in place, or in the center both move.
        let frame = |width: f32| {
            let size = vec2(width, width * image.height() / image.width());
            let left = match align {
                Align::Left => image.left(),
                Align::Center => image.center().x - width / 2.0,
                Align::Right => image.right() - width,
            };
            Rect::from_min_size(pos2(left, image.top()), size)
        };
        let corner_of = |frame: Rect| match align {
            Align::Left | Align::Center => frame.right_bottom(),
            Align::Right => frame.left_bottom(),
        };
        let square = |frame| Rect::from_center_size(corner_of(frame), vec2(CORNER, CORNER));
        let id = Id::unique(("corner", view.state.doc.blocks[block].id));
        let response = ui.interact(square(image).expand(4.0), id, Sense::drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(match align {
                Align::Left | Align::Center => CursorIcon::ResizeNwSe,
                Align::Right => CursorIcon::ResizeNeSw,
            });
        }
        let room = text_width(&view.state.doc.design) - 2.0 * MARGIN as f32 * ZOOM;
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let width = match align {
                Align::Left => pointer.x - image.left(),
                Align::Center => 2.0 * (pointer.x - image.center().x),
                Align::Right => image.right() - pointer.x,
            };
            let share = (100.0 * width / room).round().clamp(0.0, 100.0);
            self.resize = Some(ImageStyle::new(share as u8, align).width);
        }
        let shown = match self.resize {
            Some(width) => frame(room * f32::from(width) / 100.0),
            None => image,
        };
        let painter = ui.painter();
        let stroke = Stroke::new(1.0, CARET_COLOR);
        painter.rect_stroke(shown, 0.0, stroke, StrokeKind::Outside);
        painter.rect_filled(square(shown), 0.0, CARET_COLOR);
        if response.drag_stopped()
            && let Some(width) = self.resize.take()
        {
            self.act(history, Action::SetImageStyle(ImageStyle { width, align }));
            self.take_focus();
        }
    }

    /// The handle beside the block under the pointer. Dragging it moves the block,
    /// or all selected blocks if it is one of them.
    fn show_handle(
        &mut self,
        ui: &egui::Ui,
        state: &State,
        block: usize,
        history: &mut History,
        origin: Pos2,
    ) {
        let (top, bottom) = (self.tops[block], self.tops[block + 1]);
        let band = Rect::from_min_max(
            pos2(origin.x - GUTTER, origin.y + top),
            pos2(origin.x + text_width(&state.doc.design), origin.y + bottom),
        );
        let handle = state.doc.blocks[block].id;
        let id = Id::unique(("handle", handle));
        let is_shown = match &self.drag {
            Some(drag) => drag.handle == handle,
            // A quick drag leaves the block before it counts as one.
            None => ui.rect_contains_pointer(band) || ui.ctx().is_being_dragged(id),
        };
        if !is_shown {
            return;
        }
        let middle = band.top() + (bottom - top).min(40.0) / 2.0;
        let center = pos2(origin.x - GUTTER / 2.0, middle);
        let rect = Rect::from_center_size(center, vec2(HANDLE_WIDTH, 24.0));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        for dot in 0..6 {
            let (column, row) = ((dot % 2) as f32, (dot / 2) as f32);
            let at = center + vec2(6.0 * column - 3.0, 6.0 * row - 6.0);
            ui.painter().circle_filled(at, 1.5, HANDLE_COLOR);
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        let (first, last) = history.state().selection.blocks();
        if response.clicked() || (response.drag_started() && !(first..=last).contains(&block)) {
            self.go_to(history, state.start_of(block), false);
            self.act(history, Action::SelectBlock);
            self.take_focus();
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let y = pointer.y - origin.y;
            let middles = self
                .tops
                .windows(2)
                .map(|edges| (edges[0] + edges[1]) / 2.0);
            let to = middles.take_while(|middle| *middle < y).count();
            self.drag = Some(Drag { handle, to });
        }
    }

    /// Shows where dragged blocks would go, and moves them there when the button is
    /// released.
    fn finish_drag(&mut self, ui: &egui::Ui, history: &mut History, origin: Pos2) {
        let Some(to) = self.drag.as_ref().map(|drag| drag.to) else {
            return;
        };
        if !ui.input(|input| input.pointer.primary_down()) {
            self.drag = None;
            self.act(history, Action::MoveBlocksTo { to });
            return self.take_focus();
        }
        if let Some(top) = self.tops.get(to) {
            let y = origin.y + top;
            let ends = [
                pos2(origin.x, y),
                pos2(origin.x + text_width(&history.state().doc.design), y),
            ];
            ui.painter()
                .line_segment(ends, Stroke::new(2.0, CARET_COLOR));
        }
    }
}

/// The height of a block that has not been laid out yet.
fn guess_height(kind: &BlockKind) -> f32 {
    match kind {
        BlockKind::Heading { .. } | BlockKind::Paragraph(_) | BlockKind::ListItem { .. } => {
            let bytes = kind.text().map_or(0, Text::len);
            32.0 + bytes as f32 * 0.25
        }
        BlockKind::Math { .. } => 60.0,
        BlockKind::Image { .. } => 300.0,
    }
}
