//! Chooses the unit of a result and writes it for display (UNT-03, UNT-04).

use std::fmt;
use std::sync::LazyLock;

use super::quantity::{Quantity, TempKind};
use super::walk::RegionResult;
use crate::error::{ErrorCode, MathError};
use crate::math::{MathRow, parse_unit, shows_result};
use crate::numfmt::{FormattedNumber, NumberFormat, format_number};
use crate::units::dimension::Base;
use crate::units::expr::UnitTerm;
use crate::units::{Dimension, UnitExpr, registry};

/// The document's default units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnitSystem {
    #[default]
    Si,
    UsCustomary,
}

/// A result ready to typeset.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub number: FormattedNumber,
    /// Empty for a plain number.
    pub unit: UnitExpr,
    /// The expression with values in place of names, if it is to be shown (MTH-10).
    pub work: Option<MathRow>,
}

/// What to show with a math region.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A definition without `=` at the end, which needs no result.
    Nothing,
    Value(Shown),
    Check {
        pass: bool,
        /// As in `Shown`.
        work: Option<MathRow>,
    },
    /// For a text block: each name whose value stands in it, with that value as math
    /// or the reason why there is none (TXT-04).
    Live(Vec<(MathRow, Result<MathRow, String>)>),
    /// Something is still missing, as while typing.
    Incomplete(String),
    Error(String),
    /// The calculation is not finished. An older result is never shown instead
    /// (MTH-12).
    Pending,
}

/// Writes the result as math text, as in `12.35{kN}`.
impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.number)?;
        if self.unit.0.is_empty() {
            Ok(())
        } else {
            write!(f, "{{{}}}", self.unit)
        }
    }
}

/// Default units for the dimensions that have a customary one. Any other
/// dimension is written in base units.
///
/// Torque and energy share a dimension, and so do frequency and angular speed.
/// The defaults are neutral: N·m and not J, 1/s and not Hz (plan Section 15).
const SI_UNITS: [&str; 18] = [
    "N",
    "Pa",
    "N*m",
    "N/m",
    "W",
    "W/(m^2)",
    "W/(m*K)",
    "W/(m^2*K)",
    "J/(kg*K)",
    "Pa*s",
    "Pa*m^(1/2)",
    "V",
    "Ω",
    "S",
    "F",
    "H",
    "Wb",
    "T",
];

const US_UNITS: [&str; 15] = [
    "in",
    "in^2",
    "in^3",
    "in^4",
    "lbf",
    "psi",
    "lbf*in",
    "lbf/in",
    "hp",
    "BTU/(h*ft^2)",
    "BTU/(h*ft*°R)",
    "BTU/(h*ft^2*°R)",
    "BTU/(lbm*°R)",
    "ksi*in^(1/2)",
    "lbf*s",
];

/// Base units for everything else, in the order they are written.
const SI_BASE: [(Base, &str); 7] = [
    (Base::Mass, "kg"),
    (Base::Length, "m"),
    (Base::Current, "A"),
    (Base::Temperature, "K"),
    (Base::Amount, "mol"),
    (Base::LuminousIntensity, "cd"),
    (Base::Time, "s"),
];

const US_BASE: [(Base, &str); 7] = [
    (Base::Mass, "lbm"),
    (Base::Length, "ft"),
    (Base::Current, "A"),
    (Base::Temperature, "°R"),
    (Base::Amount, "mol"),
    (Base::LuminousIntensity, "cd"),
    (Base::Time, "s"),
];

type UnitTable = Vec<(Dimension, UnitExpr)>;

/// Reads a table above. A test checks that every entry is read.
fn read_table(units: &[&str]) -> UnitTable {
    let read = |text: &&str| {
        let unit = parse_unit(&text.parse().ok()?).ok()?.known()?.clone();
        Some((unit.dimension().ok()?, unit))
    };
    units.iter().filter_map(read).collect()
}

static SI_TABLE: LazyLock<UnitTable> = LazyLock::new(|| read_table(&SI_UNITS));
static US_TABLE: LazyLock<UnitTable> = LazyLock::new(|| read_table(&US_UNITS));

