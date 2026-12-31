//! The math editing tree, which mirrors what is on screen (plan Section 12).
//! An unfinished expression, such as one with an empty denominator, is a valid
//! tree.

use crate::error::{ErrorCode, MathError};

/// Structures inside structures, at most (SEC-05). It bounds the recursion of
/// every function that walks a tree or an expression, because a stack overflow
/// cannot be caught.
pub const MAX_DEPTH: usize = 64;

/// Nodes in one expression, at most (SEC-05).
pub const MAX_NODES: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathRow(pub Vec<MathNode>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathNode {
    Char(char),
    Frac {
        num: MathRow,
        den: MathRow,
    },
    /// The index is the 3 in a cube root.
    Root {
        index: Option<MathRow>,
        body: MathRow,
    },
    /// A power, a subscript or both, on whatever comes before it in the row.
    Script {
        sup: Option<MathRow>,
        sub: Option<MathRow>,
    },
    Paren(MathRow),
    /// The unit slot (D11).
    Unit(MathRow),
    /// A sum or a definite integral.
    Big {
        op: BigOp,
        var: MathRow,
        from: MathRow,
        to: MathRow,
        body: MathRow,
    },
}

/// The name of a row inside a structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Num,
    Den,
    /// Of a root.
    Index,
    /// Of a root, sum or integral.
    Body,
    Sub,
    Sup,
    Paren,
    Unit,
    Var,
    From,
    To,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BigOp {
    Sum,
    Integral,
}

impl BigOp {
    pub fn symbol(self) -> char {
        match self {
            BigOp::Sum => '∑',
            BigOp::Integral => '∫',
        }
    }
}

/// True for a character of a name, number or unit.
pub fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c.is_ascii_digit() || c == '.' || c == '°'
}

/// True for the other characters that a row may hold.
pub fn is_symbol_char(c: char) -> bool {
    "+-*·×=:<>≤≥,%!".contains(c)
}

impl MathNode {
    /// The rows inside this node, in the order the caret visits them.
    pub fn parts(&self) -> Vec<(Part, &MathRow)> {
        match self {
            MathNode::Char(_) => Vec::new(),
            MathNode::Frac { num, den } => vec![(Part::Num, num), (Part::Den, den)],
            MathNode::Root { index, body } => {
                let index = index.iter().map(|row| (Part::Index, row));
                index.chain([(Part::Body, body)]).collect()
            }
            MathNode::Script { sup, sub } => {
                let sub = sub.iter().map(|row| (Part::Sub, row));
                let sup = sup.iter().map(|row| (Part::Sup, row));
                sub.chain(sup).collect()
            }
            MathNode::Paren(row) => vec![(Part::Paren, row)],
            MathNode::Unit(row) => vec![(Part::Unit, row)],
            MathNode::Big {
                op,
                var,
                from,
                to,
                body,
            } => {
                let limits = [(Part::From, from), (Part::To, to), (Part::Body, body)];
                match op {
                    BigOp::Sum => [(Part::Var, var)].into_iter().chain(limits).collect(),
                    // The variable of an integral is written last: ∫ f dx.
                    BigOp::Integral => limits.into_iter().chain([(Part::Var, var)]).collect(),
                }
            }
        }
    }

    pub fn part_mut(&mut self, part: Part) -> Option<&mut MathRow> {
        match (self, part) {
            (MathNode::Frac { num, .. }, Part::Num) => Some(num),
            (MathNode::Frac { den, .. }, Part::Den) => Some(den),
            (MathNode::Root { index, .. }, Part::Index) => index.as_mut(),
            (MathNode::Script { sub, .. }, Part::Sub) => sub.as_mut(),
            (MathNode::Script { sup, .. }, Part::Sup) => sup.as_mut(),
            (MathNode::Paren(row), Part::Paren) | (MathNode::Unit(row), Part::Unit) => Some(row),
            (MathNode::Big { var, .. }, Part::Var) => Some(var),
            (MathNode::Big { from, .. }, Part::From) => Some(from),
            (MathNode::Big { to, .. }, Part::To) => Some(to),
            (MathNode::Root { body, .. } | MathNode::Big { body, .. }, Part::Body) => Some(body),
            (
                MathNode::Char(_)
                | MathNode::Frac { .. }
                | MathNode::Root { .. }
                | MathNode::Script { .. }
                | MathNode::Paren(_)
                | MathNode::Unit(_)
                | MathNode::Big { .. },
                _,
            ) => None,
        }
    }

    /// The character, if this node is one.
    pub fn char(&self) -> Option<char> {
        match self {
            MathNode::Char(c) => Some(*c),
            MathNode::Frac { .. }
            | MathNode::Root { .. }
            | MathNode::Script { .. }
            | MathNode::Paren(_)
            | MathNode::Unit(_)
            | MathNode::Big { .. } => None,
        }
    }

    /// The character, if it can be part of a name, number or unit.
    pub fn word_char(&self) -> Option<char> {
        self.char().filter(|c| is_word_char(*c))
    }

    pub fn is_char(&self, c: char) -> bool {
        self.char() == Some(c)
    }
}

pub fn too_deep() -> MathError {
    let message = format!("This expression is nested more than {MAX_DEPTH} levels deep.");
    MathError::new(ErrorCode::TooComplex, message)
}

pub fn too_long() -> MathError {
    let message = format!("This expression is too long: the limit is {MAX_NODES} characters.");
    MathError::new(ErrorCode::TooComplex, message)
}

impl MathRow {
    /// An error if the tree is larger or deeper than the limits.
    pub fn check_limits(&self) -> Result<(), MathError> {
        self.count_nodes().map(|_| ())
    }

    /// The number of nodes at all levels. An error beyond the limits.
    pub fn count_nodes(&self) -> Result<usize, MathError> {
        self.count(0, MAX_DEPTH)
    }

    /// Adds this row's nodes to `count`. Stops at the depth limit, so it is safe
    /// on any tree.
    fn count(&self, count: usize, depth_left: usize) -> Result<usize, MathError> {
        let mut count = count + self.0.len();
        if count > MAX_NODES {
            return Err(too_long());
        }
        for (_, part) in self.0.iter().flat_map(MathNode::parts) {
            let depth_left = depth_left.checked_sub(1).ok_or_else(too_deep)?;
            count = part.count(count, depth_left)?;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(depth: usize) -> MathRow {
        (0..depth).fold(MathRow::default(), |row, _| {
            MathRow(vec![MathNode::Paren(row)])
        })
    }

    #[test]
    fn sec_05_limits_apply_to_any_tree() {
        assert_eq!(nested(MAX_DEPTH).check_limits(), Ok(()));
        assert_eq!(nested(MAX_DEPTH + 1).check_limits(), Err(too_deep()));
        let long = |n| MathRow(vec![MathNode::Char('1'); n]);
        assert_eq!(long(MAX_NODES).check_limits(), Ok(()));
        assert_eq!(long(MAX_NODES + 1).check_limits(), Err(too_long()));
    }
}
