//! Turns an editing tree into an expression.
//!
//! Every reading that could surprise the author is an error with advice:
//! multiplication must be typed, and a power may not follow a unit slot or a
//! fraction without parentheses, because its reach would not show on screen.

use std::ops::Range;

use num_rational::Ratio;

use super::expr::{Comparison, Expr, Name, Region, Symbol, Term};
use super::tree::{MathNode, MathRow, is_word_char};
use crate::error::{ErrorCode, MathError};
use crate::units::written::{WrittenTerm, WrittenUnit};
use crate::units::{Exponent, rational, registry};

/// The result of parsing one region.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRegion {
    /// The name or unit being defined, known even when the rest has an error. Regions
    /// that use the name must then be blocked, not given an older value.
    pub defines: Option<Symbol>,
    pub region: Result<Region, MathError>,
    /// The unit that the author chose for the result (UNT-03).
    pub unit: Option<Result<WrittenUnit, MathError>>,
}

type Parsed<T> = Result<T, MathError>;

fn syntax<T>(message: impl Into<String>) -> Parsed<T> {
    Err(MathError::new(ErrorCode::Syntax, message))
}

fn incomplete<T>(message: &str) -> Parsed<T> {
    Err(MathError::new(ErrorCode::Incomplete, message))
}

pub fn parse_region(row: &MathRow) -> ParsedRegion {
    let region = row
        .check_limits()
        .and_then(|()| match split_definition(row) {
            Some((target, value)) => {
                if let Some(symbol) = parse_unit_target(target)? {
                    let expr = parse_sum(split_result(value).0)?;
                    return Ok(Region::UnitDefinition { symbol, expr });
                }
                let (name, params) = parse_target(target)?;
                let (value, shows_result) = split_result(value);
                if shows_result && !params.is_empty() {
                    return syntax(
                        "A function has no single value to show. Remove the = at the end.",
                    );
                }
                let expr = parse_sum(value)?;
                Ok(Region::Definition { name, params, expr })
            }
            None => parse_statement(&row.0),
        });
    ParsedRegion {
        defines: defined_symbol(row),
        region,
        unit: result_unit(row).map(parse_unit),
    }
}

/// What a definition is for, found without reading the rest. It works
/// on a row beyond the limits too, because it looks only at the top level.
pub fn defined_symbol(row: &MathRow) -> Option<Symbol> {
    let (nodes, _) = split_definition(row)?;
    // Also if what stands before the unit is wrong, as in 2 ply := 5 mm.
    if let Some(MathNode::Unit(unit)) = nodes.last() {
        let symbol = new_unit_symbol(unit)?;
        return registry::find(&symbol)
            .is_none()
            .then_some(Symbol::Unit(symbol));
    }
    let mut parser = Parser { nodes, at: 0 };
    let name = parser.plain_name().ok()??;
    // In a+b := 3, no name is being defined.
    matches!(parser.peek(), None | Some(MathNode::Paren(_))).then_some(Symbol::Name(name))
}

/// The name that a row consists of. `None` if it is anything else.
pub fn plain_name(row: &MathRow) -> Option<Name> {
    let nodes = &row.0;
    let mut parser = Parser { nodes, at: 0 };
    let name = parser.plain_name().ok()??;
    parser.peek().is_none().then_some(name)
}

/// True if the region shows its value: any region but a definition without an
/// = at the end.
pub fn shows_result(row: &MathRow) -> bool {
    split_definition(row).is_none_or(|(_, value)| split_result(value).1)
}

/// Where the := of a definition is.
pub(super) fn definition_sign(nodes: &[MathNode]) -> Option<usize> {
    nodes
        .windows(2)
        .position(|pair| pair[0].is_char(':') && pair[1].is_char('='))
}

/// What comes before and after the := of a definition.
fn split_definition(row: &MathRow) -> Option<(&[MathNode], &[MathNode])> {
    let at = definition_sign(&row.0)?;
    Some((&row.0[..at], &row.0[at + 2..]))
}

/// The right side of a definition, without the = that shows its value.
pub fn definition_value(row: &MathRow) -> Option<&[MathNode]> {
    let (_, value) = split_definition(row)?;
    Some(split_result(value).0)
}

/// The nodes of the expression itself: what comes after := and before the = at the
/// end.
pub fn expression_range(row: &MathRow) -> Range<usize> {
    let start = definition_sign(&row.0).map_or(0, |sign| sign + 2);
    let (value, _) = split_result(&row.0[start..]);
    start..start + value.len()
}

