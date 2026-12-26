//! Calculates every math region of a document, once each, top to bottom
//! (MTH-04).

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::eval::{Evaluator, Lookup};
use super::quantity::Quantity;
use crate::doc::BlockId;
use crate::error::{ErrorCode, MathError};
use crate::math::{MathRow, Name, ParsedRegion, Region, parse_region};

/// One math region of the document.
#[derive(Debug, Clone, Copy)]
pub struct MathBlock<'a> {
    pub id: BlockId,
    pub row: &'a MathRow,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RegionResult {
    /// The value of a definition or an evaluation.
    Value(Quantity),
    /// Whether a check passes.
    Check(bool),
    Error(MathError),
    /// This region uses `name`, which has no value because of an error in the
    /// block `by`. That block holds the error itself, however long the chain of
    /// definitions between the two (MTH-12).
    Blocked {
        by: BlockId,
        name: Name,
    },
}

/// What a name means at some place in the document.
#[derive(Debug, Clone, PartialEq)]
enum Binding {
    Value(Quantity),
    /// Its definition failed, because of an error in this block.
    Failed(BlockId),
}

/// The names defined so far. A later definition replaces an earlier one, also
/// when it fails, so that an old value is never used by mistake (MTH-05).
type Scope = HashMap<Name, Binding>;

/// The result of each block, in the same order.
pub fn calculate(blocks: &[MathBlock]) -> Vec<RegionResult> {
    let parsed: Vec<_> = blocks.iter().map(|block| parse(block.row)).collect();
    // Where each name is defined last, to tell "defined below" from "unknown".
    let mut last_defined = HashMap::new();
    for (i, region) in parsed.iter().enumerate() {
        if let Some(name) = &region.defines {
            last_defined.insert(name.as_str(), i);
        }
    }
    let mut scope = Scope::new();
    let mut results = Vec::new();
    for (i, (block, parsed)) in blocks.iter().zip(&parsed).enumerate() {
        let mut lookup = |name: &str| match scope.get(name) {
            Some(binding) => Read::Bound(binding.clone()),
            None if last_defined.get(name).is_some_and(|last| *last > i) => Read::DefinedBelow,
            None => Read::Unknown,
        };
        let result = evaluate(parsed, &mut lookup);
        if let Some(name) = &parsed.defines {
            let binding = match &result {
                RegionResult::Value(value) => Binding::Value(*value),
                RegionResult::Blocked { by, name: _ } => Binding::Failed(*by),
                RegionResult::Check(_) | RegionResult::Error(_) => Binding::Failed(block.id),
            };
            scope.insert(name.clone(), binding);
        }
        results.push(result);
    }
    results
}

/// What a region finds when it looks up a name.
#[derive(Debug, Clone, PartialEq)]
enum Read {
    Bound(Binding),
    DefinedBelow,
    Unknown,
}

/// Runs `f`, turning a panic into an error, so that a bug in one region cannot
/// close the app (REL-02). It cannot catch a stack overflow; the depth limits
/// prevent those.
fn contain<T>(f: impl FnOnce() -> T) -> Result<T, MathError> {
    // `f` only fills values that are dropped after a panic, so none is seen half
    // changed.
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| {
        let message = "Radium Math failed on this expression. This is a fault in the app.";
        MathError::new(ErrorCode::Internal, message)
    })
}

fn parse(row: &MathRow) -> ParsedRegion {
    contain(|| parse_region(row)).unwrap_or_else(|error| ParsedRegion {
        defines: None,
        region: Err(error),
    })
}

