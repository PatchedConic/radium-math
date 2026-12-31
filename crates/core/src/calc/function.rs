//! Functions that a document defines, such as f(x, y) := x*y + c (MTH-08).

use std::collections::HashMap;
use std::sync::Arc;

use super::eval::{Lookup, constant, is_built_in};
use crate::error::{ErrorCode, MathError};
use crate::math::{Expr, Name, Symbol};
use crate::units::written::unknown_unit;

/// How many functions can build on each other. It bounds the memory and stack
/// that a chain of definitions needs (SEC-05).
pub const MAX_CALL_DEPTH: usize = 64;

/// A function with everything it needs. What it uses besides its parameters
/// keeps the value from the place of the definition, so a later definition of
/// the same name does not change the function. For the same reason a function
/// cannot call itself.
#[derive(Debug)]
pub struct Function {
    pub name: Name,
    pub params: Vec<Name>,
    pub body: Expr,
    captured: HashMap<Symbol, Lookup>,
    /// 1 for a function that calls only built-in ones.
    depth: usize,
}

/// Two functions count as the same only if they come from the same evaluation of
/// the same definition. Comparing what they do could take very long.
impl PartialEq for Function {
    fn eq(&self, other: &Function) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Function {
    pub fn define(
        name: &str,
        params: &[Name],
        body: &Expr,
        lookup: &mut dyn FnMut(&Symbol) -> Result<Lookup, MathError>,
    ) -> Result<Arc<Function>, MathError> {
        let mut captured = HashMap::new();
        let mut depth = 1;
        for symbol in body.free_symbols(params) {
            let found = lookup(&symbol)?;
            match &found {
                Lookup::Value(_) => {}
                Lookup::Function(function) => depth = depth.max(function.depth + 1),
                Lookup::DefinedBelow | Lookup::Unknown => {
                    // The mistake is in this block, so it is reported here and not
                    // where the function is used.
                    match &symbol {
                        Symbol::Name(name) if constant(name).is_some() || is_built_in(name) => {}
                        Symbol::Unit(unit) if found == Lookup::Unknown => {
                            return Err(unknown_unit(unit));
                        }
                        Symbol::Name(name) | Symbol::Unit(name) => {
                            return Err(found.missing(name));
                        }
                    }
                }
            }
            captured.insert(symbol, found);
        }
        if depth > MAX_CALL_DEPTH {
            let message = format!("More than {MAX_CALL_DEPTH} functions build on each other here.");
            return Err(MathError::new(ErrorCode::TooComplex, message));
        }
        Ok(Arc::new(Function {
            name: name.to_owned(),
            params: params.to_vec(),
            body: body.clone(),
            captured,
            depth,
        }))
    }

    /// What a name in the body means.
    pub fn look_up(&self, symbol: &Symbol) -> Lookup {
        self.captured
            .get(symbol)
            .cloned()
            .unwrap_or(Lookup::Unknown)
    }
}