/// Where the unit slot for the result is: at the end, after the = that shows the
/// result. The = of := does not count.
pub fn result_slot(row: &MathRow) -> Option<usize> {
    let [before @ .., MathNode::Char('='), MathNode::Unit(_)] = row.0.as_slice() else {
        return None;
    };
    let shows = definition_sign(&row.0).is_none_or(|sign| sign + 1 != before.len());
    shows.then_some(before.len() + 1)
}

/// The unit that the author chose for the result, as typed (UNT-03).
fn result_unit(row: &MathRow) -> Option<&MathRow> {
    match row.0.get(result_slot(row)?) {
        Some(MathNode::Unit(unit)) => Some(unit),
        _ => None,
    }
}

/// What comes before the = at the end, which may have a unit slot after it, and
/// whether there is such an =.
fn split_result(value: &[MathNode]) -> (&[MathNode], bool) {
    match value {
        [value @ .., MathNode::Char('=')]
        | [value @ .., MathNode::Char('='), MathNode::Unit(_)] => (value, true),
        _ => (value, false),
    }
}

/// An evaluation or a check.
fn parse_statement(nodes: &[MathNode]) -> Parsed<Region> {
    if nodes.is_empty() {
        return incomplete("This math is empty.");
    }
    let compare = nodes
        .iter()
        .position(|node| "<>≤≥".chars().any(|c| node.is_char(c)));
    if let Some(at) = compare {
        let or_equal = nodes.get(at + 1).is_some_and(|node| node.is_char('='));
        let comparison = match (nodes[at].char(), or_equal) {
            (Some('<'), false) => Comparison::Less,
            (Some('<'), true) | (Some('≤'), _) => Comparison::LessOrEqual,
            (Some('>'), false) => Comparison::Greater,
            _ => Comparison::GreaterOrEqual,
        };
        return Ok(Region::Check {
            left: parse_sum(&nodes[..at])?,
            comparison,
            right: parse_sum(&nodes[at + 1 + usize::from(or_equal)..])?,
        });
    }
    let (value, _) = split_result(nodes);
    match nodes.iter().position(|node| node.is_char('=')) {
        Some(at) if at == value.len() => Ok(Region::Evaluation(parse_sum(value)?)),
        Some(_) => syntax("Use := to define a name, or put = at the end to show a result."),
        None => incomplete("End with = to show the result, or use := to define a name."),
    }
}

/// The symbol in a unit slot, if a new unit can have it: letters, and digits after
/// them.
fn new_unit_symbol(unit: &MathRow) -> Option<String> {
    let is_letter = |(i, c): (usize, char)| c.is_alphabetic() || (i > 0 && c.is_ascii_digit());
    let symbol: String = unit.0.iter().map(MathNode::char).collect::<Option<_>>()?;
    let is_valid = !symbol.is_empty() && symbol.chars().enumerate().all(is_letter);
    is_valid.then_some(symbol)
}

/// The left side of a unit definition, as in 1 ply := 0.005 in. `None` if it is
/// something else.
fn parse_unit_target(nodes: &[MathNode]) -> Parsed<Option<String>> {
    let [number @ .., MathNode::Unit(unit)] = nodes else {
        return Ok(None);
    };
    if !matches!(number, [one] if one.is_char('1')) {
        return syntax("To define a unit, write 1 before it, as in 1 ply := 0.005 in.");
    }
    if unit.0.is_empty() {
        return incomplete("The unit is empty.");
    }
    match new_unit_symbol(unit) {
        Some(symbol) if registry::find(&symbol).is_some() => syntax(format!(
            "{symbol} is a built-in unit, which cannot be changed. Choose another name."
        )),
        Some(symbol) => Ok(Some(symbol)),
        None => syntax("The name of a unit can only have letters, and digits after them."),
    }
}

/// The left side of a definition: a name, perhaps with parameters.
fn parse_target(nodes: &[MathNode]) -> Parsed<(Name, Vec<Name>)> {
    let mut parser = Parser { nodes, at: 0 };
    let Some(name) = parser.plain_name()? else {
        return syntax("Before := there must be a name.");
    };
    let mut params = Vec::new();
    if let Some(MathNode::Paren(row)) = parser.peek() {
        parser.at += 1;
        for part in row.0.split(|node| node.is_char(',')) {
            let mut part = Parser { nodes: part, at: 0 };
            match part.plain_name()? {
                Some(param) if part.peek().is_none() && !params.contains(&param) => {
                    params.push(param);
                }
                _ => return syntax("Between the parentheses there must be different names."),
            }
        }
    }
    if name == ROOT && !params.is_empty() {
        return syntax("root is the function that finds roots. Choose another name.");
    }
    if parser.peek().is_some() {
        return syntax("Before := there must be only a name, or a name with parameters.");
    }
    Ok((name, params))
}