/// The unit for results of this dimension when the author has not set one.
pub fn default_unit(dim: &Dimension, temp: TempKind, system: UnitSystem) -> UnitExpr {
    let (table, base_units, absolute, difference) = match system {
        UnitSystem::Si => (&SI_TABLE, SI_BASE, "°C", "Δ°C"),
        UnitSystem::UsCustomary => (&US_TABLE, US_BASE, "°F", "Δ°F"),
    };
    let temperature = match temp {
        TempKind::Ordinary => None,
        TempKind::Absolute => UnitExpr::of(absolute),
        TempKind::Difference => UnitExpr::of(difference),
    };
    if let Some(unit) = temperature {
        return unit;
    }
    if let Some((_, unit)) = table.iter().find(|(of, _)| of == dim) {
        return unit.clone();
    }
    let terms = base_units.iter().filter_map(|(base, symbol)| {
        let power = dim.get(*base);
        let unit = registry::find(symbol)?.into();
        (*power.numer() != 0).then_some(UnitTerm { unit, power })
    });
    UnitExpr(terms.collect())
}

/// Writes a value in `unit`, or in the default unit if there is none.
pub fn show(
    value: &Quantity,
    unit: Option<&UnitExpr>,
    system: UnitSystem,
    format: NumberFormat,
) -> Result<Shown, MathError> {
    let unit = match unit {
        Some(unit) => unit.clone(),
        None => default_unit(&value.dim, value.temp, system),
    };
    let number = value.in_unit(&unit)?;
    Ok(Shown {
        number: format_number(number, format),
        unit,
        work: None,
    })
}

/// What to show with the region `row`, whose result is `result`. `unit` is the one
/// that the author chose, as in `Calculation::units`.
pub fn outcome(
    row: &MathRow,
    result: &RegionResult,
    unit: Option<&Result<UnitExpr, MathError>>,
    system: UnitSystem,
    format: NumberFormat,
) -> Outcome {
    let failed = |error: &MathError| match error.code {
        ErrorCode::Incomplete => Outcome::Incomplete(error.message.clone()),
        _ => Outcome::Error(error.message.clone()),
    };
    match result {
        RegionResult::Value(_) if !shows_result(row) => Outcome::Nothing,
        RegionResult::Value(value) => {
            let shown = match unit {
                Some(Err(error)) => Err(error.clone()),
                Some(Ok(unit)) => show(value, Some(unit), system, format),
                None => show(value, None, system, format),
            };
            match shown {
                Ok(shown) => Outcome::Value(shown),
                Err(error) => failed(&error),
            }
        }
        RegionResult::Function(_) => Outcome::Nothing,
        RegionResult::Check(pass) => Outcome::Check {
            pass: *pass,
            work: None,
        },
        RegionResult::Error(error) => failed(error),
        RegionResult::Blocked { by: _, name } => {
            Outcome::Error(format!("{name} has no value, because of an error above."))
        }
    }
}

