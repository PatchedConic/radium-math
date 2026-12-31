//! Turns keys into changes of a math tree (plan Section 13.6).
//!
//! Every function here returns the changed expression, or `None` if the key does
//! nothing. No change can take a tree beyond the size and depth limits (SEC-05).

use super::caret::{MathCaret, Step};
use super::parse::{definition_sign, result_slot, shows_result};
use super::tree::{BigOp, MathNode, MathRow, Part, is_symbol_char, is_word_char};

/// Greek letters, typed by name. Those that look like Latin letters are left out.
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

/// The Greek letter with this name.
fn greek(word: &str) -> Option<char> {
    let (_, letter) = GREEK.into_iter().find(|(name, _)| *name == word)?;
    Some(letter)
}

impl MathRow {
    /// This row with Greek letters in place of their names, as typing it in a math
    /// block gives.
    pub fn with_greek(self) -> MathRow {
        let mut result: Vec<MathNode> = Vec::new();
        for mut node in self.0 {
            if node.word_char().is_none() {
                end_word(&mut result);
                let parts: Vec<Part> = node.parts().iter().map(|(part, _)| *part).collect();
                for part in parts.into_iter().filter(|part| *part != Part::Unit) {
                    if let Some(row) = node.part_mut(part) {
                        *row = std::mem::take(row).with_greek();
                    }
                }
            }
            result.push(node);
        }
        end_word(&mut result);
        MathRow(result)
    }
}

/// Turns the word at the end of `nodes` into a Greek letter if it names one.
fn end_word(nodes: &mut Vec<MathNode>) {
    let letters = nodes.iter().rev().map_while(MathNode::word_char).count();
    let start = nodes.len() - letters;
    let word: String = nodes[start..].iter().filter_map(MathNode::char).collect();
    if let Some(letter) = greek(&word) {
        nodes.splice(start.., [MathNode::Char(letter)]);
    }
}

/// Names that become a structure when `(` is typed after them.
const TEMPLATE_NAMES: [(&str, Template); 5] = [
    ("sqrt", Template::SquareRoot),
    ("cbrt", Template::CubeRoot),
    ("nthroot", Template::Root),
    ("sum", Template::Sum),
    ("int", Template::Integral),
];

/// A structure to insert at the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    /// Takes the term before the caret as its numerator.
    Fraction,
    Power,
    Subscript,
    SquareRoot,
    CubeRoot,
    /// A root with an index to fill in.
    Root,
    Parentheses,
    Sum,
    Integral,
    /// Only after a number, parentheses or a fraction, or for the result, after
    /// the = at the end.
    Unit,
}

/// An expression and the place of the caret in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathEdit {
    pub row: MathRow,
    pub caret: MathCaret,
}

impl MathRow {
    /// Where the letters and digits that end at `end` begin.
    fn word_start(&self, end: usize) -> usize {
        let word = self.0[..end].iter().rev();
        end - word.take_while(|node| node.word_char().is_some()).count()
    }

    fn word(&self, start: usize, end: usize) -> String {
        self.0[start..end]
            .iter()
            .filter_map(MathNode::char)
            .collect()
    }

    /// Where the term that ends at `end` begins. A term is what `/` takes as the
    /// numerator: a name, number, fraction, root or parentheses, with any power,
    /// subscript and unit.
    fn term_start(&self, end: usize) -> usize {
        let mut start = end;
        while let Some(MathNode::Script { .. } | MathNode::Unit(_)) = self.0[..start].last() {
            start -= 1;
        }
        match self.0[..start].last() {
            Some(MathNode::Frac { .. } | MathNode::Root { .. } | MathNode::Big { .. }) => start - 1,
            // A name just before the parentheses is a function, as in sin(x). It
            // can have a subscript, as in f_1(x).
            Some(MathNode::Paren(_)) => {
                let mut name_end = start - 1;
                if let Some(MathNode::Script { sup: None, .. }) = self.0[..name_end].last() {
                    name_end -= 1;
                }
                let name = self.word_start(name_end);
                if name < name_end { name } else { start - 1 }
            }
            Some(MathNode::Char(_)) => self.word_start(start),
            Some(MathNode::Script { .. } | MathNode::Unit(_)) | None => start,
        }
    }

