//! The table of units and SI prefixes, and finding a unit by its symbol.
//!
//! Factors come from the defining documents: the SI Brochure (9th edition),
//! NIST SP 811, and the 1959 international yard and pound agreement. All are
//! exact, so none is rounded here (UNT-08).

use std::sync::LazyLock;

use num_rational::Ratio;

use super::dimension::Dimension;
use super::rational::Exact;

/// SI units per one of this unit: `ratio`, times π if `times_pi`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factor {
    pub ratio: Exact,
    pub times_pi: bool,
}

#[derive(Debug, PartialEq)]
pub struct Unit {
    /// How the unit is written in saved text and on screen.
    pub symbol: &'static str,
    /// Other spellings that can be typed.
    pub aliases: &'static [&'static str],
    pub dimension: Dimension,
    pub factor: Factor,
    /// For °C and °F: what to add to a reading, before the factor, to count from
    /// absolute zero.
    pub offset: Option<Exact>,
    pub takes_prefix: bool,
}

#[derive(Debug, PartialEq)]
pub struct Prefix {
    pub symbol: &'static str,
    /// The power of ten.
    pub power: i32,
}

/// A unit together with the prefix it was written with, such as k and N.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrefixedUnit {
    pub prefix: Option<&'static Prefix>,
    pub unit: &'static Unit,
}

const fn prefix(symbol: &'static str, power: i32) -> Prefix {
    Prefix { symbol, power }
}

pub static PREFIXES: [Prefix; 24] = [
    prefix("Q", 30),
    prefix("R", 27),
    prefix("Y", 24),
    prefix("Z", 21),
    prefix("E", 18),
    prefix("P", 15),
    prefix("T", 12),
    prefix("G", 9),
    prefix("M", 6),
    prefix("k", 3),
    prefix("h", 2),
    prefix("da", 1),
    prefix("d", -1),
    prefix("c", -2),
    prefix("m", -3),
    prefix("μ", -6),
    prefix("n", -9),
    prefix("p", -12),
    prefix("f", -15),
    prefix("a", -18),
    prefix("z", -21),
    prefix("y", -24),
    prefix("r", -27),
    prefix("q", -30),
];

/// Other ways to type the micro prefix: the letter u, and the separate "micro
/// sign" character that some keyboards produce.
const MICRO_SPELLINGS: [&str; 2] = ["u", "µ"];

// The exponents are length, mass, time, current, temperature, amount and
// luminous intensity.
const NUMBER: Dimension = Dimension::NONE;
const LENGTH: Dimension = Dimension::new([1, 0, 0, 0, 0, 0, 0]);
const VOLUME: Dimension = Dimension::new([3, 0, 0, 0, 0, 0, 0]);
const MASS: Dimension = Dimension::new([0, 1, 0, 0, 0, 0, 0]);
const TIME: Dimension = Dimension::new([0, 0, 1, 0, 0, 0, 0]);
const PER_TIME: Dimension = Dimension::new([0, 0, -1, 0, 0, 0, 0]);
const CURRENT: Dimension = Dimension::new([0, 0, 0, 1, 0, 0, 0]);
const TEMPERATURE: Dimension = Dimension::new([0, 0, 0, 0, 1, 0, 0]);
const AMOUNT: Dimension = Dimension::new([0, 0, 0, 0, 0, 1, 0]);
const LUMINOUS: Dimension = Dimension::new([0, 0, 0, 0, 0, 0, 1]);
const FORCE: Dimension = Dimension::new([1, 1, -2, 0, 0, 0, 0]);
const PRESSURE: Dimension = Dimension::new([-1, 1, -2, 0, 0, 0, 0]);
const ENERGY: Dimension = Dimension::new([2, 1, -2, 0, 0, 0, 0]);
const AREA: Dimension = Dimension::new([2, 0, 0, 0, 0, 0, 0]);
const FLOW: Dimension = Dimension::new([3, 0, -1, 0, 0, 0, 0]);
const POWER: Dimension = Dimension::new([2, 1, -3, 0, 0, 0, 0]);

