//! The list of units offered while one is typed.

use eframe::egui::{self, Area, Frame, Id, Key, Order, Rect, TextWrapMode, vec2};
use radium_core::edit::{Action, State};
use radium_core::units::suggest;

/// What a key did to the list.
pub enum KeyResult {
    /// The list does not use this key.
    Ignored,
    /// The list changed, but not the document.
    Used,
    Act(Action),
}

#[derive(Default)]
pub struct UnitMenu {
    /// Empty when the list is not shown.
    units: Vec<&'static str>,
    selected: Option<usize>,
}

impl UnitMenu {
    /// Call after every action. Only typing opens the list, so that it is not in
    /// the way of arrow keys and clicks.
    pub fn update(&mut self, was_typing: bool, state: &State) {
        let word = state.unit_word().filter(|_| was_typing);
        self.units = word.map(|word| suggest(&word)).unwrap_or_default();
        self.selected = None;
    }

    pub fn is_open(&self) -> bool {
        !self.units.is_empty()
    }

    /// Up and Down choose. Tab takes the chosen unit or the first one. Enter takes
    /// only a chosen one, because `5 m` followed by Enter must stay 5 m.
    pub fn on_key(&mut self, key: Key) -> KeyResult {
        let count = self.units.len();
        if count == 0 {
            return KeyResult::Ignored;
        }
        let take = |index: usize| match self.units.get(index) {
            Some(unit) => KeyResult::Act(Action::CompleteUnit((*unit).to_owned())),
            None => KeyResult::Ignored,
        };
        match (key, self.selected) {
            (Key::ArrowDown, None) => self.selected = Some(0),
            (Key::ArrowDown, Some(at)) => self.selected = Some((at + 1) % count),
            (Key::ArrowUp, None) => self.selected = Some(count - 1),
            (Key::ArrowUp, Some(at)) => self.selected = Some((at + count - 1) % count),
            (Key::Escape, _) => self.units.clear(),
            (Key::Tab, at) => return take(at.unwrap_or(0)),
            (Key::Enter, Some(at)) => return take(at),
            _ => return KeyResult::Ignored,
        }
        KeyResult::Used
    }

    /// Shows the list below the caret. Returns the action if a unit is clicked.
    pub fn show(&self, ui: &egui::Ui, caret: Rect) -> Option<Action> {
        if !self.is_open() {
            return None;
        }
        let area = Area::new(Id::unique("units"))
            .order(Order::Foreground)
            .fixed_pos(caret.left_bottom() + vec2(0.0, 4.0));
        let list = |ui: &mut egui::Ui| {
            // A name stays on one line, and the list grows to fit it.
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
            let mut clicked = None;
            for (index, unit) in self.units.iter().enumerate() {
                let is_selected = self.selected == Some(index);
                if ui.selectable_label(is_selected, *unit).clicked() {
                    clicked = Some(Action::CompleteUnit((*unit).to_owned()));
                }
            }
            clicked
        };
        let shown = area.show(ui.ctx(), |ui| Frame::popup(ui.style()).show(ui, list).inner);
        shown.inner
    }
}