    /// True if a unit may follow: after a number, parentheses or a fraction,
    /// with or without a power.
    fn takes_unit(&self, end: usize) -> bool {
        let mut end = end;
        while let Some(MathNode::Script { .. }) = self.0[..end].last() {
            end -= 1;
        }
        match self.0[..end].last() {
            Some(MathNode::Paren(_) | MathNode::Frac { .. }) => true,
            Some(MathNode::Char(_)) => self.0[self.word_start(end)..end]
                .first()
                .and_then(MathNode::char)
                .is_some_and(|c| c.is_ascii_digit() || c == '.'),
            Some(
                MathNode::Root { .. }
                | MathNode::Script { .. }
                | MathNode::Unit(_)
                | MathNode::Big { .. },
            )
            | None => false,
        }
    }
}

impl MathRow {
    /// True if an = is at the end already, perhaps with the unit of the result
    /// after it. The = of := does not count.
    fn ends_with_equals(&self) -> bool {
        let ends = self.0.last().is_some_and(|node| node.is_char('='));
        (ends && shows_result(self)) || result_slot(self).is_some()
    }
}

/// True if the unit of the result may follow: after the = at the end.
fn takes_result_unit(row: &MathRow, caret: &MathCaret) -> bool {
    // The rest looks at the outermost row only.
    if !caret.path.is_empty() {
        return false;
    }
    let at = caret.index;
    let is_end = at == row.0.len() || result_slot(row) == Some(at);
    let after_equals = at.checked_sub(1).is_some_and(|at| row.0[at].is_char('='));
    is_end && after_equals && shows_result(row)
}

impl MathCaret {
    fn is_in(&self, part: Part) -> bool {
        self.path.iter().any(|step| step.part == part)
    }

    fn enter(&mut self, index: usize, part: Part) {
        self.path.push(Step { index, part });
        self.index = 0;
    }

    /// Moves out of the structure entered at this depth of the path, to the place
    /// after it.
    fn leave(&mut self, depth: usize) {
        self.index = self.path[depth].index + 1;
        self.path.truncate(depth);
    }
}

impl MathEdit {
    /// This edit, unless it is beyond the limits.
    fn checked(self) -> Option<MathEdit> {
        self.row.check_limits().is_ok().then_some(self)
    }

    fn here(&self) -> Option<&MathRow> {
        self.row.at(&self.caret.path)
    }

    /// The row with the caret, and the place in it.
    fn here_mut(&mut self) -> Option<(&mut Vec<MathNode>, &mut usize)> {
        let row = self.row.at_mut(&self.caret.path)?;
        Some((&mut row.0, &mut self.caret.index))
    }

    /// Types one character. Some of them build structures.
    pub fn typed(&self, typed: char) -> Option<MathEdit> {
        // What some keyboards and input methods send.
        let typed = match typed {
            '−' => '-',
            '⋅' => '·',
            _ => typed,
        };
        let mut edit = self.clone();
        if typed == '('
            && let Some(edit) = edit.named_template()
        {
            return edit.checked();
        }
        // No unit has a colon in it, so one ends the slot, as in 1 ply := 0.005 in.
        if typed == ':'
            && let [
                Step {
                    part: Part::Unit, ..
                },
            ] = edit.caret.path.as_slice()
        {
            edit.caret.leave(0);
        }
        if !is_word_char(typed) {
            if let Some(ended) = edit.name_ended() {
                edit = ended;
            }
            // A subscript holds only letters, digits and commas, so anything else
            // comes after it.
            if let Some(Step {
                part: Part::Sub, ..
            }) = edit.caret.path.last()
                && typed != ','
            {
                edit.caret.leave(edit.caret.path.len() - 1);
            }
        }
        // An = finishes the entry, so it goes to the end, wherever the caret is.
        if typed == '=' && !edit.completes_a_sign() {
            edit.caret = edit.row.end();
            if edit.row.ends_with_equals() {
                return Some(edit);
            }
        }
        let template = match typed {
            '/' => Template::Fraction,
            '^' => Template::Power,
            '_' => Template::Subscript,
            '(' => Template::Parentheses,
            '√' => Template::SquareRoot,
            '∑' => Template::Sum,
            '∫' => Template::Integral,
            ' ' => {
                // Otherwise a space only ends a name.
                let opened = edit.with_template(Template::Unit);
                return Some(opened.unwrap_or(edit));
            }
            ')' => {
                edit.close_parentheses();
                return Some(edit);
            }
            _ => {
                edit.insert_char(typed)?;
                return edit.checked();
            }
        };
        edit.with_template(template)
    }

