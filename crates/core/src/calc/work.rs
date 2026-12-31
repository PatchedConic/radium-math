//! Show-work: the expression of a region with every name replaced by its value
//! (MTH-10).
//!
//! A value that the author typed is shown exactly as typed. A calculated one is
//! shown the way its own definition shows it, in the same unit and number format.
//! π and e stay as they are, and so do functions and the variables of sums,
//! integrals and roots.

use std::collections::HashMap;

use super::eval::constant;
use super::show::{Outcome, Shown, outcome, show};
use super::walk::{Calculation, MathBlock, RegionResult};
use crate::doc::{MathStyle, Settings};
use crate::math::parse::{definition_value, expression_range};
use crate::math::tree::MAX_NODES;
use crate::math::{
    Expr, MathNode, MathRow, Name, ParsedRegion, Part, Region, Symbol, defined_symbol,
    parse_region, plain_name,
};
use crate::numfmt::NumberFormat;
use crate::units::written::WrittenUnit;

/// Standard gravity is a built-in constant, but few readers know its value.
const GRAVITY: (&str, &str) = ("g_0", "9.80665{m/(s^2)}");

/// A calculated document. `styles` and the results belong to `blocks`, one for each.
pub struct Calculated<'a> {
    pub blocks: &'a [MathBlock<'a>],
    pub styles: &'a [MathStyle],
    pub calculation: &'a Calculation,
    pub settings: Settings,
}

impl Calculated<'_> {
    fn numbers(&self, index: usize) -> NumberFormat {
        let own = self.styles.get(index).and_then(|style| style.numbers);
        own.unwrap_or(self.settings.numbers)
    }

    /// The value of the definition at `index`, as it appears where it is used: after
    /// the first `above` regions.
    fn written(&self, index: usize, above: usize) -> Option<MathRow> {
        let row = self.blocks.get(index)?.row;
        let parsed = parse_region(row);
        // A unit of the document can have another size by then, and 8 ply would be
        // wrong. The value then appears in another unit.
        let between = self.blocks.get(index + 1..above).unwrap_or_default();
        let is_redefined = |unit: &WrittenUnit| {
            unit.names().any(|name| {
                let symbol = Some(Symbol::Unit(name.to_owned()));
                between
                    .iter()
                    .any(|block| defined_symbol(block.row) == symbol)
            })
        };
        if let Some((typed, unit)) = typed_value(row, &parsed)
            && !unit.is_some_and(is_redefined)
        {
            return Some(typed);
        }
        let RegionResult::Value(value) = self.calculation.results.get(index)? else {
            return None;
        };
        // A unit that does not fit is reported at the definition.
        let unit = self.calculation.units.get(index)?.as_ref();
        let unit = unit.and_then(|unit| unit.as_ref().ok());
        let chosen = parsed.unit.as_ref().and_then(|unit| unit.as_ref().ok());
        let unit = unit.filter(|_| !chosen.is_some_and(is_redefined));
        let show = |unit| show(value, unit, self.settings.units, self.numbers(index));
        let shown = show(unit).or_else(|_| show(None)).ok()?;
        shown_as_math(&shown)
    }

    /// What to show with every region.
    pub fn outcomes(&self) -> Vec<Outcome> {
        let indexes = 0..self.blocks.len();
        indexes.map(|index| self.outcome(index)).collect()
    }

    fn outcome(&self, index: usize) -> Outcome {
        let row = self.blocks[index].row;
        let result = &self.calculation.results[index];
        let unit = self.calculation.units[index].as_ref();
        let format = self.numbers(index);
        let mut shown = outcome(row, result, unit, self.settings.units, format);
        if self.styles.get(index).is_some_and(|style| style.show_work) {
            let sources = &self.calculation.sources[index];
            let find = |name: &str| match sources.iter().find(|(source, _)| source == name) {
                Some((_, at)) => self.written(*at, index),
                None if name == GRAVITY.0 => GRAVITY.1.parse().ok(),
                None => None,
            };
            match &mut shown {
                Outcome::Value(Shown { work, .. }) | Outcome::Check { work, .. } => {
                    *work = substituted(row, &find);
                }
                Outcome::Nothing
                | Outcome::Live(_)
                | Outcome::Incomplete(_)
                | Outcome::Error(_)
                | Outcome::Pending => {}
            }
        }
        shown
    }

    /// The value of a built-in constant, for text.
    fn constant(&self, name: &str) -> Option<MathRow> {
        if name == GRAVITY.0 {
            return GRAVITY.1.parse().ok();
        }
        let settings = self.settings;
        let shown = show(&constant(name)?, None, settings.units, settings.numbers);
        shown_as_math(&shown.ok()?)
    }

    /// The value that `name` has after the first `above` regions, for showing it in
    /// text (TXT-04). It appears as at its own definition.
    pub fn live_value(&self, name: &MathRow, above: usize) -> Result<MathRow, String> {
        let symbol = plain_name(name).map(Symbol::Name);
        let defines = |block: &MathBlock| defined_symbol(block.row) == symbol;
        let (before, after) = self.blocks.split_at(above);
        let Some(index) = before.iter().rposition(defines) else {
            if let Some(value) = plain_name(name).and_then(|name| self.constant(&name)) {
                return Ok(value);
            }
            return Err(if after.iter().any(defines) {
                format!("{name} is defined only further down.")
            } else {
                format!("{name} is not defined.")
            });
        };
        match &self.calculation.results[index] {
            RegionResult::Function(_) => Err(format!("{name} is a function and has no value.")),
            RegionResult::Value(_) => self
                .written(index, above)
                .ok_or_else(|| format!("The value of {name} cannot be shown.")),
            RegionResult::Check(_) | RegionResult::Error(_) | RegionResult::Blocked { .. } => {
                Err(format!("The definition of {name} has an error."))
            }
        }
    }
}