fn parse_sum(nodes: &[MathNode]) -> Parsed<Expr> {
    if nodes.is_empty() {
        return incomplete("Something is missing here.");
    }
    let mut parser = Parser { nodes, at: 0 };
    let first = parser.product()?;
    let mut terms = vec![Term {
        subtract: false,
        expr: first,
    }];
    while let Some(node) = parser.peek() {
        let subtract = match node.char() {
            Some('+') => false,
            Some('-') => true,
            _ => return parser.unexpected(),
        };
        parser.at += 1;
        let expr = parser.product()?;
        terms.push(Term { subtract, expr });
    }
    Ok(match terms.pop() {
        Some(only) if terms.is_empty() => only.expr,
        last => {
            terms.extend(last);
            Expr::Sum(terms)
        }
    })
}

fn boxed_sum(row: &MathRow) -> Parsed<Box<Expr>> {
    parse_sum(&row.0).map(Box::new)
}

/// Reads one row, left to right.
struct Parser<'a> {
    nodes: &'a [MathNode],
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a MathNode> {
        self.nodes.get(self.at)
    }

    fn peek_char(&self) -> Option<char> {
        self.peek().and_then(MathNode::char)
    }

    fn unexpected<T>(&self) -> Parsed<T> {
        match self.peek() {
            Some(MathNode::Char(',')) => {
                syntax("A comma can only separate the arguments of a function.")
            }
            Some(MathNode::Char('!')) => syntax("Factorials are not supported."),
            Some(MathNode::Char(c)) if !is_word_char(*c) => {
                syntax(format!("There is a {c} where it does not belong."))
            }
            Some(MathNode::Unit(_)) => syntax("A unit can only follow a number or parentheses."),
            Some(MathNode::Script { .. }) => {
                syntax("Put parentheses around what this power or subscript applies to.")
            }
            Some(
                MathNode::Char(_)
                | MathNode::Frac { .. }
                | MathNode::Root { .. }
                | MathNode::Paren(_)
                | MathNode::Big { .. },
            ) => syntax("Type * to multiply."),
            None => incomplete("Something is missing at the end."),
        }
    }

    fn product(&mut self) -> Parsed<Expr> {
        let mut factors = vec![self.factor()?];
        while let Some('*' | '·' | '×') = self.peek_char() {
            self.at += 1;
            factors.push(self.factor()?);
        }
        Ok(match factors.pop() {
            Some(only) if factors.is_empty() => only,
            last => {
                factors.extend(last);
                Expr::Product(factors)
            }
        })
    }

    /// One factor with its signs, power and unit.
    fn factor(&mut self) -> Parsed<Expr> {
        let mut negative = false;
        while let Some(sign @ ('+' | '-')) = self.peek_char() {
            negative ^= sign == '-';
            self.at += 1;
        }
        // Only a number written directly after the sign takes it. -(20 °C) stays a
        // negated temperature, the same as -T.
        let is_number = self.peek_char().is_some();
        let expr = self.unsigned_factor()?;
        Ok(match (negative, is_number) {
            (false, _) => expr,
            (true, true) => negate(expr),
            (true, false) => Expr::Negate(Box::new(expr)),
        })
    }

    fn unsigned_factor(&mut self) -> Parsed<Expr> {
        let Some(node) = self.peek() else {
            return self.unexpected();
        };
        let expr = match node {
            MathNode::Char(c) if c.is_ascii_digit() || *c == '.' => {
                let number = self.number()?;
                let number = self.power(number)?;
                self.unit(number)?
            }
            MathNode::Char(_) => {
                let Some((name, sup)) = self.name()? else {
                    return self.unexpected();
                };
                if let Some(sup) = sup {
                    Expr::Power {
                        base: Box::new(Expr::Name(name)),
                        exponent: boxed_sum(sup)?,
                    }
                } else if let Some(MathNode::Paren(args)) = self.peek() {
                    self.at += 1;
                    if name == ROOT {
                        let root = parse_root(args)?;
                        return self.end_of_factor(root);
                    }
                    let args = parse_args(args)?;
                    let function = name;
                    self.power(Expr::Call { function, args })?
                } else {
                    self.power(Expr::Name(name))?
                }
            }
            MathNode::Paren(row) => {
                self.at += 1;
                let inner = parse_sum(&row.0)?;
                let inner = self.power(inner)?;
                self.unit(inner)?
            }
            MathNode::Frac { num, den } => {
                self.at += 1;
                let quotient = Expr::Quotient(boxed_sum(num)?, boxed_sum(den)?);
                self.unit(quotient)?
            }
            MathNode::Root { index, body } => {
                self.at += 1;
                let index = index.as_ref().map(boxed_sum).transpose()?;
                let body = boxed_sum(body)?;
                self.power(Expr::Root { index, body })?
            }
            MathNode::Big {
                op,
                var,
                from,
                to,
                body,
            } => {
                self.at += 1;
                let var =
                    parse_variable(&var.0, "A sum or integral needs the name of its variable.")?;
                Expr::Big {
                    op: *op,
                    var,
                    from: boxed_sum(from)?,
                    to: boxed_sum(to)?,
                    body: boxed_sum(body)?,
                }
            }
            MathNode::Script { .. } | MathNode::Unit(_) => return self.unexpected(),
        };
        self.end_of_factor(expr)
    }

    fn end_of_factor(&self, expr: Expr) -> Parsed<Expr> {
        // What may follow a factor is an operator, or the end of the row.
        let ends = self.peek().is_none();
        if ends || matches!(self.peek_char(), Some('+' | '-' | '*' | '·' | '×')) {
            Ok(expr)
        } else {
            self.unexpected()
        }
    }

    /// The power after `base`, if there is one.
    fn power(&mut self, base: Expr) -> Parsed<Expr> {
        let Some(MathNode::Script {
            sup: Some(sup),
            sub: None,
        }) = self.peek()
        else {
            return Ok(base);
        };
        self.at += 1;
        Ok(Expr::Power {
            base: Box::new(base),
            exponent: boxed_sum(sup)?,
        })
    }

    /// The unit after `value`, if there is one.
    fn unit(&mut self, value: Expr) -> Parsed<Expr> {
        let Some(MathNode::Unit(row)) = self.peek() else {
            return Ok(value);
        };
        self.at += 1;
        if let Some(MathNode::Script { .. }) = self.peek() {
            return syntax(
                "Put the power inside the unit, as in in², or put parentheses around the number \
                 and its unit.",
            );
        }
        Ok(Expr::WithUnit {
            value: Box::new(value),
            unit: parse_unit(row)?,
        })
    }

    fn digits(&mut self, text: &mut String) {
        while let Some(c) = self.peek_char().filter(char::is_ascii_digit) {
            text.push(c);
            self.at += 1;
        }
    }

    /// A number such as 12, 3.4 or 1.5e-3.
    fn number(&mut self) -> Parsed<Expr> {
        let mut text = String::new();
        self.digits(&mut text);
        if self.peek_char() == Some('.') {
            text.push('.');
            self.at += 1;
            self.digits(&mut text);
        }
        if text == "." {
            return syntax("There is a decimal point without a number.");
        }
        let exact = exact_decimal(&text);
        let char_at = |at: usize| self.nodes.get(at).and_then(MathNode::char);
        let mut has_exponent = false;
        if let Some('e' | 'E') = self.peek_char() {
            let sign = char_at(self.at + 1).filter(|c| "+-".contains(*c));
            let first_digit = self.at + 1 + usize::from(sign.is_some());
            if char_at(first_digit).is_some_and(|c| c.is_ascii_digit()) {
                has_exponent = true;
                text.push('e');
                text.extend(sign);
                self.at = first_digit;
                self.digits(&mut text);
            }
        }
        if self.peek().is_some_and(|node| node.word_char().is_some()) {
            return syntax(format!(
                "After {text}, type * to multiply, or a space to enter a unit."
            ));
        }
        // Rust reads any number of this form, giving the nearest f64.
        let before_exponent = text.split('e').next().unwrap_or(&text);
        let is_zero = before_exponent.chars().all(|c| "0.".contains(c));
        match text.parse::<f64>() {
            Ok(value) if value == 0.0 && !is_zero => {
                syntax(format!("The number {text} is too small."))
            }
            Ok(value) if value.is_finite() => Ok(Expr::Number {
                value,
                exact: exact.filter(|_| !has_exponent),
            }),
            _ => syntax(format!("The number {text} is too large.")),
        }
    }

    /// A name with no power, or `None` if there is no name here.
    fn plain_name(&mut self) -> Parsed<Option<Name>> {
        match self.name()? {
            Some((_, Some(_))) => syntax("A name cannot have a power here."),
            Some((name, None)) => Ok(Some(name)),
            None => Ok(None),
        }
    }

    /// A name with its subscript, or `None` if there is no name here. A power
    /// that shares a structure with the subscript, as in x_1^2, comes with it.
    fn name(&mut self) -> Parsed<Option<(Name, Option<&'a MathRow>)>> {
        let mut name = String::new();
        while let Some(c) = self.peek().and_then(MathNode::word_char) {
            if c == '°' || c == '.' || (name.is_empty() && !c.is_alphabetic()) {
                return if name.is_empty() {
                    Ok(None)
                } else {
                    syntax(format!("The character {c} cannot be part of a name."))
                };
            }
            name.push(c);
            self.at += 1;
        }
        if name.is_empty() {
            return Ok(None);
        }
        let mut power = None;
        if let Some(MathNode::Script {
            sup,
            sub: Some(sub),
        }) = self.peek()
        {
            if sub.0.is_empty() {
                return incomplete("The subscript is empty.");
            }
            name.push('_');
            for node in &sub.0 {
                match node.char() {
                    Some(c) if c.is_alphabetic() || c.is_ascii_digit() || c == ',' => name.push(c),
                    _ => return syntax("A subscript can only have letters, digits and commas."),
                }
            }
            power = sup.as_ref();
            self.at += 1;
        }
        Ok(Some((name, power)))
    }
}

