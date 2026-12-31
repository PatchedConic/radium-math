//! Calculates every math region of a document, once each, top to bottom
//! (MTH-04), skipping those that cannot have changed (MTH-07).

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use super::eval::{Evaluator, Lookup, written_unit};
use super::function::Function;
use super::quantity::Quantity;
use crate::doc::BlockId;
use crate::error::{ErrorCode, MathError};
use crate::math::{MathRow, Name, ParsedRegion, Region, Symbol, defined_symbol, parse_region};
use crate::units::UnitExpr;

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
    /// The definition of a function.
    Function(Arc<Function>),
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
    Function(Arc<Function>),
    /// Its definition failed, because of an error in this block.
    Failed(BlockId),
}

/// The names and units defined so far. A later definition replaces an earlier one, also
/// when it fails, so that an old value is never used by mistake (MTH-05).
type Scope = HashMap<Symbol, Binding>;

/// How long one region may take (SEC-04).
pub const REGION_TIME_LIMIT: Duration = Duration::from_secs(5);

/// How a calculation is stopped. The caller supplies the clock, so core needs
/// none and tests need not wait.
#[derive(Clone, Copy)]
pub struct Control<'a> {
    /// The time since any fixed moment.
    pub time: &'a dyn Fn() -> Duration,
    /// For each region.
    pub limit: Duration,
    /// True once the results are no longer wanted, because of a newer edit.
    pub cancelled: &'a dyn Fn() -> bool,
}

/// The calculation stopped early, because `Control::cancelled` became true.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

#[derive(Debug, Clone, PartialEq)]
pub struct Calculation {
    /// The result of each block, in the same order.
    pub results: Vec<RegionResult>,
    /// The unit that the author chose for each result, if any (UNT-03). A mistake
    /// in it leaves the result itself alone.
    pub units: Vec<Option<Result<UnitExpr, MathError>>>,
    /// For each block, the names it uses that have a value, and the position of the
    /// block that defines each.
    pub sources: Vec<Vec<(Name, usize)>>,
    /// The blocks that had to be evaluated again.
    pub evaluated: Vec<BlockId>,
}

/// Calculates documents, and remembers each region's result to use again while
/// nothing it depends on has changed (MTH-07).
#[derive(Debug, Default)]
pub struct Calculator {
    memory: HashMap<BlockId, Entry>,
}

/// What is remembered of one region. An evaluation depends only on the region's
/// own input and on what it found for each name, so if these are the same, so is
/// the result.
#[derive(Debug)]
struct Entry {
    row: MathRow,
    parsed: ParsedRegion,
    reads: Vec<(Symbol, Read)>,
    /// `None` if not evaluated yet, or stopped by the time limit.
    result: Option<RegionResult>,
}

impl Calculator {
    /// Calculates all blocks. If cancelled, the regions that were finished are
    /// still remembered.
    pub fn calculate(
        &mut self,
        blocks: &[MathBlock],
        control: Control,
    ) -> Result<Calculation, Cancelled> {
        let mut old = std::mem::take(&mut self.memory);
        let mut entries: Vec<Entry> = blocks
            .iter()
            .map(|block| match old.remove(&block.id) {
                Some(entry) if entry.row == *block.row => entry,
                _ => Entry {
                    row: block.row.clone(),
                    parsed: parse(block.row),
                    reads: Vec::new(),
                    result: None,
                },
            })
            .collect();
        let calculation = walk(blocks, &mut entries, control);
        let ids = blocks.iter().map(|block| block.id);
        self.memory = ids.zip(entries).collect();
        calculation
    }
}

