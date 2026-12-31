//! A unit as written: one or more units multiplied together, each with a
//! power, such as `W/(m^2*K)`.

use std::f64::consts::PI;
use std::fmt;

use num_rational::Ratio;

use super::dimension::Dimension;
use super::rational::{self, Exact, Exponent, Overflow};
use super::registry::{self, PrefixedUnit};

/// The largest whole number up to which every whole number is an `f64`.
const MAX_WHOLE: i128 = 1 << 53;

/// A unit that the document defines, such as 1 ply := 0.005 in (UNT-09).
#[derive(Debug, Clone, PartialEq)]
pub struct DefinedUnit {
    pub symbol: String,
    /// What one of it is in SI base units. Always above zero.
    pub si: f64,
    pub dimension: Dimension,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnyUnit {
    BuiltIn(PrefixedUnit),
    Defined(DefinedUnit),
}

impl From<PrefixedUnit> for AnyUnit {
    fn from(unit: PrefixedUnit) -> AnyUnit {
        AnyUnit::BuiltIn(unit)
    }
}

impl From<DefinedUnit> for AnyUnit {
    fn from(unit: DefinedUnit) -> AnyUnit {
        AnyUnit::Defined(unit)
    }
}

impl AnyUnit {
    fn built_in(&self) -> Option<&PrefixedUnit> {
        match self {
            AnyUnit::BuiltIn(unit) => Some(unit),
            AnyUnit::Defined(_) => None,
        }
    }

    fn dimension(&self) -> &Dimension {
        match self {
            AnyUnit::BuiltIn(unit) => &unit.unit.dimension,
            AnyUnit::Defined(unit) => &unit.dimension,
        }
    }
}

/// The symbol, with its prefix.
impl fmt::Display for AnyUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnyUnit::BuiltIn(PrefixedUnit { prefix, unit }) => {
                let prefix = prefix.map_or("", |prefix| prefix.symbol);
                write!(f, "{prefix}{}", unit.symbol)
            }
            AnyUnit::Defined(unit) => f.write_str(&unit.symbol),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitTerm {
    pub unit: AnyUnit,
    pub power: Exponent,
}

/// With no terms, it is the unit of a plain number.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UnitExpr(pub Vec<UnitTerm>);

/// How a value in some unit becomes an SI value: multiply by `ratio`, then by
/// `rest`. `rest` holds what no fraction can: π, roots, and extreme factors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    ratio: Exact,
    rest: f64,
}

impl Scale {
    pub fn to_si(self, value: f64) -> f64 {
        scale(value, *self.ratio.numer(), *self.ratio.denom()) * self.rest
    }

    pub fn from_si(self, si: f64) -> f64 {
        scale(si / self.rest, *self.ratio.denom(), *self.ratio.numer())
    }
}

/// `value * numer / denom`. Multiplying and dividing by whole numbers rounds
/// less than using the rounded factor: 3 mm is 3/1000 m, not 3 × 0.001.
fn scale(value: f64, numer: i128, denom: i128) -> f64 {
    if numer <= MAX_WHOLE && denom <= MAX_WHOLE {
        value * numer as f64 / denom as f64
    } else {
        value * rational::to_f64(Ratio::new_raw(numer, denom))
    }
}

impl PrefixedUnit {
    /// The exact part of the factor, including the prefix.
    fn ratio(&self) -> Result<Exact, Overflow> {
        let power = self.prefix.map_or(0, |prefix| prefix.power);
        let ten = rational::pow_exact(Ratio::from_integer(10), power)?;
        rational::mul_exact(self.unit.factor.ratio, ten)
    }
}

impl UnitExpr {
    pub fn dimension(&self) -> Result<Dimension, Overflow> {
        self.0.iter().try_fold(Dimension::NONE, |total, term| {
            total.times(&term.unit.dimension().pow(term.power)?)
        })
    }

    pub fn scale(&self) -> Result<Scale, Overflow> {
        let mut scale = Scale {
            ratio: Ratio::from_integer(1),
            rest: 1.0,
        };
        for term in &self.0 {
            let power = f64::from(*term.power.numer()) / f64::from(*term.power.denom());
            let unit = match &term.unit {
                AnyUnit::BuiltIn(unit) => unit,
                AnyUnit::Defined(unit) => {
                    scale.rest *= unit.si.powf(power);
                    continue;
                }
            };
            let ratio = unit.ratio()?;
            if unit.unit.factor.times_pi {
                scale.rest *= PI.powf(power);
            }
            // A root, or a factor beyond 128 bits, is no longer exact.
            let exact = term
                .power
                .is_integer()
                .then(|| rational::pow_exact(ratio, *term.power.numer()).ok())
                .flatten()
                .and_then(|raised| rational::mul_exact(scale.ratio, raised).ok());
            match exact {
                Some(product) => scale.ratio = product,
                None => scale.rest *= rational::to_f64(ratio).powf(power),
            }
        }
        if scale.rest.is_finite() && scale.rest > 0.0 {
            Ok(scale)
        } else {
            Err(Overflow)
        }
    }

