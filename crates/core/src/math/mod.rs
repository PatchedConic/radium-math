//! Math: the editing tree, its saved text, and the parser.
//!
//! The way from text to a calculation is text -> [`MathRow`] -> [`Expr`]. The
//! editor changes the `MathRow`, and the evaluator reads the `Expr`.

pub mod caret;
pub mod entry;
pub mod expr;
pub mod parse;
pub mod text;
pub mod tree;

pub use caret::{MathCaret, Step};
pub use entry::{MathEdit, Template};
pub use expr::{Expr, Name, Region};
pub use parse::{
    ParsedRegion, defined_name, parse_region, parse_unit, result_slot, result_unit, shows_result,
};
pub use tree::{BigOp, MathNode, MathRow, Part};
