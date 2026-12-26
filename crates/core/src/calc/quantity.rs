//! Values with a dimension, and arithmetic on them (plan Section 15).
//!
//! Every operation checks dimensions, and gives an error instead of an infinite
//! or undefined number. A `Quantity` is therefore always finite.

use std::cmp::Ordering;

use super::show::{UnitSystem, default_unit};
use crate::error::{ErrorCode, MathError};
use crate::units::{Dimension, Exponent, UnitExpr};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantity {
    /// The value in SI base units.
    pub si: f64,
    pub dim: Dimension,
    pub temp: TempKind,
}

/// What a temperature means (UNT-06). Anything that is not a temperature is
/// `Ordinary`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempKind {
    /// In K or °R, which could be a temperature or a difference.
    Ordinary,
    /// Entered as °C or °F: a point on a scale.
    Absolute,
    /// Entered as Δ°C or Δ°F, or the difference of two absolute temperatures.
    Difference,
}

const TEMPERATURE: Dimension = Dimension::new([0, 0, 0, 0, 1, 0, 0]);

fn error(code: ErrorCode, message: impl Into<String>) -> MathError {
    MathError::new(code, message)
}

/// Names a dimension for an error message.
fn describe(dim: &Dimension) -> String {
    if dim.is_none() {
        "a plain number".to_owned()
    } else {
        let unit = default_unit(dim, TempKind::Ordinary, UnitSystem::Si);
        format!("a quantity in {unit}")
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
            let temp = TempKind::Ordinary;
            Ok(Quantity { si, dim, temp })
        }
    }

    /// The same value with another meaning. An error below absolute zero.
    fn meaning(self, temp: TempKind) -> Result<Quantity, MathError> {
        if temp == TempKind::Absolute && self.si < 0.0 {
            let message = "This temperature is below absolute zero.";
            return Err(error(ErrorCode::Undefined, message));
        }
        Ok(Quantity { temp, ..self })
    }

    /// An error if this is an absolute temperature, which has no meaning in most
    /// arithmetic: twice 20 °C is not 40 °C.
    pub fn not_absolute(&self, action: &str) -> Result<(), MathError> {
        if self.temp == TempKind::Absolute {
            let message = format!(
                "A temperature in °C or °F cannot be {action}. If it is a difference, enter it in \
                 Δ°C or Δ°F. If it is a temperature, use kelvin(T) or enter it in K."
            );
            return Err(error(ErrorCode::Temperature, message));
        }
        Ok(())
    }

    /// The function kelvin(T): an absolute temperature as an ordinary value.
    pub fn kelvin(&self) -> Result<Quantity, MathError> {
        if self.dim != TEMPERATURE {
            let message = format!(
                "kelvin needs a temperature. This is {}.",
                describe(&self.dim)
            );
            return Err(error(ErrorCode::Dimension, message));
        }
        if self.temp == TempKind::Difference {
            let message = "kelvin needs a temperature. This is a temperature difference.";
            return Err(error(ErrorCode::Temperature, message));
        }
        Quantity::new(self.si, self.dim)
    }

    /// A plain number.
    pub fn number(value: f64) -> Result<Quantity, MathError> {
        Quantity::new(value, Dimension::NONE)
    }

    /// This plain number of `unit`.
    pub fn with_unit(self, unit: &UnitExpr) -> Result<Quantity, MathError> {
        let value = self.plain("A value with its own unit cannot be given another one")?;
        let (scale, dim) = (unit.scale()?, unit.dimension()?);
        if let Some(offset) = unit.offset() {
            return Quantity::new(scale.to_si(value + offset), dim)?.meaning(TempKind::Absolute);
        }
        let si = scale.to_si(value);
        not_lost(si, value != 0.0)?;
        let quantity = Quantity::new(si, dim)?;
        if unit.is_difference() {
            quantity.meaning(TempKind::Difference)
        } else {
            Ok(quantity)
        }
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
        use TempKind::{Absolute, Difference, Ordinary};
        self.same_dimension(other, "add")?;
        let temp = match (self.temp, other.temp) {
            (Absolute, Absolute) => {
                let message = "Two temperatures in °C or °F cannot be added. If one is a \
                               difference, enter it in Δ°C or Δ°F. For an average, use \
                               T_1+(T_2-T_1)/2.";
                return Err(error(ErrorCode::Temperature, message));
            }
            // K added to an absolute temperature can only be a difference.
            (Absolute, Ordinary | Difference) | (Ordinary | Difference, Absolute) => Absolute,
            (Difference, Difference) => Difference,
            (Ordinary, Ordinary | Difference) | (Difference, Ordinary) => Ordinary,
        };
        Quantity::new(self.si + other.si, self.dim)?.meaning(temp)
    }

    pub fn minus(&self, other: &Quantity) -> Result<Quantity, MathError> {
        use TempKind::{Absolute, Difference, Ordinary};
        self.same_dimension(other, "subtract")?;
        let temp = match (self.temp, other.temp) {
            (Absolute, Absolute) | (Difference, Difference) => Difference,
            (Absolute, Difference) => Absolute,
            (Absolute, Ordinary) | (Ordinary, Absolute) => {
                let message = "The value in K or °R could be a temperature or a difference. For a \
                               difference, enter it in Δ°C or Δ°F. For two temperatures, use \
                               kelvin(T) on the one in °C or °F.";
                return Err(error(ErrorCode::Temperature, message));
            }
            (Difference, Absolute) => {
                let message = "A temperature cannot be subtracted from a temperature difference.";
                return Err(error(ErrorCode::Temperature, message));
            }
            (Ordinary, Ordinary | Difference) | (Difference, Ordinary) => Ordinary,
        };
        Quantity::new(self.si - other.si, self.dim)?.meaning(temp)
    }

    pub fn negated(&self) -> Result<Quantity, MathError> {
        self.not_absolute("negated")?;
        Quantity::new(-self.si, self.dim)?.meaning(self.temp)
    }

    pub fn times(&self, other: &Quantity) -> Result<Quantity, MathError> {
        self.not_absolute("multiplied")?;
        other.not_absolute("multiplied")?;
        let si = self.si * other.si;
        let dim = self.dim.times(&other.dim)?;
        not_lost(si, self.si != 0.0 && other.si != 0.0)?;
        // A number times a difference is still a difference.
        let temp = if self.dim.is_none() {
            other.temp
        } else if other.dim.is_none() {
            self.temp
        } else {
            TempKind::Ordinary
        };
        Quantity::new(si, dim)?.meaning(temp)
    }

    pub fn over(&self, other: &Quantity) -> Result<Quantity, MathError> {
        self.not_absolute("divided")?;
        other.not_absolute("used to divide")?;
        if other.si == 0.0 {
            return Err(error(ErrorCode::Undefined, "This divides by zero."));
        }
        let si = self.si / other.si;
        let dim = self.dim.per(&other.dim)?;
        not_lost(si, self.si != 0.0)?;
        let temp = if other.dim.is_none() {
            self.temp
        } else {
            TempKind::Ordinary
        };
        Quantity::new(si, dim)?.meaning(temp)
    }

    /// This to an exact power. A root is a power such as 1/2.
    pub fn to_exact_power(&self, power: Exponent) -> Result<Quantity, MathError> {
        self.not_absolute("raised to a power")?;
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
        use TempKind::{Absolute, Difference};
        self.same_dimension(other, "compare")?;
        if let (Absolute, Difference) | (Difference, Absolute) = (self.temp, other.temp) {
            let message = "A temperature cannot be compared with a temperature difference.";
            return Err(error(ErrorCode::Temperature, message));
        }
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
