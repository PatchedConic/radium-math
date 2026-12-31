//! Evaluates a parsed expression. This is the only code that computes math from
//! a document, and it knows only the functions listed here (SEC-02).

use std::borrow::Cow;
use std::cmp::Ordering;
use std::f64::consts::{E, PI};
use std::sync::Arc;

use super::function::Function;
use super::numeric::{self, Bounded, Total};
use super::quantity::{Quantity, TempKind, loss};
use crate::error::{ErrorCode, MathError};
use crate::math::expr::{Comparison, Term};
use crate::math::{BigOp, Expr, Name, Symbol};
use crate::units::expr::DefinedUnit;
use crate::units::written::WrittenUnit;
use crate::units::{Dimension, Exponent, UnitExpr};

type Evaluated = Result<Quantity, MathError>;

/// What the document says about a name or unit at the place where it is used.
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    /// For a unit, the value of one of it.
    Value(Quantity),
    Function(Arc<Function>),
    /// Defined only further down, which does not count (MTH-04).
    DefinedBelow,
    Unknown,
}

impl Lookup {
    /// The error for a name that is needed here but has no value.
    pub fn missing(&self, name: &str) -> MathError {
        let message = match self {
            Lookup::DefinedBelow => {
                format!("{name} is defined only further down. Move its definition above this.")
            }
            Lookup::Function(function) => format!(
                "{name} is a function. Give it values, as in {name}({}).",
                function.params.join(", ")
            ),
            Lookup::Value(_) | Lookup::Unknown => format!("{name} is not defined."),
        };
        MathError::new(ErrorCode::UnknownName, message)
    }
}

/// Steps inside steps, at most, counted through every function call (SEC-05). One
/// expression needs at most five for each of its 64 levels. This many need about 5 MB of
/// stack in a debug build, and the calculation thread has 16 MB.
pub const MAX_STEPS: usize = 1000;

pub struct Evaluator<'a> {
    /// Finds what the document defines. An error stops the evaluation.
    pub lookup: &'a mut dyn FnMut(&Symbol) -> Result<Lookup, MathError>,
    /// Called at every step. An error stops the evaluation (SEC-04).
    pub tick: &'a dyn Fn() -> Result<(), MathError>,
    /// The parameters of a function, and the variables of sums and integrals. The
    /// last one with a name counts.
    pub locals: Vec<(Name, Quantity)>,
    /// How many steps this one is inside of.
    pub depth: usize,
    /// Inside an integral or sum, values may be rounded to zero (`Quantity::lost`).
    /// Anywhere else that is an error.
    pub may_lose: bool,
}

/// The unit that was written, which can use units that the document defines.
pub fn written_unit<'a>(
    unit: &'a WrittenUnit,
    lookup: &mut dyn FnMut(&Symbol) -> Result<Lookup, MathError>,
) -> Result<Cow<'a, UnitExpr>, MathError> {
    unit.resolve(
        &mut |symbol| match lookup(&Symbol::Unit(symbol.to_owned()))? {
            Lookup::Value(one) => Ok(Some(DefinedUnit {
                symbol: symbol.to_owned(),
                si: one.si,
                dimension: one.dim,
            })),
            Lookup::DefinedBelow => Err(Lookup::DefinedBelow.missing(symbol)),
            Lookup::Function(_) | Lookup::Unknown => Ok(None),
        },
    )
}

/// Built-in constants (MTH-13). A definition in the document replaces them.
pub fn constant(name: &str) -> Option<Quantity> {
    let (si, dim) = match name {
        "π" | "pi" => (PI, Dimension::NONE),
        "e" => (E, Dimension::NONE),
        "g_0" => (9.806_65, Dimension::new([1, 0, -2, 0, 0, 0, 0])),
        _ => return None,
    };
    let temp = TempKind::Ordinary;
    let lost = 0.0;
    Some(Quantity {
        si,
        dim,
        temp,
        lost,
    })
}

