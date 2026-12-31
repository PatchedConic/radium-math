//! The numbers of list items, sections, equations and figures (STY-04, IMG-02), and what
//! the references to them show. They follow from the document, so they are never saved
//! (FIL-03).

use std::collections::{BTreeSet, HashMap};

use crate::design::Numbering;
use crate::doc::{Block, BlockId, BlockKind, Document, Inline, MAX_HEADING_LEVEL, OBJECT, Text};

/// What core has numbered in one block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Numbers {
    /// Drawn with the block: `3.`, `1.2`, `(3)` or `Figure 3:`.
    pub own: Option<String>,
    pub references: References,
}

/// What references show, in the order of their targets, so that they are found fast even
/// in a hostile file. `None` if the target has no number, or is gone.
pub type References = Vec<(BlockId, Option<String>)>;

/// What a reference to this block shows.
pub fn name_of(references: &[(BlockId, Option<String>)], id: BlockId) -> Option<&str> {
    let place = references.binary_search_by_key(&id, |(id, _)| *id).ok()?;
    references[place].1.as_deref()
}

/// Something that a reference can lead to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub id: BlockId,
    /// What the reference shows, such as `Figure 3`.
    pub name: String,
    /// The heading, equation or caption itself.
    pub text: String,
}

/// Counts from the top of the document.
struct Counter {
    numbering: Numbering,
    sections: [u32; MAX_HEADING_LEVEL as usize],
    equations: u32,
    figures: u32,
}

impl Counter {
    fn new(numbering: Numbering) -> Counter {
        Counter {
            numbering,
            sections: [0; MAX_HEADING_LEVEL as usize],
            equations: 0,
            figures: 0,
        }
    }

    /// The number drawn with a block, and the text of a reference to it.
    fn count(&mut self, block: &Block) -> Option<(String, String)> {
        // No number may be missing in the export.
        if block.is_excluded {
            return None;
        }
        match &block.kind {
            BlockKind::Heading { level, .. } => {
                let depth = usize::from(level.checked_sub(self.numbering.sections?)?);
                *self.sections.get_mut(depth)? += 1;
                self.sections[depth + 1..].fill(0);
                let parts = self.sections[..=depth].iter().map(u32::to_string);
                let number = parts.collect::<Vec<_>>().join(".");
                let name = format!("Section {number}");
                Some((number, name))
            }
            BlockKind::Math { row, style, .. }
                if self.numbering.equations && !style.is_unnumbered && !row.0.is_empty() =>
            {
                self.equations += 1;
                let number = format!("({})", self.equations);
                let name = format!("Equation {number}");
                Some((number, name))
            }
            // Without a caption there is no place for the number.
            BlockKind::Image { caption, .. } if self.numbering.figures && !caption.is_empty() => {
                self.figures += 1;
                let name = format!("Figure {}", self.figures);
                Some((format!("{name}:"), name))
            }
            BlockKind::Math { .. }
            | BlockKind::Image { .. }
            | BlockKind::Paragraph(_)
            | BlockKind::ListItem { .. } => None,
        }
    }
}

/// The numbers of every block, in order.
pub fn numbers(doc: &Document) -> Vec<Numbers> {
    let mut counter = Counter::new(doc.design.numbering);
    let mut names = HashMap::new();
    let mut found: Vec<Numbers> = Vec::with_capacity(doc.blocks.len());
    for (block, item) in doc.blocks.iter().zip(doc.list_numbers()) {
        let mut own = item.map(|number| format!("{number}."));
        if let Some((number, name)) = counter.count(block) {
            own = Some(number);
            names.insert(block.id, name);
        }
        let references = Vec::new();
        found.push(Numbers { own, references });
    }
    // A reference can stand above its target.
    for (block, numbers) in doc.blocks.iter().zip(&mut found) {
        let targets = block.kind.text().into_iter().flat_map(Text::references);
        let targets: BTreeSet<BlockId> = targets.collect();
        let named = targets.into_iter().map(|id| (id, names.get(&id).cloned()));
        numbers.references = named.collect();
    }
    found
}

/// Everything that has a number, except list items.
pub fn targets(doc: &Document) -> Vec<Target> {
    let mut counter = Counter::new(doc.design.numbering);
    let target = |block: &std::sync::Arc<Block>| {
        let (_, name) = counter.count(block)?;
        let text = match (block.kind.text(), block.kind.math()) {
            (Some(text), _) => text.to_string().replace(OBJECT, "…"),
            (None, Some(row)) => row.to_string(),
            (None, None) => String::new(),
        };
        let id = block.id;
        Some(Target { id, name, text })
    };
    doc.blocks.iter().filter_map(target).collect()
}

/// How many references in the export show no number.
pub fn broken_references(doc: &Document) -> usize {
    let numbers = numbers(doc);
    let exported = doc.blocks.iter().zip(&numbers);
    let exported = exported.filter(|(block, _)| !block.is_excluded);
    let references = exported.flat_map(|(_, numbers)| &numbers.references);
    references.filter(|(_, name)| name.is_none()).count()
}

