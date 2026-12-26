//! Edits one math expression as a tree (spike, M1-T3).
//!
//! The tree mirrors what is on screen: a row of characters and structures, and
//! each structure has parts, which are rows again. A caret is a path from the
//! outer row down to the row it is in, plus a position in that row.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathRow(pub Vec<MathNode>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathNode {
    Char(char),
    Frac {
        num: MathRow,
        den: MathRow,
    },
    /// A power, a subscript or both, on whatever comes before it in the row.
    Script {
        sup: Option<MathRow>,
        sub: Option<MathRow>,
    },
    Paren(MathRow),
    /// The unit slot (D11).
    Unit(MathRow),
}

/// The name of a part of a structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Num,
    Den,
    Sub,
    Sup,
    Paren,
    Unit,
}

/// One step down the tree: into `part` of the node at `index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub index: usize,
    pub part: Part,
}

/// A place between two nodes. `index` counts the nodes before it in its row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathCaret {
    pub path: Vec<Step>,
    pub index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathState {
    pub row: MathRow,
    pub caret: MathCaret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathAction {
    /// A typed character. Some of them build structures, such as `/`.
    Type(char),
    MoveLeft,
    MoveRight,
    DeleteBackward,
    DeleteForward,
    SetCaret(MathCaret),
}

/// Structures inside structures, at most. Deeper trees could overflow the stack
/// (SEC-05).
const MAX_DEPTH: usize = 20;

/// Greek letters typed by name. Those that look like Latin letters are left out.
const GREEK: [(&str, char); 34] = [
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("pi", 'π'),
    ("rho", 'ρ'),
    ("sigma", 'σ'),
    ("tau", 'τ'),
    ("upsilon", 'υ'),
    ("phi", 'φ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
    ("Gamma", 'Γ'),
    ("Delta", 'Δ'),
    ("Theta", 'Θ'),
    ("Lambda", 'Λ'),
    ("Xi", 'Ξ'),
    ("Pi", 'Π'),
    ("Sigma", 'Σ'),
    ("Upsilon", 'Υ'),
    ("Phi", 'Φ'),
    ("Psi", 'Ψ'),
    ("Omega", 'Ω'),
];

impl MathNode {
    /// The parts of this node, in the order the caret visits them.
    pub fn parts(&self) -> Vec<(Part, &MathRow)> {
        match self {
            MathNode::Char(_) => Vec::new(),
            MathNode::Frac { num, den } => vec![(Part::Num, num), (Part::Den, den)],
            MathNode::Script { sup, sub } => {
                let sub = sub.iter().map(|row| (Part::Sub, row));
                let sup = sup.iter().map(|row| (Part::Sup, row));
                sub.chain(sup).collect()
            }
            MathNode::Paren(row) => vec![(Part::Paren, row)],
            MathNode::Unit(row) => vec![(Part::Unit, row)],
        }
    }

    fn part_mut(&mut self, part: Part) -> Option<&mut MathRow> {
        match (self, part) {
            (MathNode::Frac { num, .. }, Part::Num) => Some(num),
            (MathNode::Frac { den, .. }, Part::Den) => Some(den),
            (MathNode::Script { sub, .. }, Part::Sub) => sub.as_mut(),
            (MathNode::Script { sup, .. }, Part::Sup) => sup.as_mut(),
            (MathNode::Paren(row), Part::Paren) | (MathNode::Unit(row), Part::Unit) => Some(row),
            (
                MathNode::Char(_)
                | MathNode::Frac { .. }
                | MathNode::Script { .. }
                | MathNode::Paren(_)
                | MathNode::Unit(_),
                _,
            ) => None,
        }
    }

    /// True for a letter or digit, or the point in a number.
    fn is_word(&self) -> bool {
        matches!(self, MathNode::Char(c) if c.is_alphanumeric() || *c == '.')
    }
}

impl MathRow {
    /// The row a path leads to. `None` if the path does not fit this tree.
    pub fn at(&self, path: &[Step]) -> Option<&MathRow> {
        path.iter().try_fold(self, |row, step| {
            let parts = row.0.get(step.index)?.parts();
            let (_, inner) = parts.into_iter().find(|(part, _)| *part == step.part)?;
            Some(inner)
        })
    }

    fn at_mut(&mut self, path: &[Step]) -> Option<&mut MathRow> {
        path.iter().try_fold(self, |row, step| {
            row.0.get_mut(step.index)?.part_mut(step.part)
        })
    }

    /// Every caret position, in the order Right visits them.
    pub fn carets(&self) -> Vec<MathCaret> {
        let mut carets = Vec::new();
        self.add_carets(&mut Vec::new(), &mut carets);
        carets
    }

    fn add_carets(&self, path: &mut Vec<Step>, carets: &mut Vec<MathCaret>) {
        let caret = |path: &[Step], index| MathCaret {
            path: path.to_vec(),
            index,
        };
        carets.push(caret(path, 0));
        for (index, node) in self.0.iter().enumerate() {
            for (part, row) in node.parts() {
                path.push(Step { index, part });
                row.add_carets(path, carets);
                path.pop();
            }
            carets.push(caret(path, index + 1));
        }
    }

    fn depth(&self) -> usize {
        let parts = self.0.iter().flat_map(MathNode::parts);
        parts.map(|(_, row)| row.depth() + 1).max().unwrap_or(0)
    }

    /// Where the letters and digits that end at `end` begin.
    fn word_start(&self, end: usize) -> usize {
        let word = self.0[..end].iter().rev().take_while(|n| n.is_word());
        end - word.count()
    }

    /// Where the term that ends at `end` begins. A term is what `/` takes as the
    /// numerator: a name, number, fraction or parentheses, with any power,
    /// subscript and unit.
    fn term_start(&self, end: usize) -> usize {
        let mut start = end;
        while let Some(MathNode::Script { .. } | MathNode::Unit(_)) = self.0[..start].last() {
            start -= 1;
        }
        match self.0[..start].last() {
            Some(MathNode::Frac { .. }) => start - 1,
            // A name just before the parentheses is a function: sin(x).
            Some(MathNode::Paren(_)) => self.word_start(start - 1),
            Some(MathNode::Char(_)) => self.word_start(start),
            Some(MathNode::Script { .. } | MathNode::Unit(_)) | None => start,
        }
    }

    /// True if a unit may follow: after a number, with or without a power, and
    /// after a closing parenthesis.
    fn takes_unit(&self, end: usize) -> bool {
        let mut end = end;
        while let Some(MathNode::Script { .. }) = self.0[..end].last() {
            end -= 1;
        }
        match self.0[..end].last() {
            Some(MathNode::Paren(_)) => true,
            Some(MathNode::Char(_)) => {
                let word = &self.0[self.word_start(end)..end];
                matches!(word.first(), Some(MathNode::Char(c)) if c.is_ascii_digit() || *c == '.')
            }
            Some(MathNode::Frac { .. } | MathNode::Script { .. } | MathNode::Unit(_)) | None => {
                false
            }
        }
    }
}

/// Carries out one editing action. An action that does not apply changes
/// nothing.
pub fn apply(state: &MathState, action: MathAction) -> MathState {
    let next = match action {
        MathAction::Type(typed) => type_char(state, typed),
        MathAction::MoveLeft => neighbor(state, false),
        MathAction::MoveRight => {
            // Leaving a row also ends the name before the caret.
            let row = state.row.at(&state.caret.path);
            let at_end = row.is_some_and(|row| row.0.len() == state.caret.index);
            let ended = if at_end { end_name(state) } else { None };
            neighbor(ended.as_ref().unwrap_or(state), true)
        }
        MathAction::DeleteBackward => delete_backward(state),
        MathAction::DeleteForward => delete_forward(state),
        MathAction::SetCaret(caret) => {
            let row = state.row.at(&caret.path);
            row.filter(|row| caret.index <= row.0.len())
                .is_some()
                .then(|| MathState {
                    row: state.row.clone(),
                    caret,
                })
        }
    };
    next.filter(|next| next.row.depth() <= MAX_DEPTH)
        .unwrap_or_else(|| state.clone())
}

fn neighbor(state: &MathState, forward: bool) -> Option<MathState> {
    let carets = state.row.carets();
    let here = carets.iter().position(|caret| *caret == state.caret)?;
    let there = if forward {
        here + 1
    } else {
        here.checked_sub(1)?
    };
    Some(MathState {
        row: state.row.clone(),
        caret: carets.get(there)?.clone(),
    })
}

/// Turns the letters before the caret into a Greek letter if they name one.
/// `None` if they do not. Units keep their letters.
fn end_name(state: &MathState) -> Option<MathState> {
    let MathState { mut row, mut caret } = state.clone();
    if caret.path.iter().any(|step| step.part == Part::Unit) {
        return None;
    }
    let nodes = &mut row.at_mut(&caret.path)?.0;
    let start = MathRow(nodes.clone()).word_start(caret.index);
    let word = nodes[start..caret.index].iter().map(|node| match node {
        MathNode::Char(c) => Some(*c),
        MathNode::Frac { .. }
        | MathNode::Script { .. }
        | MathNode::Paren(_)
        | MathNode::Unit(_) => None,
    });
    let word: String = word.collect::<Option<_>>()?;
    let (_, letter) = GREEK.into_iter().find(|(name, _)| *name == word)?;
    nodes.splice(start..caret.index, [MathNode::Char(letter)]);
    caret.index = start + 1;
    Some(MathState { row, caret })
}

fn type_char(state: &MathState, typed: char) -> Option<MathState> {
    let ended = if typed.is_alphanumeric() {
        None
    } else {
        end_name(state)
    };
    let MathState { mut row, mut caret } = ended.unwrap_or_else(|| state.clone());

    if typed == ')' {
        // Moves out of the parentheses around the caret, past any structures
        // inside them. With no parentheses to close, it does nothing.
        if let Some(depth) = caret.path.iter().rposition(|s| s.part == Part::Paren) {
            caret.index = caret.path[depth].index + 1;
            caret.path.truncate(depth);
        }
        return Some(MathState { row, caret });
    }

    let at = caret.index;
    let here = row.at_mut(&caret.path)?;
    let mut enter = |index, part| {
        caret.path.push(Step { index, part });
        caret.index = 0;
    };
    match typed {
        '/' => {
            let start = here.term_start(at);
            let mut num: Vec<MathNode> = here.0.drain(start..at).collect();
            // The bar already groups the numerator.
            if let [MathNode::Paren(inner)] = num.as_mut_slice() {
                num = std::mem::take(&mut inner.0);
            }
            let part = if num.is_empty() { Part::Num } else { Part::Den };
            let num = MathRow(num);
            let den = MathRow::default();
            here.0.insert(start, MathNode::Frac { num, den });
            enter(start, part);
        }
        '^' | '_' => {
            let part = if typed == '^' { Part::Sup } else { Part::Sub };
            let before = at.checked_sub(1);
            if let Some(before) = before
                && let MathNode::Script { sup, sub } = &mut here.0[before]
            {
                // One power and one subscript share a structure.
                let row = if part == Part::Sup { sup } else { sub };
                let end = row.get_or_insert_default().0.len();
                enter(before, part);
                caret.index = end;
            } else {
                let empty = Some(MathRow::default());
                let node = match part {
                    Part::Sup => MathNode::Script {
                        sup: empty,
                        sub: None,
                    },
                    Part::Num | Part::Den | Part::Sub | Part::Paren | Part::Unit => {
                        MathNode::Script {
                            sup: None,
                            sub: empty,
                        }
                    }
                };
                here.0.insert(at, node);
                enter(at, part);
            }
        }
        '(' => {
            here.0.insert(at, MathNode::Paren(MathRow::default()));
            enter(at, Part::Paren);
        }
        ' ' => {
            let in_unit = caret.path.iter().any(|step| step.part == Part::Unit);
            if !in_unit && here.takes_unit(at) {
                // Typing a space before an existing unit goes into it.
                if !matches!(here.0.get(at), Some(MathNode::Unit(_))) {
                    here.0.insert(at, MathNode::Unit(MathRow::default()));
                }
                caret.path.push(Step {
                    index: at,
                    part: Part::Unit,
                });
                caret.index = 0;
            }
        }
        _ if typed.is_alphanumeric() || "+-*=:<>.,!%°".contains(typed) => {
            here.0.insert(at, MathNode::Char(typed));
            caret.index += 1;
        }
        _ => {}
    }
    Some(MathState { row, caret })
}

fn delete_backward(state: &MathState) -> Option<MathState> {
    let MathState { mut row, mut caret } = state.clone();
    let here = row.at_mut(&caret.path)?;
    if let Some(before) = caret.index.checked_sub(1) {
        let last = here.0[before].parts().pop().map(|(p, r)| (p, r.0.len()));
        if let Some((part, end)) = last {
            // Go into a structure instead of deleting all of it at once.
            caret.path.push(Step {
                index: before,
                part,
            });
            caret.index = end;
        } else {
            here.0.remove(before);
            caret.index = before;
        }
        return Some(MathState { row, caret });
    }

    // At the start of a part: remove the structure but keep its contents.
    let Step { index, part } = caret.path.pop()?;
    let outer = &mut row.at_mut(&caret.path)?.0;
    let (kept, offset) = match outer.remove(index) {
        MathNode::Frac { num, den } => {
            let offset = if part == Part::Den { num.0.len() } else { 0 };
            ([num.0, den.0].concat(), offset)
        }
        MathNode::Script { sup, sub } => {
            let (gone, other) = if part == Part::Sup {
                (sup, sub)
            } else {
                (sub, sup)
            };
            let mut kept = Vec::new();
            if let Some(other) = other {
                // The other script stays on its base.
                kept.push(if part == Part::Sup {
                    MathNode::Script {
                        sup: None,
                        sub: Some(other),
                    }
                } else {
                    MathNode::Script {
                        sup: Some(other),
                        sub: None,
                    }
                });
            }
            let offset = kept.len();
            kept.extend(gone.unwrap_or_default().0);
            (kept, offset)
        }
        MathNode::Paren(row) | MathNode::Unit(row) => (row.0, 0),
        node @ MathNode::Char(_) => (vec![node], 0),
    };
    outer.splice(index..index, kept);
    caret.index = index + offset;
    Some(MathState { row, caret })
}

fn delete_forward(state: &MathState) -> Option<MathState> {
    let MathState { mut row, mut caret } = state.clone();
    let here = row.at_mut(&caret.path)?;
    let first = here.0.get(caret.index)?.parts().first().map(|(p, _)| *p);
    if let Some(part) = first {
        caret.path.push(Step {
            index: caret.index,
            part,
        });
        caret.index = 0;
    } else {
        here.0.remove(caret.index);
    }
    Some(MathState { row, caret })
}

/// Writes the row as one line of text, as in `F/(A*2{in^2})`. M2-T3 settles the
/// syntax and adds the parser that reads it.
impl fmt::Display for MathRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|node| match node {
            MathNode::Char(c) => match GREEK.iter().find(|(_, letter)| letter == c) {
                Some((name, _)) => f.write_str(name),
                None => write!(f, "{c}"),
            },
            MathNode::Frac { num, den } => {
                num.write_group(f)?;
                f.write_str("/")?;
                den.write_group(f)
            }
            MathNode::Script { sup, sub } => {
                for (sign, row) in [("_", sub), ("^", sup)] {
                    if let Some(row) = row {
                        f.write_str(sign)?;
                        row.write_group(f)?;
                    }
                }
                Ok(())
            }
            MathNode::Paren(row) => write!(f, "({row})"),
            MathNode::Unit(row) => write!(f, "{{{row}}}"),
        })
    }
}