/// The right side of a definition that is a single number, and its unit if it has
/// one.
fn typed_value<'a>(
    row: &MathRow,
    parsed: &'a ParsedRegion,
) -> Option<(MathRow, Option<&'a WrittenUnit>)> {
    let Ok(Region::Definition { expr, .. }) = &parsed.region else {
        return None;
    };
    let unit = match expr {
        Expr::Number { .. } => None,
        Expr::WithUnit { value, unit } if matches!(**value, Expr::Number { .. }) => Some(unit),
        _ => return None,
    };
    Some((MathRow(definition_value(row)?.to_vec()), unit))
}

fn shown_as_math(shown: &Shown) -> Option<MathRow> {
    let characters = |text: &str| text.chars().map(MathNode::Char).collect::<Vec<_>>();
    let mut nodes = characters(&shown.number.digits);
    if let Some(exponent) = shown.number.exponent {
        nodes.extend(characters("×10"));
        nodes.push(MathNode::Script {
            sup: Some(MathRow(characters(&exponent.to_string()))),
            sub: None,
        });
    }
    if !shown.unit.0.is_empty() {
        nodes.push(MathNode::Unit(shown.unit.to_string().parse().ok()?));
    }
    Some(MathRow(nodes))
}

/// The expression of `row` with values in place of names. `None` if there is no
/// name to replace, or if the result would be too large.
fn substituted(row: &MathRow, find: &dyn Fn(&str) -> Option<MathRow>) -> Option<MathRow> {
    let mut work = Substitution {
        find,
        found: HashMap::new(),
        bound: Vec::new(),
        count: 0,
        size: 0,
    };
    let result = MathRow(work.nodes(&row.0[expression_range(row)]));
    let is_whole = work.size <= MAX_NODES;
    (work.count > 0 && is_whole && result.check_limits().is_ok()).then_some(result)
}

struct Substitution<'a> {
    find: &'a dyn Fn(&str) -> Option<MathRow>,
    /// What `find` gave, because a long expression can use a name many times.
    found: HashMap<Name, Option<MathRow>>,
    /// The variables of the sums, integrals and roots around this place.
    bound: Vec<Name>,
    count: usize,
    /// The nodes of all values so far. Beyond the limit the work is not shown, so no
    /// more are added: many long values would need gigabytes (SEC-05).
    size: usize,
}

