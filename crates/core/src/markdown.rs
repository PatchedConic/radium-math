//! Reads and writes blocks as Markdown, the form they have on the clipboard
//! (TXT-05, EDT-04).
//!
//! Beyond standard Markdown: a line `$$…$$` is a math block in the text syntax
//! of `math::text`, `$…$` is the same inside text, and `<u>`, `<sub>`, `<sup>`, `<b>` and `<i>` are marks.
//! Anything the document model has no type for becomes plain text or is dropped
//! (SEC-12).

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::doc::{
    BlockKind, Format, Inline, MAX_HEADING_LEVEL, MAX_LIST_DEPTH, OBJECT, Run, Text, TextScript,
    is_link_address,
};
use crate::math::MathRow;

/// Turns Markdown into blocks. Never fails: text without any Markdown in it is
/// one or more paragraphs.
pub fn read(markdown: &str) -> Vec<BlockKind> {
    let mut blocks = Vec::new();
    let mut other = String::new();
    for line in markdown.lines() {
        match math_line(line) {
            Some(row) => {
                read_text(&std::mem::take(&mut other), &mut blocks);
                blocks.push(BlockKind::from(row));
            }
            None => {
                other.push_str(line);
                other.push('\n');
            }
        }
    }
    read_text(&other, &mut blocks);
    blocks
}

fn math_line(line: &str) -> Option<MathRow> {
    let math = line.trim().strip_prefix("$$")?.strip_suffix("$$")?;
    math.parse().ok()
}

/// Collects the blocks of a piece of Markdown without math.
struct Reader<'a> {
    blocks: &'a mut Vec<BlockKind>,
    runs: Vec<Run>,
    format: Format,
    /// What the next finished text becomes. After that, it is a paragraph.
    kind: BlockKind,
    /// The lists around this place: true for a numbered one.
    lists: Vec<bool>,
    in_code_block: bool,
}

fn read_text(markdown: &str, blocks: &mut Vec<BlockKind>) {
    let mut reader = Reader {
        blocks,
        runs: Vec::new(),
        format: Format::default(),
        kind: BlockKind::default(),
        lists: Vec::new(),
        in_code_block: false,
    };
    for event in Parser::new_ext(markdown, Options::ENABLE_MATH) {
        reader.event(event);
    }
    reader.finish(false);
}

