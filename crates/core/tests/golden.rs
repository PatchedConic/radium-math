//! Calculates every document in `tests/golden` and compares the results with
//! stored ones (ACC-02, MNT-07). The README there explains the format.

#![allow(
    clippy::disallowed_methods,
    reason = "a test may read its own data files; radium-core itself may not"
)]

use std::path::Path;
use std::time::Duration;

use radium_core::calc::{Calculator, Control, MathBlock, Quantity, RegionResult};
use radium_core::doc::BlockId;
use radium_core::math::{Expr, MathRow, Region, parse_region};
use radium_core::units::UnitExpr;

const TOLERANCE: f64 = 1e-12;

/// Calculates one document. Returns a line for everything that is wrong.
fn failures(text: &str) -> Vec<String> {
    let mut failures = Vec::new();
    if !text.starts_with("# Source: ") {
        failures.push("the first line must be # Source: ...".to_owned());
    }
    let lines: Vec<_> = (1..)
        .zip(text.lines())
        .filter(|(_, line)| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|(number, line)| match line.split_once("=>") {
            Some((math, expected)) => (number, math.trim(), Some(expected.trim())),
            None => (number, line.trim(), None),
        })
        .collect();
    let mut rows = Vec::new();
    for (number, math, _) in &lines {
        rows.push(math.parse::<MathRow>().unwrap_or_else(|error| {
            failures.push(format!("line {number}: {error}"));
            MathRow::default()
        }));
    }
    let blocks: Vec<_> = (0..)
        .zip(&rows)
        .map(|(id, row)| MathBlock {
            id: BlockId(id),
            row,
        })
        .collect();
    let control = Control {
        time: &|| Duration::ZERO,
        limit: Duration::from_secs(1),
        cancelled: &|| false,
    };
    let calculation = Calculator::default().calculate(&blocks, control);
    let results = calculation.expect("nothing cancels this").results;
    for (((number, math, expected), row), result) in lines.iter().zip(&rows).zip(&results) {
        let is_definition = parse_region(row).defines.is_some();
        if let Err(problem) = compare(result, *expected, is_definition) {
            failures.push(format!("line {number}: {math}: {problem}"));
        }
    }
    failures
}

fn compare(
    result: &RegionResult,
    expected: Option<&str>,
    is_definition: bool,
) -> Result<(), String> {
    match (result, expected) {
        (RegionResult::Error(error), _) => Err(error.to_string()),
        (RegionResult::Blocked { name, .. }, _) => Err(format!("{name} has no value")),
        (RegionResult::Value(_), None) if is_definition => Ok(()),
        (RegionResult::Function(_), None) => Ok(()),
        (RegionResult::Function(_), Some(_)) => Err("a function has no result".to_owned()),
        (_, None) => Err("there is no expected result".to_owned()),
        (RegionResult::Check(true), Some("pass")) | (RegionResult::Check(false), Some("fail")) => {
            Ok(())
        }
        (RegionResult::Check(pass), Some(expected)) => {
            Err(format!("expected {expected}, but the check gives {pass}"))
        }
        (RegionResult::Value(value), Some(expected)) => compare_value(value, expected),
    }
}

fn compare_value(value: &Quantity, expected: &str) -> Result<(), String> {
    let (number, unit) = read_expected(expected).ok_or(format!("cannot read {expected}"))?;
    let value = value.in_unit(&unit).map_err(|error| error.to_string())?;
    if (value - number).abs() <= TOLERANCE * number.abs() {
        Ok(())
    } else {
        Err(format!("expected {expected}, but the result is {value}"))
    }
}

/// Reads a number with or without a unit.
fn read_expected(text: &str) -> Option<(f64, UnitExpr)> {
    let row = format!("{text}=").parse().ok()?;
    let Region::Evaluation(expr) = parse_region(&row).region.ok()? else {
        return None;
    };
    let (number, unit) = match expr {
        Expr::WithUnit { value, unit } => (*value, unit.known()?.clone()),
        number => (number, UnitExpr::default()),
    };
    match number {
        Expr::Number { value, .. } => Some((value, unit)),
        _ => None,
    }
}

#[test]
fn acc_02_golden_documents_match_their_expected_results() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let mut problems = Vec::new();
    let mut count = 0;
    for entry in std::fs::read_dir(&folder).expect("tests/golden exists") {
        let path = entry.expect("the folder can be read").path();
        if path
            .extension()
            .is_some_and(|extension| extension == "golden")
        {
            count += 1;
            let text = std::fs::read_to_string(&path).expect("the file can be read");
            for failure in failures(&text) {
                problems.push(format!("{}: {failure}", path.display()));
            }
        }
    }
    assert!(count > 0, "no golden documents found");
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// The runner itself must notice every kind of mistake.
#[test]
fn mnt_07_the_runner_reports_wrong_results() {
    let source = "# Source: test\n";
    for good in [
        "1+1= => 2",
        "a:=2",
        "1{m}= => 1000{mm}",
        "1<2 => pass",
        "1-1= => 0",
    ] {
        assert_eq!(failures(&format!("{source}{good}")), [""; 0], "{good}");
    }
    for bad in [
        "1+1= => 2.00000000001",
        "1+1=",
        "1<2",
        "1<2 => fail",
        "1{m}= => 1{s}",
        "1{m}= => 1",
        "1-1= => 1e-20",
        "a= => 1",
        "a:=1/0",
        "1= => x",
        "1= => 1<2",
        "2 3= => 6",
    ] {
        assert!(!failures(&format!("{source}{bad}")).is_empty(), "{bad}");
    }
    assert_eq!(failures("a:=1").len(), 1);
}
