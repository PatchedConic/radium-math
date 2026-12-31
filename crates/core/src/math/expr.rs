//! A parsed expression, ready to evaluate.

use std::fmt;

use super::tree::BigOp;
use crate::error::MathError;
use crate::units::written::WrittenUnit;
use crate::units::{Exponent, Overflow, rational};

/// A variable or function name. A subscript follows an underscore: `σ_max`.
pub type Name = String;

/// What a document can define. A unit and a variable can share a name, because
/// they never stand in the same place (D11).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Symbol {
    /// A variable or function.
    Name(Name),
    Unit(String),
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Symbol::Name(name) | Symbol::Unit(name) => f.write_str(name),
        }
    }
}

/// Sums and products are lists, not nested pairs, so the depth of an expression
/// is limited by its nesting on screen and not by its length (SEC-05).
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number {
        value: f64,
        /// The number as typed, if it is a small enough fraction to be an
        /// exponent: 0.5 is 1/2.
        exact: Option<Exponent>,
    },
    WithUnit {
        value: Box<Expr>,
        unit: WrittenUnit,
    },
    Name(Name),
    Call {
        function: Name,
        args: Vec<Expr>,
    },
    Negate(Box<Expr>),
    Sum(Vec<Term>),
    Product(Vec<Expr>),
    Quotient(Box<Expr>, Box<Expr>),
    Power {
        base: Box<Expr>,
        exponent: Box<Expr>,
    },
    /// Without an index, a square root.
    Root {
        index: Option<Box<Expr>>,
        body: Box<Expr>,
    },
    Big {
        op: BigOp,
        var: Name,
        from: Box<Expr>,
        to: Box<Expr>,
        body: Box<Expr>,
    },
}

/// One part of a sum, added or subtracted.
#[derive(Debug, Clone, PartialEq)]
pub struct Term {
    pub subtract: bool,
    pub expr: Expr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

/// What a whole math region says.
#[derive(Debug, Clone, PartialEq)]
pub enum Region {
    /// `name := expr`, or `name(params) := expr`. The first can end with `=`,
    /// which shows its value.
    Definition {
        name: Name,
        params: Vec<Name>,
        expr: Expr,
    },
    /// `1{symbol} := expr` (UNT-09)
    UnitDefinition { symbol: String, expr: Expr },
    /// `expr =`
    Evaluation(Expr),
    /// `left ≥ right`
    Check {
        left: Expr,
        comparison: Comparison,
        right: Expr,
    },
}

impl Expr {
    /// The value as an exact fraction, if the expression is only written
    /// numbers, such as 2, -0.5 or 1/3 (plan Section 15, "Exponents").
    pub fn exact_fraction(&self) -> Option<Result<Exponent, MathError>> {
        let fraction = |result: Result<Exponent, Overflow>| Some(result.map_err(MathError::from));
        match self {
            Expr::Number { value: _, exact } => exact.map(Ok),
            Expr::Negate(inner) => match inner.exact_fraction()? {
                Ok(value) => fraction(rational::sub(Exponent::from_integer(0), value)),
                Err(error) => Some(Err(error)),
            },
            Expr::Quotient(num, den) => match (num.exact_fraction()?, den.exact_fraction()?) {
                (Ok(num), Ok(den)) => {
                    let inverse = rational::exponent((*den.denom()).into(), (*den.numer()).into());
                    fraction(inverse.and_then(|inverse| rational::mul(num, inverse)))
                }
                (Err(error), _) | (_, Err(error)) => Some(Err(error)),
            },
            Expr::WithUnit { .. }
            | Expr::Name(_)
            | Expr::Call { .. }
            | Expr::Sum(_)
            | Expr::Product(_)
            | Expr::Power { .. }
            | Expr::Root { .. }
            | Expr::Big { .. } => None,
        }
    }
}