    /// True if an = typed here belongs to the sign before the caret: ≤, ≥ or :=.
    fn completes_a_sign(&self) -> bool {
        let Some(row) = self.here() else {
            return false;
        };
        let before = &row.0[..self.caret.index];
        let is_definition = self.caret.path.is_empty()
            && definition_sign(&row.0)
                .is_some_and(|sign| (sign + 1..=sign + 2).contains(&self.caret.index));
        is_definition
            || before
                .last()
                .is_some_and(|node| node.is_char('<') || node.is_char('>'))
    }

    fn insert_char(&mut self, typed: char) -> Option<()> {
        if !is_word_char(typed) && !is_symbol_char(typed) {
            return None;
        }
        let is_outermost = self.caret.path.is_empty();
        let (row, at) = self.here_mut()?;
        if is_outermost && typed == ':' && definition_sign(row).is_none() {
            // The = comes by itself, unless it is there already.
            if !row.get(*at).is_some_and(|next| next.is_char('=')) {
                row.insert(*at, MathNode::Char('='));
            }
            row.insert(*at, MathNode::Char(':'));
            *at += 2;
            return Some(());
        }
        if is_outermost && typed == '=' {
            // Typing := in full gives the same as the : alone.
            match definition_sign(row) {
                Some(sign) if *at == sign + 2 => return Some(()),
                Some(sign) if *at == sign + 1 => {
                    *at += 1;
                    return Some(());
                }
                Some(_) | None => {}
            }
        }
        let before = at.checked_sub(1).and_then(|before| row.get_mut(before));
        match (before, typed) {
            (Some(MathNode::Char(c @ '<')), '=') => *c = '≤',
            (Some(MathNode::Char(c @ '>')), '=') => *c = '≥',
            (_, typed) => {
                row.insert(*at, MathNode::Char(typed));
                *at += 1;
            }
        }
        Some(())
    }

    /// `)` leaves the innermost parentheses, past any structure inside them. Roots,
    /// sums and integrals count, because they are typed with a parenthesis too.
    fn close_parentheses(&mut self) {
        let opened_by_parenthesis = |depth: &usize| match self.caret.path[*depth].part {
            Part::Paren | Part::Index | Part::Body | Part::Var | Part::From | Part::To => true,
            Part::Num | Part::Den | Part::Sub | Part::Sup | Part::Unit => false,
        };
        let depths = 0..self.caret.path.len();
        if let Some(depth) = depths.rev().find(opened_by_parenthesis) {
            self.caret.leave(depth);
        }
    }

    /// Turns the letters before the caret into a Greek letter if they name one.
    /// `None` if they do not. Units keep their letters.
    pub fn name_ended(&self) -> Option<MathEdit> {
        if self.caret.is_in(Part::Unit) {
            return None;
        }
        let end = self.caret.index;
        let row = self.here()?;
        let start = row.word_start(end);
        let word = row.word(start, end);
        let letter = greek(&word)?;
        let mut edit = self.clone();
        let (row, at) = edit.here_mut()?;
        row.splice(start..end, [MathNode::Char(letter)]);
        *at = start + 1;
        Some(edit)
    }

    /// Replaces a name such as `sqrt` before the caret by its structure.
    fn named_template(&self) -> Option<MathEdit> {
        if self.caret.is_in(Part::Unit) {
            return None;
        }
        let end = self.caret.index;
        let row = self.here()?;
        let start = row.word_start(end);
        let word = row.word(start, end);
        let (_, template) = TEMPLATE_NAMES.into_iter().find(|(name, _)| *name == word)?;
        let mut edit = self.clone();
        let (row, at) = edit.here_mut()?;
        row.drain(start..end);
        *at = start;
        edit.with_template(template)
    }