impl MathRow {
    /// Writes parentheses around anything but a single name or number.
    fn write_group(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.0.is_empty() && self.0.iter().all(MathNode::is_word) {
            write!(f, "{self}")
        } else {
            write!(f, "({self})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types `keys`, where `>` stands for the Right arrow, `<` for Left and `#`
    /// for Backspace.
    fn keys(keys: &str) -> MathState {
        keys.chars().fold(MathState::default(), |state, key| {
            let action = match key {
                '>' => MathAction::MoveRight,
                '<' => MathAction::MoveLeft,
                '#' => MathAction::DeleteBackward,
                _ => MathAction::Type(key),
            };
            apply(&state, action)
        })
    }

    fn text(typed: &str) -> String {
        keys(typed).row.to_string()
    }

    const TASK: &str = "sigma_max>:=F/A*2 in^2";

    #[test]
    fn mth_01_task_expression_builds_the_expected_tree() {
        let chars = |s: &str| s.chars().map(MathNode::Char).collect::<Vec<_>>();
        let script = |sup: Option<&str>, sub: Option<&str>| MathNode::Script {
            sup: sup.map(|s| MathRow(chars(s))),
            sub: sub.map(|s| MathRow(chars(s))),
        };
        let mut unit = chars("in");
        unit.push(script(Some("2"), None));
        let mut den = chars("A*2");
        den.push(MathNode::Unit(MathRow(unit)));
        let mut row = chars("σ");
        row.push(script(None, Some("max")));
        row.extend(chars(":="));
        row.push(MathNode::Frac {
            num: MathRow(chars("F")),
            den: MathRow(den),
        });
        assert_eq!(keys(TASK).row, MathRow(row));
        assert_eq!(text(TASK), "sigma_max:=F/(A*2{in^2})");
    }

    #[test]
    fn mth_01_right_reaches_every_position_and_left_retraces() {
        let mut state = keys(TASK);
        let carets = state.row.carets();
        state = apply(&state, MathAction::SetCaret(MathCaret::default()));
        let mut seen = vec![state.caret.clone()];
        for _ in 1..carets.len() {
            state = apply(&state, MathAction::MoveRight);
            seen.push(state.caret.clone());
        }
        assert_eq!(seen, carets);
        assert_eq!(apply(&state, MathAction::MoveRight), state);
        for expected in carets.iter().rev() {
            assert_eq!(state.caret, *expected);
            state = apply(&state, MathAction::MoveLeft);
        }
    }

    #[test]
    fn mth_01_greek_names_convert_when_the_name_ends() {
        assert_eq!(keys("sigma").row.0.len(), 5);
        assert_eq!(keys("sigma+").row.0[0], MathNode::Char('σ'));
        assert_eq!(keys("F/sigma>").row.to_string(), "F/sigma");
        assert_eq!(keys("sigma+#").row.0, [MathNode::Char('σ')]);
        // Part of a longer name, or in a unit slot, it stays as typed.
        assert_eq!(keys("etalon+").row.0.len(), 7);
        assert_eq!(keys("eta1+").row.0.len(), 5);
        assert_eq!(keys("xeta+").row.0.len(), 5);
        assert_eq!(text("2 mu*"), "2{mu*}");
    }

    #[test]
    fn mth_01_slash_takes_the_term_before_it() {
        assert_eq!(text("a+b*c/d"), "a+b*c/d");
        assert_eq!(text("x_1>^2>/d"), "(x_1^2)/d");
        assert_eq!(text("(a+b)/c"), "(a+b)/c");
        assert_eq!(text("sin(x)/c"), "(sin(x))/c");
        assert_eq!(text("3 in>/2"), "(3{in})/2");
        assert_eq!(text("/a>b"), "a/b");
    }

    #[test]
    fn unt_01_space_opens_the_unit_slot_only_after_a_number_or_parenthesis() {
        assert_eq!(text("2 m"), "2{m}");
        assert_eq!(text("(a) m"), "(a){m}");
        assert_eq!(text("10^3> m"), "10^3{m}");
        assert_eq!(text("a m"), "am");
        assert_eq!(text("x2 m"), "x2m");
        assert_eq!(text("2+ m"), "2+m");
        assert_eq!(text("2 kg/m^3"), "2{kg/(m^3)}");
        // Going back in does not make a second slot.
        assert_eq!(text("2 m<< k"), "2{km}");
    }

    #[test]
    fn edt_backspace_removes_a_structure_but_keeps_its_contents() {
        assert_eq!(text("a/b<#"), "ab");
        assert_eq!(text("a/b<<<#"), "ab");
        assert_eq!(text("x^2<#"), "x2");
        assert_eq!(text("x^2>_i<#"), "x^2i");
        assert_eq!(text("(a)<<#"), "a");
        assert_eq!(text("2 m<#"), "2m");
        // After a structure, it goes in and deletes one character.
        assert_eq!(text("a/bc>##"), "a/b");
        assert_eq!(text("#"), "");
    }

    #[test]
    fn edt_backspace_alone_empties_any_expression() {
        let mut state = keys("sigma_max>^2>:=(F+1)/A*2 in^2");
        for _ in 0..100 {
            state = apply(&state, MathAction::DeleteBackward);
        }
        // The caret started at the end, so nothing is left after it.
        assert_eq!(state, MathState::default());
    }

    #[test]
    fn sec_05_nesting_stops_at_the_limit() {
        let state = keys(&"(".repeat(MAX_DEPTH + 50));
        assert_eq!(state.row.depth(), MAX_DEPTH);
        // The rows inside a new numerator get deeper too.
        let full = keys(&("(".repeat(MAX_DEPTH) + &")".repeat(MAX_DEPTH)));
        assert_eq!(apply(&full, MathAction::Type('^')).row.depth(), MAX_DEPTH);
        assert!(keys(&"1/(".repeat(100)).row.depth() <= MAX_DEPTH);
    }

    #[test]
    fn sec_05_a_caret_outside_the_tree_is_refused() {
        let state = keys("a/b");
        let path = vec![Step {
            index: 0,
            part: Part::Sup,
        }];
        for caret in [
            MathCaret { path, index: 0 },
            MathCaret {
                path: vec![],
                index: 9,
            },
        ] {
            assert_eq!(apply(&state, MathAction::SetCaret(caret)), state);
        }
    }
}