fn ratio(numer: i128, denom: i128) -> Factor {
    Factor {
        ratio: Ratio::new(numer, denom),
        times_pi: false,
    }
}

fn pi_ratio(numer: i128, denom: i128) -> Factor {
    Factor {
        ratio: Ratio::new(numer, denom),
        times_pi: true,
    }
}

/// An SI unit, which takes prefixes.
fn si(symbol: &'static str, dimension: Dimension) -> Unit {
    Unit {
        symbol,
        aliases: &[],
        dimension,
        factor: ratio(1, 1),
        offset: None,
        takes_prefix: true,
    }
}

/// Any other unit, which does not.
fn other(symbol: &'static str, dimension: Dimension, factor: Factor) -> Unit {
    Unit {
        symbol,
        aliases: &[],
        dimension,
        factor,
        offset: None,
        takes_prefix: false,
    }
}

fn also(unit: Unit, aliases: &'static [&'static str]) -> Unit {
    Unit { aliases, ..unit }
}

fn with_offset(unit: Unit, numer: i128, denom: i128) -> Unit {
    Unit {
        offset: Some(Ratio::new(numer, denom)),
        ..unit
    }
}

fn with_prefixes(unit: Unit) -> Unit {
    Unit {
        takes_prefix: true,
        ..unit
    }
}

/// 1 lbf = 0.453 592 37 kg × 9.806 65 m/s² = 4.448 221 615 260 5 N.
const LBF: i128 = 44_482_216_152_605;
const LBF_DENOM: i128 = 10_000_000_000_000;

/// 1 mmHg = 13 595.1 kg/m³ × 9.806 65 m/s² × 1 mm = 133.322 387 415 Pa.
const MMHG: i128 = 133_322_387_415;
const MMHG_DENOM: i128 = 1_000_000_000;

/// 1 eV = 1.602 176 634 × 10⁻¹⁹ J, exact since 2019.
const EV: i128 = 1_602_176_634;
const EV_DENOM: i128 = 10_i128.pow(28);

/// Built once, on first use.
pub static UNITS: LazyLock<Vec<Unit>> = LazyLock::new(units);