/// The name of the function that finds roots. It is no ordinary function, because
/// its second argument is the name of a variable and not a value.
const ROOT: &str = "root";

/// The arguments of `root(f, x, a, b)`.
fn parse_root(row: &MathRow) -> Parsed<Expr> {
    let args: Vec<_> = row.0.split(|node| node.is_char(',')).collect();
    let [body, var, from, to] = args.as_slice() else {
        return syntax(
            "root needs four parts, as in root(x^2-2, x, 0, 5): what must be zero, its variable, \
             and the two ends of the interval to search.",
        );
    };
    Ok(Expr::Solve {
        body: Box::new(parse_sum(body)?),
        var: parse_variable(
            var,
            "The second part of root must be the name of a variable.",
        )?,
        from: Box::new(parse_sum(from)?),
        to: Box::new(parse_sum(to)?),
    })
}

fn parse_variable(nodes: &[MathNode], problem: &str) -> Parsed<Name> {
    let mut parser = Parser { nodes, at: 0 };
    match parser.plain_name()? {
        Some(name) if parser.peek().is_none() => Ok(name),
        _ => syntax(problem),
    }
}

fn parse_args(row: &MathRow) -> Parsed<Vec<Expr>> {
    row.0
        .split(|node| node.is_char(','))
        .map(parse_sum)
        .collect()
}