    /// The offset, if this is °C or °F alone.
    pub fn offset(&self) -> Option<f64> {
        match self.0.as_slice() {
            [term] if term.power == Ratio::from_integer(1) => {
                term.unit.built_in()?.unit.offset.map(rational::to_f64)
            }
            _ => None,
        }
    }

    /// True for Δ°C or Δ°F alone. Inside a larger unit they mean the same as K
    /// and °R.
    pub fn is_difference(&self) -> bool {
        matches!(self.0.as_slice(), [term] if term.power == Ratio::from_integer(1)
            && term.unit.built_in().is_some_and(|unit| unit.unit.symbol.starts_with("Δ°")))
    }

    /// °C or °F inside a larger unit, such as W/°C, where it has no meaning.
    pub fn misplaced_offset(&self) -> Option<&'static str> {
        let mut units = self.0.iter().filter_map(|term| term.unit.built_in());
        let unit = units.find(|unit| unit.unit.offset.is_some())?.unit;
        self.offset().is_none().then_some(unit.symbol)
    }

    /// A unit alone, by its symbol.
    pub fn of(symbol: &str) -> Option<UnitExpr> {
        let unit = registry::find(symbol)?.into();
        let power = Ratio::from_integer(1);
        Some(UnitExpr(vec![UnitTerm { unit, power }]))
    }
}