fn walk(
    blocks: &[MathBlock],
    entries: &mut [Entry],
    control: Control,
) -> Result<Calculation, Cancelled> {
    // Where each name is defined last, to tell "defined below" from "unknown".
    let mut last_defined: HashMap<Symbol, usize> = HashMap::new();
    for (i, entry) in entries.iter().enumerate() {
        if let Some(name) = &entry.parsed.defines {
            last_defined.insert(name.clone(), i);
        }
    }
    let mut scope = Scope::new();
    let mut results = Vec::new();
    let mut units = Vec::new();
    let mut sources = Vec::new();
    let mut defined_at: HashMap<Symbol, usize> = HashMap::new();
    let mut evaluated = Vec::new();
    for (i, (block, entry)) in blocks.iter().zip(entries).enumerate() {
        if (control.cancelled)() {
            return Err(Cancelled);
        }
        let look_up = |name: &Symbol| match scope.get(name) {
            Some(binding) => Read::Bound(binding.clone()),
            None if last_defined.get(name).is_some_and(|last| *last > i) => Read::DefinedBelow,
            None => Read::Unknown,
        };
        let unchanged = entry.reads.iter().all(|(name, was)| look_up(name) == *was);
        let result = match &entry.result {
            Some(result) if unchanged => result.clone(),
            _ => {
                let mut reads: Vec<(Symbol, Read)> = Vec::new();
                let mut read = |name: &Symbol| {
                    // An integral asks for the same names many times.
                    if let Some((_, found)) = reads.iter().find(|(read, _)| read == name) {
                        return found.clone();
                    }
                    let found = look_up(name);
                    reads.push((name.clone(), found.clone()));
                    found
                };
                evaluated.push(block.id);
                let result = evaluate(&entry.parsed, &mut read, control)?;
                let timed_out = matches!(
                    &result,
                    RegionResult::Error(error) if error.code == ErrorCode::TimedOut
                );
                entry.reads = reads;
                // A slow moment of the computer must not leave a lasting error.
                entry.result = (!timed_out).then(|| result.clone());
                result
            }
        };
        units.push(entry.parsed.unit.as_ref().map(|unit| {
            let mut lookup = |symbol: &Symbol| to_lookup(symbol, look_up(symbol));
            let unit = unit.as_ref().map_err(Clone::clone)?;
            written_unit(unit, &mut lookup).map(Cow::into_owned)
        }));
        let source = |(symbol, found): &(Symbol, Read)| match (symbol, found) {
            (Symbol::Name(name), Read::Bound(Binding::Value(_))) => {
                Some((name.clone(), *defined_at.get(symbol)?))
            }
            _ => None,
        };
        sources.push(entry.reads.iter().filter_map(source).collect());
        if let Some(name) = &entry.parsed.defines {
            defined_at.insert(name.clone(), i);
            let binding = match &result {
                RegionResult::Value(value) => Binding::Value(*value),
                RegionResult::Function(function) => Binding::Function(Arc::clone(function)),
                RegionResult::Blocked { by, name: _ } => Binding::Failed(*by),
                RegionResult::Check(_) | RegionResult::Error(_) => Binding::Failed(block.id),
            };
            scope.insert(name.clone(), binding);
        }
        results.push(result);
    }
    Ok(Calculation {
        results,
        units,
        sources,
        evaluated,
    })
}

/// What a region finds when it looks up a name.
#[derive(Debug, Clone, PartialEq)]
enum Read {
    Bound(Binding),
    DefinedBelow,
    Unknown,
}

fn to_lookup(symbol: &Symbol, read: Read) -> Result<Lookup, MathError> {
    match read {
        Read::Bound(Binding::Value(value)) => Ok(Lookup::Value(value)),
        Read::Bound(Binding::Function(function)) => Ok(Lookup::Function(function)),
        Read::Bound(Binding::Failed(_)) => {
            let message = format!("{symbol} has no value, because of an error above.");
            Err(MathError::new(ErrorCode::Blocked, message))
        }
        Read::DefinedBelow => Ok(Lookup::DefinedBelow),
        Read::Unknown => Ok(Lookup::Unknown),
    }
}

/// Runs `f`, turning a panic into an error, so that a bug in one region cannot
/// close the app (REL-02). It cannot catch a stack overflow; the depth limits
/// prevent those.
pub(super) fn contain<T>(f: impl FnOnce() -> T) -> Result<T, MathError> {
    // `f` only fills values that are dropped after a panic, so none is seen half
    // changed.
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| {
        let message = "Radium Notebook failed on this expression. This is a fault in the app.";
        MathError::new(ErrorCode::Internal, message)
    })
}

fn parse(row: &MathRow) -> ParsedRegion {
    contain(|| parse_region(row)).unwrap_or_else(|error| ParsedRegion {
        // The name still counts, so that an older value is not used below.
        defines: contain(|| defined_symbol(row)).ok().flatten(),
        region: Err(error),
        unit: None,
    })
}

