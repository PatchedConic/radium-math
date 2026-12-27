//! Saves a math tree as one line of text, and reads it back (D4).
//!
//! | On screen | Text |
//! | --- | --- |
//! | fraction | `a/b`, `(a+b)/(2*c)` |
//! | power, subscript | `x^2`, `σ_max`, `x_1^(n+1)` |
//! | unit slot | `12{kN}`, `5{W/(m^2*K)}` |
//! | roots | `√(x)`, `√[3](x)` |
//! | sum, integral | `∑(i;1;10;i^2)`, `∫(x;0{m};L;w*x)` |
//!
//! The parentheses after `/`, `^` and `_`, and those before `/`, only group:
//! they are not on screen. Parentheses that are on screen are written inside
//! them, as in `((a+b))/c`. A single name or number needs no group.
//!
//! Greek letters are saved as themselves. Reading a written tree gives the same
//! tree, except that a subscript directly followed by a separate power becomes
//! one structure, which looks the same.

use std::fmt;
use std::str::FromStr;

use super::tree::{
    BigOp, MAX_DEPTH, MAX_NODES, MathNode, MathRow, is_symbol_char, is_word_char, too_deep,
    too_long,
};
use crate::error::{ErrorCode, MathError};

impl fmt::Display for MathRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, node) in self.0.iter().enumerate() {
            // A name or number beside another one needs parentheses to end it.
            let word_before = i > 0 && self.0[i - 1].word_char().is_some();
            let word_after = self.0.get(i + 1).is_some_and(|next| {
                next.word_char().is_some() || matches!(next, MathNode::Frac { .. })
            });
            match node {
                MathNode::Char(c) => write!(f, "{c}")?,
                MathNode::Frac { num, den } => {
                    num.write_group(f, word_before)?;
                    f.write_str("/")?;
                    den.write_group(f, word_after)?;
                }
                MathNode::Root { index, body } => {
                    f.write_str("√")?;
                    if let Some(index) = index {
                        write!(f, "[{index}]")?;
                    }
                    write!(f, "({body})")?;
                }
                MathNode::Script { sup, sub } => {
                    for (sign, row) in [("_", sub), ("^", sup)] {
                        if let Some(row) = row {
                            f.write_str(sign)?;
                            row.write_group(f, word_after)?;
                        }
                    }
                }
                MathNode::Paren(row) => write!(f, "({row})")?,
                MathNode::Unit(row) => write!(f, "{{{row}}}")?,
                MathNode::Big {
                    op,
                    var,
                    from,
                    to,
                    body,
                } => write!(f, "{}({var};{from};{to};{body})", op.symbol())?,
            }
        }
        Ok(())
    }
}

impl MathRow {
    fn write_group(&self, f: &mut fmt::Formatter<'_>, beside_word: bool) -> fmt::Result {
        let is_word = !self.0.is_empty() && self.0.iter().all(|node| node.word_char().is_some());
        if is_word && !beside_word {
            write!(f, "{self}")
        } else {
            write!(f, "({self})")
        }
    }
}

/// Reads saved math text. The text may come from an untrusted file, so size and
/// nesting are limited while reading (SEC-05).
impl FromStr for MathRow {
    type Err = MathError;

    fn from_str(text: &str) -> Result<MathRow, MathError> {
        let mut reader = Reader {
            rest: text,
            nodes: 0,
            depth: 0,
        };
        let row = reader.row()?;
        match reader.peek() {
            None if reader.nodes > MAX_NODES => Err(too_long()),
            None => Ok(row),
            Some(c) => Err(syntax(format!("There is a {c} with nothing to close."))),
        }
    }
}

fn syntax(message: String) -> MathError {
    MathError::new(ErrorCode::Syntax, message)
}