/// Writes the unit as in `W/(m^2*K)`, `1/s` or `m^(1/2)`.
impl fmt::Display for UnitExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let zero = Ratio::from_integer(0);
        let above: Vec<_> = self.0.iter().filter(|term| term.power > zero).collect();
        let below: Vec<_> = self.0.iter().filter(|term| term.power < zero).collect();
        let write = |f: &mut fmt::Formatter<'_>, terms: &[&UnitTerm]| {
            for (i, term) in terms.iter().enumerate() {
                if i > 0 {
                    f.write_str("*")?;
                }
                write!(f, "{}", term.unit)?;
                let (numer, denom) = (term.power.numer().abs(), *term.power.denom());
                if denom != 1 {
                    write!(f, "^({numer}/{denom})")?;
                } else if numer != 1 {
                    write!(f, "^{numer}")?;
                }
            }
            Ok(())
        };
        if above.is_empty() && !below.is_empty() {
            f.write_str("1")?;
        }
        write(f, &above)?;
        match below.as_slice() {
            [] => Ok(()),
            [term] if term.power == Ratio::from_integer(-1) => {
                f.write_str("/")?;
                write(f, &below)
            }
            _ => {
                f.write_str("/(")?;
                write(f, &below)?;
                f.write_str(")")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::registry::{PREFIXES, UNITS};
    use proptest::prelude::*;

    fn unit(terms: &[(&str, i32, i32)]) -> UnitExpr {
        let term = |&(symbol, numer, denom): &(&str, i32, i32)| UnitTerm {
            unit: registry::find(symbol).unwrap().into(),
            power: Ratio::new(numer, denom),
        };
        UnitExpr(terms.iter().map(term).collect())
    }

    fn si(value: f64, symbol: &str) -> f64 {
        UnitExpr::of(symbol).unwrap().scale().unwrap().to_si(value)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-15 * b.abs()
    }

    proptest! {
        /// Plan Section 9: converting A to B to A returns A.
        #[test]
        fn unt_10_conversion_round_trips(
            value in -1e6f64..1e6, a in 0..UNITS.len(), b in 0..UNITS.len(),
            prefix in 0..PREFIXES.len(),
        ) {
            let scale = |i: usize| {
                let unit = &UNITS[i];
                let prefix = unit.takes_prefix.then(|| &PREFIXES[prefix]);
                let unit = PrefixedUnit { prefix, unit }.into();
                UnitExpr(vec![UnitTerm { unit, power: Ratio::from_integer(1) }]).scale().unwrap()
            };
            let (a, b) = (scale(a), scale(b));
            let there = b.from_si(a.to_si(value));
            let back = a.from_si(b.to_si(there));
            prop_assert!((back - value).abs() <= 2e-15 * value.abs());
        }
    }

    /// Published values, typed here as decimals and not taken from the table.
    #[test]
    fn unt_08_factors_match_published_values() {
        for (symbol, published) in [
            ("in", 0.0254),
            ("mil", 0.000_025_4),
            ("ft", 0.3048),
            ("yd", 0.9144),
            ("mi", 1609.344),
            ("lbm", 0.453_592_37),
            ("slug", 14.593_902_937_206_365),
            ("lbf", 4.448_221_615_260_5),
            ("kip", 4_448.221_615_260_5),
            ("psi", 6_894.757_293_168_361),
            ("ksi", 6_894_757.293_168_361),
            ("BTU", 1_055.055_852_62),
            ("hp", 745.699_871_582_270_2),
            ("gal", 0.003_785_411_784),
            ("mph", 0.447_04),
            ("bar", 1e5),
            ("atm", 101_325.0),
            ("kgf", 9.806_65),
            ("L", 0.001),
            ("t", 1000.0),
            ("oz", 0.028_349_523_125),
            ("lbmol", 453.592_37),
            ("Torr", 133.322_368_421_052_63),
            ("mmHg", 133.322_387_415),
            ("inHg", 3_386.388_640_341),
            ("keV", 1.602_176_634e-16),
            ("ha", 1e4),
            ("acre", 4_046.856_422_4),
            ("gpm", 6.309_019_64e-5),
            ("cfm", 4.719_474_432e-4),
            ("rpm", 0.104_719_755_119_659_77),
            ("deg", 0.017_453_292_519_943_295),
            ("degR", 5.0 / 9.0),
            ("kg", 1.0),
            ("MPa", 1e6),
            ("QN", 1e30),
            ("qN", 1e-30),
        ] {
            assert!(close(si(1.0, symbol), published), "{symbol}");
        }
    }

    #[test]
    fn unt_10_compound_units_scale_and_have_a_dimension() {
        let heat = unit(&[("W", 1, 1), ("m", -2, 1), ("K", -1, 1)]);
        assert_eq!(heat.dimension().unwrap().to_string(), "kg*s^-3*K^-1");
        assert_eq!(heat.scale().unwrap().to_si(5.0), 5.0);
        let cubic_feet = unit(&[("ft", 3, 1)]).scale().unwrap();
        let cubic_inches = unit(&[("in", 3, 1)]).scale().unwrap();
        assert_eq!(cubic_inches.from_si(cubic_feet.to_si(1.0)), 1728.0);
        // Fracture toughness: 1 ksi·√in = 1.098 843... MPa·√m.
        let toughness = unit(&[("ksi", 1, 1), ("in", 1, 2)]).scale().unwrap();
        assert!(close(
            toughness.to_si(1.0),
            6_894_757.293_168_361 * 0.0254f64.sqrt()
        ));
    }

    #[test]
    fn unt_08_factors_beyond_128_bits_still_convert() {
        let scale = unit(&[("QN", 2, 1)]).scale().unwrap();
        assert!(close(scale.to_si(1.0), 1e60));
        assert_eq!(unit(&[("QN", 20, 1)]).scale(), Err(Overflow));
        assert_eq!(unit(&[("qN", 20, 1)]).scale(), Err(Overflow));
    }

    #[test]
    fn unt_06_offset_belongs_only_to_a_temperature_alone() {
        assert_eq!(UnitExpr::of("degC").unwrap().offset(), Some(273.15));
        assert_eq!(UnitExpr::of("deltaC").unwrap().offset(), None);
        assert_eq!(UnitExpr::of("degC").unwrap().misplaced_offset(), None);
        let per_degree = unit(&[("W", 1, 1), ("degC", -1, 1)]);
        assert_eq!(per_degree.misplaced_offset(), Some("°C"));
        assert_eq!(unit(&[("K", -1, 1)]).misplaced_offset(), None);
    }

    #[test]
    fn unt_01_units_are_written_with_a_fraction() {
        for (terms, text) in [
            (&[("kN", 1, 1), ("m", 1, 1)][..], "kN*m"),
            (&[("W", 1, 1), ("m", -2, 1), ("K", -1, 1)], "W/(m^2*K)"),
            (&[("s", -1, 1)], "1/s"),
            (&[("N", 1, 1), ("m", -2, 1)], "N/(m^2)"),
            (&[("um", 1, 2)], "μm^(1/2)"),
            (&[], ""),
        ] {
            assert_eq!(unit(terms).to_string(), text);
        }
        assert_eq!(UnitExpr::of("nothing"), None);
    }
}
