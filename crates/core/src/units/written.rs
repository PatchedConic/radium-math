//! A unit as the author wrote it, which can use units that the document defines
//! (UNT-09). Those are known only once the definitions above have a value.

use std::borrow::Cow;

use super::expr::{DefinedUnit, UnitExpr, UnitTerm};
use super::rational::Exponent;
use super::registry;
use crate::error::{ErrorCode, MathError};

#[derive(Debug, Clone, PartialEq)]
pub struct WrittenTerm {
    pub symbol: String,
    pub power: Exponent,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WrittenUnit {
    /// Only built-in units.
    Known(UnitExpr),
    /// At least one unit is not built in.
    Named(Vec<WrittenTerm>),
}

impl WrittenUnit {
    pub fn new(terms: Vec<WrittenTerm>) -> Result<WrittenUnit, MathError> {
        if terms
            .iter()
            .all(|term| registry::find(&term.symbol).is_some())
        {
            build(&terms, &mut |_| Ok(None)).map(WrittenUnit::Known)
        } else {
            Ok(WrittenUnit::Named(terms))
        }
    }

    /// The unit, if it is made of built-in units only.
    pub fn known(&self) -> Option<&UnitExpr> {
        match self {
            WrittenUnit::Known(unit) => Some(unit),
            WrittenUnit::Named(_) => None,
        }
    }

    /// The symbols that are not built in.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let terms = match self {
            WrittenUnit::Known(_) => &[],
            WrittenUnit::Named(terms) => terms.as_slice(),
        };
        let symbols = terms.iter().map(|term| term.symbol.as_str());
        symbols.filter(|symbol| registry::find(symbol).is_none())
    }

    /// The unit, where `find` gives the units that the document defines.
    pub fn resolve(
        &self,
        find: &mut dyn FnMut(&str) -> Result<Option<DefinedUnit>, MathError>,
    ) -> Result<Cow<'_, UnitExpr>, MathError> {
        match self {
            WrittenUnit::Known(unit) => Ok(Cow::Borrowed(unit)),
            WrittenUnit::Named(terms) => build(terms, find).map(Cow::Owned),
        }
    }
}

fn build(
    terms: &[WrittenTerm],
    find: &mut dyn FnMut(&str) -> Result<Option<DefinedUnit>, MathError>,
) -> Result<UnitExpr, MathError> {
    let mut found = Vec::new();
    for WrittenTerm { symbol, power } in terms {
        // A document cannot define a unit that is built in, so the order does not
        // matter.
        let unit = match registry::find(symbol) {
            Some(unit) => unit.into(),
            None => find(symbol)?.ok_or_else(|| unknown_unit(symbol))?.into(),
        };
        let power = *power;
        found.push(UnitTerm { unit, power });
    }
    let unit = UnitExpr(found);
    if let Some(symbol) = unit.misplaced_offset() {
        return Err(MathError::new(
            ErrorCode::Syntax,
            format!(
                "{symbol} is a temperature on a scale with an offset, so it cannot be part of a \
                 larger unit. Use K or Δ{symbol}."
            ),
        ));
    }
    // Refuses units whose size or dimension does not fit.
    unit.dimension()?;
    unit.scale()?;
    Ok(unit)
}

pub fn unknown_unit(symbol: &str) -> MathError {
    let message = match symbol {
        "lb" | "lbs" => "Use lbm for a mass or lbf for a force.".to_owned(),
        _ => format!("There is no unit named {symbol}."),
    };
    MathError::new(ErrorCode::UnknownUnit, message)
}