impl Reader<'_> {
    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) if self.in_code_block => {
                // Each line of code is a paragraph of its own.
                for line in text.lines() {
                    self.push(line);
                    self.finish(false);
                }
            }
            Event::Text(text) => self.push(&text),
            Event::Code(text) => {
                self.format.code = true;
                self.push(&text);
                self.format.code = false;
            }
            Event::InlineHtml(html) => self.html(&html),
            Event::Html(html) => {
                self.push(html.trim_end());
                self.finish(false);
            }
            Event::SoftBreak => self.push(" "),
            Event::HardBreak => self.finish(false),
            Event::InlineMath(math) => self.math(&math, "$"),
            Event::DisplayMath(math) => self.math(&math, "$$"),
            // Not switched on in the options, or without a block type.
            Event::Rule | Event::FootnoteReference(_) | Event::TaskListMarker(_) => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Heading { level, .. } => {
                self.finish(false);
                let level = (level as u8).min(MAX_HEADING_LEVEL);
                let text = Text::default();
                self.kind = BlockKind::Heading { level, text };
            }
            Tag::List(first_number) => {
                self.finish(false);
                self.lists.push(first_number.is_some());
            }
            Tag::Item => {
                self.finish(false);
                let depth = self.lists.len().saturating_sub(1);
                self.kind = BlockKind::ListItem {
                    ordered: self.lists.last().copied().unwrap_or_default(),
                    depth: u8::try_from(depth).map_or(MAX_LIST_DEPTH, |d| d.min(MAX_LIST_DEPTH)),
                    text: Text::default(),
                };
            }
            Tag::CodeBlock(CodeBlockKind::Indented | CodeBlockKind::Fenced(_)) => {
                self.finish(false);
                self.in_code_block = true;
                self.format.code = true;
            }
            Tag::Strong => self.format.bold = true,
            Tag::Emphasis => self.format.italic = true,
            Tag::Link { dest_url, .. } => {
                let address = dest_url.into_string();
                self.format.link = Some(address).filter(|address| is_link_address(address));
            }
            // Of an image, the description stays.
            Tag::Paragraph
            | Tag::Image { .. }
            | Tag::BlockQuote(_)
            | Tag::HtmlBlock
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong => self.format.bold = false,
            TagEnd::Emphasis => self.format.italic = false,
            TagEnd::Link => self.format.link = None,
            // An item or heading without text is a block too.
            TagEnd::Item | TagEnd::Heading(_) => self.finish(true),
            TagEnd::List(_) => {
                self.lists.pop();
            }
            TagEnd::CodeBlock => {
                self.in_code_block = false;
                self.format.code = false;
            }
            TagEnd::Paragraph => self.finish(false),
            TagEnd::Image
            | TagEnd::BlockQuote(_)
            | TagEnd::HtmlBlock
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    fn html(&mut self, html: &str) {
        match html {
            "<u>" => self.format.underline = true,
            "</u>" => self.format.underline = false,
            "<b>" => self.format.bold = true,
            "</b>" => self.format.bold = false,
            "<i>" => self.format.italic = true,
            "</i>" => self.format.italic = false,
            "<sub>" => self.format.script = Some(TextScript::Sub),
            "<sup>" => self.format.script = Some(TextScript::Super),
            "</sub>" | "</sup>" => self.format.script = None,
            // As text, it is harmless, and nothing the user wrote is lost.
            _ => self.push(html),
        }
    }

    /// Math inside text. What is not in our syntax, such as LaTeX, stays as text.
    fn math(&mut self, math: &str, sign: &str) {
        match math.parse::<MathRow>() {
            Ok(row) if !row.0.is_empty() => {
                let inline = Some(Inline::Math(row));
                let format = Format {
                    inline,
                    ..self.format.clone()
                };
                let text = OBJECT.to_string();
                self.runs.push(Run { text, format });
            }
            Ok(_) | Err(_) => self.push(&format!("{sign}{math}{sign}")),
        }
    }

    fn push(&mut self, text: &str) {
        self.runs.push(Run {
            text: text.to_owned(),
            format: self.format.clone(),
        });
    }

    /// Ends the block. Without text, there is one only for an item or heading
    /// that is `complete`.
    fn finish(&mut self, complete: bool) {
        let text = Text::new(std::mem::take(&mut self.runs));
        let is_paragraph = matches!(self.kind, BlockKind::Paragraph(_));
        if text.is_empty() && (is_paragraph || !complete) {
            // An item that begins with a nested list is a block without text.
            return;
        }
        let mut kind = std::mem::take(&mut self.kind);
        if let Some(empty) = kind.text_mut() {
            *empty = text;
        }
        self.blocks.push(kind);
        // Marks do not reach into the next block, unless it is code.
        self.format = Format {
            code: self.in_code_block,
            ..Format::default()
        };
    }
}

/// Writes blocks as Markdown.
pub fn write(blocks: &[BlockKind]) -> String {
    let mut out = String::new();
    // The number of the last item at each depth of the list.
    let mut counts: Vec<(bool, u32)> = Vec::new();
    let mut after_item = false;
    for block in blocks {
        let is_item = matches!(block, BlockKind::ListItem { .. });
        if !out.is_empty() {
            out.push_str(if is_item && after_item { "\n" } else { "\n\n" });
        }
        if !is_item {
            counts.clear();
        }
        after_item = is_item;
        match block {
            BlockKind::Heading { level, text } => {
                out.push_str(&"#".repeat(usize::from(*level)));
                out.push(' ');
                write_text(text, &mut out);
            }
            BlockKind::Paragraph(text) => write_text(text, &mut out),
            BlockKind::ListItem {
                ordered,
                depth,
                text,
            } => {
                // An item can be only one level deeper than the one before it.
                let depth = usize::from(*depth).min(counts.len());
                counts.truncate(depth + 1);
                if counts.last().is_none_or(|(same, _)| same != ordered) || counts.len() <= depth {
                    counts.truncate(depth);
                    counts.push((*ordered, 0));
                }
                let number = counts.last_mut().map_or(1, |(_, number)| {
                    *number += 1;
                    *number
                });
                out.push_str(&"    ".repeat(depth));
                if *ordered {
                    out.push_str(&format!("{number}. "));
                } else {
                    out.push_str("- ");
                }
                write_text(text, &mut out);
            }
            BlockKind::Math { row, .. } => out.push_str(&format!("$${row}$$")),
            // Text cannot hold the image. Other programs see where it was.
            BlockKind::Image { caption, .. } => {
                out.push_str("![");
                write_text(caption, &mut out);
                out.push_str("]()");
            }
        }
    }
    out
}

