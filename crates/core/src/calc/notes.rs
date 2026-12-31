//! What a document says about its math as a whole: the list of checks (MTH-14)
//! and the names that are defined again (MTH-05).

use std::collections::HashSet;

use super::eval::constant;
use super::show::Outcome;
use crate::math::{MathNode, MathRow, Symbol, defined_symbol};

/// True for a comparison, also while it is unfinished or wrong. A check with a
/// mistake in it then stays in the list, and is not taken for a passed one.
pub fn is_check(row: &MathRow) -> bool {
    let compares = |node: &MathNode| node.char().is_some_and(|c| "<>≤≥".contains(c));
    defined_symbol(row).is_none() && row.0.iter().any(compares)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Pass,
    Fail,
    /// It has a mistake, or needs a value that has one.
    Error,
    /// The calculation is not finished.
    Pending,
}

impl CheckState {
    /// The state of a check from what is shown with it.
    pub fn of(outcome: &Outcome) -> CheckState {
        match outcome {
            Outcome::Check { pass: true, .. } => CheckState::Pass,
            Outcome::Check { pass: false, .. } => CheckState::Fail,
            Outcome::Pending => CheckState::Pending,
            // The first three do not belong to a check.
            Outcome::Nothing
            | Outcome::Live(_)
            | Outcome::Value(_)
            | Outcome::Incomplete(_)
            | Outcome::Error(_) => CheckState::Error,
        }
    }
}

/// What the reader of a report must know about (EXP-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Problems {
    /// Math that has a mistake or is unfinished, and live values that do not exist.
    pub errors: usize,
    pub failed_checks: usize,
    /// References to something that has no number. They are not outcomes, so `of` does not
    /// count them.
    pub broken_references: usize,
    /// Blocks that are left out of the export (STY-05). `of` does not count these either.
    pub excluded: usize,
}

impl Problems {
    pub fn of<'a>(outcomes: impl IntoIterator<Item = &'a Outcome>) -> Problems {
        let mut problems = Problems::default();
        for outcome in outcomes {
            match outcome {
                Outcome::Error(_) | Outcome::Incomplete(_) | Outcome::Pending => {
                    problems.errors += 1;
                }
                Outcome::Live(values) => {
                    problems.errors += values.iter().filter(|(_, value)| value.is_err()).count();
                }
                Outcome::Check { pass: false, .. } => problems.failed_checks += 1,
                Outcome::Check { pass: true, .. } | Outcome::Nothing | Outcome::Value(_) => {}
            }
        }
        problems
    }
}

/// Whether each block, from the top, defines a name or unit that already has a
/// meaning above it. Built-in constants count too. A text block has no row.
pub fn redefined<'a>(rows: impl IntoIterator<Item = Option<&'a MathRow>>) -> Vec<bool> {
    let mut seen = HashSet::new();
    let is_again = |row: Option<&MathRow>| {
        let Some(symbol) = row.and_then(defined_symbol) else {
            return false;
        };
        let is_constant = matches!(&symbol, Symbol::Name(name) if constant(name).is_some());
        !seen.insert(symbol) || is_constant
    };
    rows.into_iter().map(is_again).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> MathRow {
        text.parse().unwrap()
    }

    #[test]
    fn mth_14_unfinished_checks_are_checks_too() {
        for text in ["a<b", "a≥2*b", "MS>", "a<b<c", "a+>2"] {
            assert!(is_check(&row(text)), "{text}");
        }
        for text in ["", "a=", "x:=a", "x:=a<b", "a+b", "f(a<b)="] {
            assert!(!is_check(&row(text)), "{text}");
        }
    }

    #[test]
    fn mth_14_only_a_passed_check_counts_as_passed() {
        let check = |pass| Outcome::Check { pass, work: None };
        for (outcome, state) in [
            (check(true), CheckState::Pass),
            (check(false), CheckState::Fail),
            (Outcome::Error("no".into()), CheckState::Error),
            (Outcome::Incomplete("no".into()), CheckState::Error),
            (Outcome::Nothing, CheckState::Error),
            (Outcome::Pending, CheckState::Pending),
        ] {
            assert_eq!(CheckState::of(&outcome), state);
        }
    }

    #[test]
    fn exp_01_every_problem_is_counted() {
        let check = |pass| Outcome::Check { pass, work: None };
        let outcomes = [
            check(true),
            check(false),
            Outcome::Nothing,
            Outcome::Error("no".into()),
            Outcome::Incomplete("no".into()),
            Outcome::Live(vec![
                (row("a"), Ok(row("1"))),
                (row("b"), Err("no".into())),
                (row("c"), Err("no".into())),
            ]),
        ];
        let expected = Problems {
            errors: 4,
            failed_checks: 1,
            broken_references: 0,
            excluded: 0,
        };
        assert_eq!(Problems::of(&outcomes), expected);
        assert_eq!(Problems::of(&outcomes[..1]), Problems::default());
    }

    #[test]
    fn mth_05_a_name_defined_again_is_found() {
        let lines = [
            "a:=1",
            "a=",
            "b:=2",
            "a:=b",
            "f(a):=a",
            "f:=3",
            "a:=",
            "1{ply}:=2{mm}",
            "ply:=3",
            "1{ply}:=3{mm}",
            "g_0:=9.81{m/(s^2)}",
        ];
        let rows: Vec<_> = lines.iter().map(|line| row(line)).collect();
        let marked: Vec<_> = redefined(rows.iter().map(Some))
            .into_iter()
            .zip(lines)
            .filter_map(|(again, line)| again.then_some(line))
            .collect();
        let expected = ["a:=b", "f:=3", "a:=", "1{ply}:=3{mm}", "g_0:=9.81{m/(s^2)}"];
        assert_eq!(marked, expected);
    }
}
