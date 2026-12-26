//! Scrolls and edits a 50-page document, and measures how long that takes
//! (spike, M1-T4).
//!
//! Only blocks near the visible area have images. The page layout runs on
//! another thread.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::Instant;

use eframe::egui::{self, Color32, Event, Id, RawInput, Rect, ScrollArea, UiBuilder, vec2};
use radium_core::sample::{Block, LONG_BLOCK, document};
use radium_layout::{TEXT_WIDTH, paginate};

use crate::editor::{Editor, ZOOM};
use crate::math_editor::MathEditor;

/// Space between blocks, in screen units.
const GAP: f32 = 4.0;

enum BlockEditor {
    Text(Editor),
    Math(MathEditor),
}

impl BlockEditor {
    fn new(block: Block) -> Self {
        match block {
            Block::Paragraph(runs) => Self::Text(Editor::with_width(runs, TEXT_WIDTH)),
            Block::Math(row) => Self::Math(MathEditor::new(row, ZOOM)),
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, id: Id) -> Result<(), String> {
        match self {
            Self::Text(editor) => editor.show(ui, id),
            Self::Math(editor) => editor.show(ui, id),
        }
    }

    fn content(&self) -> Block {
        match self {
            Self::Text(editor) => Block::Paragraph(editor.runs().to_vec()),
            Self::Math(editor) => Block::Math(editor.row().clone()),
        }
    }

    fn forget_layout(&mut self) {
        match self {
            Self::Text(editor) => editor.forget_layout(),
            Self::Math(editor) => editor.forget_layout(),
        }
    }
}

/// The height of a block on screen, guessed until it has been laid out.
#[derive(Clone, Copy)]
struct Height {
    value: f32,
    known: bool,
}

fn guess_height(block: &Block) -> Height {
    let value = match block {
        Block::Paragraph(runs) => {
            let bytes: usize = runs.iter().map(|run| run.text.len()).sum();
            30.0 + bytes as f32 * 0.23
        }
        Block::Math(_) => 60.0,
    };
    Height {
        value,
        known: false,
    }
}

/// What a measured frame did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    TypeInParagraph,
    TypeInMath,
    TypeInLongParagraph,
    Scroll,
}

const ALL_WORK: [Work; 4] = [
    Work::TypeInParagraph,
    Work::TypeInMath,
    Work::TypeInLongParagraph,
    Work::Scroll,
];

impl Work {
    fn name(self) -> &'static str {
        match self {
            Self::TypeInParagraph => "Typing, normal paragraph",
            Self::TypeInMath => "Typing, math block",
            Self::TypeInLongParagraph => "Typing, very long paragraph",
            Self::Scroll => "Scrolling",
        }
    }

    /// The block that the automatic run types into.
    fn block(self) -> Option<usize> {
        match self {
            Self::TypeInParagraph => Some(240),
            Self::TypeInMath => Some(241),
            Self::TypeInLongParagraph => Some(LONG_BLOCK),
            Self::Scroll => None,
        }
    }

    fn typing_in(block: usize, editor: &BlockEditor) -> Self {
        match editor {
            BlockEditor::Text(_) if block == LONG_BLOCK => Self::TypeInLongParagraph,
            BlockEditor::Text(_) => Self::TypeInParagraph,
            BlockEditor::Math(_) => Self::TypeInMath,
        }
    }
}

/// "median, 95% within, slowest" of times in milliseconds.
fn summary(times: &[f32]) -> String {
    let mut times = times.to_vec();
    times.sort_by(f32::total_cmp);
    let Some(slowest) = times.last() else {
        return "not measured yet".into();
    };
    format!(
        "median {:.1} ms, 95% within {:.1} ms, slowest {slowest:.1} ms ({} frames)",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times.len(),
    )
}

/// Lays out the pages on another thread, one run at a time.
struct Pagination {
    running: Option<Receiver<Result<(usize, f32), String>>>,
    /// The document has changed since the current run began.
    stale: bool,
    pages: usize,
    times: Vec<f32>,
    error: Option<String>,
}