    /// Inserts a structure, with the caret in the first part to fill in.
    pub fn with_template(&self, template: Template) -> Option<MathEdit> {
        let mut edit = self.clone();
        let at = edit.caret.index;
        let empty = MathRow::default;
        let (node, part) = match template {
            Template::Fraction => {
                let row = edit.row.at_mut(&edit.caret.path)?;
                let start = row.term_start(at);
                let mut num: Vec<MathNode> = row.0.drain(start..at).collect();
                // The bar already groups the numerator.
                if let [MathNode::Paren(inner)] = num.as_mut_slice() {
                    num = std::mem::take(&mut inner.0);
                }
                let part = if num.is_empty() { Part::Num } else { Part::Den };
                let (num, den) = (MathRow(num), empty());
                edit.caret.index = start;
                (MathNode::Frac { num, den }, part)
            }
            Template::Power | Template::Subscript => {
                let is_power = template == Template::Power;
                let part = if is_power { Part::Sup } else { Part::Sub };
                let (row, _) = edit.here_mut()?;
                if let Some(before) = at.checked_sub(1)
                    && let MathNode::Script { sup, sub } = &mut row[before]
                {
                    // One power and one subscript share a structure.
                    let script = if is_power { sup } else { sub };
                    let end = script.get_or_insert_default().0.len();
                    edit.caret.enter(before, part);
                    edit.caret.index = end;
                    return edit.checked();
                }
                let (sup, sub) = if is_power {
                    (Some(empty()), None)
                } else {
                    (None, Some(empty()))
                };
                (MathNode::Script { sup, sub }, part)
            }
            Template::SquareRoot => {
                let (index, body) = (None, empty());
                (MathNode::Root { index, body }, Part::Body)
            }
            Template::CubeRoot => {
                let index = Some(MathRow(vec![MathNode::Char('3')]));
                let body = empty();
                (MathNode::Root { index, body }, Part::Body)
            }
            Template::Root => {
                let (index, body) = (Some(empty()), empty());
                (MathNode::Root { index, body }, Part::Index)
            }
            Template::Parentheses => (MathNode::Paren(empty()), Part::Paren),
            Template::Sum | Template::Integral => {
                let (op, part) = if template == Template::Sum {
                    (BigOp::Sum, Part::Var)
                } else {
                    (BigOp::Integral, Part::From)
                };
                let node = MathNode::Big {
                    op,
                    var: empty(),
                    from: empty(),
                    to: empty(),
                    body: empty(),
                };
                (node, part)
            }
            Template::Unit => {
                if edit.caret.is_in(Part::Unit) {
                    return None;
                }
                if !edit.here()?.takes_unit(at) && !takes_result_unit(&edit.row, &edit.caret) {
                    return None;
                }
                // Before an existing unit, the caret goes into that one.
                if let Some(MathNode::Unit(_)) = edit.here()?.0.get(at) {
                    edit.caret.enter(at, Part::Unit);
                    return Some(edit);
                }
                (MathNode::Unit(empty()), Part::Unit)
            }
        };
        let (row, at) = edit.here_mut()?;
        let at = *at;
        row.insert(at, node);
        edit.caret.enter(at, part);
        edit.checked()
    }

    /// The next empty part, or without one, the place just outside the innermost
    /// structure.
    pub fn next_slot(&self, forward: bool) -> Option<MathEdit> {
        let edit = self.name_ended().unwrap_or_else(|| self.clone());
        let carets = edit.row.carets();
        let here = carets.iter().position(|caret| *caret == edit.caret)?;
        let is_slot = |caret: &&MathCaret| {
            let row = edit.row.at(&caret.path);
            !caret.path.is_empty() && row.is_some_and(|row| row.0.is_empty())
        };
        let slot = if forward {
            carets[here + 1..].iter().find(is_slot)
        } else {
            carets[..here].iter().rfind(is_slot)
        };
        let caret = match slot {
            Some(slot) => slot.clone(),
            None => {
                let mut path = edit.caret.path.clone();
                let index = path.pop()?.index + usize::from(forward);
                MathCaret { path, index }
            }
        };
        let row = edit.row;
        Some(MathEdit { row, caret })
    }

