//! Writes numbers for display (MTH-11). Rounding happens only here, on a copy:
//! stored values keep their full precision (ACC-01).

use std::fmt;

/// Digits beyond this say nothing more about an `f64`.
pub const MAX_DIGITS: u8 = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Digits {
    /// 4 gives 12.35 and 0.001235.
    Significant(u8),
    /// After the decimal point. 2 gives 12.35 and 0.00.
    Decimals(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notation {
    /// Fixed from 0.001 up to a million, and engineering beyond.
    Auto,
    /// 12350
    Fixed,
    /// 1.235 × 10^4
    Scientific,
    /// 12.35 × 10^3: the exponent is a multiple of three, like the SI prefixes.
    Engineering,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberFormat {
    pub digits: Digits,
    pub notation: Notation,
}

impl Default for NumberFormat {
    fn default() -> NumberFormat {
        NumberFormat {
            digits: Digits::Significant(4),
            notation: Notation::Auto,
        }
    }
}

/// A number ready to typeset, as in `digits` × 10^`exponent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormattedNumber {
    pub digits: String,
    pub exponent: Option<i32>,
}

/// Writes the number so that it can be typed back in, as in 12.35e3.
impl fmt::Display for FormattedNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.digits)?;
        match self.exponent {
            Some(exponent) => write!(f, "e{exponent}"),
            None => Ok(()),
        }
    }
}

/// A rounded number: its decimal digits, and the power of ten of the first one.
struct Rounded {
    digits: String,
    exponent: i32,
}

/// Rounds a positive number to `count` significant digits.
fn round(size: f64, count: usize) -> Rounded {
    // Rust rounds the exact value of the f64 here, not an approximation of it.
    let text = format!("{size:.*e}", count.clamp(1, MAX_DIGITS.into()) - 1);
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    Rounded {
        digits: digits.replace('.', ""),
        exponent: exponent.parse().unwrap_or(0),
    }
}

impl Rounded {
    /// Writes the digits with the first one worth 10^`power`.
    fn place(&self, power: i32) -> String {
        let Ok(whole) = usize::try_from(power + 1) else {
            let zeros = "0".repeat(power.unsigned_abs() as usize - 1);
            return format!("0.{zeros}{}", self.digits);
        };
        if whole == 0 {
            return format!("0.{}", self.digits);
        }
        if whole >= self.digits.len() {
            return format!("{:0<whole$}", self.digits);
        }
        let (whole, decimals) = self.digits.split_at(whole);
        format!("{whole}.{decimals}")
    }
}

pub fn format_number(value: f64, format: NumberFormat) -> FormattedNumber {
    let size = value.abs();
    let (digits, exponent) = match format.notation {
        _ if size == 0.0 => (fixed(0.0, format.digits), 0),
        Notation::Fixed => (fixed(size, format.digits), 0),
        Notation::Scientific => with_exponent(size, format.digits, 1),
        Notation::Engineering => with_exponent(size, format.digits, 3),
        Notation::Auto if (1e-3..1e6).contains(&size) => (fixed(size, format.digits), 0),
        Notation::Auto => with_exponent(size, format.digits, 3),
    };
    // A number that rounds to zero has no sign.
    let is_zero = digits.chars().all(|c| "0.".contains(c));
    let sign = if value < 0.0 && !is_zero { "-" } else { "" };
    FormattedNumber {
        digits: format!("{sign}{digits}"),
        exponent: Some(exponent).filter(|exponent| *exponent != 0),
    }
}

fn fixed(size: f64, digits: Digits) -> String {
    match digits {
        Digits::Decimals(count) => format!("{size:.*}", count.min(MAX_DIGITS).into()),
        Digits::Significant(_) if size == 0.0 => "0".to_owned(),
        Digits::Significant(count) => {
            let rounded = round(size, count.into());
            rounded.place(rounded.exponent)
        }
    }
}

/// The digits and the exponent, which is a multiple of `step`.
fn with_exponent(size: f64, digits: Digits, step: i32) -> (String, i32) {
    let whole_digits = |exponent: i32| exponent.rem_euclid(step) + 1;
    let rounded = match digits {
        Digits::Significant(count) => round(size, count.into()),
        Digits::Decimals(count) => {
            let round_for = |exponent| {
                let whole = usize::try_from(whole_digits(exponent)).unwrap_or(1);
                round(size, whole + usize::from(count))
            };
            // Rounding 9.99 up to 10.0 changes how many digits come before the
            // decimal point, so round again for the new exponent.
            let first = round_for(round(size, MAX_DIGITS.into()).exponent);
            round_for(first.exponent)
        }
    };
    let place = whole_digits(rounded.exponent) - 1;
    (rounded.place(place), rounded.exponent - place)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn show(value: f64, digits: Digits, notation: Notation) -> String {
        format_number(value, NumberFormat { digits, notation }).to_string()
    }

    #[test]
    fn mth_11_significant_figures() {
        use Notation::{Auto, Engineering, Fixed, Scientific};
        for (value, count, notation, expected) in [
            (12.3456, 4, Fixed, "12.35"),
            (0.001_234_56, 4, Fixed, "0.001235"),
            (0.5, 3, Fixed, "0.500"),
            (123_456.0, 4, Fixed, "123500"),
            (1234.0, 4, Fixed, "1234"),
            (-2.0, 3, Fixed, "-2.00"),
            (9.996, 3, Fixed, "10.0"),
            (0.0, 4, Fixed, "0"),
            (12_345.6, 4, Scientific, "1.235e4"),
            (1.5, 2, Scientific, "1.5"),
            (0.000_123, 2, Scientific, "1.2e-4"),
            (12_345.6, 4, Engineering, "12.35e3"),
            (0.000_123, 2, Engineering, "120e-6"),
            (999_960.0, 4, Engineering, "1.000e6"),
            (123.0, 1, Engineering, "100"),
            (999_999.0, 4, Auto, "1000000"),
            (1_000_000.0, 4, Auto, "1.000e6"),
            (0.001, 4, Auto, "0.001000"),
            (0.000_99, 4, Auto, "990.0e-6"),
            (-0.0, 4, Auto, "0"),
        ] {
            let shown = show(value, Digits::Significant(count), notation);
            assert_eq!(shown, expected, "{value}");
        }
    }

    #[test]
    fn mth_11_decimals() {
        use Notation::{Auto, Engineering, Fixed, Scientific};
        for (value, count, notation, expected) in [
            (12.3456, 2, Fixed, "12.35"),
            (12.0, 0, Fixed, "12"),
            (-0.001, 2, Fixed, "0.00"),
            (0.0, 2, Auto, "0.00"),
            (12_345.6, 2, Scientific, "1.23e4"),
            (9.996, 2, Scientific, "1.00e1"),
            (12_345.6, 1, Engineering, "12.3e3"),
            (999.96, 1, Engineering, "1.0e3"),
            (1e7, 1, Auto, "10.0e6"),
        ] {
            let shown = show(value, Digits::Decimals(count), notation);
            assert_eq!(shown, expected, "{value}");
        }
    }

    proptest! {
        /// With 17 digits, every notation gives back exactly the stored value.
        #[test]
        fn acc_01_seventeen_digits_give_back_the_value(value in -1e9f64..1e9, power in -30i32..30) {
            let value = value * 10f64.powi(power);
            for notation in [
                Notation::Auto, Notation::Fixed, Notation::Scientific, Notation::Engineering,
            ] {
                let shown = show(value, Digits::Significant(17), notation);
                prop_assert_eq!(shown.parse::<f64>().unwrap(), value);
            }
        }
    }
}
