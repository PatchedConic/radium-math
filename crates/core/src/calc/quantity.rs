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
    /// How far `si` can be from the exact value because something was too small for an
    /// `f64` and became zero. The evaluator allows it only inside integrals and sums,
    /// which check that all of it together does not matter. Otherwise it is 0.
    pub lost: f64,
}

/// The smallest number above zero. What is rounded to zero is smaller.
const SMALLEST: f64 = f64::from_bits(1);

/// The bound `lost` after a multiplication by `factor`. It never becomes zero itself.
pub fn scaled_loss(lost: f64, factor: f64) -> f64 {
    if lost == 0.0 {
        0.0
    } else {
        lost * factor.abs() + SMALLEST
    }
}

/// The bound for a result that is `si` in an `f64`, and is not zero if `is_nonzero`.
pub fn loss(si: f64, is_nonzero: bool) -> f64 {
    if si == 0.0 && is_nonzero {
        SMALLEST
    } else {
        0.0
    }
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
            let lost = 0.0;
            Ok(Quantity {
                si,
                dim,
                temp,
                lost,
            })
        }
    }

    /// The same value, which can be wrong by `lost`. Less than the rounding of `si`
    /// itself does not count, as in 1+exp(-1000).
    pub fn losing(self, lost: f64) -> Quantity {
        let is_rounding = lost <= f64::EPSILON / 4.0 * self.si.abs();
        let lost = if is_rounding { 0.0 } else { lost };
        Quantity { lost, ..self }
    }

    /// An error if something was rounded to zero in this value.
    pub fn not_lost(&self) -> Result<(), MathError> {
        // An undefined bound is an error too.
        if self.lost == 0.0 {
            Ok(())
        } else {
            let message = "This result is too small to calculate.";
            Err(error(ErrorCode::Undefined, message))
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
        self.not_lost()?;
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
        // A bound can be scaled to the unit, unlike in other uses of a plain number.
        let exact = Quantity { lost: 0.0, ..self };
        let value = exact.plain("A value with its own unit cannot be given another one")?;
        let (scale, dim) = (unit.scale()?, unit.dimension()?);
        if let Some(offset) = unit.offset() {
            self.not_lost()?;
            return Quantity::new(scale.to_si(value + offset), dim)?.meaning(TempKind::Absolute);
        }
        let si = scale.to_si(value);
        let lost = scaled_loss(self.lost, scale.to_si(1.0)) + loss(si, value != 0.0);
        let quantity = Quantity::new(si, dim)?.losing(lost);
        if unit.is_difference() {
            quantity.meaning(TempKind::Difference)
        } else {
            Ok(quantity)
        }
    }

    /// The value, if this is a plain number. `why` starts the message if not.
    pub fn plain(&self, why: &str) -> Result<f64, MathError> {
        if self.dim.is_none() {
            self.not_lost()?;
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
        Quantity::new(self.si + other.si, self.dim)?
            .losing(self.lost + other.lost)
            .meaning(temp)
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
        Quantity::new(self.si - other.si, self.dim)?
            .losing(self.lost + other.lost)
            .meaning(temp)
    }

    pub fn negated(&self) -> Result<Quantity, MathError> {
        self.not_absolute("negated")?;
        Ok(Quantity {
            si: -self.si,
            ..*self
        })
    }

    pub fn times(&self, other: &Quantity) -> Result<Quantity, MathError> {
        self.not_absolute("multiplied")?;
        other.not_absolute("multiplied")?;
        let si = self.si * other.si;
        let dim = self.dim.times(&other.dim)?;
        let lost = scaled_loss(self.lost, other.si)
            + scaled_loss(other.lost, self.si)
            + scaled_loss(self.lost, other.lost)
            + loss(si, self.si != 0.0 && other.si != 0.0);
        // A number times a difference is still a difference.
        let temp = if self.dim.is_none() {
            other.temp
        } else if other.dim.is_none() {
            self.temp
        } else {
            TempKind::Ordinary
        };
        Quantity::new(si, dim)?.losing(lost).meaning(temp)
    }

    pub fn over(&self, other: &Quantity) -> Result<Quantity, MathError> {
        self.not_absolute("divided")?;
        other.not_absolute("used to divide")?;
        other.not_lost()?;
        if other.si == 0.0 {
            return Err(error(ErrorCode::Undefined, "This divides by zero."));
        }
        let si = self.si / other.si;
        let dim = self.dim.per(&other.dim)?;
        let lost = scaled_loss(self.lost, 1.0 / other.si) + loss(si, self.si != 0.0);
        let temp = if other.dim.is_none() {
            self.temp
        } else {
            TempKind::Ordinary
        };
        Quantity::new(si, dim)?.losing(lost).meaning(temp)
    }

    /// This to an exact power. A root is a power such as 1/2.
    pub fn to_exact_power(&self, power: Exponent) -> Result<Quantity, MathError> {
        self.not_absolute("raised to a power")?;
        let dim = self.dim.pow(power)?;
        let (numer, denom) = (*power.numer(), *power.denom());
        // A number below 1 only becomes smaller in a whole power.
        if self.si == 0.0 && self.lost > 0.0 && self.lost < 1.0 && numer >= 1 && denom == 1 {
            return Ok(Quantity::new(0.0, dim)?.losing(self.lost));
        }
        self.not_lost()?;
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
        Ok(Quantity::new(si, dim)?.losing(loss(si, self.si != 0.0)))
    }

    /// Which is larger. The two are compared exactly as calculated.
    pub fn compare(&self, other: &Quantity) -> Result<Ordering, MathError> {
        use TempKind::{Absolute, Difference};
        self.same_dimension(other, "compare")?;
        self.not_lost()?;
        other.not_lost()?;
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