impl Pagination {
    fn update(&mut self, blocks: &[Block], context: &egui::Context) {
        match self.running.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok((pages, ms)))) => {
                self.running = None;
                self.pages = pages;
                self.times.push(ms);
            }
            Some(Ok(Err(message))) => {
                self.running = None;
                self.error = Some(message);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.running = None;
                self.error = Some("the page layout stopped".into());
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if !self.stale || self.running.is_some() {
            return;
        }
        self.stale = false;
        let (sender, receiver) = channel();
        self.running = Some(receiver);
        let (blocks, context) = (blocks.to_vec(), context.clone());
        thread::spawn(move || {
            let start = Instant::now();
            let result = paginate(&blocks);
            let ms = start.elapsed().as_secs_f32() * 1000.0;
            // Sending fails only if the demo was closed in the meantime.
            let _ = sender.send(result.map(|paged| (paged.pages, ms)));
            context.request_repaint();
        });
    }
}

/// The automatic run: types into three blocks, then scrolls to the end.
#[derive(Clone, Copy)]
struct Script {
    /// Position in `ALL_WORK`.
    step: usize,
    /// Frames since the step began.
    frame: usize,
}

/// Frames at the start of a step that let the block appear first.
const SETTLE_FRAMES: usize = 10;
/// Tests take fewer and longer steps, because their build is not optimized.
const KEYSTROKES: usize = if cfg!(test) { 6 } else { 60 };
/// A key every third frame, so that keystrokes do not share a frame.
const FRAMES_PER_KEY: usize = 3;
const SCROLL_PER_FRAME: f32 = if cfg!(test) { 500.0 } else { 200.0 };

pub struct DocumentDemo {
    editors: Vec<BlockEditor>,
    heights: Vec<Height>,
    /// The content of the editors, for the page layout.
    blocks: Vec<Block>,
    pagination: Pagination,
    script: Option<Script>,
    /// Where to scroll in the next frame.
    scroll_to: Option<f32>,
    offset: f32,
    bottom: f32,
    /// What the frame before this one did.
    last_work: Option<Work>,
    /// Times for each kind in `ALL_WORK`.
    times: [Vec<f32>; 4],
}

fn block_id(block: usize) -> Id {
    Id::unique(("document block", block))
}

impl DocumentDemo {
    pub fn new() -> Self {
        let blocks = document();
        Self {
            heights: blocks.iter().map(guess_height).collect(),
            editors: blocks.iter().cloned().map(BlockEditor::new).collect(),
            blocks,
            pagination: Pagination {
                running: None,
                stale: true,
                pages: 0,
                times: Vec::new(),
                error: None,
            },
            script: None,
            scroll_to: None,
            offset: 0.0,
            bottom: 0.0,
            last_work: None,
            times: Default::default(),
        }
    }

    /// Starts the automatic run, which measures from fresh.
    pub fn start_measuring(&mut self) {
        self.times = Default::default();
        self.script = Some(Script { step: 0, frame: 0 });
    }

    /// During the automatic run, puts its keystrokes in place of real input, so
    /// that using the mouse or keyboard does not disturb it.
    pub fn before_frame(&mut self, input: &mut RawInput) {
        let Some(script) = &self.script else { return };
        input.events.clear();
        if ALL_WORK[script.step].block().is_some()
            && script.frame >= SETTLE_FRAMES
            && script.frame.is_multiple_of(FRAMES_PER_KEY)
        {
            input.events.push(Event::Text("e".into()));
        }
    }

    /// `frame_time` is how long the frame before took, in seconds: input,
    /// layout, drawing and handing over to the graphics system, without waiting
    /// for the screen.
    pub fn show(&mut self, ui: &mut egui::Ui, frame_time: Option<f32>) {
        if let (Some(work), Some(seconds)) = (self.last_work.take(), frame_time) {
            let at = ALL_WORK.iter().position(|each| *each == work);
            if let Some(times) = at.and_then(|at| self.times.get_mut(at)) {
                times.push(seconds * 1000.0);
            }
            // Shows the new number.
            ui.ctx().request_repaint();
        }
        self.pagination.update(&self.blocks, ui.ctx());
        self.run_script(ui);
        self.show_results(ui);
        ui.separator();
        self.show_canvas(ui);
    }