struct Reader<'a> {
    rest: &'a str,
    /// Nodes of the tree so far, as `MathRow::check_limits` counts them.
    nodes: usize,
    depth: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn take(&mut self, c: char) -> bool {
        match self.rest.strip_prefix(c) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn expect(&mut self, c: char) -> Result<(), MathError> {
        if self.take(c) {
            Ok(())
        } else {
            Err(syntax(format!("A {c} is missing.")))
        }
    }

    /// Reads up to the end or an unmatched closing character.
    fn row(&mut self) -> Result<MathRow, MathError> {
        let mut row = Vec::new();
        while let Some(c) = self.peek() {
            if ")}];".contains(c) {
                break;
            }
            self.nodes += 1;
            // A parenthesis counts until a / shows that it only groups, and at
            // most MAX_DEPTH are waiting for that. The end checks the exact limit.
            if self.nodes > MAX_NODES + MAX_DEPTH {
                return Err(too_long());
            }
            self.rest = &self.rest[c.len_utf8()..];
            let node = match c {
                // Spaces separate nothing: `a b` must not turn into `ab`.
                ' ' => {
                    let after = self.peek().is_some_and(is_word_char);
                    if after && ends_with_word(&row) {
                        let message = "A space cannot separate two names or numbers.";
                        return Err(syntax(message.into()));
                    }
                    self.nodes -= 1;
                    continue;
                }
                '/' => {
                    if let Some(MathNode::Paren(_)) = row.last() {
                        self.nodes -= 1;
                    }
                    let num = take_numerator(&mut row)?;
                    let den = self.operand('/')?;
                    MathNode::Frac { num, den }
                }
                '^' => MathNode::Script {
                    sup: Some(self.operand('^')?),
                    sub: None,
                },
                '_' => {
                    let sub = Some(self.operand('_')?);
                    let sup = if self.take('^') {
                        Some(self.operand('^')?)
                    } else {
                        None
                    };
                    MathNode::Script { sup, sub }
                }
                '(' => MathNode::Paren(self.inside(')')?),
                '{' => MathNode::Unit(self.inside('}')?),
                '√' => {
                    let index = if self.take('[') {
                        Some(self.inside(']')?)
                    } else {
                        None
                    };
                    self.expect('(')?;
                    let body = self.inside(')')?;
                    MathNode::Root { index, body }
                }
                '∑' => self.big(BigOp::Sum)?,
                '∫' => self.big(BigOp::Integral)?,
                _ if is_word_char(c) || is_symbol_char(c) => MathNode::Char(c),
                _ => return Err(syntax(format!("The character {c} cannot be used in math."))),
            };
            row.push(node);
        }
        Ok(MathRow(row))
    }

    /// The rest of a structure whose opening character has been read.
    fn inside(&mut self, close: char) -> Result<MathRow, MathError> {
        if self.depth == MAX_DEPTH {
            return Err(too_deep());
        }
        self.depth += 1;
        let row = self.row()?;
        self.depth -= 1;
        self.expect(close)?;
        Ok(row)
    }

    /// What follows `/`, `^` or `_`: a group, or a single name or number.
    fn operand(&mut self, after: char) -> Result<MathRow, MathError> {
        if self.take('(') {
            return self.inside(')');
        }
        let end = self.rest.find(|c| !is_word_char(c));
        let (word, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        if word.is_empty() {
            return Err(syntax(format!(
                "After {after} there must be a name, a number or parentheses."
            )));
        }
        self.rest = rest;
        let row: Vec<_> = word.chars().map(MathNode::Char).collect();
        self.nodes += row.len();
        Ok(MathRow(row))
    }

    fn big(&mut self, op: BigOp) -> Result<MathNode, MathError> {
        self.expect('(')?;
        Ok(MathNode::Big {
            op,
            var: self.inside(';')?,
            from: self.inside(';')?,
            to: self.inside(';')?,
            body: self.inside(')')?,
        })
    }
}

fn ends_with_word(row: &[MathNode]) -> bool {
    row.last().is_some_and(|node| node.word_char().is_some())
}

/// Removes what a `/` takes as its numerator from the end of the row.
fn take_numerator(row: &mut Vec<MathNode>) -> Result<MathRow, MathError> {
    if let Some(MathNode::Paren(_)) = row.last()
        && let Some(MathNode::Paren(group)) = row.pop()
    {
        return Ok(group);
    }
    let word = row.iter().rev().take_while(|n| n.word_char().is_some());
    let start = row.len() - word.count();
    if start == row.len() {
        let message = "Before / there must be a name, a number or parentheses. Put a numerator \
                       with a power, subscript or unit in parentheses, as in (x^2)/4.";
        return Err(syntax(message.into()));
    }
    Ok(MathRow(row.split_off(start)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn read(text: &str) -> Result<MathRow, MathError> {
        text.parse()
    }

    fn any_row() -> impl Strategy<Value = MathRow> {
        let char = prop::sample::select("ab2.σ°+-*=,<".chars().collect::<Vec<_>>());
        let leaf = prop::collection::vec(char.prop_map(MathNode::Char), 0..4).prop_map(MathRow);
        leaf.prop_recursive(5, 60, 5, |row| {
            let node = prop_oneof![
                4 => prop::sample::select(vec!['a', '7', '+']).prop_map(MathNode::Char),
                2 => (row.clone(), row.clone()).prop_map(|(num, den)| MathNode::Frac { num, den }),
                1 => (prop::option::of(row.clone()), row.clone())
                    .prop_map(|(index, body)| MathNode::Root { index, body }),
                2 => row.clone().prop_map(|row| MathNode::Script { sup: Some(row), sub: None }),
                1 => row.clone().prop_map(|row| MathNode::Script { sup: None, sub: Some(row) }),
                1 => (row.clone(), row.clone())
                    .prop_map(|(sup, sub)| MathNode::Script { sup: Some(sup), sub: Some(sub) }),
                2 => row.clone().prop_map(MathNode::Paren),
                1 => row.clone().prop_map(MathNode::Unit),
                1 => (row.clone(), row.clone(), row.clone(), row).prop_map(
                    |(var, from, to, body)| MathNode::Big { op: BigOp::Sum, var, from, to, body }
                ),
            ];
            prop::collection::vec(node, 0..5).prop_map(|mut nodes| {
                // The one tree that is read back differently (module notes).
                nodes.dedup_by(|b, a| {
                    matches!(a, MathNode::Script { .. }) && matches!(b, MathNode::Script { .. })
                });
                MathRow(nodes)
            })
        })
    }

    proptest! {
        #[test]
        fn mth_01_reading_a_written_tree_gives_the_same_tree(row in any_row()) {
            prop_assert_eq!(read(&row.to_string()), Ok(row));
        }

        #[test]
        fn sec_05_any_text_is_read_or_refused(text in "[ab1 ./^_(){};√\\[\\]∑∫+*=:\\PC]{0,40}") {
            if let Ok(row) = read(&text) {
                prop_assert_eq!(read(&row.to_string()), Ok(row));
            }
        }
    }

    #[test]
    fn mth_01_text_is_written_without_needless_parentheses() {
        for text in [
            "σ_max:=F/(A*2{in^2})",
            "(x_1^2)/c",
            "(sin(x))/c",
            "((a+b))/c",
            "a(b)/c",
            "a/(b)c",
            "√[3](x)+√(y)",
            "∑(i;1;10;i^2)",
            "∫(x;0{m};L;w*x)=",
            "q≥5{W/(m^2*K)}",
            "x:=2{m}={mm}",
        ] {
            assert_eq!(read(text).unwrap().to_string(), text);
        }
        assert_eq!(read("a + b").unwrap().to_string(), "a+b");
    }

    #[test]
    fn mth_01_grouping_parentheses_are_not_on_screen() {
        let chars = |s: &str| MathRow(s.chars().map(MathNode::Char).collect());
        let frac = |num, den| MathRow(vec![MathNode::Frac { num, den }]);
        assert_eq!(read("(a+b)/c").unwrap(), frac(chars("a+b"), chars("c")));
        let shown = MathRow(vec![MathNode::Paren(chars("a+b"))]);
        assert_eq!(read("((a+b))/c").unwrap(), frac(shown, chars("c")));
        assert_eq!(read("()/()").unwrap(), frac(chars(""), chars("")));
    }

    #[test]
    fn sec_10_text_that_is_not_math_is_refused() {
        for text in [
            "x^2/c", "a b", "(a", "a)", "2{m", "/2", "a/", "x^", "x_+", "√x", "∑(i;1)", "a#b",
            "#eval", "\n", "a\\b", "\"",
        ] {
            assert_eq!(read(text).unwrap_err().code, ErrorCode::Syntax, "{text}");
        }
    }

    /// Otherwise a saved document could not be opened again.
    #[test]
    fn sec_05_the_largest_allowed_tree_is_read_back() {
        let chars = |n| vec![MathNode::Char('1'); n];
        let over = |num| MathNode::Frac {
            num: MathRow(num),
            den: MathRow(chars(1)),
        };
        // Numerators side by side, and inside each other to the depth limit.
        let sum = || [chars(1), vec![MathNode::Char('+')], chars(1)].concat();
        let wide: Vec<_> = (0..1900).map(|_| over(sum())).collect();
        let deep = (0..MAX_DEPTH).fold(sum(), |row, _| vec![over(row)]);
        for (mut nodes, used) in [(wide, 1900 * 5), (deep, 2 * MAX_DEPTH + 3)] {
            nodes.extend(vec![MathNode::Char('+'); MAX_NODES - used]);
            let mut row = MathRow(nodes);
            assert_eq!(row.check_limits(), Ok(()));
            assert_eq!(read(&row.to_string()), Ok(row.clone()));
            row.0.push(MathNode::Char('+'));
            assert_eq!(row.check_limits(), Err(too_long()));
            assert_eq!(read(&row.to_string()), Err(too_long()));
        }
    }

    #[test]
    fn sec_05_long_and_deep_text_is_refused() {
        let nested = |n: usize| format!("{}{}", "(".repeat(n), ")".repeat(n));
        assert!(read(&nested(MAX_DEPTH)).is_ok());
        assert_eq!(read(&nested(MAX_DEPTH + 1)), Err(too_deep()));
        assert_eq!(read(&"(".repeat(1_000_000)), Err(too_deep()));
        assert_eq!(read(&"1".repeat(MAX_NODES + 1)), Err(too_long()));
        assert_eq!(read(&"x^".repeat(100)).unwrap_err().code, ErrorCode::Syntax);
    }
}
