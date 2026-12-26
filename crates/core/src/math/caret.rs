//! Places in a math tree: where the caret can stand, and what a selection
//! covers.

use std::ops::Range;

use super::tree::{MathRow, Part};

/// One step down the tree: into `part` of the node at `index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub index: usize,
    pub part: Part,
}

/// A place between two nodes: the way down to a row, and the number of nodes
/// before the caret in that row. The default is the start of the expression.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathCaret {
    pub path: Vec<Step>,
    pub index: usize,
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

    pub fn at_mut(&mut self, path: &[Step]) -> Option<&mut MathRow> {
        path.iter().try_fold(self, |row, step| {
            row.0.get_mut(step.index)?.part_mut(step.part)
        })
    }

    /// The place after everything.
    pub fn end(&self) -> MathCaret {
        MathCaret {
            path: Vec::new(),
            index: self.0.len(),
        }
    }

    /// True if the caret is a place in this tree.
    pub fn holds(&self, caret: &MathCaret) -> bool {
        self.at(&caret.path)
            .is_some_and(|row| caret.index <= row.0.len())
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

    /// The caret position after or before `at`. `None` at the ends.
    pub fn neighbor(&self, at: &MathCaret, forward: bool) -> Option<MathCaret> {
        let carets = self.carets();
        let here = carets.iter().position(|caret| caret == at)?;
        let there = if forward {
            here + 1
        } else {
            here.checked_sub(1)?
        };
        carets.get(there).cloned()
    }
}

/// What lies between two carets: the way to the innermost row that holds both,
/// and the nodes of it that are covered. A structure with only one of the carets
/// inside is covered whole.
pub fn between(a: &MathCaret, b: &MathCaret) -> (Vec<Step>, Range<usize>) {
    let pairs = a.path.iter().zip(&b.path);
    let shared = pairs.take_while(|(a, b)| a == b).count();
    let nodes = |caret: &MathCaret| match caret.path.get(shared) {
        Some(step) => step.index..step.index + 1,
        None => caret.index..caret.index,
    };
    let (a_nodes, b_nodes) = (nodes(a), nodes(b));
    let covered = a_nodes.start.min(b_nodes.start)..a_nodes.end.max(b_nodes.end);
    (a.path[..shared].to_vec(), covered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> MathRow {
        text.parse().unwrap()
    }

    #[test]
    fn mth_01_neighbors_visit_every_position_and_return() {
        let row = row("a/b+√[3](x_1^2)*(2{m})+∑(i;1;9;i)-∫(x;0;1;x)");
        let carets = row.carets();
        let mut at = MathCaret::default();
        for expected in &carets[1..] {
            at = row.neighbor(&at, true).unwrap();
            assert_eq!(at, *expected);
        }
        assert_eq!(at, row.end());
        assert_eq!(row.neighbor(&at, true), None);
        for expected in carets[..carets.len() - 1].iter().rev() {
            at = row.neighbor(&at, false).unwrap();
            assert_eq!(at, *expected);
        }
        assert_eq!(row.neighbor(&at, false), None);
    }

    #[test]
    fn mth_01_every_caret_leads_to_its_row_both_ways() {
        let mut row = row("a/b+√[3](x_1^2)*(2{m})+∑(i;1;9;i)-∫(x;0;1;x)");
        for caret in row.carets() {
            assert!(row.holds(&caret));
            let inner = row.at(&caret.path).cloned().unwrap();
            assert_eq!(row.at_mut(&caret.path), Some(&mut inner.clone()));
        }
    }

    #[test]
    fn edt_02_a_selection_covers_whole_structures() {
        let step = |index, part| Step { index, part };
        let caret = |path: &[Step], index| MathCaret {
            path: path.to_vec(),
            index,
        };
        // In a+b/c, from the denominator to the start.
        let den = caret(&[step(2, Part::Den)], 1);
        assert_eq!(between(&den, &caret(&[], 0)), (vec![], 0..3));
        assert_eq!(between(&caret(&[], 0), &den), (vec![], 0..3));
        let num = caret(&[step(2, Part::Num)], 0);
        assert_eq!(between(&num, &den), (vec![], 2..3));
        let den_start = caret(&[step(2, Part::Den)], 0);
        assert_eq!(between(&den_start, &den), (vec![step(2, Part::Den)], 0..1));
        assert_eq!(between(&den, &den), (vec![step(2, Part::Den)], 1..1));
    }
}