/// Changes the sign. For a written number the sign joins the number, so that
/// -5 °C is five degrees below zero, and not minus the temperature 5 °C.
fn negate(expr: Expr) -> Expr {
    match expr {
        Expr::Number { value, exact } => Expr::Number {
            value: -value,
            // The numerator is never i32::MIN (units::rational::exponent).
            exact: exact.map(|exact| Ratio::new_raw(-exact.numer(), *exact.denom())),
        },
        Expr::WithUnit { value, unit } if matches!(*value, Expr::Number { .. }) => Expr::WithUnit {
            value: Box::new(negate(*value)),
            unit,
        },
        other => Expr::Negate(Box::new(other)),
    }
}

/// A plain decimal such as 2 or 0.25 as a fraction, if it fits.
fn exact_decimal(text: &str) -> Option<Exponent> {
    let (whole, decimals) = text.split_once('.').unwrap_or((text, ""));
    let numer = format!("{whole}{decimals}").parse().ok()?;
    let denom = 10i64.checked_pow(u32::try_from(decimals.len()).ok()?)?;
    rational::exponent(numer, denom).ok()
}

/// Parses the contents of a unit slot, such as `kg/m^3`.
pub fn parse_unit(row: &MathRow) -> Parsed<WrittenUnit> {
    row.check_limits()?;
    if row.0.is_empty() {
        return incomplete("The unit is empty.");
    }
    let mut terms = Vec::new();
    add_unit_terms(&row.0, Exponent::from_integer(1), &mut terms)?;
    WrittenUnit::new(terms)
}