fn evaluate(
    parsed: &ParsedRegion,
    read: &mut dyn FnMut(&Symbol) -> Read,
    control: Control,
) -> Result<RegionResult, Cancelled> {
    let region = match &parsed.region {
        Ok(region) => region,
        Err(error) => return Ok(RegionResult::Error(error.clone())),
    };
    let start = (control.time)();
    let cancelled = Cell::new(false);
    let tick = || {
        if (control.cancelled)() {
            cancelled.set(true);
        }
        if cancelled.get() || (control.time)().saturating_sub(start) > control.limit {
            let limit = control.limit.as_secs_f64();
            let message = format!("This took longer than {limit} s and was stopped.");
            return Err(MathError::new(ErrorCode::TimedOut, message));
        }
        Ok(())
    };
    let mut blocked = None;
    let mut lookup = |symbol: &Symbol| {
        let found = read(symbol);
        if let Read::Bound(Binding::Failed(by)) = found {
            let name = symbol.to_string();
            blocked = Some(RegionResult::Blocked { by, name });
        }
        to_lookup(symbol, found)
    };
    let result = contain(|| {
        let mut evaluator = Evaluator {
            lookup: &mut lookup,
            tick: &tick,
            locals: Vec::new(),
            depth: 0,
            may_lose: false,
        };
        match region {
            Region::Definition { name, params, expr } if !params.is_empty() => {
                let function = Function::define(name, params, expr, evaluator.lookup);
                function.map(RegionResult::Function)
            }
            Region::Definition { expr, .. } | Region::Evaluation(expr) => {
                evaluator.value(expr).map(RegionResult::Value)
            }
            Region::UnitDefinition { symbol: _, expr } => {
                evaluator.new_unit(expr).map(RegionResult::Value)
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
    if cancelled.get() {
        return Err(Cancelled);
    }
    Ok(match (blocked, result) {
        (Some(blocked), _) => blocked,
        (None, Ok(Ok(result))) => result,
        (None, Ok(Err(error)) | Err(error)) => RegionResult::Error(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::tree::MAX_DEPTH;
    use proptest::prelude::*;

    /// A clock that stands still.
    const UNLIMITED: Control = Control {
        time: &|| Duration::ZERO,
        limit: REGION_TIME_LIMIT,
        cancelled: &|| false,
    };

    /// Calculates a new document.
    fn run(lines: &[&str]) -> Vec<RegionResult> {
        let calculation = rerun(&mut Calculator::default(), lines, UNLIMITED);
        calculation.unwrap().results
    }

    /// Calculates a document with one region per line. Block IDs count from 0.
    fn rerun(
        calculator: &mut Calculator,
        lines: &[&str],
        control: Control,
    ) -> Result<Calculation, Cancelled> {
        let rows: Vec<MathRow> = lines.iter().map(|line| line.parse().unwrap()).collect();
        let blocks: Vec<_> = (0..)
            .zip(&rows)
            .map(|(id, row)| MathBlock {
                id: BlockId(id),
                row,
            })
            .collect();
        calculator.calculate(&blocks, control)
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
        // An = at the end of a definition changes nothing below it.
        let shown = run(&["a:=2=", "a*3="]);
        assert_eq!(shown, [number(2.0), number(6.0)]);
        // Nor does the unit it is shown in, even one that does not fit (UNT-03).
        for unit in ["{mm}", "{s}", "{zz}", "{}"] {
            let shown = run(&[&format!("a:=2{{m}}={unit}"), "a/(1{m})="]);
            assert_eq!(shown[1], number(2.0), "{unit}");
        }
        let own = run(&["a:=a+1"]);
        assert_error(&own[0], ErrorCode::UnknownName, "a is not defined");
    }

    #[test]
    fn unt_09_a_defined_unit_holds_from_there_down() {
        let lines = [
            "1{ply}:=0.005{in}",
            "t:=8{ply}",
            "t/(1{in})=",
            "(5{lbf/ply})/(1{lbf/in})=",
            "ply=",
            "t={ply}",
            "1{ply}:=0.01{in}",
            "(8{ply})/(1{in})=",
        ];
        let calculator = &mut Calculator::default();
        let done = rerun(calculator, &lines, UNLIMITED).unwrap();
        let plain = |i: usize| match &done.results[i] {
            RegionResult::Value(value) => value.plain("").unwrap(),
            other => panic!("{other:?}"),
        };
        assert!((plain(2) - 0.04).abs() < 1e-15);
        assert!((plain(3) - 1000.0).abs() < 1e-9);
        // A unit is not a variable (D11).
        assert_error(&done.results[4], ErrorCode::UnknownName, "ply");
        let (Some(Ok(unit)), RegionResult::Value(t)) = (&done.units[5], &done.results[5]) else {
            panic!("{done:?}");
        };
        assert_eq!(unit.to_string(), "ply");
        assert!((t.in_unit(unit).unwrap() - 8.0).abs() < 1e-12);
        assert!((plain(7) - 0.08).abs() < 1e-15);
        // Only what uses the unit is evaluated again.
        let mut edited = lines;
        edited[6] = "1{ply}:=0.02{in}";
        let again = rerun(calculator, &edited, UNLIMITED).unwrap();
        assert_eq!(again.evaluated, ids(&[6, 7]));
    }

    #[test]
    fn unt_09_mistakes_in_a_unit_are_explained() {
        for (lines, code, part) in [
            (
                ["x=", "2{furlong}="],
                ErrorCode::UnknownUnit,
                "no unit named",
            ),
            (["x=", "2{lb}="], ErrorCode::UnknownUnit, "lbm for a mass"),
            (
                ["2{u}=", "1{u}:=0{m}"],
                ErrorCode::Undefined,
                "larger than zero",
            ),
            (
                ["x=", "1{u}:=20{°C}"],
                ErrorCode::Temperature,
                "define a unit",
            ),
            (
                ["x=", "1{u}:=2{u}"],
                ErrorCode::UnknownUnit,
                "no unit named u",
            ),
        ] {
            assert_error(&run(&lines)[1], code, part);
        }
        let below = run(&["2{u}=", "1{u}:=1{m}"]);
        assert_error(&below[0], ErrorCode::UnknownName, "only further down");
        for broken in ["1{u}:=", "2{u}:=5{m}", "x{u}:=5{m}"] {
            let failed = run(&["1{u}:=1{m}", broken, "2{u}="]);
            assert_eq!(failed[2], blocked(1, "u"), "{broken}");
        }
    }

    #[test]
    fn mth_08_functions_are_defined_and_called() {
        let results = run(&[
            "c:=10",
            "f(x,y):=x*y+c",
            "f(2,3)=",
            // Later changes of c do not reach f, and x stays its own.
            "c:=20",
            "x:=7",
            "f(1,1)+x=",
            "g(z):=f(z,z)*2",
            "g(3)=",
            // A definition replaces a built-in function.
            "sin(a):=a+1",
            "sin(1)=",
            // Units pass through, and are checked at every call.
            "A(d):=π*(d^2)/4",
            "(A(2{m}))/(π*1{m^2})=",
        ]);
        assert_eq!(results[2], number(16.0));
        assert_eq!(results[5], number(18.0));
        assert_eq!(results[7], number(38.0));
        assert_eq!(results[9], number(2.0));
        assert_eq!(results[11], number(1.0));
    }

    #[test]
    fn mth_08_mistakes_with_functions_are_explained() {
        let results = run(&[
            "f(x):=x+1{m}",
            "f=",
            "f(1,2)=",
            "f(2)=",
            "g(x):=x+k",
            "g(1)=",
            "h(x):=h(x-1)",
            "p(x):=f(x)*2",
            "p(1)=",
            "f:=2",
            "f(3)=",
            "q(1)=",
            "q(x):=x",
            "k:=1",
        ]);
        for (index, code, part) in [
            (
                1,
                ErrorCode::UnknownName,
                "f is a function. Give it values, as in f(x).",
            ),
            (2, ErrorCode::Syntax, "f takes one value: x."),
            (3, ErrorCode::Dimension, "In f: Units do not match"),
            // The mistake is in the definition, not where it is used.
            (4, ErrorCode::UnknownName, "k is defined only further down"),
            (6, ErrorCode::UnknownName, "h is not defined"),
            (8, ErrorCode::Dimension, "In p: In f: Units"),
            (10, ErrorCode::UnknownName, "To multiply, type *"),
            (11, ErrorCode::UnknownName, "q is defined only further down"),
        ] {
            assert_error(&results[index], code, part);
        }
        assert_eq!(results[5], blocked(4, "g"));
        let units = run(&["f(x):=x*2{zz}", "g(x):=x*2{u}", "1{u}:=1{m}", "f(1)="]);
        assert_error(&units[0], ErrorCode::UnknownUnit, "no unit named zz");
        assert_error(&units[1], ErrorCode::UnknownName, "only further down");
        assert_eq!(units[3], blocked(0, "f"));
    }

    #[test]
    fn mth_07_a_changed_function_recalculates_what_calls_it() {
        let mut calculator = Calculator::default();
        let mut run = |lines: &[&str]| rerun(&mut calculator, lines, UNLIMITED).unwrap();
        run(&["c:=1", "f(x):=x+c", "f(1)=", "2+2="]);
        assert_eq!(run(&["c:=1", "f(x):=x+c", "f(1)=", "2+2="]).evaluated, []);
        let edited = run(&["c:=2", "f(x):=x+c", "f(1)=", "2+2="]);
        assert_eq!(edited.evaluated, ids(&[0, 1, 2]));
        assert_eq!(edited.results[2], number(3.0));
    }

    #[test]
    fn sec_05_a_chain_of_functions_has_a_limit() {
        let mut lines = vec!["f_0(x):=x".to_owned()];
        // Each calls the one before twice. Without a time limit this would never
        // end, so only the definitions are calculated.
        lines.extend((1..70).map(|i| format!("f_{i}(x):=f_{0}(x)+f_{0}(x)", i - 1)));
        let lines: Vec<_> = lines.iter().map(String::as_str).collect();
        let results = run(&lines);
        assert!(matches!(results[63], RegionResult::Function(_)));
        assert_error(&results[64], ErrorCode::TooComplex, "64 functions");
        assert_eq!(results[69], blocked(64, "f_68"));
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
        // Reads as text, but its tree is one level too deep.
        let deep = format!("a:={}2^2{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
        for broken in [
            "a:=",
            "a:=2*",
            "a:=2x",
            "a:=zz",
            "a(x,x):=x",
            "a(2):=5",
            &deep,
        ] {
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
        let result = evaluate(&parsed, &mut |_| panic!("expected by this test"), UNLIMITED);
        assert_error(&result.unwrap(), ErrorCode::Internal, "fault in the app");
    }

    fn ids(ids: &[u64]) -> Vec<BlockId> {
        ids.iter().map(|id| BlockId(*id)).collect()
    }

    #[test]
    fn mth_07_only_dependent_regions_are_evaluated_again() {
        let mut calculator = Calculator::default();
        let mut run = |lines: &[&str]| rerun(&mut calculator, lines, UNLIMITED).unwrap();
        let first = run(&["a:=2", "b:=3", "a+1=", "b+1="]);
        assert_eq!(first.evaluated, ids(&[0, 1, 2, 3]));
        assert_eq!(run(&["a:=2", "b:=3", "a+1=", "b+1="]).evaluated, []);
        let edited = run(&["a:=5", "b:=3", "a+1=", "b+1="]);
        assert_eq!(edited.evaluated, ids(&[0, 2]));
        assert_eq!(edited.results[2], number(6.0));
        // The input changed but not its value, so nothing below is affected.
        let same = run(&["a:=4+1", "b:=3", "a+1=", "b+1="]);
        assert_eq!(same.evaluated, ids(&[0]));
        // A definition that turns up below changes the message above it.
        let unknown = run(&["a:=5", "c=", "a+1=", "b+1="]);
        assert_error(
            &unknown.results[1],
            ErrorCode::UnknownName,
            "c is not defined",
        );
        let below = run(&["a:=5", "c=", "a+1=", "c:=1"]);
        assert_error(&below.results[1], ErrorCode::UnknownName, "further down");
        assert_eq!(below.evaluated, ids(&[1, 3]));
    }

    #[test]
    fn mth_07_removed_blocks_are_forgotten() {
        let mut calculator = Calculator::default();
        rerun(&mut calculator, &["a:=2", "a="], UNLIMITED).unwrap();
        rerun(&mut calculator, &["a:=2"], UNLIMITED).unwrap();
        assert_eq!(calculator.memory.len(), 1);
    }

    proptest! {
        /// Reusing results must never change an answer (MTH-06, MTH-12).
        #[test]
        fn mth_07_edited_documents_match_a_fresh_calculation(
            versions in prop::collection::vec(
                prop::collection::vec(
                    prop::sample::select(vec![
                        "a:=1", "a:=2", "a:=b", "b:=a+1", "b:=1/0", "b:=", "c:=a*b", "a=", "c=",
                        "a<b", "a:=a+1", "1{u}:=a*1{m}", "1{u}:=2{s}", "b:=3{u}", "a={u}", "a(x):=x*b", "c:=a(2)", "c:=a(c)", "e:=a", "e=", "d:=20{°C}", "a:=d-d", "kelvin(d)=",
                    ]),
                    0..8,
                ),
                1..6,
            ),
        ) {
            let mut calculator = Calculator::default();
            for lines in versions {
                let done = rerun(&mut calculator, &lines, UNLIMITED).unwrap();
                let fresh = rerun(&mut Calculator::default(), &lines, UNLIMITED).unwrap();
                // Two definitions of a function are never equal, so compare their text.
                let text = |done: &Calculation| format!("{:?}", done.results);
                prop_assert_eq!(text(&done), text(&fresh));
                prop_assert_eq!(done.units, fresh.units);
            }
        }
    }

    #[test]
    fn sec_04_a_slow_region_times_out_and_the_rest_continues() {
        // Every look at the clock costs one second.
        let now = Cell::new(0);
        let time = || {
            now.set(now.get() + 1);
            Duration::from_secs(now.get())
        };
        let control = Control {
            time: &time,
            ..UNLIMITED
        };
        let slow = format!("a:={}", "1+".repeat(20) + "1");
        let lines = [slow.as_str(), "a=", "2="];
        let mut calculator = Calculator::default();
        let results = rerun(&mut calculator, &lines, control).unwrap().results;
        assert_error(&results[0], ErrorCode::TimedOut, "longer than 5 s");
        assert_eq!(results[1], blocked(0, "a"));
        assert_eq!(results[2], number(2.0));
        // It is tried again, also without an edit.
        let retried = rerun(&mut calculator, &lines, UNLIMITED).unwrap();
        assert_eq!(retried.evaluated, ids(&[0, 1]));
        assert_eq!(retried.results[1], number(21.0));
    }

    #[test]
    fn sec_04_endless_sums_and_integrals_time_out() {
        let now = Cell::new(0);
        let time = || {
            now.set(now.get() + 1);
            Duration::from_millis(now.get())
        };
        let control = Control {
            time: &time,
            ..UNLIMITED
        };
        let lines = [
            "∑(i;1;1e15;i)=",
            "∫(x;0;1;∫(y;0;1;∫(z;0;1;x*y*z)))=",
            "f(x):=∑(i;1;1e15;i)",
            "f(1)=",
        ];
        let results = rerun(&mut Calculator::default(), &lines, control);
        let results = results.unwrap().results;
        for index in [0, 1, 3] {
            assert_error(&results[index], ErrorCode::TimedOut, "longer than 5 s");
        }
    }

    #[test]
    fn mth_06_a_newer_edit_cancels_the_calculation() {
        let mut calculator = Calculator::default();
        let lines = ["a:=1", "b:=1+1+1+1", "a+b="];
        // Stops at every possible moment in turn, until none is left.
        let mut stops = 0;
        loop {
            let left = Cell::new(stops);
            let cancelled = || {
                left.set(left.get() - 1);
                left.get() < 0
            };
            let control = Control {
                cancelled: &cancelled,
                ..UNLIMITED
            };
            match rerun(&mut calculator, &lines, control) {
                Err(Cancelled) => stops += 1,
                Ok(done) => {
                    assert_eq!(done.results[2], number(5.0));
                    // The regions finished earlier were kept.
                    assert!(done.evaluated.len() < lines.len());
                    break;
                }
            }
        }
        assert!(stops > 3);
    }
}