fn write_text(text: &Text, out: &mut String) {
    let start = out.len();
    for run in text.runs() {
        write_run(run, start, out);
    }
}

fn write_run(run: &Run, start: usize, out: &mut String) {
    let Format {
        bold,
        italic,
        underline,
        code,
        script,
        link,
        inline,
    } = &run.format;
    // `**` works only beside letters, and not beside another `*`.
    let edge = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let stars = !code
        && edge(run.text.chars().next())
        && edge(run.text.chars().next_back())
        && !out[start..].ends_with('*');
    let mut marks: Vec<(&str, &str)> = Vec::new();
    if link.is_some() {
        marks.push(("[", ""));
    }
    if *underline {
        marks.push(("<u>", "</u>"));
    }
    match script {
        Some(TextScript::Sub) => marks.push(("<sub>", "</sub>")),
        Some(TextScript::Super) => marks.push(("<sup>", "</sup>")),
        None => {}
    }
    match (bold, stars) {
        (true, true) => marks.push(("**", "**")),
        (true, false) => marks.push(("<b>", "</b>")),
        (false, _) => {}
    }
    match (italic, stars) {
        (true, true) => marks.push(("*", "*")),
        (true, false) => marks.push(("<i>", "</i>")),
        (false, _) => {}
    }
    for (open, _) in &marks {
        out.push_str(open);
    }
    if let Some(inline) = inline {
        let text = match inline {
            Inline::Math(row) => format!("${row}$"),
            // Read back, this is only text: other programs use braces too.
            Inline::Value(name) => format!("{{{name}}}"),
            // `numbering::spelled_out` replaces these before.
            Inline::Reference(_) => "?".to_owned(),
        };
        out.push_str(&text.repeat(run.text.chars().count()));
    } else if *code {
        write_code(&run.text, out);
    } else {
        write_plain(&run.text, start, out);
    }
    for (_, close) in marks.iter().rev() {
        out.push_str(close);
    }
    if let Some(address) = link {
        let address = address.replace('&', "\\&").replace('*', "\\*");
        out.push_str(&format!("](<{address}>)"));
    }
}

/// Code cannot hold escapes. Its fence is longer than any row of ` in it.
fn write_code(code: &str, out: &mut String) {
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    // One space at each end is removed when it is read, if both are there.
    let is_edge = |c: char| c == '`' || c == ' ';
    let is_blank = code.chars().all(|c| c == ' ');
    let pad = if code.starts_with(is_edge) || code.ends_with(is_edge) {
        if is_blank { "" } else { " " }
    } else {
        ""
    };
    out.push_str(&format!("{fence}{pad}{code}{pad}{fence}"));
}

