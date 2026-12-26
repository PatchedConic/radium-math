//! Generates a long document of text and math for measurements (spike, M1-T4).

use crate::edit::Run;
use crate::math::{MathAction, MathRow, MathState, apply};

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Vec<Run>),
    Math(MathRow),
}

/// Paragraph and math pairs in the document. Together they fill about 50 pages.
const PAIRS: usize = 230;
/// The pair that has the very long paragraph instead of a normal one.
const LONG_PAIR: usize = 100;
const NORMAL_CHARS: usize = 600;
/// About three pages.
const LONG_CHARS: usize = 12_000;

const WORDS: [&str; 24] = [
    "the", "bracket", "carries", "a", "thrust", "load", "and", "its", "bending", "stress", "must",
    "stay", "below", "yield", "strength", "of", "material", "at", "each", "section", "office",
    "where", "bolts", "shear",
];

/// The block that holds the very long paragraph.
pub const LONG_BLOCK: usize = LONG_PAIR * 2;

/// About 50 pages: paragraphs and math blocks in turn. Always the same.
pub fn document() -> Vec<Block> {
    (0..PAIRS)
        .flat_map(|pair| {
            let chars = if pair == LONG_PAIR {
                LONG_CHARS
            } else {
                NORMAL_CHARS
            };
            [
                Block::Paragraph(paragraph(pair, chars)),
                Block::Math(math(pair)),
            ]
        })
        .collect()
}

/// At least `chars` characters of text, with bold words here and there. `seed`
/// chooses the words.
pub fn paragraph(seed: usize, chars: usize) -> Vec<Run> {
    // A linear congruential generator: enough variety, and no crate needed.
    let mut random = seed as u32;
    let mut next = |limit: usize| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 16) as usize % limit
    };
    let mut runs = vec![Run {
        text: format!("Paragraph {}:", seed + 1),
        bold: true,
    }];
    let mut length = 0;
    while length < chars {
        let bold = next(5) == 0;
        let words = if bold { 2 } else { 12 };
        let mut text = String::new();
        for _ in 0..words {
            text.push(' ');
            text.push_str(WORDS[next(WORDS.len())]);
        }
        length += text.len();
        runs.push(Run { text, bold });
    }
    runs
}

fn math(seed: usize) -> MathRow {
    let keys = format!("sigma_{seed}\u{1}:=F_{seed}\u{1}/A*2.{seed} in^2\u{1}\u{1}\u{1}+(M*c)/I");
    let state = keys.chars().fold(MathState::default(), |state, key| {
        // Character 1 stands for the Right arrow.
        let action = match key {
            '\u{1}' => MathAction::MoveRight,
            _ => MathAction::Type(key),
        };
        apply(&state, action)
    });
    state.row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prf_03_sample_document_has_text_math_and_a_long_paragraph() {
        let blocks = document();
        assert_eq!(blocks, document());
        let Block::Paragraph(runs) = &blocks[LONG_BLOCK] else {
            panic!("the long block is not a paragraph");
        };
        let length: usize = runs.iter().map(|run| run.text.len()).sum();
        assert!(length >= LONG_CHARS);
        let Block::Math(row) = &blocks[3] else {
            panic!("the second block of a pair is not math");
        };
        assert_eq!(row.to_string(), "sigma_1:=(F_1)/(A*2.1{in^2})+(M*c)/I");
    }
}