fn evaluate(parsed: &ParsedRegion, read: &mut dyn FnMut(&str) -> Read) -> RegionResult {
    let region = match &parsed.region {
        Ok(region) => region,
        Err(error) => return RegionResult::Error(error.clone()),
    };
    let mut blocked = None;
    let mut lookup = |name: &str| match read(name) {
        Read::Bound(Binding::Value(value)) => Ok(Lookup::Value(value)),
        Read::Bound(Binding::Failed(by)) => {
            let name = name.to_owned();
            let message = format!("{name} has no value, because of an error above.");
            blocked = Some(RegionResult::Blocked { by, name });
            Err(MathError::new(ErrorCode::Blocked, message))
        }
        Read::DefinedBelow => Ok(Lookup::DefinedBelow),
        Read::Unknown => Ok(Lookup::Unknown),
    };
    let result = contain(|| {
        let mut evaluator = Evaluator {
            lookup: &mut lookup,
        };
        match region {
            Region::Definition { params, .. } if !params.is_empty() => {
                let message = "Defining a function is not supported yet.";
                Err(MathError::new(ErrorCode::NotSupported, message))
            }
            Region::Definition { expr, .. } | Region::Evaluation(expr) => {
                evaluator.value(expr).map(RegionResult::Value)
            }
            Region::Check {
                left,
                comparison,
                right,
            } => evaluator
                .check(left, *comparison, right)
                .map(RegionResult::Check),
        }
    });
    match (blocked, result) {
        (Some(blocked), _) => blocked,
        (None, Ok(Ok(result))) => result,
        (None, Ok(Err(error)) | Err(error)) => RegionResult::Error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calculates a document with one region per line. Block IDs count from 0.
    fn run(lines: &[&str]) -> Vec<RegionResult> {
        let rows: Vec<MathRow> = lines.iter().map(|line| line.parse().unwrap()).collect();
        let blocks: Vec<_> = (0..)
            .zip(&rows)
            .map(|(id, row)| MathBlock {
                id: BlockId(id),
                row,
            })
            .collect();
        calculate(&blocks)
    }

    fn number(value: f64) -> RegionResult {
        RegionResult::Value(Quantity::number(value).unwrap())
    }

    fn blocked(by: u64, name: &str) -> RegionResult {
        RegionResult::Blocked {
            by: BlockId(by),
            name: name.to_owned(),
        }
    }

    #[track_caller]
    fn assert_error(result: &RegionResult, code: ErrorCode, part: &str) {
        match result {
            RegionResult::Error(error) => {
                assert_eq!(error.code, code);
                assert!(error.message.contains(part), "{error}");
            }
            other => panic!("not an error: {other:?}"),
        }
    }

    #[test]
    fn mth_02_a_definition_holds_for_every_region_below() {
        assert_eq!(
            run(&["a:=2", "b:=a+1", "a*b=", "b≥a"]),
            [
                number(2.0),
                number(3.0),
                number(6.0),
                RegionResult::Check(true)
            ]
        );
    }

    #[test]
    fn mth_04_a_name_defined_only_below_is_an_error() {
        let results = run(&["a=", "a:=2", "a=", "c="]);
        assert_error(&results[0], ErrorCode::UnknownName, "only further down");
        assert_eq!(results[2], number(2.0));
        assert_error(&results[3], ErrorCode::UnknownName, "c is not defined");
        // A definition does not see itself.
        let own = run(&["a:=a+1"]);
        assert_error(&own[0], ErrorCode::UnknownName, "a is not defined");
    }

    #[test]
    fn mth_05_a_redefinition_holds_from_there_down() {
        let results = run(&["a:=2", "a=", "a:=a+1", "a=", "e:=1", "e="]);
        assert_eq!(results[1], number(2.0));
        assert_eq!(results[3], number(3.0));
        assert_eq!(results[5], number(1.0));
    }

    #[test]
    fn mth_12_regions_that_use_a_failed_name_are_blocked() {
        let results = run(&["a:=1/0", "b:=a+1", "b=", "3=", "a:=4", "a=", "b="]);
        assert_error(&results[0], ErrorCode::Undefined, "divides by zero");
        assert_eq!(results[1], blocked(0, "a"));
        // The chain leads back to the block with the error.
        assert_eq!(results[2], blocked(0, "b"));
        assert_eq!(results[3], number(3.0));
        assert_eq!(results[5], number(4.0));
        assert_eq!(results[6], blocked(0, "b"));
    }

    #[test]
    fn mth_12_a_broken_redefinition_never_leaves_the_old_value() {
        for broken in ["a:=", "a:=2*", "a:=2x", "a:=zz", "a(x):=x"] {
            let results = run(&["a:=2", broken, "a="]);
            assert!(matches!(results[1], RegionResult::Error(_)), "{broken}");
            assert_eq!(results[2], blocked(1, "a"), "{broken}");
        }
    }

    #[test]
    fn rel_02_a_panic_becomes_an_error() {
        assert_eq!(contain(|| 1), Ok(1));
        let error = contain(|| panic!("expected by this test")).unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        // The same through a whole region.
        let parsed = parse(&"a=".parse().unwrap());
        let result = evaluate(&parsed, &mut |_| panic!("expected by this test"));
        assert_error(&result, ErrorCode::Internal, "fault in the app");
    }
}