impl Evaluator<'_> {
    pub fn value(&mut self, expr: &Expr) -> Evaluated {
        (self.tick)()?;
        if self.depth >= MAX_STEPS {
            let message = "Functions, sums and integrals are nested too deep here.";
            return Err(MathError::new(ErrorCode::TooComplex, message));
        }
        self.depth += 1;
        let value = self.step(expr);
        self.depth -= 1;
        if !self.may_lose {
            value.as_ref().map_or(Ok(()), Quantity::not_lost)?;
        }
        value
    }

    fn step(&mut self, expr: &Expr) -> Evaluated {
        match expr {
            Expr::Number { value, exact: _ } => Quantity::number(*value),
            Expr::WithUnit { value, unit } => {
                let value = self.value(value)?;
                value.with_unit(&*written_unit(unit, self.lookup)?)
            }
            Expr::Name(name) => self.name(name),
            Expr::Call { function, args } => {
                let args = args
                    .iter()
                    .map(|arg| self.value(arg))
                    .collect::<Result<Vec<_>, _>>()?;
                self.call(function, &args)
            }
            Expr::Negate(inner) => self.value(inner)?.negated(),
            Expr::Sum(terms) => self.sum(terms),
            Expr::Product(factors) => {
                let mut total = Quantity::number(1.0)?;
                for (i, factor) in factors.iter().enumerate() {
                    let factor = self.value(factor)?;
                    total = if i == 0 {
                        factor
                    } else {
                        total.times(&factor)?
                    };
                }
                Ok(total)
            }
            Expr::Quotient(num, den) => {
                let num = self.value(num)?;
                num.over(&self.value(den)?)
            }
            Expr::Power { base, exponent } => {
                let base = self.value(base)?;
                self.power(&base, exponent)
            }
            Expr::Root { index, body } => {
                let index = match index {
                    None => Exponent::from_integer(2),
                    Some(index) => root_index(index)?,
                };
                self.value(body)?.to_exact_power(index.recip())
            }
            Expr::Big { .. } | Expr::Solve { .. } => self.numeric(expr),
        }
    }

    /// Sums, integrals and roots. They are apart from `step` to keep the stack that
    /// each step needs small.
    fn numeric(&mut self, expr: &Expr) -> Evaluated {
        match expr {
            Expr::Big {
                op,
                var,
                from,
                to,
                body,
            } => {
                let (from, to) = (self.value(from)?, self.value(to)?);
                match op {
                    BigOp::Sum => self.big_sum(var, from, to, body),
                    BigOp::Integral => self.integral(var, from, to, body),
                }
            }
            Expr::Solve {
                body,
                var,
                from,
                to,
            } => {
                let (from, to) = (self.value(from)?, self.value(to)?);
                self.root(var, from, to, body)
            }
            Expr::Number { .. }
            | Expr::WithUnit { .. }
            | Expr::Name(_)
            | Expr::Call { .. }
            | Expr::Negate(_)
            | Expr::Sum(_)
            | Expr::Product(_)
            | Expr::Quotient(..)
            | Expr::Power { .. }
            | Expr::Root { .. } => self.step(expr),
        }
    }

    /// The value of one of a new unit (UNT-09).
    pub fn new_unit(&mut self, expr: &Expr) -> Evaluated {
        let one = self.value(expr)?;
        one.not_absolute("used to define a unit")?;
        if one.si <= 0.0 {
            return Err(undefined("A unit must be larger than zero."));
        }
        Ok(one)
    }

    /// The outcome of a check, such as MS ≥ 0.
    pub fn check(
        &mut self,
        left: &Expr,
        comparison: Comparison,
        right: &Expr,
    ) -> Result<bool, MathError> {
        let left = self.value(left)?;
        let order = left.compare(&self.value(right)?)?;
        Ok(match comparison {
            Comparison::Less => order == Ordering::Less,
            Comparison::LessOrEqual => order != Ordering::Greater,
            Comparison::Greater => order == Ordering::Greater,
            Comparison::GreaterOrEqual => order != Ordering::Less,
        })
    }

    fn name(&mut self, name: &str) -> Evaluated {
        if let Some((_, value)) = self.locals.iter().rfind(|(local, _)| local == name) {
            return Ok(*value);
        }
        let found = (self.lookup)(&Symbol::Name(name.to_owned()))?;
        match (&found, constant(name)) {
            (Lookup::Value(value), _) => Ok(*value),
            (Lookup::DefinedBelow | Lookup::Unknown, Some(value)) => Ok(value),
            (Lookup::Function(_), _) | (_, None) => Err(found.missing(name)),
        }
    }

    /// Calls a function of the document, or else a built-in one.
    fn call(&mut self, name: &str, args: &[Quantity]) -> Evaluated {
        let function = match (self.lookup)(&Symbol::Name(name.to_owned()))? {
            Lookup::Function(function) => function,
            found @ Lookup::DefinedBelow if !is_built_in(name) => return Err(found.missing(name)),
            Lookup::Value(_) | Lookup::DefinedBelow | Lookup::Unknown => return call(name, args),
        };
        let params = &function.params;
        if params.len() != args.len() {
            let message = format!(
                "{name} takes {}: {}.",
                counted(params.len()),
                params.join(", ")
            );
            return Err(MathError::new(ErrorCode::Syntax, message));
        }
        let mut inside = Evaluator {
            lookup: &mut |symbol| Ok(function.look_up(symbol)),
            tick: self.tick,
            locals: params.iter().cloned().zip(args.iter().copied()).collect(),
            depth: self.depth,
            may_lose: self.may_lose,
        };
        inside
            .value(&function.body)
            .map_err(|error| match error.code {
                // It is about the whole region.
                ErrorCode::TimedOut => error,
                code => MathError::new(code, format!("In {name}: {}", error.message)),
            })
    }

    fn sum(&mut self, terms: &[Term]) -> Evaluated {
        let mut total: Option<Quantity> = None;
        for Term { subtract, expr } in terms {
            let value = self.value(expr)?;
            total = Some(match (total, subtract) {
                (None, false) => value,
                (None, true) => value.negated()?,
                (Some(total), false) => total.plus(&value)?,
                (Some(total), true) => total.minus(&value)?,
            });
        }
        total.map_or_else(|| Quantity::number(0.0), Ok)
    }

    /// The value of `body` where the variable `var` is `at`. With `may_lose`, the caller
    /// checks how much was rounded to zero.
    fn value_at(&mut self, body: &Expr, var: &str, at: Quantity, may_lose: bool) -> Evaluated {
        let before = std::mem::replace(&mut self.may_lose, may_lose);
        self.locals.push((var.to_owned(), at));
        let value = self.value(body);
        self.locals.pop();
        self.may_lose = before;
        value
    }

    /// The sum of `body` for every whole number between the limits.
    fn big_sum(&mut self, var: &str, from: Quantity, to: Quantity, body: &Expr) -> Evaluated {
        let whole = |limit: Quantity| {
            let limit = near_whole(limit.plain("The limits of a sum must be plain numbers")?);
            if limit.fract() == 0.0 && limit.abs() <= MAX_WHOLE {
                Ok(limit)
            } else {
                Err(undefined(format!(
                    "The limits of a sum must be whole numbers. This one is {limit}."
                )))
            }
        };
        let (from, to) = (whole(from)?, whole(to)?);
        if to < from {
            return Err(undefined(
                "This sum has no terms, because it ends before it starts.",
            ));
        }
        let mut sum = self.value_at(body, var, Quantity::number(from)?, true)?;
        let mut total = Total::default();
        total.add(sum.si);
        let (mut size, mut lost) = (sum.si.abs(), sum.lost);
        let mut at = from + 1.0;
        while at <= to {
            let term = self.value_at(body, var, Quantity::number(at)?, true)?;
            // Checks the units and the kind of temperature.
            sum = sum.plus(&term)?;
            total.add(term.si);
            size += term.si.abs();
            lost += term.lost;
            at += 1.0;
        }
        let Bounded { value: si, lost } = Bounded::total(total.value(), size, lost);
        Ok(Quantity { si, lost, ..sum })
    }

    fn integral(&mut self, var: &str, from: Quantity, to: Quantity, body: &Expr) -> Evaluated {
        same_scale(&from, &to)?;
        // Gives the dimension, also if the limits are the same. In the middle,
        // because the function can be infinite at an end, as 1/√x is.
        let si = f64::midpoint(from.si, to.si);
        let first = self.value_at(body, var, Quantity { si, ..from }, true)?;
        let dim = first.dim.times(&from.dim)?;
        if from.si == to.si {
            return Quantity::new(0.0, dim);
        }
        let mut f = |x: f64| {
            let value = self.value_at(body, var, Quantity { si: x, ..from }, true)?;
            value.not_absolute("integrated")?;
            Ok(Bounded {
                value: value.si,
                lost: value.lost,
            })
        };
        let Bounded { value, lost } = numeric::integral(&mut f, from.si, to.si)?;
        Ok(Quantity::new(value, dim)?.losing(lost))
    }

    /// Where `body` is zero between two values of its variable.
    fn root(&mut self, var: &str, from: Quantity, to: Quantity, body: &Expr) -> Evaluated {
        same_scale(&from, &to)?;
        let mut f = |x: f64| {
            let value = self.value_at(body, var, Quantity { si: x, ..from }, false)?;
            value.not_absolute("compared with zero")?;
            Ok(value.si)
        };
        let si = numeric::root(&mut f, from.si, to.si)?;
        Ok(Quantity { si, ..from })
    }

    fn power(&mut self, base: &Quantity, exponent: &Expr) -> Evaluated {
        if let Some(exact) = exponent.exact_fraction() {
            return base.to_exact_power(exact?);
        }
        let exponent = self
            .value(exponent)?
            .plain("A power must be a plain number")?;
        let base = base.plain(
            "The power of a quantity with units must be written as a number, as in L^2 or L^(1/3)",
        )?;
        if base == 0.0 && exponent < 0.0 {
            return Err(undefined("This divides by zero."));
        }
        if base < 0.0 && exponent.fract() != 0.0 {
            let message = "A negative number to a power that is not whole has no real value.";
            return Err(undefined(message));
        }
        let result = base.powf(exponent);
        Ok(Quantity::number(result)?.losing(loss(result, base != 0.0)))
    }
}