fn units() -> Vec<Unit> {
    vec![
        // SI base units. The gram stands in for the kilogram, which already has a
        // prefix.
        si("m", LENGTH),
        with_prefixes(other("g", MASS, ratio(1, 1000))),
        si("s", TIME),
        si("A", CURRENT),
        si("K", TEMPERATURE),
        si("mol", AMOUNT),
        si("cd", LUMINOUS),
        // SI derived units.
        si("rad", NUMBER),
        si("sr", NUMBER),
        si("Hz", PER_TIME),
        si("N", FORCE),
        si("Pa", PRESSURE),
        si("J", ENERGY),
        si("W", POWER),
        si("C", Dimension::new([0, 0, 1, 1, 0, 0, 0])),
        si("V", Dimension::new([2, 1, -3, -1, 0, 0, 0])),
        si("F", Dimension::new([-2, -1, 4, 2, 0, 0, 0])),
        // The second spelling is the separate "ohm sign" character.
        also(
            si("Ω", Dimension::new([2, 1, -3, -2, 0, 0, 0])),
            &["ohm", "\u{2126}"],
        ),
        si("S", Dimension::new([-2, -1, 3, 2, 0, 0, 0])),
        si("Wb", Dimension::new([2, 1, -2, -1, 0, 0, 0])),
        si("T", Dimension::new([0, 1, -2, -1, 0, 0, 0])),
        si("H", Dimension::new([2, 1, -2, -2, 0, 0, 0])),
        si("lm", LUMINOUS),
        si("lx", Dimension::new([-2, 0, 0, 0, 0, 0, 1])),
        si("Bq", PER_TIME),
        si("Gy", Dimension::new([2, 0, -2, 0, 0, 0, 0])),
        si("Sv", Dimension::new([2, 0, -2, 0, 0, 0, 0])),
        si("kat", Dimension::new([0, 0, -1, 0, 0, 1, 0])),
        // Accepted for use with the SI.
        other("min", TIME, ratio(60, 1)),
        also(other("h", TIME, ratio(3600, 1)), &["hr"]),
        other("day", TIME, ratio(86_400, 1)),
        also(with_prefixes(other("L", VOLUME, ratio(1, 1000))), &["l"]),
        with_prefixes(other("bar", PRESSURE, ratio(100_000, 1))),
        other("atm", PRESSURE, ratio(101_325, 1)),
        other("kgf", FORCE, ratio(980_665, 100_000)),
        also(other("t", MASS, ratio(1000, 1)), &["tonne"]),
        other("ha", AREA, ratio(10_000, 1)),
        // One atmosphere is exactly 760 Torr. The two below are the conventional
        // columns of mercury, with 13 595.1 kg/m³ and standard gravity.
        with_prefixes(other("Torr", PRESSURE, ratio(101_325, 760))),
        other("mmHg", PRESSURE, ratio(MMHG, MMHG_DENOM)),
        // The elementary charge times one volt. A prefix such as p would take the
        // factor beyond 128 bits, so the usual ones are units of their own.
        other("eV", ENERGY, ratio(EV, EV_DENOM)),
        other("keV", ENERGY, ratio(EV * 1000, EV_DENOM)),
        other("MeV", ENERGY, ratio(EV * 1_000_000, EV_DENOM)),
        other("GeV", ENERGY, ratio(EV * 1_000_000_000, EV_DENOM)),
        // Angles, rotation and percent.
        also(other("°", NUMBER, pi_ratio(1, 180)), &["deg"]),
        also(other("rpm", PER_TIME, pi_ratio(1, 30)), &["RPM"]),
        other("rev", NUMBER, pi_ratio(2, 1)),
        other("%", NUMBER, ratio(1, 100)),
        // Temperature.
        also(
            with_offset(other("°C", TEMPERATURE, ratio(1, 1)), 27_315, 100),
            &["degC"],
        ),
        also(
            with_offset(other("°F", TEMPERATURE, ratio(5, 9)), 45_967, 100),
            &["degF"],
        ),
        also(other("Δ°C", TEMPERATURE, ratio(1, 1)), &["ΔdegC", "deltaC"]),
        also(other("Δ°F", TEMPERATURE, ratio(5, 9)), &["ΔdegF", "deltaF"]),
        also(other("°R", TEMPERATURE, ratio(5, 9)), &["degR"]),
        // US customary.
        other("in", LENGTH, ratio(127, 5000)),
        other("mil", LENGTH, ratio(127, 5_000_000)),
        other("ft", LENGTH, ratio(381, 1250)),
        other("yd", LENGTH, ratio(1143, 1250)),
        other("mi", LENGTH, ratio(1_609_344, 1000)),
        other("lbm", MASS, ratio(45_359_237, 100_000_000)),
        // Of mass, avoirdupois: 1/16 lbm.
        other("oz", MASS, ratio(45_359_237, 1_600_000_000)),
        other("lbmol", AMOUNT, ratio(45_359_237, 100_000)),
        // 1 slug = 1 lbf·s²/ft.
        other("slug", MASS, ratio(LBF * 1250, LBF_DENOM * 381)),
        other("lbf", FORCE, ratio(LBF, LBF_DENOM)),
        other("kip", FORCE, ratio(LBF * 1000, LBF_DENOM)),
        // 1 in² = 127²/5000² m².
        other("psi", PRESSURE, ratio(LBF * 25_000_000, LBF_DENOM * 16_129)),
        other(
            "ksi",
            PRESSURE,
            ratio(LBF * 25_000_000_000, LBF_DENOM * 16_129),
        ),
        // The International Table BTU: 1 BTU/lbm = 2326 J/kg.
        also(
            other("BTU", ENERGY, ratio(2326 * 45_359_237, 100_000_000)),
            &["Btu"],
        ),
        // 550 ft·lbf/s.
        other("hp", POWER, ratio(LBF * 550 * 381, LBF_DENOM * 1250)),
        // 231 in³.
        other("gal", VOLUME, ratio(231 * 2_048_383, 125_000_000_000)),
        // gal/min and ft³/min.
        other("gpm", FLOW, ratio(231 * 2_048_383, 125_000_000_000 * 60)),
        other("cfm", FLOW, ratio(381 * 381 * 381, 1250 * 1250 * 1250 * 60)),
        // 43 560 ft².
        other("acre", AREA, ratio(43_560 * 381 * 381, 1250 * 1250)),
        other("inHg", PRESSURE, ratio(MMHG * 254, MMHG_DENOM * 10)),
        other(
            "mph",
            Dimension::new([1, 0, -1, 0, 0, 0, 0]),
            ratio(44_704, 100_000),
        ),
    ]
}