    fn results(&self) -> String {
        let mut lines: Vec<String> = ALL_WORK
            .iter()
            .zip(&self.times)
            .map(|(work, times)| format!("{}: {}", work.name(), summary(times)))
            .collect();
        let first = self.pagination.times.first();
        lines.push(format!(
            "Page layout: {} pages, first {:.0} ms, later {}",
            self.pagination.pages,
            first.copied().unwrap_or_default(),
            summary(self.pagination.times.get(1..).unwrap_or_default()),
        ));
        lines.join("\n")
    }

    fn show_results(&mut self, ui: &mut egui::Ui) {
        let results = self.results();
        ui.horizontal(|ui| {
            let running = self.script.is_some();
            let start = egui::Button::new("Run measurements (about 20 s)");
            if ui.add_enabled(!running, start).clicked() {
                self.start_measuring();
                ui.ctx().request_repaint();
            }
            if ui.button("Copy results").clicked() {
                ui.ctx().copy_text(results.clone());
            }
            if running {
                ui.label("Running. The mouse and keyboard are ignored.");
            }
        });
        ui.label(results);
        if let Some(message) = &self.pagination.error {
            ui.colored_label(Color32::RED, message);
        }
    }

    fn top_of(&self, block: usize) -> f32 {
        let above = self.heights.iter().take(block);
        above.map(|height| height.value + GAP).sum()
    }

    /// Moves the automatic run on by one frame.
    fn run_script(&mut self, ui: &egui::Ui) {
        let Some(Script { step, frame }) = self.script else {
            return;
        };
        ui.ctx().request_repaint();
        let work = ALL_WORK[step];
        let begins = frame == 0;
        let frame = frame + 1;
        self.script = Some(Script { step, frame });
        if let Some(block) = work.block() {
            if begins {
                self.scroll_to = Some(self.top_of(block));
                ui.memory_mut(|memory| memory.request_focus(block_id(block)));
                if let BlockEditor::Text(editor) = &mut self.editors[block] {
                    let length: usize = editor.runs().iter().map(|run| run.text.len()).sum();
                    editor.place_caret(length / 2);
                }
            }
            if frame > SETTLE_FRAMES + KEYSTROKES * FRAMES_PER_KEY {
                self.script = Some(Script {
                    step: step + 1,
                    frame: 0,
                });
            }
        } else if begins {
            if let Some(focused) = ui.memory(|memory| memory.focused()) {
                ui.memory_mut(|memory| memory.surrender_focus(focused));
            }
            self.scroll_to = Some(0.0);
        } else if frame > SETTLE_FRAMES {
            self.scroll_to = Some(self.offset + SCROLL_PER_FRAME);
            if self.offset >= self.bottom - 1.0 {
                self.script = None;
                self.scroll_to = None;
                println!("{}", self.results());
            }
        }
    }

