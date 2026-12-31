//! Opens and calculates the documents in `examples`, so that they keep working as
//! the app changes.

#![allow(
    clippy::disallowed_methods,
    reason = "a test may read its own data files; radium-core itself may not"
)]

use std::path::Path;
use std::time::Duration;

use radium_core::calc::{Calculated, Calculator, Control, MathBlock, Outcome};
use radium_core::doc::{BlockKind, Document, Inline};
use radium_core::format;

/// The last section of the tour, whose math is wrong on purpose.
const MISTAKES: &str = "8. When something is wrong";

/// Reads one of the documents.
fn open(name: &str) -> Document {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let bytes = std::fs::read(folder.join(name)).expect("the example can be read");
    format::read(&bytes).expect("the example is a valid document")
}

/// Nothing cancels the calculation, and its time does not run.
fn control() -> Control<'static> {
    Control {
        time: &|| Duration::ZERO,
        limit: Duration::from_secs(1),
        cancelled: &|| false,
    }
}

/// True unless it is an error or a check that fails.
fn is_fine(outcome: &Outcome) -> bool {
    matches!(
        outcome,
        Outcome::Nothing | Outcome::Value(_) | Outcome::Check { pass: true, .. }
    )
}

/// An analysis by the user, which was the exit criterion of M4.
#[test]
fn fil_01_the_maxwell_coupling_opens_and_calculates() {
    let doc = open("Contact Stress in a Maxwell Coupling.rmath");
    let mut blocks = Vec::new();
    let mut styles = Vec::new();
    for block in &doc.blocks {
        if let BlockKind::Math { row, style, .. } = &block.kind {
            blocks.push(MathBlock { id: block.id, row });
            styles.push(*style);
        }
    }
    let calculation = Calculator::default().calculate(&blocks, control());
    let calculated = Calculated {
        blocks: &blocks,
        styles: &styles,
        calculation: &calculation.expect("nothing cancels this"),
        settings: doc.settings,
    };
    assert!(!blocks.is_empty());
    for (block, outcome) in blocks.iter().zip(calculated.outcomes()) {
        assert!(is_fine(&outcome), "{}: {outcome:?}", block.row);
    }
}

#[test]
fn fil_01_the_feature_tour_opens_and_calculates() {
    let doc = open("feature-tour.rmath");

    let mut blocks = Vec::new();
    let mut styles = Vec::new();
    // Each name, and how many math blocks are above it.
    let mut live_values = Vec::new();
    let mut before_mistakes = None;
    for block in &doc.blocks {
        match &block.kind {
            BlockKind::Math { row, style, .. } => {
                blocks.push(MathBlock { id: block.id, row });
                styles.push(*style);
            }
            BlockKind::Heading { text, .. }
            | BlockKind::Paragraph(text)
            | BlockKind::ListItem { text, .. }
            | BlockKind::Image { caption: text, .. } => {
                for run in text.runs() {
                    if run.text == MISTAKES {
                        before_mistakes = Some(blocks.len());
                    }
                    if let Some(Inline::Value(name)) = &run.format.inline {
                        live_values.push((name, blocks.len()));
                    }
                }
            }
        }
    }
    let before_mistakes = before_mistakes.expect("the tour has a section about mistakes");

    let calculation = Calculator::default().calculate(&blocks, control());
    let calculated = Calculated {
        blocks: &blocks,
        styles: &styles,
        calculation: &calculation.expect("nothing cancels this"),
        settings: doc.settings,
    };
    let outcomes = calculated.outcomes();
    let (fine, mistakes) = outcomes.split_at(before_mistakes);
    for (block, outcome) in blocks.iter().zip(fine) {
        assert!(is_fine(outcome), "{}: {outcome:?}", block.row);
    }
    // All but the definition that stands too far down.
    let wrong = mistakes.iter().filter(|outcome| !is_fine(outcome)).count();
    assert_eq!((mistakes.len(), wrong), (6, 5));

    assert!(!live_values.is_empty());
    for (name, above) in live_values {
        let value = calculated.live_value(name, above);
        assert!(value.is_ok(), "{name}: {value:?}");
    }
}