/// Beyond this, not every whole number is an `f64`.
const MAX_WHOLE: f64 = 9_007_199_254_740_992.0;

/// The ends of an interval must have the same dimension, and mean the same kind
/// of temperature, which the variable then has too.
fn same_scale(from: &Quantity, to: &Quantity) -> Result<(), MathError> {
    from.compare(to)?;
    if from.temp == to.temp {
        return Ok(());
    }
    let message = "One end of this interval is in °C or °F and the other in K or °R. Write both \
                   the same way.";
    Err(MathError::new(ErrorCode::Temperature, message))
}

fn undefined(message: impl Into<String>) -> MathError {
    MathError::new(ErrorCode::Undefined, message)
}

fn root_index(index: &Expr) -> Result<Exponent, MathError> {
    match index.exact_fraction() {
        Some(Ok(index)) if index.is_integer() && *index.numer() > 0 => Ok(index),
        _ => Err(undefined(
            "The index of a root must be a whole number above zero.",
        )),
    }
}

fn counted(count: usize) -> String {
    match count {
        1 => "one value".to_owned(),
        count => format!("{count} values"),
    }
}

/// True for the name of a function in the table below.
pub fn is_built_in(name: &str) -> bool {
    // Without arguments every known function gives a syntax error.
    call(name, &[]).is_err_and(|error| error.code == ErrorCode::Syntax)
}