    fn show_canvas(&mut self, ui: &mut egui::Ui) {
        let focused = ui.memory(|memory| memory.focused());
        let focused = focused.and_then(|id| (0..self.editors.len()).find(|b| block_id(*b) == id));
        let typed = ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, Event::Text(_) | Event::Key { pressed: true, .. }))
        });

        let mut area = ScrollArea::vertical().auto_shrink(false).animated(false);
        if let Some(offset) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let output = area.show_viewport(ui, |ui, viewport| {
            self.show_blocks(ui, viewport, focused);
        });

        let before = std::mem::replace(&mut self.offset, output.state.clamped_offset().y);
        self.bottom = output.content_size.y - output.inner_rect.height();
        if let Some(block) = focused.filter(|_| typed) {
            let editor = &self.editors[block];
            self.last_work = Some(Work::typing_in(block, editor));
            let content = editor.content();
            if content != self.blocks[block] {
                self.blocks[block] = content;
                self.pagination.stale = true;
                ui.ctx().request_repaint();
            }
        } else if before != self.offset {
            self.last_work = Some(Work::Scroll);
        }
    }

    /// Shows the blocks in `viewport`, the visible part of the document.
    fn show_blocks(&mut self, ui: &mut egui::Ui, viewport: Rect, focused: Option<usize>) {
        ui.set_height(self.top_of(self.editors.len()));
        let origin = ui.min_rect().min;
        let screen = viewport.height();
        let mut top = 0.0;
        let mut shift = 0.0;
        for (block, editor) in self.editors.iter_mut().enumerate() {
            let height = self.heights[block];
            let bottom = top + height.value;
            let visible = bottom > viewport.top() && top < viewport.bottom();
            // The block with the focus must see the keys even when scrolled away.
            if visible || focused == Some(block) {
                let size = vec2(TEXT_WIDTH as f32 * ZOOM, height.value);
                let rect = Rect::from_min_size(origin + vec2(0.0, top), size);
                let shown = ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    if let Err(message) = editor.show(ui, block_id(block)) {
                        ui.colored_label(Color32::RED, message);
                    }
                    ui.min_rect().height()
                });
                let value = shown.inner;
                // A wrong guess above the visible area must not move what the
                // user is looking at.
                if !height.known && top < viewport.top() {
                    shift += value - height.value;
                }
                if value != height.value {
                    ui.ctx().request_repaint();
                }
                self.heights[block] = Height { value, known: true };
            } else if bottom < viewport.top() - screen || top > viewport.bottom() + screen {
                editor.forget_layout();
            }
            top += height.value + GAP;
        }
        if shift != 0.0 && self.script.is_none() {
            self.scroll_to = Some(viewport.top() + shift);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Pos2, pos2};

    fn frame(context: &Context, demo: &mut DocumentDemo) {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, pos2(900.0, 700.0))),
            max_texture_side: Some(8192),
            ..RawInput::default()
        };
        demo.before_frame(&mut input);
        let mut output = context.run_ui(input, |ui| demo.show(ui, Some(0.001)));
        // There is no window to draw them, and egui insists they be handled.
        output.textures_delta.clear();
    }

    #[test]
    fn prf_03_automatic_run_types_and_scrolls_the_whole_document() {
        let context = Context::default();
        let mut demo = DocumentDemo::new();
        frame(&context, &mut demo);
        demo.start_measuring();
        let mut frames = 0;
        while demo.script.is_some() {
            frame(&context, &mut demo);
            frames += 1;
            assert!(frames < 3_000, "the run did not end");
        }
        frame(&context, &mut demo);
        let fresh = document();
        for (work, times) in ALL_WORK.iter().zip(&demo.times) {
            if let Some(block) = work.block() {
                assert!(times.len() >= KEYSTROKES - 1, "{work:?}: {}", times.len());
                assert_ne!(demo.blocks[block], fresh[block], "{work:?}");
            } else {
                assert!(times.len() > 100, "{work:?}: {}", times.len());
            }
        }
        // Every block was laid out on the way down, but few are kept.
        assert!(demo.heights.iter().filter(|h| h.known).count() > 450);
    }

    #[test]
    fn prf_03_only_the_visible_part_of_a_long_block_is_drawn() {
        let context = Context::default();
        let mut demo = DocumentDemo::new();
        let inside = |demo: &DocumentDemo| demo.top_of(LONG_BLOCK) + 900.0;
        // Again until the height is known instead of guessed.
        for _ in 0..3 {
            demo.scroll_to = Some(inside(&demo));
            frame(&context, &mut demo);
        }
        let BlockEditor::Text(editor) = &demo.editors[LONG_BLOCK] else {
            panic!("the long block is not a paragraph");
        };
        let rows = editor.drawn_rows();
        assert!(rows.start > 500 && rows.contains(&1_000), "{rows:?}");
        assert!(rows.len() < 1_200, "{rows:?}");
        assert!(demo.heights[LONG_BLOCK].value > 2_000.0);
    }
}
