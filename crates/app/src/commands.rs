//! What the user can ask for. One table gives the menus, the names and the
//! keyboard shortcuts, so that everything in a menu can be reached from the
//! keyboard (EDT-06).

use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use radium_core::calc::UnitSystem;
use radium_core::edit::{Mark, TextKind};
use radium_core::math::Template;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    New,
    Open,
    Save,
    SaveAs,
    /// Opens the document that teaches the app.
    Tutorial,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Mark(Mark),
    Kind(TextKind),
    Indent {
        deeper: bool,
    },
    InsertMath,
    InsertTemplate(Template),
    /// Asks for an image file.
    InsertImage,
    /// Asks for the size and place of the image at the caret.
    ImageStyle,
    /// Asks for math or a live value to stand in the text.
    EditInline,
    /// Asks for the section, equation or figure that a reference leads to.
    EditReference,
    /// Asks for the address of a link.
    EditLink,
    /// Opens the link at the caret in the browser.
    OpenLink,
    Units(UnitSystem),
    /// Asks for the number format of the document.
    Numbers,
    /// Asks what is numbered.
    Numbering,
    /// Gives the selected math a number, or takes it away.
    NumberEquation,
    /// Asks for the comment of the equation at the caret.
    EditComment,
    /// Starts a new page at the caret, or takes the page break there away.
    PageBreak,
    /// Hides or shows the section with the caret.
    Collapse,
    /// Leaves the selected blocks out of the export, or not.
    Exclude,
    /// Writes the pages to a PDF file.
    Export,
    /// Shows the pages as they will be printed, or goes back to editing.
    Preview,
    /// Asks for the paper and the margins.
    PageSetup,
    /// The title and other metadata, headers and footers.
    Info,
    /// Asks for the look of the whole document.
    Theme,
    /// Shows or hides the list of checks.
    Checks,
    /// Shows or hides the substituted values of the selected math.
    ShowWork,
    /// Asks for the number format of the selected math.
    BlockNumbers,
    MoveBlocks {
        down: bool,
    },
    DeleteBlocks,
}

#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub command: Command,
    pub name: &'static str,
    pub shortcut: Option<KeyboardShortcut>,
    /// What to type in math instead of using the menu.
    pub typed: Option<&'static str>,
}

pub struct Menu {
    pub title: &'static str,
    /// Groups of entries, with a line between them.
    pub groups: &'static [&'static [Entry]],
}

/// Ctrl, or Command on a Mac.
const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CTRL_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

const fn entry(command: Command, name: &'static str, modifiers: Modifiers, key: Key) -> Entry {
    Entry {
        command,
        name,
        shortcut: Some(KeyboardShortcut::new(modifiers, key)),
        typed: None,
    }
}

const fn template(template: Template, name: &'static str, typed: &'static str) -> Entry {
    Entry {
        command: Command::InsertTemplate(template),
        name,
        shortcut: None,
        typed: Some(typed),
    }
}

use Command as C;