/// Built-in functions (MTH-13).
fn call(function: &str, args: &[Quantity]) -> Evaluated {
    let one = |f: fn(&str, &Quantity) -> Evaluated| match args {
        [x] => f(function, x),
        _ => Err(MathError::new(
            ErrorCode::Syntax,
            format!("{function} takes one argument."),
        )),
    };
    // Functions whose argument and result are plain numbers.
    let plain = |f: fn(f64) -> f64| match args {
        [x] => {
            let x = x.plain(&format!(
                "The argument of {function} must be a plain number"
            ))?;
            let y = f(x);
            if y.is_nan() || (y.is_infinite() && x == 0.0) {
                return Err(undefined(format!("{function} is not defined for {x}.")));
            }
            Quantity::number(y)
        }
        _ => one(|_, x| Ok(*x)),
    };
    match function {
        "sin" => plain(f64::sin),
        "cos" => plain(f64::cos),
        "tan" => plain(tan),
        "asin" | "arcsin" => plain(f64::asin),
        "acos" | "arccos" => plain(f64::acos),
        "atan" | "arctan" => plain(f64::atan),
        "sinh" => plain(f64::sinh),
        "cosh" => plain(f64::cosh),
        "tanh" => plain(f64::tanh),
        "asinh" => plain(f64::asinh),
        "acosh" => plain(f64::acosh),
        "atanh" => plain(atanh),
        // e^x is never zero, so a zero has been rounded.
        "exp" => plain(f64::exp).map(|y| y.losing(loss(y.si, true))),
        "ln" => plain(f64::ln),
        "log" => plain(f64::log10),
        "floor" => plain(|x| near_whole(x).floor()),
        "ceil" => plain(|x| near_whole(x).ceil()),
        "round" => plain(f64::round),
        "sqrt" => one(|_, x| x.to_exact_power(Exponent::new(1, 2))),
        "kelvin" => one(|_, x| x.kelvin()),
        "abs" => one(|_, x| {
            x.not_absolute("an argument of abs")?;
            let si = x.si.abs();
            Ok(Quantity { si, ..*x })
        }),
        "min" => extreme(function, args, Ordering::Less),
        "max" => extreme(function, args, Ordering::Greater),
        _ => Err(MathError::new(
            ErrorCode::UnknownName,
            format!(
                "There is no function named {function}. To multiply, type * before the parentheses."
            ),
        )),
    }
}

/// 90° has no exact `f64`, so the plain tangent there is a huge number, not an
/// error.
fn tan(x: f64) -> f64 {
    let half_turns = x / PI - 0.5;
    if (half_turns - half_turns.round()).abs() <= 1e-15 * half_turns.abs().max(1.0) {
        f64::NAN
    } else {
        x.tan()
    }
}

/// The whole number that `x` misses only by rounding, or else `x`. In `f64`,
/// 0.3/0.1 is 2.9999999999999996, whose floor must still be 3.
fn near_whole(x: f64) -> f64 {
    let whole = x.round();
    // The cap keeps real fractions of large numbers.
    let tolerance = (1e-12 * x.abs()).min(1e-6);
    if (x - whole).abs() <= tolerance {
        whole
    } else {
        x
    }
}

/// atanh(±1) is infinite, which is undefined and not merely large.
fn atanh(x: f64) -> f64 {
    if x.abs() == 1.0 { f64::NAN } else { x.atanh() }
}