    /// The Backspace key. At the end of a structure it goes in, and at the start
    /// of a part it removes the structure but keeps what is in it. With `word`,
    /// it deletes a whole name, number or structure. The := of a definition goes
    /// in one step, as it came. `None` at the start.
    pub fn deleted_before(&self, word: bool) -> Option<MathEdit> {
        let mut edit = self.clone();
        let end = edit.caret.index;
        let Some(before) = end.checked_sub(1) else {
            return edit.unwrapped();
        };
        let row = edit.here()?;
        if edit.caret.path.is_empty()
            && let Some(sign) = definition_sign(&row.0)
            && end == sign + 2
        {
            edit.here_mut()?.0.drain(sign..end);
            edit.caret.index = sign;
            return Some(edit);
        }
        if word {
            let start = row.word_start(end).min(before);
            edit.here_mut()?.0.drain(start..end);
            edit.caret.index = start;
            return Some(edit);
        }
        let last = row.0[before].parts().pop();
        match last.map(|(part, row)| (part, row.0.len())) {
            Some((part, length)) => {
                edit.caret.enter(before, part);
                edit.caret.index = length;
            }
            None => {
                edit.here_mut()?.0.remove(before);
                edit.caret.index = before;
            }
        }
        Some(edit)
    }

    /// The Delete key: the same in the other direction, except that at the end of
    /// a part it only moves on. `None` at the end.
    pub fn deleted_after(&self, word: bool) -> Option<MathEdit> {
        let mut edit = self.clone();
        let at = edit.caret.index;
        let row = edit.here()?;
        let Some(node) = row.0.get(at) else {
            let caret = edit.row.neighbor(&edit.caret, true)?;
            return Some(MathEdit { caret, ..edit });
        };
        if word {
            let letters = row.0[at..].iter();
            let length = letters.take_while(|n| n.word_char().is_some()).count();
            edit.here_mut()?.0.drain(at..at + length.max(1));
        } else if let Some((part, _)) = node.parts().first() {
            let part = *part;
            edit.caret.enter(at, part);
        } else {
            edit.here_mut()?.0.remove(at);
        }
        Some(edit)
    }

    /// Removes the structure around the caret, which is at the start of a part.
    fn unwrapped(mut self) -> Option<MathEdit> {
        let Step { index, part } = *self.caret.path.last()?;
        self.caret.path.pop();
        if self.caret.path.is_empty() && result_slot(&self.row) == Some(index) {
            // Its letters would mean nothing after the =.
            self.row.0.remove(index);
            self.caret.index = index;
            return Some(self);
        }
        let row = &mut self.row.at_mut(&self.caret.path)?.0;
        // The parts of these are filled in one after the other, so Backspace goes
        // back through them first.
        if let MathNode::Root { .. } | MathNode::Big { .. } = row[index] {
            let parts = row[index].parts();
            let at = parts.iter().position(|(other, _)| *other == part)?;
            if let Some(before) = at.checked_sub(1) {
                let (part, length) = (parts[before].0, parts[before].1.0.len());
                self.caret.enter(index, part);
                self.caret.index = length;
                return Some(self);
            }
        }
        let (kept, offset) = match row.remove(index) {
            MathNode::Frac { num, den } => {
                let offset = if part == Part::Den { num.0.len() } else { 0 };
                ([num.0, den.0].concat(), offset)
            }
            MathNode::Script { sup, sub } => {
                // The other script stays on its base.
                let (gone, sup, sub) = if part == Part::Sup {
                    (sup, None, sub)
                } else {
                    (sub, sup, None)
                };
                let mut kept = Vec::new();
                if sup.is_some() || sub.is_some() {
                    kept.push(MathNode::Script { sup, sub });
                }
                let offset = kept.len();
                kept.extend(gone.unwrap_or_default().0);
                (kept, offset)
            }
            MathNode::Paren(row) | MathNode::Unit(row) => (row.0, 0),
            MathNode::Root { index: _, body } | MathNode::Big { body, .. } => (body.0, 0),
            node @ MathNode::Char(_) => (vec![node], 0),
        };
        row.splice(index..index, kept);
        self.caret.index = index + offset;
        self.checked()
    }

    /// The unit name around the caret in a unit slot, up to the caret. `None`
    /// outside a slot or with nothing typed.
    pub fn unit_word(&self) -> Option<String> {
        if !self.caret.is_in(Part::Unit) || self.caret.is_in(Part::Sup) {
            return None;
        }
        let row = self.here()?;
        let start = row.word_start(self.caret.index);
        let word = row.word(start, self.caret.index);
        (!word.is_empty()).then_some(word)
    }

