//! What the document says about itself: its title and who is responsible for it, and
//! the headers and footers that show this (STY-03).

/// The most characters in one field.
pub const MAX_FIELD: usize = 200;

/// Every text is one line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Info {
    pub title: String,
    pub number: String,
    pub revision: String,
    pub author: String,
    pub checker: String,
    /// Typed by the author, so that the same document always gives the same PDF.
    pub date: String,
    /// The left, middle and right of the top of each page. They can hold `FIELDS`.
    pub header: [String; 3],
    /// The same for the bottom.
    pub footer: [String; 3],
}

/// What a header or footer can hold in place of a text that changes.
pub const FIELDS: [&str; 8] = [
    "{title}",
    "{number}",
    "{revision}",
    "{author}",
    "{checker}",
    "{date}",
    "{page}",
    "{pages}",
];

impl Info {
    /// The text of a header or footer on a page, counted from 1. Anything in braces
    /// that is not a field stays as it is, so that a mistake is seen.
    pub fn fill(&self, text: &str, page: usize, pages: usize) -> String {
        let mut filled = String::new();
        let mut rest = text;
        // In one pass, so that braces in a title are not taken for a field.
        while let Some(start) = rest.find('{') {
            filled.push_str(&rest[..start]);
            rest = &rest[start..];
            let field = FIELDS.iter().find(|field| rest.starts_with(**field));
            let Some(field) = field else {
                filled.push('{');
                rest = &rest[1..];
                continue;
            };
            match *field {
                "{title}" => filled.push_str(&self.title),
                "{number}" => filled.push_str(&self.number),
                "{revision}" => filled.push_str(&self.revision),
                "{author}" => filled.push_str(&self.author),
                "{checker}" => filled.push_str(&self.checker),
                "{date}" => filled.push_str(&self.date),
                "{page}" => filled.push_str(&page.to_string()),
                "{pages}" => filled.push_str(&pages.to_string()),
                other => filled.push_str(other),
            }
            rest = &rest[field.len()..];
        }
        filled + rest
    }

    /// The same with every text brought into its limits.
    pub fn cleaned(mut self) -> Info {
        let own = [
            &mut self.title,
            &mut self.number,
            &mut self.revision,
            &mut self.author,
            &mut self.checker,
            &mut self.date,
        ];
        for text in own
            .into_iter()
            .chain(&mut self.header)
            .chain(&mut self.footer)
        {
            *text = one_line(text, MAX_FIELD);
        }
        self
    }
}

/// The text without control characters or spaces around it, and not longer than `max`
/// characters.
pub fn one_line(text: &str, max: usize) -> String {
    let line: String = text.chars().filter(|c| !c.is_control()).collect();
    let short: String = line.trim().chars().take(max).collect();
    // The cut can leave a space at the end.
    short.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sty_03_fields_are_filled_in() {
        let info = Info {
            title: "Bracket {page}".into(),
            number: "C-12".into(),
            revision: "B".into(),
            author: "A".into(),
            checker: "C".into(),
            date: "2026-12-30".into(),
            ..Info::default()
        };
        for (text, expected) in [
            ("", ""),
            ("Page {page} of {pages}", "Page 3 of 12"),
            ("{title}", "Bracket {page}"),
            ("{number}{revision}, {date}", "C-12B, 2026-12-30"),
            ("{author}/{checker}", "A/C"),
            ("{é} {{page} {Page} {", "{é} {3 {Page} {"),
        ] {
            assert_eq!(info.fill(text, 3, 12), expected);
        }
        // Every field that is offered means something.
        for field in FIELDS {
            assert_ne!(info.fill(field, 3, 12), field);
        }
    }

    #[test]
    fn sty_03_a_field_is_one_short_line() {
        let info = Info {
            title: " a\nb\t ".into(),
            footer: ["é".repeat(300), String::new(), String::new()],
            ..Info::default()
        };
        let cleaned = info.cleaned();
        assert_eq!(cleaned.title, "ab");
        assert_eq!(cleaned.footer[0].chars().count(), MAX_FIELD);
        assert_eq!(cleaned.clone().cleaned(), cleaned);
    }
}