pub const MENUS: [Menu; 5] = [
    Menu {
        title: "File",
        groups: &[
            &[
                entry(C::New, "New", CTRL, Key::N),
                entry(C::Open, "Open…", CTRL, Key::O),
            ],
            &[
                entry(C::Save, "Save", CTRL, Key::S),
                entry(C::SaveAs, "Save as…", CTRL_SHIFT, Key::S),
            ],
            &[
                entry(C::Preview, "Page preview", CTRL, Key::P),
                entry(C::Export, "Export to PDF…", CTRL_SHIFT, Key::E),
            ],
            &[entry(C::Tutorial, "Tutorial", Modifiers::NONE, Key::F1)],
            &[entry(C::Quit, "Quit", CTRL, Key::Q)],
        ],
    },
    Menu {
        title: "Edit",
        groups: &[
            &[
                entry(C::Undo, "Undo", CTRL, Key::Z),
                entry(C::Redo, "Redo", CTRL_SHIFT, Key::Z),
            ],
            &[
                entry(C::Cut, "Cut", CTRL, Key::X),
                entry(C::Copy, "Copy", CTRL, Key::C),
                entry(C::Paste, "Paste", CTRL, Key::V),
            ],
            &[entry(C::SelectAll, "Select all", CTRL, Key::A)],
            &[
                entry(
                    C::MoveBlocks { down: false },
                    "Move block up",
                    Modifiers::ALT,
                    Key::ArrowUp,
                ),
                entry(
                    C::MoveBlocks { down: true },
                    "Move block down",
                    Modifiers::ALT,
                    Key::ArrowDown,
                ),
                entry(C::DeleteBlocks, "Delete block", CTRL_SHIFT, Key::K),
            ],
            &[
                entry(C::Collapse, "Collapse this section", CTRL_ALT, Key::H),
                entry(C::Exclude, "Leave out of the export", CTRL_ALT, Key::L),
            ],
        ],
    },
    Menu {
        title: "Insert",
        groups: &[
            &[
                entry(C::InsertMath, "Math", CTRL, Key::M),
                entry(C::EditInline, "Math in text…", CTRL_SHIFT, Key::M),
                entry(C::EditReference, "Reference…", CTRL_SHIFT, Key::R),
                entry(C::EditLink, "Link…", CTRL, Key::K),
                entry(C::OpenLink, "Open link", CTRL_SHIFT, Key::O),
            ],
            &[
                entry(C::InsertImage, "Image…", CTRL_SHIFT, Key::I),
                entry(C::PageBreak, "Page break", CTRL, Key::Enter),
            ],
            &[
                template(Template::Fraction, "Fraction", "/"),
                template(Template::Power, "Power", "^"),
                template(Template::Subscript, "Subscripted name", "_"),
                template(Template::Parentheses, "Parentheses", "("),
                template(Template::SquareRoot, "Square root", "sqrt("),
                template(Template::CubeRoot, "Cube root", "cbrt("),
                template(Template::Root, "Other root", "nthroot("),
                template(Template::Sum, "Sum", "sum("),
                template(Template::Integral, "Integral", "int("),
                template(Template::Unit, "Unit", "Space"),
            ],
        ],
    },
    Menu {
        title: "Format",
        groups: &[
            &[
                entry(C::Mark(Mark::Bold), "Bold", CTRL, Key::B),
                entry(C::Mark(Mark::Italic), "Italic", CTRL, Key::I),
                entry(C::Mark(Mark::Underline), "Underline", CTRL, Key::U),
                entry(C::Mark(Mark::Code), "Code", CTRL, Key::E),
                entry(C::Mark(Mark::Subscript), "Subscript", CTRL, Key::Comma),
                entry(C::Mark(Mark::Superscript), "Superscript", CTRL, Key::Period),
            ],
            &[
                entry(
                    C::Kind(TextKind::Paragraph),
                    "Paragraph",
                    CTRL_ALT,
                    Key::Num0,
                ),
                entry(
                    C::Kind(TextKind::Heading(1)),
                    "Heading 1",
                    CTRL_ALT,
                    Key::Num1,
                ),
                entry(
                    C::Kind(TextKind::Heading(2)),
                    "Heading 2",
                    CTRL_ALT,
                    Key::Num2,
                ),
                entry(
                    C::Kind(TextKind::Heading(3)),
                    "Heading 3",
                    CTRL_ALT,
                    Key::Num3,
                ),
                entry(
                    C::Kind(TextKind::Heading(4)),
                    "Heading 4",
                    CTRL_ALT,
                    Key::Num4,
                ),
            ],
            &[
                entry(
                    C::Kind(TextKind::List { ordered: false }),
                    "Bulleted list",
                    CTRL_ALT,
                    Key::B,
                ),
                entry(
                    C::Kind(TextKind::List { ordered: true }),
                    "Numbered list",
                    CTRL_ALT,
                    Key::N,
                ),
                entry(
                    C::Indent { deeper: true },
                    "Indent list item",
                    CTRL,
                    Key::CloseBracket,
                ),
                entry(
                    C::Indent { deeper: false },
                    "Outdent list item",
                    CTRL,
                    Key::OpenBracket,
                ),
            ],
            &[
                entry(C::ShowWork, "Show work of this math", CTRL_ALT, Key::W),
                entry(
                    C::BlockNumbers,
                    "Number format of this math…",
                    CTRL_SHIFT,
                    Key::F,
                ),
                entry(C::NumberEquation, "Number this equation", CTRL_ALT, Key::E),
                entry(
                    C::EditComment,
                    "Comment on this equation…",
                    CTRL_ALT,
                    Key::M,
                ),
            ],
            &[entry(
                C::ImageStyle,
                "Size and place of this image…",
                CTRL_ALT,
                Key::I,
            )],
        ],
    },
    Menu {
        title: "Document",
        groups: &[
            &[entry(C::Checks, "List of checks", CTRL_ALT, Key::K)],
            &[
                entry(C::PageSetup, "Page setup…", CTRL_SHIFT, Key::P),
                entry(C::Theme, "Theme…", CTRL_SHIFT, Key::T),
                entry(C::Numbering, "Numbering…", CTRL_SHIFT, Key::N),
                entry(C::Info, "Title, header and footer…", CTRL_SHIFT, Key::H),
            ],
            &[entry(C::Numbers, "Number format…", CTRL_ALT, Key::F)],
            &[
                entry(C::Units(UnitSystem::Si), "SI units", CTRL_ALT, Key::S),
                entry(
                    C::Units(UnitSystem::UsCustomary),
                    "US customary units",
                    CTRL_ALT,
                    Key::U,
                ),
            ],
        ],
    },
];