impl Substitution<'_> {
    fn nodes(&mut self, nodes: &[MathNode]) -> Vec<MathNode> {
        let mut result = Vec::new();
        let mut at = 0;
        while let Some(node) = nodes.get(at) {
            if node.word_char().is_none() {
                result.push(self.inside(node));
                at += 1;
                continue;
            }
            let length = |rest: &[MathNode]| {
                let letters = rest.iter().take_while(|node| node.word_char().is_some());
                letters.count()
            };
            let end = at + length(&nodes[at..]);
            let word = &nodes[at..end];
            let mut name: String = word.iter().filter_map(MathNode::char).collect();
            at = end;
            // A subscript belongs to the name, but a power that shares its
            // structure does not.
            let mut power = None;
            let mut script = None;
            if let Some(node @ MathNode::Script { sup, sub }) = nodes.get(at) {
                if let Some(sub) = sub {
                    let letters = sub.0.iter().filter_map(MathNode::char);
                    name = format!("{name}_{}", letters.collect::<String>());
                    script = Some(node);
                    at += 1;
                }
                power = sup.as_ref();
            }
            if let Some(MathNode::Paren(args)) = nodes.get(at) {
                // The name of a function.
                result.extend(word.iter().cloned());
                result.extend(script.map(|node| self.inside(node)));
                let is_root = name == "root";
                let variable = args.0.split(|node| node.is_char(',')).nth(1);
                let depth = self.bound.len();
                if let Some(variable) = variable.filter(|_| is_root) {
                    let letters = MathRow(variable.to_vec()).to_string();
                    self.bound.push(letters);
                }
                result.push(MathNode::Paren(MathRow(self.nodes(&args.0))));
                self.bound.truncate(depth);
                at += 1;
                continue;
            }
            let value = if self.bound.contains(&name) || self.size > MAX_NODES {
                None
            } else {
                let find = self.find;
                let found = self.found.entry(name).or_insert_with_key(|name| find(name));
                found.clone()
            };
            let Some(value) = value else {
                result.extend(word.iter().cloned());
                result.extend(script.map(|node| self.inside(node)));
                continue;
            };
            self.count += 1;
            // A value too large to count is beyond the limit too.
            self.size += value.count_nodes().unwrap_or(MAX_NODES + 1);
            let is_alone = word.len() + usize::from(script.is_some()) == nodes.len();
            let is_plain = value
                .0
                .iter()
                .all(|node| matches!(node, MathNode::Unit(_)) || node.word_char().is_some());
            let is_single = value.0.iter().all(|node| node.word_char().is_some());
            // Without parentheses, 5 mm² could mean (5 mm)² too.
            if (power.is_some() && !(is_single && is_plain)) || !(is_plain || is_alone) {
                result.push(MathNode::Paren(value));
            } else {
                result.extend(value.0);
            }
            if let (Some(_), Some(power)) = (script, power) {
                let sup = Some(MathRow(self.nodes(&power.0)));
                result.push(MathNode::Script { sup, sub: None });
            }
        }
        result
    }

    /// The same structure, with the values in its parts.
    fn inside(&mut self, node: &MathNode) -> MathNode {
        let mut result = node.clone();
        for (part, row) in node.parts() {
            // These hold names or units, and no expression.
            if let Part::Unit | Part::Sub | Part::Var = part {
                continue;
            }
            let variable = match node {
                MathNode::Big { var, .. } if part == Part::Body => Some(var.to_string()),
                _ => None,
            };
            let depth = self.bound.len();
            self.bound.extend(variable);
            let new = self.nodes(&row.0);
            self.bound.truncate(depth);
            if let Some(row) = result.part_mut(part) {
                row.0 = new;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Calculator, Control};
    use crate::doc::BlockId;
    use crate::numfmt::{Digits, Notation};
    use std::time::Duration;

    /// Calculates the lines and passes them to `test`.
    fn with_lines<T>(
        lines: &[&str],
        styles: &[MathStyle],
        test: impl FnOnce(&Calculated) -> T,
    ) -> T {
        let rows: Vec<MathRow> = lines.iter().map(|line| line.parse().unwrap()).collect();
        let block = |(id, row)| MathBlock {
            id: BlockId(id),
            row,
        };
        let blocks: Vec<_> = (0..).zip(&rows).map(block).collect();
        let control = Control {
            time: &|| Duration::ZERO,
            limit: Duration::from_secs(1),
            cancelled: &|| false,
        };
        let calculation = Calculator::default().calculate(&blocks, control).unwrap();
        test(&Calculated {
            blocks: &blocks,
            styles,
            calculation: &calculation,
            settings: Settings::default(),
        })
    }

    /// The substituted values and the result of the last line.
    fn work_with(lines: &[&str], style: MathStyle) -> (Option<String>, String) {
        let mut styles = vec![MathStyle::default(); lines.len()];
        styles[0] = style;
        if let Some(last) = styles.last_mut() {
            last.show_work = true;
        }
        let shown = with_lines(lines, &styles, |calculated| calculated.outcomes());
        let text = |work: &Option<MathRow>| work.as_ref().map(MathRow::to_string);
        match shown.last() {
            Some(Outcome::Value(shown)) => (text(&shown.work), shown.to_string()),
            Some(Outcome::Check { pass, work }) => (text(work), pass.to_string()),
            other => (None, format!("{other:?}")),
        }
    }

    fn work(lines: &[&str]) -> Option<String> {
        work_with(lines, MathStyle::default()).0
    }

    #[test]
    fn mth_10_names_are_replaced_by_their_values() {
        for (lines, expected) in [
            // Typed values stay as typed, whatever the number format.
            (
                &["F:=12345{lbf}", "A:=2.50{in^2}", "σ:=F/A={ksi}"][..],
                "(12345{lbf})/(2.50{in^2})",
            ),
            // Calculated ones appear as at their definition.
            (&["a:=2{m}", "b:=a*3={mm}", "a+b="], "2{m}+6000{mm}"),
            (&["a:=2", "b:=a/3", "b*2="], "0.6667*2"),
            // The nearest definition above counts.
            (&["a:=2", "a:=3", "a+1="], "3+1"),
            // Parentheses, where the meaning would change without them.
            (&["a:=2{m}", "a^2="], "(2{m})^2"),
            (&["a_1:=2{m}", "a_1^2="], "(2{m})^2"),
            (&["a:=3", "a^2="], "3^2"),
            (&["a:=-3", "2*a="], "2*(-3)"),
            // These only group: they are not on screen.
            (&["a:=-3", "a/2="], "(-3)/2"),
            (&["a:=2{MPa}", "b:=a*1", "b*2="], "(2.000×10^6{Pa})*2"),
            // Inside structures.
            (&["n:=2", "x:=3", "√(x)+x^n="], "√(3)+3^2"),
            // Functions, constants and variables of a sum stay.
            (&["x:=1", "sin(x)+π="], "sin(1)+π"),
            (&["i:=9", "k:=2", "∑(i;1;k;i*k)+i="], "∑(i;1;2;i*2)+9"),
            (&["x:=9", "c:=4", "root(x-c,x,0,x)="], "root(x-4,x,0,x)"),
            (&["m:=2{kg}", "m*g_0="], "2{kg}*9.80665{m/(s^2)}"),
            (&["a:=1", "a<2"], "1<2"),
        ] {
            assert_eq!(work(lines).as_deref(), Some(expected), "{lines:?}");
        }
    }

    #[test]
    fn sec_05_work_that_would_be_too_large_is_not_shown() {
        let long = format!("a:=1.{}", "0".repeat(100));
        let sum = |count: usize| format!("a{}=", "+a".repeat(count - 1));
        // 102 characters for each value, and the + signs between them.
        let shown = work(&[&long, &sum(97)]).unwrap();
        assert_eq!(shown.len(), 97 * 102 + 96);
        assert_eq!(work(&[&long, &sum(98)]), None);

        // No more values are added once it is too large.
        let value: MathRow = "1".repeat(9000).parse().unwrap();
        let find = |_: &str| Some(value.clone());
        let mut work = Substitution {
            find: &find,
            found: HashMap::new(),
            bound: Vec::new(),
            count: 0,
            size: 0,
        };
        let row: MathRow = format!("a{}", "+a".repeat(4000)).parse().unwrap();
        assert!(work.nodes(&row.0).len() < 30_000);
        assert_eq!(work.count, 2);
    }

    /// 8 ply from before the change is not 8 ply after it.
    #[test]
    fn mth_10_a_value_in_a_redefined_unit_appears_in_another() {
        for (lines, expected) in [
            (
                &["1{ply}:=1{mm}", "t:=8{ply}", "1{ply}:=2{mm}", "t*2="][..],
                "0.008000{m}*2",
            ),
            (&["1{ply}:=1{mm}", "t:=8{ply}", "t*2="], "8{ply}*2"),
            // The unit chosen for the result still fits, or changes too.
            (
                &["1{ply}:=1{mm}", "t:=8{ply}={mm}", "1{ply}:=2{mm}", "t*2="],
                "8.000{mm}*2",
            ),
            (
                &["1{ply}:=1{m}", "t:=2{m}*3={ply}", "1{ply}:=2{m}", "t={ply}"],
                "6.000{m}",
            ),
        ] {
            assert_eq!(work(lines).as_deref(), Some(expected), "{lines:?}");
        }
        let lines = ["1{ply}:=1{m}", "t:=8{ply}", "1{ply}:=2{m}"];
        with_lines(&lines, &[], |calculated| {
            let live = |above| calculated.live_value(&"t".parse().unwrap(), above);
            assert_eq!(live(2).unwrap().to_string(), "8{ply}");
            assert_eq!(live(3).unwrap().to_string(), "8.000{m}");
        });
    }

    #[test]
    fn mth_10_nothing_is_shown_without_a_name_to_replace() {
        for lines in [&["2+3="][..], &["2*π="], &["a:=2", "b:=5="], &["b="]] {
            assert_eq!(work(lines), None, "{lines:?}");
        }
    }

    #[test]
    fn mth_10_a_value_keeps_the_number_format_of_its_definition() {
        let numbers = Some(NumberFormat {
            digits: Digits::Decimals(1),
            notation: Notation::Fixed,
        });
        let style = MathStyle {
            numbers,
            ..MathStyle::default()
        };
        let (work, result) = work_with(&["a:=2/3", "a*3="], style);
        assert_eq!(work.as_deref(), Some("0.7*3"));
        // Rounding is only on screen (ACC-01).
        assert_eq!(result, "2.000");
    }

    #[test]
    fn txt_04_a_live_value_is_the_nearest_one_above() {
        let lines = [
            "a:=2.50{m}",
            "b:=a*2={mm}",
            "a:=1/0",
            "f(x):=x",
            "a:=3",
            "c:=1",
        ];
        with_lines(&lines, &[], |calculated| {
            for (name, above, expected) in [
                ("a", 0, "a is defined only further down."),
                ("a", 1, "2.50{m}"),
                ("b", 2, "5000{mm}"),
                ("a", 3, "The definition of a has an error."),
                ("f", 4, "f is a function and has no value."),
                ("a", 6, "3"),
                ("zz", 6, "zz is not defined."),
                // Built-in constants need no definition.
                ("π", 0, "3.142"),
                ("g_0", 0, "9.80665{m/(s^2)}"),
            ] {
                let value = calculated.live_value(&name.parse().unwrap(), above);
                let shown = value.map_or_else(|error| error, |row| row.to_string());
                assert_eq!(shown, expected);
            }
        });
    }
}