/// The smallest or largest argument.
fn extreme(function: &str, args: &[Quantity], wanted: Ordering) -> Evaluated {
    let Some((first, rest)) = args.split_first() else {
        let message = format!("{function} needs at least one argument.");
        return Err(MathError::new(ErrorCode::Syntax, message));
    };
    // Comparing each neighbor below would miss a temperature and a difference
    // that have a value in K between them.
    let find = |kind| args.iter().find(|arg| arg.temp == kind);
    if let (Some(absolute), Some(difference)) =
        (find(TempKind::Absolute), find(TempKind::Difference))
    {
        absolute.compare(difference)?;
    }
    let mut best = *first;
    for arg in rest {
        if arg.compare(&best)? == wanted {
            best = *arg;
        }
    }
    // Among mixed kinds the answer is an ordinary value in K, whichever wins.
    if rest.iter().any(|arg| arg.temp != first.temp) {
        best.temp = TempKind::Ordinary;
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Region, parse_region};
    use proptest::prelude::*;

    /// Evaluates `text`, where the only names are L = 2 m, n = 2 and z = 0.
    fn eval(text: &str) -> Evaluated {
        let mut lookup = |symbol: &Symbol| {
            let Symbol::Name(name) = symbol else {
                return Ok(Lookup::Unknown);
            };
            Ok(match name.as_str() {
                "L" => Lookup::Value(Quantity {
                    si: 2.0,
                    dim: Dimension::new([1, 0, 0, 0, 0, 0, 0]),
                    temp: TempKind::Ordinary,
                    lost: 0.0,
                }),
                "n" => Lookup::Value(Quantity::number(2.0)?),
                "z" => Lookup::Value(Quantity::number(0.0)?),
                "later" => Lookup::DefinedBelow,
                _ => Lookup::Unknown,
            })
        };
        let mut evaluator = Evaluator {
            lookup: &mut lookup,
            tick: &|| Ok(()),
            locals: Vec::new(),
            depth: 0,
            may_lose: false,
        };
        match parse_region(&format!("{text}=").parse()?).region? {
            Region::Evaluation(expr) => evaluator.value(&expr),
            other => panic!("not an evaluation: {other:?}"),
        }
    }

    fn check(text: &str) -> Result<bool, MathError> {
        let mut lookup = |_: &Symbol| Ok(Lookup::Unknown);
        let mut evaluator = Evaluator {
            lookup: &mut lookup,
            tick: &|| Ok(()),
            locals: Vec::new(),
            depth: 0,
            may_lose: false,
        };
        match parse_region(&text.parse()?).region? {
            Region::Check {
                left,
                comparison,
                right,
            } => evaluator.check(&left, comparison, &right),
            other => panic!("not a check: {other:?}"),
        }
    }

    #[track_caller]
    fn assert_value(text: &str, si: f64, dim: &str) {
        let value = eval(text).unwrap_or_else(|error| panic!("{text}: {error}"));
        assert_eq!(value.dim.to_string(), dim, "{text}");
        let close = (value.si - si).abs() <= 4.0 * f64::EPSILON * si.abs().max(1e-3);
        assert!(close, "{text}: {} is not {si}", value.si);
    }

    #[track_caller]
    fn assert_error(text: &str, code: ErrorCode, part: &str) {
        let error = eval(text).unwrap_err();
        assert_eq!(error.code, code, "{text}: {error}");
        assert!(error.message.contains(part), "{text}: {error}");
    }

    /// The two examples in the requirement.
    #[test]
    fn unt_10_mixed_lengths_multiply_and_add() {
        assert_value("2{m}*3.4{in}", 0.17272, "m^2");
        assert_value("2{m}+3.4{in}", 2.08636, "m");
    }

    #[test]
    fn unt_01_quantities_carry_their_dimension() {
        for (text, si, dim) in [
            ("(12{kN})/(3{cm^2})", 4e7, "kg*m^-1*s^-2"),
            ("L^2*5", 20.0, "m^2"),
            ("L^(1/2)", 2f64.sqrt(), "m^(1/2)"),
            ("√(9{m^2})", 3.0, "m"),
            ("round(L/(1{in}))*1{in}", 79.0 * 0.0254, "m"),
            ("√[3](-8{m^3})", -2.0, "m"),
            ("(2+3){kg}", 5.0, "kg"),
            ("5{mm}-L", -1.995, "m"),
            ("L/(4{m})", 0.5, "1"),
            ("-L", -2.0, "m"),
            ("50{%}", 0.5, "1"),
            ("g_0*2{kg}", 19.6133, "kg*m*s^-2"),
        ] {
            assert_value(text, si, dim);
        }
    }

    #[test]
    fn mth_13_functions_and_constants() {
        for (text, value) in [
            ("sin(30{°})", 0.5),
            ("cos(60{deg})", 0.5),
            ("tan(45{deg})", 1.0),
            ("asin(1)", PI / 2.0),
            ("arccos(0)", PI / 2.0),
            ("atan(1)", PI / 4.0),
            ("sinh(1)", (E - 1.0 / E) / 2.0),
            ("cosh(0)", 1.0),
            ("tanh(0)", 0.0),
            ("asinh(sinh(2))", 2.0),
            ("acosh(1)", 0.0),
            ("atanh(0.5)", 3f64.ln() / 2.0),
            ("exp(1)", E),
            ("ln(e)", 1.0),
            ("log(1000)", 3.0),
            ("abs(-3)", 3.0),
            ("min(3,1,2)", 1.0),
            ("max(3,1,2)", 3.0),
            ("sqrt(16)", 4.0),
            ("floor(2.7)+ceil(2.1)+round(2.5)", 8.0),
            ("2*π-2*pi", 0.0),
            ("2^0.5", 2f64.sqrt()),
            ("2^(1/3)", 2f64.cbrt()),
            ("4^(3/2)", 8.0),
            ("2^(n+1)", 8.0),
            ("(-8)^(1/3)", -2.0),
            ("(-8)^(2/5)", 8f64.powf(0.4)),
            ("(-8)^(3/5)", -(8f64.powf(0.6))),
            ("(-2)^n", 4.0),
        ] {
            assert_value(text, value, "1");
        }
        assert_value("abs(-3{m})+max(1{m},2{ft})", 4.0, "m");
    }

    #[test]
    fn mth_13_floor_and_ceil_ignore_rounding_errors() {
        for (text, value) in [
            ("floor((0.3{m})/(0.1{m}))", 3.0),
            ("floor(-(0.3/0.1))", -3.0),
            ("ceil(3.0000000000000004)", 3.0),
            // Real fractions still count.
            ("floor(2.999999999)", 2.0),
            ("ceil(3.000000001)", 4.0),
            ("ceil(1e-20)", 1.0),
            ("floor(6e11+0.9)", 6e11),
        ] {
            assert_eq!(eval(text).unwrap().si, value, "{text}");
        }
    }

    #[test]
    fn unt_02_mismatched_units_are_errors() {
        for (text, part) in [
            ("L+1", "cannot add a quantity in m and a plain number"),
            (
                "L-1{s}",
                "cannot subtract a quantity in m and a quantity in s",
            ),
            ("max(L,1{kg})", "cannot compare"),
            ("sin(L)", "argument of sin must be a plain number"),
            ("exp(L)", "argument of exp"),
            ("ln(L)", "argument of ln"),
            ("floor(L)", "argument of floor"),
            ("2^L", "A power must be a plain number"),
            ("L^n", "written as a number"),
            ("(L){m}", "cannot be given another"),
        ] {
            assert_error(text, ErrorCode::Dimension, part);
        }
        assert_eq!(check("1{m}<2{s}").unwrap_err().code, ErrorCode::Dimension);
    }

    #[test]
    fn mth_12_results_without_a_value_are_errors() {
        for (text, part) in [
            ("1/z", "divides by zero"),
            ("z^(-1)", "divides by zero"),
            ("z^(-n)", "divides by zero"),
            ("√(-1)", "even root of a negative"),
            ("sqrt(-1)", "even root of a negative"),
            ("(-2)^(n/3)", "not whole"),
            ("asin(2)", "asin is not defined for 2"),
            ("ln(0)", "ln is not defined for 0"),
            ("log(-1)", "log is not defined"),
            ("atanh(1)", "atanh is not defined"),
            ("tan(90{deg})", "tan is not defined"),
            ("tan(270{deg})", "tan is not defined"),
            ("exp(1000)", "too large"),
            ("1e200*1e200", "too large"),
            ("1e-200*1e-200", "too small"),
            ("(1e-200)/1e200", "too small"),
            ("1e-200^2", "too small"),
            ("exp(-1000)", "too small"),
            ("1e-300{qm}", "too small"),
            ("0.5^(1000*n)", "too small"),
            ("√[0](2)", "whole number above zero"),
            ("√[n](2)", "whole number above zero"),
        ] {
            assert_error(text, ErrorCode::Undefined, part);
        }
    }

    #[test]
    fn sec_02_only_known_names_and_functions_are_evaluated() {
        assert_error("x", ErrorCode::UnknownName, "x is not defined");
        assert_error("later", ErrorCode::UnknownName, "only further down");
        assert_error(
            "system(1)",
            ErrorCode::UnknownName,
            "no function named system",
        );
        assert_error("sin(1,2)", ErrorCode::Syntax, "takes one argument");
        assert_error("sqrt(1,2)", ErrorCode::Syntax, "takes one argument");
        assert_eq!(
            extreme("min", &[], Ordering::Less).unwrap_err().code,
            ErrorCode::Syntax
        );
    }

    #[test]
    fn mth_16_sums_and_integrals_carry_units() {
        for (text, si, dim) in [
            ("∑(i;1;4;i^2)", 30.0, "1"),
            ("∑(i;1;3;i*L)", 12.0, "m"),
            ("∑(i;-1;n;1)", 4.0, "1"),
            ("∑(i;2;2;i)*∑(i;1;2;∑(j;1;i;i*j))", 14.0, "1"),
            ("∫(x;0{m};L;x)", 2.0, "m^2"),
            ("∫(x;L;0{m};x)", -2.0, "m^2"),
            ("∫(x;0{in};L;3{N/m})", 6.0, "kg*m*s^-2"),
            ("∫(x;L;L;x^2)", 0.0, "m^3"),
            // The variable hides a definition of the same name.
            ("∫(L;0;1;L)", 0.5, "1"),
            ("∫(T;0{°C};100{°C};1)", 100.0, "K"),
            ("root(x^2-4{m^2},x,0{m},3{m})", 2.0, "m"),
            ("root(x-L,x,0{m},100{in})", 2.0, "m"),
        ] {
            assert_value(text, si, dim);
        }
        // Infinite at one end, which only the rule itself must not touch.
        let value = eval("∫(x;0;1;1/(√(x)))").unwrap().si;
        assert!((value - 2.0).abs() < 2e-12, "{value}");
    }

    /// Far from its peak, the function is too small for an `f64`.
    #[test]
    fn mth_16_negligible_values_count_as_zero_in_integrals_and_sums() {
        let half = PI.sqrt() / 2.0;
        // The sum of exp(-i^2) from 0, from its series.
        let sum = 1.386_318_602_413_326;
        for (text, expected) in [
            ("∫(x;0;26;exp(-x^2))", half),
            ("∫(x;0;50;exp(-x^2))", half),
            ("∫(x;50;0;exp(-x^2))", -half),
            ("∫(x;-5000;5000;exp(-x^2))", 2.0 * half),
            ("∫(x;0;50;e^(-x^2))", half),
            // What is lost is scaled, added, negated and squared.
            ("∫(x;0;50;1e300*(exp(-x^2))/3)", 1e300 * half / 3.0),
            ("∫(x;0;50;-x*exp(-x^2)+abs(exp(-x^2)))", half - 0.5),
            ("∫(x;0;50;(exp(-(x^2)/2))^2)", half),
            ("∫(x;0;50;(x*exp(-x^2)){mm})", 0.0005),
            // Beside 1 it is less than rounding, so it can divide.
            ("∫(x;-1000;1;1/(1+exp(x)))", 1001.0 - (1.0 + E).ln()),
            // The inner integral is lost completely where x is large.
            ("∫(x;0;50;∫(y;0;50;exp(-x^2-y^2)))", half * half),
            ("∑(i;0;50;exp(-i^2))", sum),
            ("∑(i;0;50;∑(j;0;50;exp(-i^2-j^2)))", sum * sum),
        ] {
            let value = eval(text).unwrap_or_else(|error| panic!("{text}: {error}"));
            assert_eq!(value.lost, 0.0, "{text}");
            let error = (value.si / expected - 1.0).abs();
            assert!(error <= 2e-12, "{text}: {} is not {expected}", value.si);
        }
    }

    #[test]
    fn mth_16_values_that_may_matter_are_not_lost() {
        for text in [
            // Everything is too small, or no sample is near the peak.
            "∫(x;100;200;exp(-x^2))",
            "∫(x;0;1e6;exp(-x^2))",
            "∑(i;100;200;exp(-i^2))",
            // The integral is 1.96e-4, not 0.
            "∫(x;0;10;(exp(-(x+30)^2))^0.01)",
            "∫(x;0;10;√(exp(-(x+30)^2)))",
            // A lost value is scaled up to where it could matter.
            "∫(x;0;50;1e-200*exp(-x^2)+1e300*(1e-200*1e-200)*1e10)",
            "∫(x;0;50;1/(exp(-x^2)))",
            "∫(x;0;50;ln(exp(-x^2)))",
            "∫(x;0;50;max(exp(-x^2),0))",
            "∫(x;0;50;kelvin(exp(-x^2)*1{K}))",
            // Outside the integral, and in a root inside one.
            "∫(x;0;50;exp(-x^2))+exp(-1000)",
            "∫(x;0;1;root(y-x+0*exp(-1000),y,-1,2))",
        ] {
            assert_error(text, ErrorCode::Undefined, "too small");
        }
    }

    #[test]
    fn mth_16_mistakes_in_numeric_methods_are_explained() {
        use ErrorCode::{Dimension, NoConvergence, Temperature, Undefined, UnknownName};
        for (text, code, part) in [
            ("∑(i;1;L;i)", Dimension, "limits of a sum must be plain"),
            ("∑(i;1;2.5;i)", Undefined, "must be whole numbers"),
            ("∑(i;3;1;i)", Undefined, "no terms"),
            ("∑(i;1;3;i)+i", UnknownName, "i is not defined"),
            ("∑(i;1;2;L^2*i+i)", Dimension, "cannot add"),
            (
                "∫(x;0;L;x)",
                Dimension,
                "a plain number and a quantity in m",
            ),
            ("∫(x;0;1;1/x)", NoConvergence, "does not converge"),
            ("∫(x;-1;1;ln(x))", Undefined, "ln is not defined"),
            ("∫(T;0{°C};300{K};1)", Temperature, "the same way"),
            ("∫(T;0{°C};1{°C};T)", Temperature, "integrated"),
            ("root(x^2+1,x,0,1)", NoConvergence, "same sign"),
            ("root(x-1,x,0{m},1{m})", Dimension, "cannot subtract"),
        ] {
            assert_error(text, code, part);
        }
    }

    /// `kind` is the meaning of the result: "" for ordinary, "abs" or "diff".
    #[track_caller]
    fn assert_temperature(text: &str, kelvin: f64, kind: &str) {
        assert_value(text, kelvin, "K");
        let kind = match kind {
            "abs" => TempKind::Absolute,
            "diff" => TempKind::Difference,
            _ => TempKind::Ordinary,
        };
        assert_eq!(eval(text).unwrap().temp, kind, "{text}");
    }

    #[test]
    fn unt_06_temperatures_and_differences_combine() {
        for (text, kelvin, kind) in [
            ("20{°C}", 293.15, "abs"),
            ("-40{°F}", 233.15, "abs"),
            ("-40{°C}", 233.15, "abs"),
            ("68{degF}", 293.15, "abs"),
            ("9{Δ°F}", 5.0, "diff"),
            ("300{K}", 300.0, ""),
            ("9{°R}", 5.0, ""),
            ("100{°C}-20{°C}", 80.0, "diff"),
            ("212{°F}-32{°F}", 100.0, "diff"),
            ("20{°C}+5{Δ°C}", 298.15, "abs"),
            ("5{Δ°C}+20{°C}", 298.15, "abs"),
            ("20{°C}+5{K}", 298.15, "abs"),
            ("20{°C}-5{Δ°C}", 288.15, "abs"),
            ("5{Δ°C}-9{Δ°F}", 0.0, "diff"),
            ("5{Δ°C}+3{Δ°C}", 8.0, "diff"),
            ("300{K}+5{Δ°C}", 305.0, ""),
            ("5{Δ°C}-2{K}", 3.0, ""),
            ("20{°C}+(100{°C}-20{°C})/2", 333.15, "abs"),
            ("100{°C}-2*5{Δ°C}", 363.15, "abs"),
            ("100{°C}-5{Δ°C}*2", 363.15, "abs"),
            ("-(5{Δ°C})", -5.0, "diff"),
            ("abs(20{°C}-100{°C})", 80.0, "diff"),
            ("kelvin(20{°C})", 293.15, ""),
            ("kelvin(20{K})", 20.0, ""),
            ("max(20{°C},30{°C})", 303.15, "abs"),
            ("max(20{°C},280{K})", 293.15, ""),
            ("min(20{°C},280{K},30{°C})", 280.0, ""),
            ("max(20{°C},280{K},30{°C})", 303.15, ""),
            ("max(20{°C},30{°C},280{K})", 303.15, ""),
        ] {
            assert_temperature(text, kelvin, kind);
        }
        assert_eq!(check("20{°C}<300{K}"), Ok(true));
        assert_eq!(check("32{°F}≥0{°C}"), Ok(true));
    }

    /// The two formulas that made this an error (plan Section 15).
    #[test]
    fn unt_06_formulas_get_the_right_temperature() {
        // Thermal strain with a temperature difference.
        assert_value("12e-6{1/K}*(120{°C}-20{°C})", 1.2e-3, "1");
        assert_error("12e-6{1/K}*20{°C}", ErrorCode::Temperature, "Δ°C");
        // Ideal gas law with an absolute temperature.
        let gas = "1.2{kg/(m^3)}*287{J/(kg*K)}*kelvin(20{°C})";
        assert_value(gas, 1.2 * 287.0 * 293.15, "kg*m^-1*s^-2");
    }

    #[test]
    fn unt_06_unclear_temperatures_are_errors() {
        for (text, part) in [
            ("20{°C}+20{°C}", "cannot be added"),
            ("20{°C}-293.15{K}", "could be a temperature or a difference"),
            ("293.15{K}-20{°C}", "could be a temperature or a difference"),
            ("5{Δ°C}-20{°C}", "subtracted from a temperature difference"),
            ("2*20{°C}", "cannot be multiplied"),
            ("20{°C}*2", "cannot be multiplied"),
            ("(20{°C})/2", "cannot be divided"),
            ("1/(20{°C})", "used to divide"),
            ("(20{°C})^2", "raised to a power"),
            ("√(20{°C})", "raised to a power"),
            ("-(20{°C})", "cannot be negated"),
            ("abs(20{°C})", "argument of abs"),
            ("kelvin(5{Δ°C})", "is a temperature difference"),
            ("max(20{°C},5{Δ°C})", "cannot be compared"),
            ("max(20{°C},280{K},5{Δ°C})", "cannot be compared"),
            ("min(280{K},5{Δ°C},20{°C})", "cannot be compared"),
        ] {
            assert_error(text, ErrorCode::Temperature, part);
        }
        assert_error("kelvin(5{m})", ErrorCode::Dimension, "needs a temperature");
        assert_error("-300{°C}", ErrorCode::Undefined, "below absolute zero");
        assert_error(
            "20{°C}-300{Δ°C}",
            ErrorCode::Undefined,
            "below absolute zero",
        );
    }

    #[test]
    fn unt_02_checks_compare_across_units() {
        for (text, pass) in [
            ("1{in}<3{cm}", true),
            ("1{ft}≥12{in}", true),
            ("2>2", false),
            ("2≤2", true),
            ("3<2", false),
            ("3>2", true),
            ("1≥2", false),
        ] {
            assert_eq!(check(text), Ok(pass), "{text}");
        }
    }

    #[test]
    fn sec_05_deepest_allowed_expression_evaluates() {
        // Each level holds a sum, a product, a sign, a power and a call.
        let deepest = (0..60).fold("1".to_owned(), |inner, _| format!("1+2*-abs({inner})^1"));
        assert!(eval(&deepest).is_ok());
        let longest = format!("1{}", "+1".repeat(4900));
        assert_value(&longest, 4901.0, "1");
    }

    proptest! {
        #[test]
        fn unt_10_sums_do_not_depend_on_the_units_used(a in -1e3f64..1e3, b in -1e3f64..1e3) {
            let metres = eval(&format!("({a:.6}){{ft}}+({b:.6}){{ft}}")).unwrap().si;
            let inches = eval(&format!("({a:.6}*12){{in}}+({b:.6}/3){{yd}}")).unwrap().si;
            prop_assert!((metres - inches).abs() <= 1e-12 * (a.abs() + b.abs()));
        }
    }
}