impl Quantity {
    /// The value as a number of `unit`, at full precision.
    pub fn in_unit(&self, unit: &UnitExpr) -> Result<f64, MathError> {
        let wrong = |code, message: String| Err(MathError::new(code, message));
        if unit.dimension()? != self.dim {
            let own = default_unit(&self.dim, self.temp, UnitSystem::Si);
            let message = if own.0.is_empty() {
                format!("This result is a plain number, so it cannot be shown in {unit}.")
            } else {
                format!("This result is in {own}, so it cannot be shown in {unit}.")
            };
            return wrong(ErrorCode::Dimension, message);
        }
        let number = unit.scale()?.from_si(self.si);
        if number == 0.0 && self.si != 0.0 {
            let message = format!("This result is too small to show in {unit}.");
            return wrong(ErrorCode::Undefined, message);
        }
        let number = match (unit.offset(), self.temp) {
            (Some(_), TempKind::Difference) => {
                let message = format!("This is a temperature difference. Show it in Δ{unit} or K.");
                return wrong(ErrorCode::Temperature, message);
            }
            (None, TempKind::Absolute) if unit.is_difference() => {
                let message = "This is a temperature, not a difference. Show it in °C, °F or K.";
                return wrong(ErrorCode::Temperature, message.to_owned());
            }
            (Some(offset), TempKind::Ordinary | TempKind::Absolute) => number - offset,
            (None, _) => number,
        };
        if number.is_finite() {
            Ok(number)
        } else {
            let message = format!("This result is too large to show in {unit}.");
            wrong(ErrorCode::Undefined, message)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Expr, Region, parse_region};
    use crate::numfmt::{Digits, Notation};

    fn unit(text: &str) -> UnitExpr {
        let unit = parse_unit(&text.parse().unwrap()).unwrap();
        unit.known().unwrap().clone()
    }

    /// Reads a single number with a unit.
    fn quantity(text: &str) -> Quantity {
        let parsed = parse_region(&format!("{text}=").parse().unwrap()).region;
        match parsed.unwrap() {
            Region::Evaluation(Expr::WithUnit { value, unit }) => match *value {
                Expr::Number { value, .. } => {
                    let unit = unit.known().unwrap();
                    Quantity::number(value).unwrap().with_unit(unit).unwrap()
                }
                other => panic!("not a number: {other:?}"),
            },
            Region::Evaluation(Expr::Number { value, .. }) => Quantity::number(value).unwrap(),
            other => panic!("not a quantity: {other:?}"),
        }
    }

    fn in_system(text: &str, system: UnitSystem) -> String {
        let shown = show(&quantity(text), None, system, NumberFormat::default());
        shown.unwrap().to_string()
    }

    fn in_unit(text: &str, to: &str) -> Result<String, MathError> {
        let format = NumberFormat::default();
        let shown = show(&quantity(text), Some(&unit(to)), UnitSystem::Si, format)?;
        Ok(shown.to_string())
    }

    #[test]
    fn unt_04_every_table_entry_is_its_own_default() {
        for (system, units) in [
            (UnitSystem::Si, &SI_UNITS[..]),
            (UnitSystem::UsCustomary, &US_UNITS[..]),
        ] {
            for text in units {
                let shown = in_system(&format!("2.5{{{text}}}"), system);
                assert_eq!(shown, format!("2.500{{{text}}}"));
            }
        }
    }

    #[test]
    fn unt_04_results_without_a_unit_use_the_document_system() {
        for (text, si, us) in [
            ("1{m}", "1.000{m}", "39.37{in}"),
            ("1{kN}", "1000{N}", "224.8{lbf}"),
            ("1{ksi}", "6.895e6{Pa}", "1000{psi}"),
            ("10{m/s}", "10.00{m/s}", "32.81{ft/s}"),
            ("1{kg/(m^3)}", "1.000{kg/(m^3)}", "0.06243{lbm/(ft^3)}"),
            ("20{°C}", "20.00{°C}", "68.00{°F}"),
            ("5{Δ°C}", "5.000{Δ°C}", "9.000{Δ°F}"),
            ("300{K}", "300.0{K}", "540.0{°R}"),
            ("0.25", "0.2500", "0.2500"),
            ("30{deg}", "0.5236", "0.5236"),
        ] {
            assert_eq!(in_system(text, UnitSystem::Si), si);
            assert_eq!(in_system(text, UnitSystem::UsCustomary), us);
        }
    }

    /// Q11: shared dimensions get a neutral default (plan Section 15).
    #[test]
    fn unt_04_torque_and_speed_have_neutral_defaults() {
        assert_eq!(in_system("5{J}", UnitSystem::Si), "5.000{N*m}");
        assert_eq!(
            in_system("5{lbf*in}", UnitSystem::UsCustomary),
            "5.000{lbf*in}"
        );
        assert_eq!(in_system("60{rpm}", UnitSystem::Si), "6.283{1/s}");
        assert_eq!(in_unit("5{N*m}", "J").unwrap(), "5.000{J}");
        assert_eq!(
            in_unit("6.283185307179586{1/s}", "rpm").unwrap(),
            "60.00{rpm}"
        );
    }

    #[test]
    fn unt_03_the_author_can_choose_the_unit() {
        for (text, to, shown) in [
            ("250e6{Pa}", "MPa", "250.0{MPa}"),
            ("0.17272{m^2}", "in^2", "267.7{in^2}"),
            ("0.5", "%", "50.00{%}"),
            ("20{°C}", "K", "293.1{K}"),
            ("300{K}", "°C", "26.85{°C}"),
            ("9{Δ°F}", "K", "5.000{K}"),
        ] {
            assert_eq!(in_unit(text, to).unwrap(), shown);
        }
    }

    #[test]
    fn unt_03_a_unit_that_does_not_fit_is_an_error() {
        for (text, to, code, part) in [
            (
                "1{kN}",
                "m",
                ErrorCode::Dimension,
                "is in N, so it cannot be shown in m",
            ),
            ("1", "m", ErrorCode::Dimension, "is a plain number"),
            ("5{Δ°C}", "°C", ErrorCode::Temperature, "Show it in Δ°C"),
            ("20{°C}", "Δ°C", ErrorCode::Temperature, "not a difference"),
            ("1e300{m}", "qm", ErrorCode::Undefined, "too large"),
            ("1e-300{m}", "Qm", ErrorCode::Undefined, "too small"),
        ] {
            let error = in_unit(text, to).unwrap_err();
            assert_eq!(error.code, code);
            assert!(error.message.contains(part), "{error}");
        }
    }

    #[test]
    fn acc_01_display_rounding_leaves_the_value_alone() {
        let value = quantity("1.23456789{m}");
        let format = NumberFormat {
            digits: Digits::Decimals(1),
            notation: Notation::Fixed,
        };
        let shown = show(&value, None, UnitSystem::Si, format).unwrap();
        assert_eq!(shown.to_string(), "1.2{m}");
        assert_eq!(value.si, 1.234_567_89);
    }

    #[test]
    fn unt_03_the_author_chooses_the_unit_of_a_result() {
        let show = |text: &str| {
            let format = NumberFormat::default();
            let result = RegionResult::Value(quantity("2500{N}"));
            let row = text.parse().unwrap();
            // As `walk` does it, where the document defines no units.
            let unit = parse_region(&row).unit;
            let unit = unit.map(|unit| Ok(unit?.resolve(&mut |_| Ok(None))?.into_owned()));
            match outcome(&row, &result, unit.as_ref(), UnitSystem::Si, format) {
                Outcome::Value(shown) => shown.to_string(),
                Outcome::Incomplete(message) => format!("incomplete: {message}"),
                Outcome::Error(message) => format!("error: {message}"),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(show("F="), "2500{N}");
        assert_eq!(show("F={kN}"), "2.500{kN}");
        assert_eq!(show("F:=2500{N}={kN}"), "2.500{kN}");
        assert_eq!(show("F={(kg*m)/(s^2)}"), "2500{kg*m/(s^2)}");
        assert_eq!(show("F={}"), "incomplete: The unit is empty.");
        assert!(show("F={kN*}").starts_with("incomplete"));
        assert!(show("F={zz}").starts_with("error"));
        assert!(show("F={m}").contains("is in N, so it cannot be shown in m"));
    }

    #[test]
    fn mth_12_every_result_has_something_to_show() {
        let show = |text: &str, result: RegionResult| {
            let format = NumberFormat::default();
            outcome(
                &text.parse().unwrap(),
                &result,
                None,
                UnitSystem::Si,
                format,
            )
        };
        let value = || RegionResult::Value(Quantity::number(2.0).unwrap());
        assert_eq!(show("x:=2", value()), Outcome::Nothing);
        assert!(matches!(show("2=", value()), Outcome::Value(_)));
        assert!(matches!(show("x:=2=", value()), Outcome::Value(_)));
        let check = show("1<2", RegionResult::Check(true));
        assert!(matches!(check, Outcome::Check { pass: true, .. }));
        let error = |code| RegionResult::Error(MathError::new(code, "why"));
        let incomplete = show("2", error(ErrorCode::Incomplete));
        assert_eq!(incomplete, Outcome::Incomplete("why".into()));
        assert_eq!(
            show("2/0=", error(ErrorCode::Undefined)),
            Outcome::Error("why".into())
        );
        let (by, name) = (crate::doc::BlockId(1), "x".to_owned());
        let Outcome::Error(message) = show("x=", RegionResult::Blocked { by, name }) else {
            panic!("a blocked region must show why");
        };
        assert!(message.contains('x'));
    }
}
