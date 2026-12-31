//! Document model, editing, math, units, evaluator and file format.
//!
//! Pure functions over plain data: no window, no Typst, no files, no network
//! (plan Section 11).

pub mod calc;
pub mod design;
pub mod doc;
pub mod edit;
pub mod error;
pub mod format;
pub mod image;
pub mod info;
pub mod markdown;
pub mod math;
pub mod numbering;
pub mod numfmt;
pub mod units;
