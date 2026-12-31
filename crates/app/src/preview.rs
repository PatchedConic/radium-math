//! The document as it will be printed, page by page (STY-07). It can be read but not
//! edited.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, Event, FontId, Key, Rect, ScrollArea, Stroke, StrokeKind, pos2, vec2,
};
use radium_core::doc::BlockId;
use radium_layout::Picture;

use crate::canvas::{DESK_COLOR, ERROR_COLOR, PAPER_COLOR, ZOOM};
use crate::commands::{self, Command};
use crate::page_thread::{PageThread, Paged};
use crate::strip::Strip;

/// Between two pages. The number of the page above stands in it.
const GAP: f32 = 32.0;
const EDGE_COLOR: Color32 = Color32::from_gray(190);
const NOTE_COLOR: Color32 = Color32::from_gray(90);
const NOTE_SIZE: f32 = 12.0;

/// How far an arrow key scrolls.
const STEP: f32 = 60.0;

pub struct Preview {
    /// The block to show first, until its page is known.
    start: Option<BlockId>,
    /// The pages that the pictures are of.
    paged: Option<Arc<Paged>>,
    /// Pixels per point of the pictures.
    scale: f64,
    /// The pages that are visible.
    pictures: HashMap<usize, (Picture, Strip)>,
    /// Where the next frame must scroll to.
    scroll_to: Option<f32>,
    offset: f32,
    window_height: f32,
}

impl Preview {
    /// Begins at the page with this block.
    pub fn new(start: BlockId) -> Preview {
        Preview {
            start: Some(start),
            paged: None,
            scale: 0.0,
            pictures: HashMap::new(),
            scroll_to: None,
            offset: 0.0,
            window_height: 0.0,
        }
    }

    /// Scrolls with the keys, and returns the commands that were pressed. Escape gives
    /// the one that closes the preview.
    pub fn handle_input(&mut self, ui: &egui::Ui) -> Vec<Command> {
        let mut found = Vec::new();
        for event in ui.input(|input| input.events.clone()) {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if let Some(command) = commands::for_key(modifiers, key) {
                found.push(command);
                continue;
            }
            let from = self.scroll_to.unwrap_or(self.offset);
            let page = 0.9 * self.window_height;
            let to = match key {
                Key::Escape => {
                    found.push(Command::Preview);
                    continue;
                }
                Key::ArrowUp => from - STEP,
                Key::ArrowDown => from + STEP,
                Key::PageUp => from - page,
                Key::PageDown => from + page,
                Key::Home => 0.0,
                // egui stops at the end.
                Key::End => 1e9,
                _ => continue,
            };
            self.scroll_to = Some(to.max(0.0));
        }
        found
    }

    pub fn show(&mut self, ui: &mut egui::Ui, thread: &PageThread) {
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, DESK_COLOR);
        let note = if thread.has_failed() {
            Some("The pages could not be made because of a fault in the app.")
        } else if !thread.is_current() {
            Some("Updating…")
        } else {
            None
        };
        if let Some(paged) = thread.paged() {
            self.show_pages(ui, paged);
        }
        if let Some(note) = note {
            let font = FontId::proportional(NOTE_SIZE);
            let at = whole.left_top() + vec2(8.0, 8.0);
            ui.painter()
                .text(at, Align2::LEFT_TOP, note, font, NOTE_COLOR);
        }
    }

    fn show_pages(&mut self, ui: &mut egui::Ui, paged: &Arc<Paged>) {
        let pages = &paged.pages;
        let pixels_per_point = ui.ctx().pixels_per_point();
        let (width, height) = pages.size();
        let room = (ui.available_width() - 2.0 * GAP).max(100.0);
        let zoom = ZOOM.min(room / width as f32);
        let scale = f64::from(zoom * pixels_per_point);
        let is_same = self.paged.as_ref().is_some_and(|p| Arc::ptr_eq(p, paged));
        if !is_same || self.scale != scale {
            self.pictures.clear();
            self.paged = Some(Arc::clone(paged));
            self.scale = scale;
        }
        // Whole pixels, so that the pictures are sharp.
        let on_screen = |points: f64| (points * scale).round() as f32 / pixels_per_point;
        let size = vec2(on_screen(width), on_screen(height));
        let step = size.y + GAP;
        if let Some(page) = self.start.take().and_then(|block| paged.page_of(block)) {
            self.scroll_to = Some(page as f32 * step);
        }
        self.window_height = ui.available_height();
        let mut area = ScrollArea::vertical().auto_shrink(false).animated(false);
        if let Some(offset) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let output = area.show_viewport(ui, |ui, window| {
            ui.set_min_size(vec2(ui.available_width(), GAP + pages.len() as f32 * step));
            let content = ui.max_rect();
            let first = (window.top() / step).floor().max(0.0) as usize;
            let last = (window.bottom() / step).ceil().max(0.0) as usize;
            let visible = first..last.min(pages.len());
            self.pictures.retain(|page, _| visible.contains(page));
            let snap = |x: f32| (x * pixels_per_point).round() / pixels_per_point;
            let left = snap(content.center().x - size.x / 2.0);
            for page in visible {
                let top = snap(content.top() + GAP + page as f32 * step);
                let paper = Rect::from_min_size(pos2(left, top), size);
                self.show_page(ui, paged, page, paper);
            }
        });
        self.offset = output.state.clamped_offset().y;
    }

    fn show_page(&mut self, ui: &egui::Ui, paged: &Paged, page: usize, paper: Rect) {
        let painter = ui.painter();
        painter.rect_filled(paper, 0.0, PAPER_COLOR);
        if !self.pictures.contains_key(&page)
            && let Some(picture) = paged.pages.picture(page, self.scale)
        {
            self.pictures.insert(page, (picture, Strip::default()));
        }
        if let Some((picture, strip)) = self.pictures.get_mut(&page)
            && let Err(message) = strip.paint(ui, picture, paper)
        {
            let font = FontId::proportional(14.0);
            let text = format!("This page cannot be shown: {message}.");
            let at = paper.left_top() + vec2(10.0, 10.0);
            painter.text(at, Align2::LEFT_TOP, text, font, ERROR_COLOR);
        }
        let edge = Stroke::new(1.0, EDGE_COLOR);
        painter.rect_stroke(paper, 0.0, edge, StrokeKind::Outside);
        let number = format!("Page {} of {}", page + 1, paged.pages.len());
        let at = paper.center_bottom() + vec2(0.0, GAP / 2.0);
        let font = FontId::proportional(NOTE_SIZE);
        painter.text(at, Align2::CENTER_CENTER, number, font, NOTE_COLOR);
    }
}
