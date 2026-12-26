//! Evaluation engine (plan Section 14).

pub mod eval;
pub mod quantity;

pub use eval::{Evaluator, Lookup};
pub use quantity::{Quantity, TempKind};