/// Adds the units in `nodes`, each raised to `power`.
fn add_unit_terms(nodes: &[MathNode], power: Exponent, terms: &mut Vec<WrittenTerm>) -> Parsed<()> {
    let times = |node: &MathNode| "*·×".chars().any(|c| node.is_char(c));
    for factor in nodes.split(times) {
        let (body, power) = match factor {
            [
                body @ ..,
                MathNode::Script {
                    sup: Some(sup),
                    sub: None,
                },
            ] => match parse_sum(&sup.0)?.exact_fraction() {
                Some(exponent) => (body, rational::mul(power, exponent?)?),
                None => return syntax("The power of a unit must be a number."),
            },
            body => (body, power),
        };
        match body {
            [] => return incomplete("Part of the unit is missing."),
            // As in 1/s.
            [MathNode::Char('1')] => {}
            [MathNode::Paren(row)] => add_unit_terms(&row.0, power, terms)?,
            [MathNode::Frac { num, den }] => {
                if body.len() != factor.len() {
                    return syntax("Put parentheses around what this power applies to.");
                }
                add_unit_terms(&num.0, power, terms)?;
                let inverse = rational::mul(power, Exponent::from_integer(-1))?;
                add_unit_terms(&den.0, inverse, terms)?;
            }
            _ => {
                let Some(symbol) = body.iter().map(MathNode::char).collect::<Option<String>>()
                else {
                    return syntax("A unit can only have unit names, *, / and powers.");
                };
                terms.push(WrittenTerm { symbol, power });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::tree::MAX_DEPTH;

    fn parse(text: &str) -> ParsedRegion {
        parse_region(&text.parse().unwrap())
    }

    /// The expression in `text`, written with every grouping shown.
    fn shape(text: &str) -> String {
        match parse(&format!("{text}=")).region {
            Ok(Region::Evaluation(expr)) => show(&expr),
            other => panic!("{text}: {other:?}"),
        }
    }

    fn show(expr: &Expr) -> String {
        let list = |items: &[Expr]| items.iter().map(show).collect::<Vec<_>>().join(" ");
        match expr {
            Expr::Number { value, .. } => value.to_string(),
            Expr::WithUnit { value, unit } => {
                format!("{}{{{}}}", show(value), unit.known().unwrap())
            }
            Expr::Name(name) => name.clone(),
            Expr::Call { function, args } => format!("{function}({})", list(args)),
            Expr::Negate(inner) => format!("(neg {})", show(inner)),
            Expr::Sum(terms) => {
                let terms = terms.iter().map(|term| {
                    let sign = if term.subtract { "-" } else { "+" };
                    format!("{sign}{}", show(&term.expr))
                });
                format!("(sum {})", terms.collect::<Vec<_>>().join(" "))
            }
            Expr::Product(factors) => format!("(mul {})", list(factors)),
            Expr::Quotient(num, den) => format!("(div {} {})", show(num), show(den)),
            Expr::Power { base, exponent } => format!("(pow {} {})", show(base), show(exponent)),
            Expr::Root { index, body } => {
                let index = index.as_ref().map_or("2".into(), |index| show(index));
                format!("(root {index} {})", show(body))
            }
            Expr::Big {
                op,
                var,
                from,
                to,
                body,
            } => {
                let parts = [from, to, body].map(|part| show(part)).join(" ");
                format!("({} {var} {parts})", op.symbol())
            }
            Expr::Solve {
                body,
                var,
                from,
                to,
            } => {
                let parts = [from, to, body].map(|part| show(part)).join(" ");
                format!("(root of {var} {parts})")
            }
        }
    }

    fn name(text: &str) -> Symbol {
        Symbol::Name(text.to_owned())
    }

    fn message(text: &str) -> String {
        parse(text).region.unwrap_err().message
    }

    #[test]
    fn mth_01_operators_bind_as_written() {
        for (text, expected) in [
            ("a+b*c-d", "(sum +a +(mul b c) -d)"),
            ("-x^2", "(neg (pow x 2))"),
            ("a--b", "(sum +a -(neg b))"),
            ("2*-3", "(mul 2 -3)"),
            ("a/b*c", "(mul (div a b) c)"),
            ("(a+b)*c", "(mul (sum +a +b) c)"),
            ("x_1^2", "(pow x_1 2)"),
            ("σ_max", "σ_max"),
            ("√(x)^2", "(pow (root 2 x) 2)"),
            ("√[3](x)", "(root 3 x)"),
            ("min(a,b+1)", "min(a (sum +b +1))"),
            ("sin(x)^2", "(pow sin(x) 2)"),
            ("∑(i;1;n;i)", "(∑ i 1 n i)"),
            ("∫(x;0;L;x)", "(∫ x 0 L x)"),
            (
                "2*root(x^2-2,x,0,5)",
                "(mul 2 (root of x 0 5 (sum +(pow x 2) -2)))",
            ),
        ] {
            assert_eq!(shape(text), expected, "{text}");
        }
    }

    #[test]
    fn mth_01_numbers_are_read_exactly() {
        for (text, expected) in [
            ("12", "12"),
            (".5", "0.5"),
            ("5.", "5"),
            ("1.5e-3", "0.0015"),
            ("2E+2", "200"),
            ("0.1", "0.1"),
        ] {
            assert_eq!(shape(text), expected);
        }
        assert!(message("1e999=").contains("too large"));
        assert!(message("0.1e-400=").contains("too small"));
        assert_eq!(shape("0.0e-400"), "0");
        assert!(message(".=").contains("decimal point"));
        assert!(message("1.2.3=").contains("type *"));
    }

    #[test]
    fn unt_01_units_follow_numbers_and_parentheses() {
        for (text, expected) in [
            ("12{kN}", "12{kN}"),
            ("5{W/(m^2*K)}", "5{W/(m^2*K)}"),
            ("3{1/s}", "3{1/s}"),
            ("3{(N*m)^(1/2)}", "3{N^(1/2)*m^(1/2)}"),
            ("10^3{m}", "(pow 10 3){m}"),
            ("(a+b){m}", "(sum +a +b){m}"),
            ("1/2{in}", "(div 1 2){in}"),
            ("-5{°C}", "-5{°C}"),
            ("-(5{°C})", "(neg 5{°C})"),
            ("a-5{°C}", "(sum +a -5{°C})"),
            ("(2{in})^2", "(pow 2{in} 2)"),
        ] {
            assert_eq!(shape(text), expected, "{text}");
        }
    }

    #[test]
    fn unt_05_unit_mistakes_are_explained() {
        for (text, part) in [
            ("2{}=", "empty"),
            ("2{m*}=", "missing"),
            ("2{W/°C}=", "Use K or Δ°C"),
            ("2{m^n}=", "must be a number"),
            ("2{√(m)}=", "only have unit names"),
            ("2{(m)/s^2}=", "parentheses"),
            ("2{Qm^99}=", "too large"),
            ("x{m}=", "only follow a number"),
            ("2{m}^2=", "inside the unit"),
        ] {
            assert!(message(text).contains(part), "{text}: {}", message(text));
        }
    }

    #[test]
    fn unt_09_a_unit_is_defined_as_one_of_it() {
        let region = parse("1{ply}:=0.005{in}");
        assert_eq!(region.defines, Some(Symbol::Unit("ply".into())));
        assert!(matches!(region.region, Ok(Region::UnitDefinition { .. })));
        // Known even when the rest is missing.
        assert!(parse("1{ply}:=").defines.is_some());
        for text in ["2{ply}:=1{in}", "x{ply}:=1{in}", "{ply}:=1{in}"] {
            assert!(message(text).contains("write 1 before it"), "{text}");
            // Still known, so that an older unit is not used below (MTH-12).
            assert_eq!(parse(text).defines, Some(Symbol::Unit("ply".into())));
        }
        for (text, part) in [
            ("1{}:=1{in}", "empty"),
            ("1{mm}:=1{in}", "mm is a built-in unit"),
            ("1{ply*m}:=1{in}", "only have letters"),
            ("1{2x}:=1{in}", "only have letters"),
        ] {
            assert!(message(text).contains(part), "{text}: {}", message(text));
            assert_eq!(parse(text).defines, None, "{text}");
        }
    }

    #[test]
    fn mth_12_syntax_mistakes_are_explained() {
        for (text, part) in [
            ("", "empty"),
            ("a", "End with ="),
            ("a=b", "Use :="),
            ("2x=", "After 2, type *"),
            ("2(a+b)=", "Type *"),
            ("a/b^2=", "parentheses around"),
            ("x!=", "Factorials"),
            ("a,b=", "comma"),
            ("a+=", "missing"),
            ("a+*b=", "does not belong"),
            ("()/2=", "missing"),
            ("a.b=", "part of a name"),
            ("x_()=", "subscript is empty"),
            ("x_(a+b)=", "letters, digits"),
            ("°=", "Type *"),
            ("sin()=", "missing"),
            ("2_1=", "parentheses around"),
            ("^2=", "parentheses around"),
            ("∑(1;1;2;i)=", "name of its variable"),
            ("a<b<c", "does not belong"),
            ("root(x,x,0)=", "four parts"),
            ("root(x,2,0,1)=", "name of a variable"),
            ("root(x,x,0,1)y=", "Type *"),
            ("root(x):=x", "Choose another name"),
            ("a:b=", "does not belong"),
        ] {
            assert!(message(text).contains(part), "{text}: {}", message(text));
        }
    }

    #[test]
    fn mth_02_regions_are_told_apart() {
        let region = parse("A:=2*b");
        assert_eq!(region.defines, Some(name("A")));
        assert!(matches!(region.region, Ok(Region::Definition { .. })));
        let Ok(Region::Definition { params, .. }) = parse("f(x,y_1):=x").region else {
            panic!("not a definition");
        };
        assert_eq!(params, ["x", "y_1"]);
        for (text, expected) in [
            ("a<b", Comparison::Less),
            ("a<=b", Comparison::LessOrEqual),
            ("a≤b", Comparison::LessOrEqual),
            ("a>b", Comparison::Greater),
            ("a>=b", Comparison::GreaterOrEqual),
            ("a≥b", Comparison::GreaterOrEqual),
        ] {
            let Ok(Region::Check { comparison, .. }) = parse(text).region else {
                panic!("{text} is not a check");
            };
            assert_eq!(comparison, expected);
        }
    }

    #[test]
    fn mth_03_a_definition_can_end_with_an_equals_sign() {
        assert_eq!(parse("A:=2*b=").region, parse("A:=2*b").region);
        assert_eq!(parse("A:=2*b=").defines, Some(name("A")));
        for (text, shows) in [
            ("A:=2", false),
            ("A:=", false),
            ("A:=2=", true),
            ("2=", true),
        ] {
            assert_eq!(shows_result(&text.parse().unwrap()), shows, "{text}");
        }
        for (text, part) in [
            ("A:==", "missing"),
            ("A:=2==", "does not belong"),
            ("A:=b=2", "does not belong"),
            ("f(x):=x=", "no single value"),
        ] {
            assert!(message(text).contains(part), "{text}: {}", message(text));
        }
    }

    #[test]
    fn unt_03_the_unit_of_the_result_is_not_part_of_the_expression() {
        // Any unit will do here, so that one that is half typed does not take
        // the value away from the regions below.
        for unit in ["{kN}", "{}", "{zz}"] {
            for text in ["2*b=", "A:=2*b="] {
                let row: MathRow = format!("{text}{unit}").parse().unwrap();
                assert_eq!(parse_region(&row).region, parse(text).region);
                assert_eq!(format!("{{{}}}", result_unit(&row).unwrap()), unit);
            }
        }
        for text in ["2{m}", "2=", "A:=2{m}", "A:={m}", "2={m}+1"] {
            assert_eq!(result_slot(&text.parse().unwrap()), None, "{text}");
        }
        assert!(message("A:={m}").contains("only follow a number"));
        assert!(message("2={m}+1").contains("Use :="));
    }

    #[test]
    fn mth_12_a_broken_definition_still_names_what_it_defines() {
        let region = parse("A:=2+");
        assert_eq!(region.defines, Some(name("A")));
        assert_eq!(region.region.unwrap_err().code, ErrorCode::Incomplete);
        for text in ["2:=3", ":=3", "a+b:=3", "x^2:=3", "x_1^2:=3"] {
            let region = parse(text);
            assert_eq!(region.defines, None, "{text}");
            assert_eq!(region.region.unwrap_err().code, ErrorCode::Syntax, "{text}");
        }
        for text in ["f(x,x):=1", "f(2):=1"] {
            let region = parse(text);
            assert_eq!(region.defines, Some(name("f")), "{text}");
            assert_eq!(region.region.unwrap_err().code, ErrorCode::Syntax, "{text}");
        }
    }

    #[test]
    fn unt_02_exponents_are_exact_fractions() {
        let exact = |text: &str| {
            let Ok(Region::Evaluation(expr)) = parse(&format!("{text}=")).region else {
                panic!("{text} does not parse");
            };
            expr.exact_fraction()
                .map(|result| result.map(|r| r.to_string()))
        };
        for (text, expected) in [
            ("2", "2"),
            ("-0.5", "-1/2"),
            ("1/3", "1/3"),
            ("-1/3", "-1/3"),
        ] {
            assert_eq!(exact(text), Some(Ok(expected.to_owned())), "{text}");
        }
        for text in ["n", "2e1", "1+1", "99999999999", "0.12345678901234567890"] {
            assert_eq!(exact(text), None, "{text}");
        }
        assert!(exact("1/0").unwrap().is_err());
        assert!(exact("(1/0)/2").unwrap().is_err());
        assert!(exact("-(1/0)").unwrap().is_err());
    }

    #[test]
    fn sec_05_deepest_allowed_tree_parses() {
        let text = format!("{}1{}=", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
        assert!(parse(&text).region.is_ok());
        let deeper = MathRow(vec![MathNode::Paren(
            text.trim_end_matches('=').parse().unwrap(),
        )]);
        let region = parse_region(&deeper).region;
        assert_eq!(region.unwrap_err().code, ErrorCode::TooComplex);
        assert_eq!(parse_unit(&deeper).unwrap_err().code, ErrorCode::TooComplex);
    }
}
