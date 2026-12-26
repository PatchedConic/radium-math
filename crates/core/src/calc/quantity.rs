//! Values with a dimension, and arithmetic on them (plan Section 15).
//!
//! Every operation checks dimensions, and gives an error instead of an infinite
//! or undefined number. A `Quantity` is therefore always finite.

use std::cmp::Ordering;

use crate::error::{ErrorCode, MathError};
use crate::units::{Dimension, Exponent, UnitExpr};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantity {
    /// The value in SI base units.
    pub si: f64,
    pub dim: Dimension,
}

fn error(code: ErrorCode, message: impl Into<String>) -> MathError {
    MathError::new(code, message)
}

/// Names a dimension for an error message.
fn describe(dim: &Dimension) -> String {
    if dim.is_none() {
        "a plain number".to_owned()
    } else {
        format!("a quantity in {dim}")
    }
}

impl Quantity {
    /// An error if `si` is not a finite number.
    pub fn new(si: f64, dim: Dimension) -> Result<Quantity, MathError> {
        if si.is_nan() {
            Err(error(ErrorCode::Undefined, "This has no defined value."))
        } else if si.is_infinite() {
            Err(error(ErrorCode::Undefined, "This result is too large."))
        } else {
            Ok(Quantity { si, dim })
        }
    }

    /// A plain number.
    pub fn number(value: f64) -> Result<Quantity, MathError> {
        Quantity::new(value, Dimension::NONE)
    }

    /// This plain number of `unit`.
    pub fn with_unit(self, unit: &UnitExpr) -> Result<Quantity, MathError> {
        let value = self.plain("A value with its own unit cannot be given another one")?;
        Quantity::new(unit.scale()?.to_si(value), unit.dimension()?)
    }

    /// The value, if this is a plain number. `why` starts the message if not.
    pub fn plain(&self, why: &str) -> Result<f64, MathError> {
        if self.dim.is_none() {
            Ok(self.si)
        } else {
            let message = format!("{why}. This is {}.", describe(&self.dim));
            Err(error(ErrorCode::Dimension, message))
        }
    }

    fn same_dimension(&self, other: &Quantity, action: &str) -> Result<(), MathError> {
        if self.dim == other.dim {
            return Ok(());
        }
        let (a, b) = (describe(&self.dim), describe(&other.dim));
        let message = format!("Units do not match: cannot {action} {a} and {b}.");
        Err(error(ErrorCode::Dimension, message))
    }

    pub fn plus(&self, other: &Quantity) -> Result<Quantity, MathError> {
        self.same_dimension(other, "add")?;
        Quantity::new(self.si + other.si, self.dim)
    }

    pub fn minus(&self, other: &Quantity) -> Result<Quantity, MathError> {
        self.same_dimension(other, "subtract")?;
        Quantity::new(self.si - other.si, self.dim)
    }

    pub fn negated(&self) -> Result<Quantity, MathError> {
        Quantity::new(-self.si, self.dim)
    }

    pub fn times(&self, other: &Quantity) -> Result<Quantity, MathError> {
        let si = self.si * other.si;
        let dim = self.dim.times(&other.dim)?;
        not_lost(si, self.si != 0.0 && other.si != 0.0)?;
        Quantity::new(si, dim)
    }

    pub fn over(&self, other: &Quantity) -> Result<Quantity, MathError> {
        if other.si == 0.0 {
            return Err(error(ErrorCode::Undefined, "This divides by zero."));
        }
        let si = self.si / other.si;
        let dim = self.dim.per(&other.dim)?;
        not_lost(si, self.si != 0.0)?;
        Quantity::new(si, dim)
    }

    /// This to an exact power. A root is a power such as 1/2.
    pub fn to_exact_power(&self, power: Exponent) -> Result<Quantity, MathError> {
        let dim = self.dim.pow(power)?;
        let (numer, denom) = (*power.numer(), *power.denom());
        if self.si == 0.0 && numer < 0 {
            return Err(error(ErrorCode::Undefined, "This divides by zero."));
        }
        if self.si < 0.0 && denom % 2 == 0 {
            let message = "An even root of a negative number has no real value.";
            return Err(error(ErrorCode::Undefined, message));
        }
        let si = match (numer, denom) {
            (1, 2) => self.si.sqrt(),
            (1, 3) => self.si.cbrt(),
            (_, 1) => self.si.powf(f64::from(numer)),
            _ => {
                // An odd root of a negative number is negative.
                let size = self.si.abs().powf(f64::from(numer) / f64::from(denom));
                if self.si < 0.0 && numer % 2 != 0 {
                    -size
                } else {
                    size
                }
            }
        };
        not_lost(si, self.si != 0.0)?;
        Quantity::new(si, dim)
    }

    /// Which is larger. The two are compared exactly as calculated.
    pub fn compare(&self, other: &Quantity) -> Result<Ordering, MathError> {
        self.same_dimension(other, "compare")?;
        // Finite numbers can always be ordered.
        self.si
            .partial_cmp(&other.si)
            .ok_or_else(|| error(ErrorCode::Undefined, "This has no defined value."))
    }
}

/// An error if a result that cannot be zero was rounded to zero.
pub fn not_lost(si: f64, is_nonzero: bool) -> Result<(), MathError> {
    if si == 0.0 && is_nonzero {
        let message = "This result is too small to calculate.";
        Err(error(ErrorCode::Undefined, message))
    } else {
        Ok(())
    }
}