/// Finds a unit by its symbol. A whole symbol wins over a prefix and a symbol,
/// so `ft`, `min` and `cd` mean what they usually do.
pub fn find(symbol: &str) -> Option<PrefixedUnit> {
    let named = |name: &str| {
        UNITS
            .iter()
            .find(|unit| unit.symbol == name || unit.aliases.contains(&name))
    };
    if let Some(unit) = named(symbol) {
        return Some(PrefixedUnit { prefix: None, unit });
    }
    PREFIXES.iter().find_map(|prefix| {
        let micro: &[&str] = if prefix.power == -6 {
            &MICRO_SPELLINGS
        } else {
            &[]
        };
        let rest = std::iter::once(&prefix.symbol)
            .chain(micro)
            .find_map(|spelling| symbol.strip_prefix(spelling))?;
        let unit = named(rest).filter(|unit| unit.takes_prefix)?;
        Some(PrefixedUnit {
            prefix: Some(prefix),
            unit,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unt_05_every_spelling_is_unique() {
        let mut seen = std::collections::HashMap::new();
        for unit in UNITS.iter() {
            for name in std::iter::once(&unit.symbol).chain(unit.aliases) {
                assert_eq!(seen.insert(*name, unit.symbol), None, "{name}");
            }
        }
        // Two different prefixed units never share a spelling, and one that
        // matches a whole symbol is listed here, because `find` hides it.
        let mut hidden = Vec::new();
        let mut prefixed = std::collections::HashSet::new();
        for unit in UNITS.iter().filter(|unit| unit.takes_prefix) {
            for prefix in &PREFIXES {
                for name in std::iter::once(&unit.symbol).chain(unit.aliases) {
                    let spelling = format!("{}{name}", prefix.symbol);
                    if seen.contains_key(spelling.as_str()) {
                        hidden.push(spelling);
                    } else {
                        assert!(prefixed.insert(spelling.clone()), "{spelling}");
                    }
                }
            }
        }
        assert_eq!(hidden, [""; 0]);
    }

    #[test]
    fn unt_05_prefixes_apply_only_where_allowed() {
        let kn = find("kN").unwrap();
        assert_eq!((kn.prefix.unwrap().symbol, kn.unit.symbol), ("k", "N"));
        for spelling in ["μm", "um", "µm"] {
            let found = find(spelling).unwrap();
            assert_eq!((found.prefix.unwrap().power, found.unit.symbol), (-6, "m"));
        }
        assert_eq!(find("dam").unwrap().prefix.unwrap().power, 1);
        assert_eq!(find("min").unwrap().unit.symbol, "min");
        assert_eq!(find("degC").unwrap().unit.symbol, "°C");
        for unknown in ["kin", "kft", "k", "", "xyz", "kkN", "m°C"] {
            assert_eq!(find(unknown), None, "{unknown}");
        }
    }
}