    /// Replaces the unit name before the caret.
    pub fn with_unit_word(&self, symbol: &str) -> Option<MathEdit> {
        self.unit_word()?;
        let mut edit = self.clone();
        let end = edit.caret.index;
        let start = edit.here()?.word_start(end);
        let letters: Vec<_> = symbol.chars().map(MathNode::Char).collect();
        edit.caret.index = start + letters.len();
        edit.here_mut()?.0.splice(start..end, letters);
        edit.checked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::tree::{MAX_DEPTH, MAX_NODES};
    use proptest::prelude::*;

    /// Types `keys`, where `>` stands for the Right arrow, `<` for Left, `#` for
    /// Backspace, `$` for Delete, `~` for Tab and `@` for Shift+Tab.
    fn keys(keys: &str) -> MathEdit {
        keys.chars()
            .fold(MathEdit::default(), |edit, key| press(&edit, key))
    }

    fn press(edit: &MathEdit, key: char) -> MathEdit {
        let moved = |forward| {
            let caret = edit.row.neighbor(&edit.caret, forward)?;
            let row = edit.row.clone();
            Some(MathEdit { row, caret })
        };
        let next = match key {
            '>' => moved(true),
            '<' => moved(false),
            '#' => edit.deleted_before(false),
            '$' => edit.deleted_after(false),
            '~' => edit.next_slot(true),
            '@' => edit.next_slot(false),
            _ => edit.typed(key),
        };
        next.unwrap_or_else(|| edit.clone())
    }

    #[track_caller]
    fn check(typed: &str, expected: &str) {
        assert_eq!(keys(typed).row.to_string(), expected, "{typed}");
    }

    #[test]
    fn mth_01_greek_names_convert_when_the_name_ends() {
        check("sigma", "sigma");
        check("sigma+", "σ+");
        check("Delta T", "ΔT");
        check("sigma+#", "σ");
        check("x_alpha+", "x_α+");
        // Part of a longer name, or in a unit slot, it stays as typed.
        check("etalon+", "etalon+");
        check("eta1+xeta+", "eta1+xeta+");
        check("2 mu*", "2{mu*}");
    }

    #[test]
    fn txt_03_greek_names_convert_in_a_whole_row() {
        for (text, expected) in [
            ("sigma", "σ"),
            ("2*pi*r", "2*π*r"),
            ("(sigma_max)/(alpha^beta)", "(σ_max)/(α^β)"),
            ("sigmas+√(xi)", "sigmas+√(ξ)"),
            ("2{mu}", "2{mu}"),
            ("∑(i;1;n;pi)", "∑(i;1;n;π)"),
        ] {
            let row: MathRow = text.parse().unwrap();
            assert_eq!(row.with_greek(), expected.parse().unwrap(), "{text}");
        }
    }

    #[test]
    fn mth_01_slash_takes_the_term_before_it() {
        check("a+b*c/d", "a+b*c/d");
        check("x_1^2>/d", "(x_1^2)/d");
        check("(a+b)/c", "(a+b)/c");
        check("2*(a)/c", "2*a/c");
        check("1+sin(x)/c", "1+(sin(x))/c");
        check("1+f_1(x)/c", "1+(f_1(x))/c");
        check("sqrt(2)/c", "(√(2))/c");
        check("3 in>/2", "(3{in})/2");
        check("/a>b", "a/b");
        check("a/b>/c", "(a/b)/c");
    }

    #[test]
    fn mth_01_names_and_symbols_build_structures() {
        check("sqrt(x)+1", "√(x)+1");
        check("cbrt(x)+1", "√[3](x)+1");
        check("nthroot(4~x)+1", "√[4](x)+1");
        check("sum(i~1~10~i^2)=", "∑(i;1;10;i^2)=");
        check("int(0 #~L~w*x~x)=", "∫(x;0;L;w*x)=");
        check("√x)+1", "√(x)+1");
        check("a*sqrt(x", "a*√(x)");
        check("asqrt(x", "asqrt(x)");
    }

    #[test]
    fn mth_01_comparisons_become_one_symbol() {
        // `<` and `>` are arrow keys in the other tests.
        for (first, both) in [('<', "a≤"), ('>', "a≥")] {
            let edit = keys("a").typed(first).and_then(|edit| edit.typed('='));
            assert_eq!(edit.unwrap().row.to_string(), both);
        }
        assert_eq!(keys("a").typed('#'), None);
    }

    #[test]
    fn mth_01_a_colon_types_the_whole_definition_sign() {
        check("x:2", "x:=2");
        check("x:=2", "x:=2");
        check("x:2=", "x:=2=");
        check("sigma_max:F", "σ_max:=F");
        // An = that is there already is used.
        check("x=<:2", "x:=2");
        check("x:<=2", "x:=2");
        // Backspace takes both, and anything else can follow.
        check("x:#", "x");
        check("x:#=", "x=");
        // Only the first one, and only outside structures.
        check("x:2:", "x:=2:");
        check("(a:", "(a:)");
        assert_eq!(
            keys("x:").deleted_before(true).unwrap().row.to_string(),
            "x"
        );
    }

    #[test]
    fn mth_01_equals_goes_to_the_end() {
        check("F/A=", "F/A=");
        check("a+b<<=", "a+b=");
        check("x/sigma=", "x/σ=");
        check("F:2 kN=", "F:=2{kN}=");
        check("x^2=", "x^2=");
        check("sqrt((a+b/c=", "√((a+b/c))=");
        // Also from before the := of a definition.
        check("x:2<<<=", "x:=2=");
        // An = at the end is not repeated, and the caret goes after it.
        check("F/A=<<=", "F/A=");
        check("F/A= MPa>", "F/A={MPa}");
        for typed in ["F/A=<<=", "F/A= MPa<<<<<<=", "a+b<<="] {
            let edit = keys(typed);
            assert_eq!(edit.caret, edit.row.end(), "{typed}");
        }
        // It completes a sign where it stands.
        check("x:2<=", "x:=2");
        for (sign, expected) in [('<', "(a≤b)"), ('>', "(a≥b)")] {
            let edit = keys("(ab<").typed(sign).and_then(|edit| edit.typed('='));
            assert_eq!(edit.unwrap().row.to_string(), expected);
        }
    }

    #[test]
    fn mth_01_an_operator_ends_a_subscript() {
        check("sigma_max:=F", "σ_max:=F");
        check("x_1,2^2>/3", "(x_(1,2)^2)/3");
        check("x_1/3", "(x_1)/3");
        check("f_1(x)", "f_1(x)");
        // A power can hold a sum, so it stays open.
        check("x^n+1", "x^(n+1)");
    }

    #[test]
    fn mth_01_one_power_and_one_subscript_share_a_base() {
        check("x^2>_1", "x_1^2");
        assert_eq!(keys("x^2>_1").row.0.len(), 2);
        check("x_1>_2", "x_12");
    }

    #[test]
    fn mth_01_tab_visits_the_empty_parts() {
        check("/~b@a", "a/b");
        // With none left, it leaves the structure.
        check("a/b~+1", "a/b+1");
        check("(a/b~+1~+2", "(a/b+1)+2");
        check("(ab@+", "+(ab)");
        assert_eq!(keys("ab").next_slot(true), None);
    }

    #[test]
    fn unt_01_space_opens_the_unit_slot_after_a_value() {
        check("2 m", "2{m}");
        check("(a) m", "(a){m}");
        check("10^3> m", "10^3{m}");
        check("1/2> in", "1/2{in}");
        check("2 kg/m^3", "2{kg/(m^3)}");
        check("2 m*s", "2{m*s}");
        for (typed, expected) in [("a m", "am"), ("x2 m", "x2m"), ("2+ m", "2+m")] {
            check(typed, expected);
        }
        // Going back in does not make a second slot.
        check("2 m<< k", "2{km}");
    }

    #[test]
    fn unt_03_space_after_the_last_equals_sign_opens_a_unit_slot() {
        check("F= kN", "F={kN}");
        check("x:2 m>= mm", "x:=2{m}={mm}");
        assert_eq!(keys("F= k").unit_word().as_deref(), Some("k"));
        // Going back in does not make a second slot.
        check("F= m<< k", "F={km}");
        // Backspace at its start removes it, with the unit.
        check("F= #", "F=");
        check("F= kN<<#", "F=");
        // The = of := shows nothing, and neither does one in the middle.
        check("x: m", "x:=m");
        // An = typed in parentheses goes to the end, so a slot can follow it.
        check("(F= m", "(F)={m}");
        check("^a* ", "^(a*)");
        check("F=2< m", "F=m2");
    }

    #[test]
    fn unt_09_a_colon_ends_the_unit_being_defined() {
        check("1 ply:0.005 in", "1{ply}:=0.005{in}");
    }

    #[test]
    fn unt_01_a_suggested_unit_replaces_the_typed_letters() {
        let edit = keys("2 kg/mp");
        assert_eq!(edit.unit_word().as_deref(), Some("mp"));
        let done = edit.with_unit_word("MPa").unwrap();
        assert_eq!(done.row.to_string(), "2{kg/MPa}");
        assert_eq!(press(&done, '*').row.to_string(), "2{kg/(MPa*)}");
        for typed in ["mp", "2 ", "2 m^2"] {
            assert_eq!(keys(typed).unit_word(), None, "{typed}");
            assert_eq!(keys(typed).with_unit_word("m"), None);
        }
    }

    #[test]
    fn edt_02_backspace_removes_a_structure_but_keeps_its_contents() {
        check("a/b<#", "ab");
        check("a/b<<<#", "ab");
        check("x^2<#", "x2");
        check("x^2>_i<#", "x^(2)i");
        check("x_i>^2<#", "x_(i)2");
        check("(a)<<#", "a");
        check("2 m<#", "2m");
        check("sqrt(x<#", "x");
        // After a structure, it goes in and deletes one character.
        check("a/bc>##", "a/b");
        check("#", "");
        // The parts of a sum come one after the other.
        check("sum(#", "");
        check("sum(i~1~#2", "∑(i;12;;)");
        check("cbrt(x<###", "x");
    }

    #[test]
    fn edt_02_delete_goes_into_a_structure_and_out_again() {
        check("a/b<<<<$c", "ca/b");
        check("a/b<<<<$$$c", "()/cb");
        check("ab<<$", "b");
        assert_eq!(keys("ab").deleted_after(false), None);
    }

    #[test]
    fn edt_02_deleting_by_word_takes_names_and_whole_structures() {
        let back = |typed: &str| keys(typed).deleted_before(true).unwrap().row.to_string();
        assert_eq!(back("a+bcd"), "a+");
        assert_eq!(back("a+"), "a");
        assert_eq!(back("a+b/c>"), "a+");
        let next = |typed: &str| keys(typed).deleted_after(true).unwrap().row.to_string();
        assert_eq!(next("ab+c<<<<"), "+c");
        assert_eq!(next("a/b<<<<"), "");
    }

    #[test]
    fn sec_05_typing_stops_at_the_limits() {
        for typed in ["(", "1/", "x^", "sqrt("] {
            let edit = keys(&typed.repeat(MAX_DEPTH + 20));
            assert_eq!(edit.row.check_limits(), Ok(()));
        }
        // The rows inside a new numerator get deeper too.
        let full = keys(&("(".repeat(MAX_DEPTH) + &")".repeat(MAX_DEPTH)));
        assert_eq!(full.typed('^').unwrap().row.check_limits(), Ok(()));
        assert_eq!(
            keys(&("a".to_owned() + &"(".repeat(MAX_DEPTH))).typed('('),
            None
        );
        let long = MathEdit {
            row: MathRow(vec![MathNode::Char('1'); MAX_NODES]),
            caret: MathCaret::default(),
        };
        for key in ['1', '(', '^'] {
            assert_eq!(long.typed(key), None);
        }
    }

    proptest! {
        /// Whatever is typed, the caret stays in the tree, and Backspace alone
        /// empties the expression from its end.
        #[test]
        fn edt_02_any_keys_leave_a_valid_expression(
            typed in "[ab2 ./^_()√∑∫+*=:<>#$~@]{0,30}|(sum\\(|int\\(|cbrt\\(|[a2~)>/^ ]){0,12}"
        ) {
            let mut edit = keys(&typed);
            prop_assert!(edit.row.holds(&edit.caret), "{typed}");
            prop_assert_eq!(edit.row.check_limits(), Ok(()));
            edit.caret = edit.row.end();
            for _ in 0..1000 {
                edit = press(&edit, '#');
            }
            prop_assert_eq!(edit, MathEdit::default());
        }
    }
}
