//! Evaluation engine (plan Section 14).

pub mod eval;
pub mod function;
pub mod notes;
mod numeric;
mod quantity;
pub mod show;
pub mod walk;
pub mod work;

pub use eval::{Evaluator, Lookup};
pub use quantity::{Quantity, TempKind};
pub use show::{Outcome, Shown, UnitSystem, outcome, show};
pub use walk::{
    Calculation, Calculator, Cancelled, Control, MathBlock, REGION_TIME_LIMIT, RegionResult,
};
pub use work::Calculated;
