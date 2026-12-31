//! Suggests units while one is typed (M3-T4).

use super::registry::UNITS;

/// Units with a prefix that engineers use often, in the order they are offered.
/// Any other prefix can be typed.
const COMMON_PREFIXED: [&str; 27] = [
    "kN", "MN", "kPa", "MPa", "GPa", "kg", "mg", "mm", "cm", "km", "μm", "ms", "μs", "kJ", "MJ",
    "mW", "kW", "MW", "mA", "mV", "kV", "kΩ", "kHz", "MHz", "GHz", "mL", "mrad",
];

const MAX_SUGGESTIONS: usize = 10;

/// Units whose symbol or other spelling begins with `typed`, best first. The
/// case may differ, but a symbol in the same case comes first. A unit that is
/// already typed in full is left out. `defined` holds the units of the document,
/// which come first among equals.
pub fn suggest(typed: &str, defined: &[String]) -> Vec<String> {
    if typed.is_empty() {
        return Vec::new();
    }
    let lower = typed.to_lowercase();
    // 0 is the best rank.
    let rank = |symbol: &str, aliases: &[&str]| {
        if symbol.starts_with(typed) {
            Some(0)
        } else if aliases.iter().any(|alias| alias.starts_with(typed)) {
            Some(1)
        } else if symbol.to_lowercase().starts_with(&lower) {
            Some(2)
        } else {
            None
        }
    };
    let units = UNITS.iter().map(|unit| (unit.symbol, unit.aliases));
    let prefixed = COMMON_PREFIXED.iter().map(|symbol| (*symbol, &[][..]));
    let defined = defined.iter().map(|symbol| (symbol.as_str(), &[][..]));
    let mut found: Vec<_> = defined
        .chain(prefixed)
        .chain(units)
        .filter(|(symbol, _)| *symbol != typed)
        .filter_map(|(symbol, aliases)| Some((rank(symbol, aliases)?, symbol)))
        .collect();
    // Within a rank, the order of the tables stays.
    found.sort_by_key(|(rank, _)| *rank);
    found.truncate(MAX_SUGGESTIONS);
    found
        .into_iter()
        .map(|(_, symbol)| symbol.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::registry::find;

    fn suggest(typed: &str) -> Vec<String> {
        super::suggest(typed, &[])
    }

    #[test]
    fn unt_09_defined_units_are_suggested_first() {
        let defined = ["ply".to_owned(), "bolt".to_owned()];
        assert_eq!(super::suggest("p", &defined)[..2], ["ply", "psi"]);
        assert_eq!(super::suggest("ply", &defined), [""; 0]);
    }

    #[test]
    fn unt_01_units_are_suggested_by_their_first_letters() {
        assert_eq!(suggest("k")[..4], ["kN", "kPa", "kg", "km"]);
        assert_eq!(suggest("mp"), ["mph", "MPa"]);
        assert_eq!(suggest("lb"), ["lbm", "lbmol", "lbf"]);
        assert_eq!(suggest("deg"), ["°", "°C", "°F", "°R"]);
        assert_eq!(suggest("deltaC"), ["Δ°C"]);
        assert_eq!(suggest("kN"), [""; 0]);
        for typed in ["", "xyz", "9"] {
            assert_eq!(suggest(typed), [""; 0], "{typed}");
        }
        assert!(suggest("m").len() <= MAX_SUGGESTIONS);
    }

    #[test]
    fn unt_01_every_suggestion_is_a_unit() {
        for symbol in COMMON_PREFIXED {
            assert!(find(symbol).is_some_and(|unit| unit.prefix.is_some()));
        }
    }
}