/// The buttons above the document, with their labels. The kinds of text are in a
/// list before them.
pub const TOOLBAR: &[&[(Command, &str)]] = &[
    &[
        (C::Mark(Mark::Bold), "B"),
        (C::Mark(Mark::Italic), "I"),
        (C::Mark(Mark::Underline), "U"),
    ],
    &[
        (C::Kind(TextKind::List { ordered: false }), "• List"),
        (C::Kind(TextKind::List { ordered: true }), "1. List"),
        (C::EditLink, "Link"),
        (C::InsertImage, "Image"),
    ],
    &[
        (C::InsertMath, "Math"),
        (C::InsertTemplate(Template::Fraction), "a/b"),
        (C::InsertTemplate(Template::Power), "x²"),
        (C::InsertTemplate(Template::SquareRoot), "√"),
        (C::InsertTemplate(Template::Sum), "∑"),
        (C::InsertTemplate(Template::Integral), "∫"),
    ],
];

/// The buttons at the right edge of the toolbar, from the right.
pub const TOOLBAR_END: [(Command, &str); 2] = [(C::Tutorial, "Tutorial"), (C::Preview, "Preview")];

/// The kinds of text in the list of the toolbar.
pub const KINDS: [TextKind; 5] = [
    TextKind::Paragraph,
    TextKind::Heading(1),
    TextKind::Heading(2),
    TextKind::Heading(3),
    TextKind::Heading(4),
];

/// Also Redo, because many Windows programs use it.
const SECOND_REDO: Entry = entry(C::Redo, "Redo", CTRL, Key::Y);

/// The menu entry for a command.
pub fn entry_for(command: Command) -> Option<&'static Entry> {
    entries().find(|entry| entry.command == command)
}

/// Every menu entry, and the second shortcut for Redo.
pub fn entries() -> impl Iterator<Item = &'static Entry> {
    static MENUS: [Menu; 5] = self::MENUS;
    let entries = MENUS
        .iter()
        .flat_map(|menu| menu.groups.iter().copied().flatten());
    entries.chain([&SECOND_REDO])
}

/// The command for a pressed key. The modifiers must match exactly: Ctrl+Z and
/// Ctrl+Shift+Z are different commands.
pub fn for_key(modifiers: Modifiers, key: Key) -> Option<Command> {
    let is_pressed = |entry: &&Entry| {
        entry.shortcut.is_some_and(|shortcut| {
            shortcut.logical_key == key && modifiers.matches_exact(shortcut.modifiers)
        })
    };
    entries().find(is_pressed).map(|entry| entry.command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edt_06_every_command_can_be_given_by_keyboard() {
        let mut seen = Vec::new();
        for entry in entries() {
            let Some(shortcut) = entry.shortcut else {
                assert!(entry.typed.is_some(), "{} needs the mouse", entry.name);
                continue;
            };
            assert!(!seen.contains(&shortcut), "{} is used twice", entry.name);
            seen.push(shortcut);
            let found = for_key(shortcut.modifiers, shortcut.logical_key);
            assert_eq!(found, Some(entry.command));
        }
        assert_eq!(for_key(Modifiers::NONE, Key::Z), None);
        let buttons = TOOLBAR
            .iter()
            .copied()
            .flatten()
            .chain(&TOOLBAR_END)
            .map(|(command, _)| *command);
        for command in buttons.chain(KINDS.map(Command::Kind)) {
            assert!(entry_for(command).is_some(), "{command:?} is in no menu");
        }
    }
}
