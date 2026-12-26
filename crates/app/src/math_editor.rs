//! Edits one math expression with the keyboard and mouse (spike, M1-T3).

use eframe::egui::{
    self, Color32, ColorImage, Event, EventFilter, Id, Key, Modifiers, Rect, Sense, TextureHandle,
    TextureOptions, pos2, vec2,
};
use radium_core::math::{MathAction, MathCaret, MathRow, MathState, apply};
use radium_layout::{Direction, MathLayout, Point, layout_math};

/// Screen units per Typst point in the demo. Larger than for text, to show the caret well.
const ZOOM: f32 = 2.5;

struct Cached {
    row: MathRow,
    pixels_per_point: f32,
    layout: MathLayout,
    /// Made when the layout is first drawn.
    texture: Option<TextureHandle>,
}

pub struct MathEditor {
    state: MathState,
    zoom: f32,
    /// Set when the caret has moved and should be scrolled into view.
    reveal: bool,
    pixels_per_point: f32,
    cached: Option<Cached>,
}

impl MathEditor {
    pub fn new(row: MathRow, zoom: f32) -> Self {
        Self {
            state: MathState {
                row,
                caret: MathCaret::default(),
            },
            zoom,
            reveal: false,
            pixels_per_point: 1.0,
            cached: None,
        }
    }

    pub fn row(&self) -> &MathRow {
        &self.state.row
    }

    /// Frees the layout and its image. They are made again when next shown.
    pub fn forget_layout(&mut self) {
        self.cached = None;
    }

    /// The layout of the expression, made again only if it has changed.
    fn layout(&mut self) -> Result<&mut Cached, String> {
        let current = |cached: &Cached| {
            cached.row == self.state.row && cached.pixels_per_point == self.pixels_per_point
        };
        let cached = match self.cached.take() {
            Some(cached) if current(&cached) => cached,
            Some(_) | None => Cached {
                row: self.state.row.clone(),
                pixels_per_point: self.pixels_per_point,
                layout: layout_math(
                    &self.state.row,
                    f64::from(self.zoom * self.pixels_per_point),
                )?,
                texture: None,
            },
        };
        Ok(self.cached.insert(cached))
    }

    fn act(&mut self, action: MathAction) {
        self.state = apply(&self.state, action);
        self.reveal = true;
    }

    fn on_event(&mut self, event: &Event) -> Result<(), String> {
        match event {
            Event::Text(text) => text.chars().for_each(|c| self.act(MathAction::Type(c))),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => self.on_key(*key, *modifiers)?,
            _ => {}
        }
        Ok(())
    }

    fn on_key(&mut self, key: Key, modifiers: Modifiers) -> Result<(), String> {
        // Shortcuts are not part of this task.
        if modifiers.ctrl || modifiers.alt || modifiers.command {
            return Ok(());
        }
        match key {
            Key::ArrowLeft => self.act(MathAction::MoveLeft),
            Key::ArrowRight => self.act(MathAction::MoveRight),
            Key::ArrowUp => self.go_vertically(Direction::Up)?,
            Key::ArrowDown => self.go_vertically(Direction::Down)?,
            Key::Backspace => self.act(MathAction::DeleteBackward),
            Key::Delete => self.act(MathAction::DeleteForward),
            Key::Home => self.act(MathAction::SetCaret(MathCaret::default())),
            Key::End => self.act(MathAction::SetCaret(MathCaret {
                path: Vec::new(),
                index: self.state.row.0.len(),
            })),
            _ => {}
        }
        Ok(())
    }

    fn go_vertically(&mut self, direction: Direction) -> Result<(), String> {
        let caret = self.state.caret.clone();
        let target = self.layout()?.layout.positions.vertical(&caret, direction);
        if let Some(target) = target {
            self.act(MathAction::SetCaret(target));
        }
        Ok(())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, id: Id) -> Result<(), String> {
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
        }