/// The text with words in place of its references, for other programs.
pub fn spelled_out(text: &Text, references: &[(BlockId, Option<String>)]) -> Text {
    let mut result = Text::default();
    let mut start = 0;
    for run in text.runs() {
        let end = start + run.text.len();
        let mut part = text.slice(start..end);
        if let Some(Inline::Reference(id)) = run.format.inline {
            let name = name_of(references, id).unwrap_or("?");
            let mut format = run.format.clone();
            format.inline = None;
            let count = run.text.chars().count();
            part = Text::with_format(&name.repeat(count), format);
        }
        result = result.replace(result.len()..result.len(), part);
        start = end;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Format, MathStyle, Settings};
    use crate::math::MathRow;

    fn heading(level: u8) -> BlockKind {
        let text = Text::plain("h");
        BlockKind::Heading { level, text }
    }

    fn math(text: &str) -> BlockKind {
        BlockKind::from(text.parse::<MathRow>().unwrap())
    }

    fn reference(id: BlockId) -> BlockKind {
        let format = Format {
            inline: Some(Inline::Reference(id)),
            ..Format::default()
        };
        BlockKind::Paragraph(Text::with_format("\u{FFFC}", format))
    }

    fn document(kinds: Vec<BlockKind>, equations: bool, sections: Option<u8>) -> Document {
        let mut doc = Document::new(Settings::default(), kinds);
        doc.design.numbering = Numbering {
            equations,
            sections,
            ..Numbering::default()
        };
        doc
    }

    fn own(doc: &Document) -> Vec<String> {
        let numbers = numbers(doc).into_iter();
        numbers.map(|n| n.own.unwrap_or_default()).collect()
    }

    #[test]
    fn sty_04_sections_are_numbered_by_level() {
        let kinds = [1, 2, 2, 3, 1, 3, 2].map(heading).to_vec();
        let doc = document(kinds.clone(), false, Some(1));
        let expected = ["1", "1.1", "1.2", "1.2.1", "2", "2.0.1", "2.1"];
        assert_eq!(own(&doc), expected);
        // Heading 1 can be the title of the document.
        let doc = document(kinds.clone(), false, Some(2));
        assert_eq!(own(&doc), ["", "1", "2", "2.1", "", "2.2", "3"]);
        assert_eq!(own(&document(kinds, true, None)).concat(), "");
    }

    #[test]
    fn sty_04_single_equations_can_have_no_number() {
        let mut silent = math("b:=2");
        if let BlockKind::Math { style, .. } = &mut silent {
            *style = MathStyle {
                is_unnumbered: true,
                ..MathStyle::default()
            };
        }
        let kinds = vec![math("a:=1"), silent, math(""), math("c:=3")];
        assert_eq!(
            own(&document(kinds.clone(), true, None)),
            ["(1)", "", "", "(2)"]
        );
        assert_eq!(own(&document(kinds, false, None)).concat(), "");
    }

    #[test]
    fn sty_04_references_follow_their_targets() {
        let kinds = vec![heading(1), math("a:=1"), math("b:=2"), math("x")];
        let mut doc = document(kinds, true, Some(1));
        let ids: Vec<_> = doc.blocks.iter().map(|block| block.id).collect();
        for id in [ids[0], ids[2]] {
            let block = doc.new_block(reference(id));
            doc.blocks.insert(0, block);
        }
        let shown = |doc: &Document| {
            let numbers = numbers(doc);
            let first_two = numbers[..2].iter().flat_map(|n| n.references.clone());
            let names = first_two.map(|(_, name)| name.unwrap_or("?".into()));
            names.collect::<Vec<_>>()
        };
        assert_eq!(shown(&doc), ["Equation (2)", "Section 1"]);
        doc.blocks.swap(3, 4);
        assert_eq!(shown(&doc), ["Equation (1)", "Section 1"]);
        assert_eq!(broken_references(&doc), 0);
        doc.blocks.remove(3);
        assert_eq!(shown(&doc), ["?", "Section 1"]);
        assert_eq!(broken_references(&doc), 1);
        let targets = targets(&doc);
        let names: Vec<_> = targets.iter().map(|t| (&*t.name, &*t.text)).collect();
        let expected = [
            ("Section 1", "h"),
            ("Equation (1)", "a:=1"),
            ("Equation (2)", "x"),
        ];
        assert_eq!(names, expected);
    }

    #[test]
    fn sec_05_many_references_are_found_fast() {
        let kinds = (0..20_000).map(|_| reference(BlockId(1)));
        let mut doc = document(kinds.collect(), false, Some(1));
        doc.blocks[0] = doc.new_block(heading(1));
        // Each leads somewhere else.
        for index in 1..doc.blocks.len() {
            let target = reference(doc.blocks[index - 1].id);
            std::sync::Arc::make_mut(&mut doc.blocks[index]).kind = target;
        }
        let start = std::time::Instant::now();
        let mut all: References = Vec::new();
        numbers(&doc)
            .into_iter()
            .for_each(|n| all.extend(n.references));
        all.sort();
        for block in &doc.blocks {
            block.kind.text().map(|text| spelled_out(text, &all));
        }
        assert!(start.elapsed().as_secs() < 5);
    }

    #[test]
    fn edt_04_other_programs_get_the_words_of_a_reference() {
        let kind = reference(BlockId(7));
        let text = kind.text().unwrap();
        let text = Text::plain("see ").replace(4..4, text.clone());
        let known = [(BlockId(7), Some("Figure 2".to_owned()))];
        assert_eq!(spelled_out(&text, &known), Text::plain("see Figure 2"));
        assert_eq!(spelled_out(&text, &[]), Text::plain("see ?"));
    }
}
