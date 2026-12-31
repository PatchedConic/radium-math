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
    /// `root(body, var, from, to)`: where `body` is zero (MTH-16).
    Solve {
        body: Box<Expr>,
        var: Name,
        from: Box<Expr>,
        to: Box<Expr>,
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
    /// The names and units used here that are not in `bound`, each once.
    pub fn free_symbols(&self, bound: &[Name]) -> Vec<Symbol> {
        let mut found = Vec::new();
        self.collect_symbols(&mut bound.to_vec(), &mut found);
        found
    }

    fn collect_symbols(&self, bound: &mut Vec<Name>, found: &mut Vec<Symbol>) {
        let mut add = |symbol: Symbol| {
            if !found.contains(&symbol) {
                found.push(symbol);
            }
        };
        match self {
            Expr::Number { .. } => {}
            Expr::WithUnit { value, unit } => {
                for symbol in unit.names() {
                    add(Symbol::Unit(symbol.to_owned()));
                }
                value.collect_symbols(bound, found);
            }
            Expr::Name(name) => {
                if !bound.contains(name) {
                    add(Symbol::Name(name.clone()));
                }
            }
            Expr::Call { function, args } => {
                add(Symbol::Name(function.clone()));
                for arg in args {
                    arg.collect_symbols(bound, found);
                }
            }
            Expr::Negate(inner) => inner.collect_symbols(bound, found),
            Expr::Sum(terms) => {
                for term in terms {
                    term.expr.collect_symbols(bound, found);
                }
            }
            Expr::Product(factors) => {
                for factor in factors {
                    factor.collect_symbols(bound, found);
                }
            }
            Expr::Quotient(a, b)
            | Expr::Power {
                base: a,
                exponent: b,
            } => {
                a.collect_symbols(bound, found);
                b.collect_symbols(bound, found);
            }
            Expr::Root { index, body } => {
                if let Some(index) = index {
                    index.collect_symbols(bound, found);
                }
                body.collect_symbols(bound, found);
            }
            Expr::Big {
                op: _,
                var,
                from,
                to,
                body,
            }
            | Expr::Solve {
                body,
                var,
                from,
                to,
            } => {
                from.collect_symbols(bound, found);
                to.collect_symbols(bound, found);
                bound.push(var.clone());
                body.collect_symbols(bound, found);
                bound.pop();
            }
        }
    }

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
            | Expr::Big { .. }
            | Expr::Solve { .. } => None,
        }
    }
}