        let pixels_per_point = self.pixels_per_point;
        let image = &self.layout()?.layout.image;
        let size = vec2(image.width as f32, image.height as f32) / pixels_per_point;
        let (_, area) = ui.allocate_space(size);
        self.on_click(ui, id, area)?;
        self.draw(ui, id, area)
    }

    fn on_click(&mut self, ui: &egui::Ui, id: Id, area: Rect) -> Result<(), String> {
        let response = ui.interact(area, id, Sense::click_and_drag());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let pressed = ui.input(|input| input.pointer.primary_pressed());
        if !pressed || !response.is_pointer_button_down_on() {
            return Ok(());
        }
        let Some(position) = response.interact_pointer_pos() else {
            return Ok(());
        };
        response.request_focus();
        let point = Point {
            x: f64::from((position.x - area.min.x) / self.zoom),
            y: f64::from((position.y - area.min.y) / self.zoom),
        };
        let target = self.layout()?.layout.positions.hit(point);
        self.act(MathAction::SetCaret(target));
        Ok(())
    }

    fn draw(&mut self, ui: &egui::Ui, id: Id, area: Rect) -> Result<(), String> {
        let caret = self.state.caret.clone();
        let reveal = std::mem::take(&mut self.reveal);
        let zoom = self.zoom;
        let cached = self.layout()?;
        let limit = ui.input(|input| input.max_texture_side);
        if cached.layout.image.height.max(cached.layout.image.width) > limit {
            return Err("this block is too large to draw".into());
        }
        let texture = cached.texture.get_or_insert_with(|| {
            let image = &cached.layout.image;
            let size = [image.width, image.height];
            let image = ColorImage::from_rgba_premultiplied(size, &image.rgba);
            ui.ctx().load_texture("math", image, TextureOptions::LINEAR)
        });
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), area, whole, Color32::WHITE);

        let rect = cached.layout.positions.caret_rect(&caret);
        if let Some(rect) = rect.filter(|_| ui.memory(|memory| memory.has_focus(id))) {
            let top_left = area.min + vec2(rect.x as f32, rect.top as f32) * zoom;
            let height = (rect.bottom - rect.top) as f32 * zoom;
            let bar = Rect::from_min_size(top_left, vec2(1.5, height));
            ui.painter().rect_filled(bar, 0.0, Color32::BLUE);
            if reveal {
                ui.scroll_to_rect(bar, None);
            }
        }
        Ok(())
    }
}

/// The math editor with instructions, starting from an empty expression.
pub struct MathDemo {
    editor: MathEditor,
    needs_focus: bool,
}

impl MathDemo {
    pub fn new() -> Self {
        Self {
            editor: MathEditor::new(MathRow::default(), ZOOM),
            needs_focus: true,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let id = Id::unique("math editor");
        // Done in the frame after a button click, because egui takes the focus
        // from the editor in the frame where something else is clicked.
        if self.needs_focus {
            ui.memory_mut(|memory| memory.request_focus(id));
            self.needs_focus = false;
        }
        ui.label("Type: sigma_max, Right arrow, :=F/A*2, Space, in^2");
        if ui.button("Clear").clicked() {
            *self = Self::new();
            ui.ctx().request_repaint();
        }
        if let Err(message) = self.editor.show(ui, id) {
            ui.colored_label(Color32::RED, message);
        }
        ui.label(format!("As text: {}", self.editor.state.row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, PointerButton, Pos2, RawInput};

    /// Runs the editor inside egui, but with no window.
    struct Harness {
        context: Context,
        editor: MathEditor,
    }

    impl Harness {
        fn new() -> Self {
            let mut harness = Self {
                context: Context::default(),
                editor: MathEditor::new(MathRow::default(), ZOOM),
            };
            harness
                .context
                .memory_mut(|memory| memory.request_focus(Id::unique("test")));
            // egui needs a frame to learn where the editor is.
            harness.frame(vec![]);
            harness
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
                events,
                ..RawInput::default()
            };
            let editor = &mut self.editor;
            let mut output = self.context.run_ui(input, |ui| {
                editor.show(ui, Id::unique("test")).unwrap();
            });
            // There is no window to draw them, and egui insists they be handled.
            output.textures_delta.clear();
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn enter_task_expression(&mut self) {
            self.frame(vec![Event::Text("sigma_max".into())]);
            self.key(Key::ArrowRight);
            for text in [":=F/A*2", " ", "in^2"] {
                self.frame(vec![Event::Text(text.into())]);
            }
        }
    }

    #[test]
    fn mth_01_typing_and_arrow_keys_enter_the_expression() {
        let mut harness = Harness::new();
        harness.enter_task_expression();
        let text = harness.editor.state.row.to_string();
        assert_eq!(text, "sigma_max:=F/(A*2{in^2})");
        harness.key(Key::ArrowUp);
        harness.frame(vec![Event::Text("1".into())]);
        let text = harness.editor.state.row.to_string();
        assert_eq!(text, "sigma_max:=F1/(A*2{in^2})");
    }

    #[test]
    fn mth_01_a_click_places_the_caret_in_a_part() {
        let mut harness = Harness::new();
        harness.enter_task_expression();
        for caret in harness.editor.state.row.carets() {
            let positions = &harness.editor.layout().unwrap().layout.positions;
            let rect = positions.caret_rect(&caret).unwrap();
            let middle = (rect.top + rect.bottom) / 2.0;
            let pos = pos2(rect.x as f32, middle as f32) * ZOOM;
            for pressed in [true, false] {
                harness.frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            assert_eq!(harness.editor.state.caret, caret);
        }
    }
}
