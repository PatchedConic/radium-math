//! The list of all checks in the document, beside the page (MTH-14).

use eframe::egui::{Button, Color32, RichText, ScrollArea, Ui};
use radium_core::calc::Outcome;
use radium_core::calc::notes::{CheckState, is_check};
use radium_core::doc::Document;

use crate::calc_thread::Outcomes;

const GOOD: Color32 = Color32::from_rgb(28, 110, 48);
const BAD: Color32 = Color32::from_rgb(176, 28, 28);
const WAITING: Color32 = Color32::from_gray(110);

/// Shows the list. Returns the position of the block that the user clicked.
pub fn show(ui: &mut Ui, doc: &Document, outcomes: &Outcomes) -> Option<usize> {
    let mut checks = Vec::new();
    for (index, block) in doc.blocks.iter().enumerate() {
        if let Some(row) = block.kind.math().filter(|row| is_check(row)) {
            // A new block has no outcome until its calculation starts.
            let outcome = outcomes.get(&block.id).unwrap_or(&Outcome::Pending);
            checks.push((index, row, CheckState::of(outcome)));
        }
    }
    let states: Vec<_> = checks.iter().map(|(_, _, state)| *state).collect();
    ui.add_space(4.0);
    ui.strong("Checks");
    ui.label(summary(&states));
    ui.separator();
    let mut chosen = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for (index, row, state) in checks {
            let (word, color) = match state {
                CheckState::Pass => ("pass", GOOD),
                CheckState::Fail => ("fail", BAD),
                CheckState::Error => ("error", BAD),
                CheckState::Pending => ("…", WAITING),
            };
            let text = row.to_string();
            ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(word).color(color));
                    let button = Button::new(&text).frame(false).truncate();
                    if ui.add(button).on_hover_text(&text).clicked() {
                        chosen = Some(index);
                    }
                });
            });
        }
    });
    chosen
}

/// How many checks there are in each state. "All pass" needs every one of them.
fn summary(states: &[CheckState]) -> String {
    let count = |state| states.iter().filter(|other| **other == state).count();
    let passed = count(CheckState::Pass);
    if states.is_empty() {
        return "There are none. A comparison such as MS > 0 is a check.".into();
    }
    if passed == states.len() {
        return format!("All {passed} pass");
    }
    let parts = [
        (count(CheckState::Fail), "fail"),
        (count(CheckState::Error), "with an error"),
        (count(CheckState::Pending), "not finished"),
        (passed, "pass"),
    ];
    let parts = parts.iter().filter(|(count, _)| *count > 0);
    let parts: Vec<_> = parts
        .map(|(count, word)| format!("{count} {word}"))
        .collect();
    format!("{} of {}", parts.join(", "), states.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mth_14_the_summary_never_hides_a_check_that_did_not_pass() {
        use CheckState::{Error, Fail, Pass, Pending};
        for (states, expected) in [
            (&[Pass, Pass][..], "All 2 pass"),
            (&[Pass, Fail, Pass], "1 fail, 2 pass of 3"),
            (&[Error, Pending], "1 with an error, 1 not finished of 2"),
        ] {
            assert_eq!(summary(states), expected);
        }
        assert!(summary(&[]).starts_with("There are none"));
    }
}