/// Writes text, with a backslash before what would otherwise be Markdown.
/// `start` is where the block's text begins in `out`.
fn write_plain(text: &str, start: usize, out: &mut String) {
    for (at, c) in text.char_indices() {
        let written = &out[start..];
        let before = written.chars().next_back();
        let rest = &text[at + c.len_utf8()..];
        let after = rest.chars().next();
        // A tab may be written as `&#9;`, which is not a space to Markdown.
        let is_space = |c: Option<char>| c.is_none_or(|c| c != '\t' && c.is_whitespace());
        if c == '\t' {
            // Markdown drops spaces and tabs at the edges of a block, or reads code.
            let is_inside = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
            let is_plain = is_inside(before) && is_inside(after);
            out.push_str(if is_plain { "\t" } else { "&#9;" });
            continue;
        }
        // Digits at the start of a block, as in `1. `.
        let after_number =
            !written.is_empty() && written.chars().all(|digit| digit.is_ascii_digit());
        let escape = match c {
            '\\' | '`' | '[' | ']' | '$' => true,
            '*' => written.is_empty() || !(is_space(before) && is_space(after)),
            // Inside a name, as in sigma_max, it means nothing.
            '_' => {
                let is_letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                !(is_letter(before) && is_letter(after))
            }
            '<' => !is_space(after),
            '&' => rest.contains(';'),
            '#' | '-' | '+' | '>' | '~' | '=' => written.is_empty(),
            '.' | ')' => after_number,
            _ => false,
        };
        if escape {
            out.push('\\');
        }
        out.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn plain(text: &str) -> BlockKind {
        BlockKind::Paragraph(Text::plain(text))
    }

    /// Shows each block on a line, with the marks of each run in brackets.
    fn shown(markdown: &str) -> Vec<String> {
        let run = |run: &Run| {
            let f = &run.format;
            let mut marks = String::new();
            for (on, name) in [
                (f.bold, 'b'),
                (f.italic, 'i'),
                (f.underline, 'u'),
                (f.code, 'c'),
                (f.script == Some(TextScript::Sub), '_'),
                (f.script == Some(TextScript::Super), '^'),
            ] {
                marks.extend(on.then_some(name));
            }
            marks.push_str(f.link.as_deref().unwrap_or_default());
            if marks.is_empty() {
                run.text.clone()
            } else {
                format!("[{marks}:{}]", run.text)
            }
        };
        let text = |text: &Text| text.runs().iter().map(run).collect::<String>();
        let block = |kind: &BlockKind| match kind {
            BlockKind::Heading { level, text: t } => format!("h{level} {}", text(t)),
            BlockKind::Paragraph(t) => text(t),
            BlockKind::ListItem {
                ordered,
                depth,
                text: t,
            } => format!("{}{depth} {}", if *ordered { "n" } else { "-" }, text(t)),
            BlockKind::Math { row, .. } => format!("${row}"),
            BlockKind::Image { .. } => unreachable!("Markdown gives no images"),
        };
        read(markdown).iter().map(block).collect()
    }

    #[test]
    fn txt_05_markdown_becomes_blocks() {
        let markdown = "# Title\n\nSome **bold**, *italic* and `code`\nwrapped.\n\n\
                        ##### Deep\n- one\n  1. nested\n- two\n\n[site](https://a.b) end";
        assert_eq!(
            shown(markdown),
            [
                "h1 Title",
                "Some [b:bold], [i:italic] and [c:code] wrapped.",
                "h4 Deep",
                "-0 one",
                "n1 nested",
                "-0 two",
                "[https://a.b:site] end",
            ]
        );
        assert_eq!(shown("a <u>b</u><sub>c</sub>"), ["a [u:b][_:c]"]);
        assert_eq!(shown("```rust\nlet a;\n\nb\n```"), ["[c:let a;]", "[c:b]"]);
        assert_eq!(shown("- a\n\n  more\n- "), ["-0 a", "more", "-0 "]);
        assert_eq!(shown(""), [""; 0]);
    }

    #[test]
    fn edt_04_math_lines_become_math() {
        let shown = shown("Stress:\n$$σ:=F/A$$\nand\n\n  $$σ=$$  \n");
        assert_eq!(shown, ["Stress:", "$σ:=F/A", "and", "$σ="]);
        // Not our syntax, so it stays text.
        assert_eq!(
            super::tests::shown("$$\\frac{a}{b}$$"),
            ["$$\\frac{a}{b}$$"]
        );
    }

    #[test]
    fn sec_12_pasted_content_is_reduced_to_the_model() {
        // Addresses that are not allowed lose the link, and keep the text.
        assert_eq!(shown("[x](javascript:alert(1))"), ["x"]);
        assert_eq!(shown("[x](file:///etc/passwd)"), ["x"]);
        assert_eq!(shown("![alt](https://a.b/c.png)"), ["alt"]);
        // Other HTML is text.
        assert_eq!(shown("a <script>b</script>"), ["a <script>b</script>"]);
        assert_eq!(shown("<div onclick=x>\n"), ["<div onclick=x>"]);
        assert_eq!(shown("a\u{0}b\u{7}"), ["ab"]);
        assert_eq!(shown("> quoted\n\n---\n\nb"), ["quoted", "b"]);
        // Very deep lists stop at the limit.
        let deep: Vec<_> = (0..20).map(|i| format!("{}- x", "  ".repeat(i))).collect();
        let blocks = read(&deep.join("\n"));
        assert_eq!(blocks.len(), 20);
        for block in &blocks {
            let BlockKind::ListItem { depth, .. } = block else {
                panic!("{block:?}")
            };
            assert!(*depth <= MAX_LIST_DEPTH);
        }
    }

    #[test]
    fn edt_04_blocks_are_written_as_plain_markdown() {
        let item = |ordered, depth, text| BlockKind::ListItem {
            ordered,
            depth,
            text: Text::plain(text),
        };
        let blocks = [
            BlockKind::Heading {
                level: 2,
                text: Text::plain("Loads"),
            },
            plain("Use sigma_max * 2 < 3, 4 - 1."),
            item(true, 0, "a"),
            item(true, 0, "b"),
            item(false, 1, "c"),
            item(true, 0, "d"),
            BlockKind::from("F:=2{kN}".parse::<MathRow>().unwrap()),
        ];
        let expected = "## Loads\n\nUse sigma_max * 2 < 3, 4 - 1.\n\n1. a\n2. b\n    - c\n3. d\n\n\
                        $$F:=2{kN}$$";
        assert_eq!(write(&blocks), expected);
        assert_eq!(read(expected), blocks);
        for (text, written) in [
            ("# no", "\\# no"),
            ("1. no", "1\\. no"),
            ("*no*", "\\*no\\*"),
            ("$$x$$", "\\$\\$x\\$\\$"),
        ] {
            assert_eq!(write(&[plain(text)]), written);
        }
    }

    #[test]
    fn txt_03_math_in_text_is_read_and_other_dollar_signs_stay() {
        let read_text = |markdown: &str| read(markdown)[0].text().unwrap().clone();
        let text = read_text("The stress $σ=F/A$ is low.");
        assert_eq!(text.to_string(), "The stress \u{FFFC} is low.");
        assert_eq!(text.runs()[1].format.inline, Inline::math("σ=F/A"));
        for same in ["It costs $5 and $6.", "$\\frac{a}{b}$", "a {MS} b"] {
            assert_eq!(read_text(same), Text::plain(same));
        }
    }

    fn any_text() -> impl Strategy<Value = Text> {
        let format = (
            any::<(bool, bool, bool, bool)>(),
            prop::sample::select(vec![None, Some(TextScript::Sub), Some(TextScript::Super)]),
            prop::option::weighted(0.2, Just("https://a.b/c(d)?e=1&copy;*f*_g_".to_owned())),
        );
        let format = format.prop_map(|((bold, italic, underline, code), script, link)| Format {
            bold,
            italic,
            underline,
            code,
            script,
            link,
            inline: None,
        });
        let format = prop_oneof![Just(Format::default()), format];
        let run = ("[a1*_`#. \t<>&;$~+()\\[\\]\\\\é=-]{1,8}", format)
            .prop_map(|(text, format)| Run { text, format });
        let math = prop::sample::select(vec!["σ=F/A", "x_1*y_2^(a+b)", "2{kN}<3"]);
        let math = (math, any::<bool>()).prop_map(|(math, bold)| Run {
            text: OBJECT.to_string(),
            format: Format {
                bold,
                inline: Inline::math(math),
                ..Format::default()
            },
        });
        // Letters after it, because $a$$b$ and $a$1 are not math in Markdown.
        let math = math.prop_map(|math| {
            vec![
                math,
                Run {
                    text: "m".into(),
                    format: Format::default(),
                },
            ]
        });
        let run = prop_oneof![5 => run.prop_map(|run| vec![run]), 1 => math];
        // The edges are letters: Markdown drops spaces there.
        prop::collection::vec(run, 0..4).prop_map(|runs| {
            let mut runs = runs.concat();
            let end = |text: &str| Run {
                text: text.to_owned(),
                format: Format::default(),
            };
            runs.push(end("z"));
            if runs[0].text.starts_with(' ') {
                runs.insert(0, end("a"));
            }
            Text::new(runs)
        })
    }

    fn any_block() -> impl Strategy<Value = BlockKind> {
        prop_oneof![
            any_text().prop_map(BlockKind::Paragraph),
            (1..=4u8, any_text()).prop_map(|(level, text)| BlockKind::Heading { level, text }),
            any_text().prop_map(|text| BlockKind::ListItem {
                ordered: true,
                depth: 0,
                text
            }),
            any_text().prop_map(|text| BlockKind::ListItem {
                ordered: false,
                depth: 0,
                text
            }),
            prop::sample::select(vec!["x:=(a+b)/2", "x=", "5{kN}*y_1^2="])
                .prop_map(|math| BlockKind::from(math.parse::<MathRow>().unwrap())),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1500))]
        #[test]
        fn edt_04_written_blocks_are_read_back(
            blocks in prop::collection::vec(any_block(), 0..5)
        ) {
            let markdown = write(&blocks);
            prop_assert_eq!(read(&markdown), blocks, "{}", markdown);
        }

        #[test]
        fn sec_12_any_text_can_be_pasted(text in "[-ab #*_`<>/u&;:$\\[\\]()!0-9.\\n\\\\\\PC]{0,80}") {
            for block in read(&text) {
                if let Some(text) = block.text() {
                    prop_assert_eq!(&Text::new(text.runs().to_vec()), text);
                }
            }
        }
    }
}
