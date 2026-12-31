//! Exports the document to PDF (EXP-01): waits for its pages, tells about problems in
//! it, and then asks for a file.

use std::sync::Arc;

use eframe::egui;
use radium_core::calc::notes::Problems;

use crate::dialogs::ask;
use crate::page_thread::{PageThread, Paged};

/// How far an export is.
#[derive(Default)]
pub enum Export {
    #[default]
    None,
    /// For the pages of the document as it is now.
    Waiting,
    /// The question whether to go on in spite of problems.
    Asking(Arc<Paged>, Problems),
    /// The user chooses a file for these pages. The document may change meanwhile.
    Choosing(Arc<Paged>),
}

/// What the rest of the window must do.
pub enum Step {
    Nothing,
    ChooseFile,
    Tell(String),
}

impl Export {
    pub fn is_asking(&self) -> bool {
        matches!(self, Export::Asking(..))
    }

    /// Call once per frame.
    pub fn update(
        &mut self,
        context: &egui::Context,
        pages: &PageThread,
        problems: impl FnOnce() -> Problems,
    ) -> Step {
        match std::mem::take(self) {
            Export::Waiting if pages.has_failed() => {
                Step::Tell("Nothing was exported, because of a fault in the app.".into())
            }
            Export::Waiting => match pages.paged() {
                Some(paged) if pages.is_current() => {
                    let paged = Arc::clone(paged);
                    let problems = problems();
                    if problems == Problems::default() {
                        *self = Export::Choosing(paged);
                        return Step::ChooseFile;
                    }
                    *self = Export::Asking(paged, problems);
                    // The question comes with the next frame.
                    context.request_repaint();
                    Step::Nothing
                }
                Some(_) | None => {
                    *self = Export::Waiting;
                    Step::Nothing
                }
            },
            Export::Asking(paged, problems) => {
                let text = describe(problems);
                let names = ["Export anyway", "Cancel"];
                match ask(context, "Export this document?", &text, names) {
                    Some(0) => {
                        *self = Export::Choosing(paged);
                        Step::ChooseFile
                    }
                    Some(_) => Step::Nothing,
                    None => {
                        *self = Export::Asking(paged, problems);
                        Step::Nothing
                    }
                }
            }
            state @ (Export::None | Export::Choosing(_)) => {
                *self = state;
                Step::Nothing
            }
        }
    }

    /// The pages to write, once there is a file for them.
    pub fn take_pages(&mut self) -> Option<Arc<Paged>> {
        match std::mem::take(self) {
            Export::Choosing(paged) => Some(paged),
            Export::None | Export::Waiting | Export::Asking(..) => None,
        }
    }
}

fn describe(problems: Problems) -> String {
    let Problems {
        errors,
        failed_checks,
        broken_references,
        excluded,
    } = problems;
    let count = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {many}")),
    };
    let found = [
        count(
            errors,
            "error or unfinished calculation",
            "errors or unfinished calculations",
        ),
        count(failed_checks, "failed check", "failed checks"),
        count(
            broken_references,
            "reference that leads nowhere",
            "references that lead nowhere",
        ),
        count(
            excluded,
            "block that is left out",
            "blocks that are left out",
        ),
    ];
    let found: Vec<String> = found.into_iter().flatten().collect();
    let list = match found.as_slice() {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => found.concat(),
    };
    format!("The document has {list}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_01_problems_are_counted_in_words() {
        let only = |excluded| Problems {
            excluded,
            ..Problems::default()
        };
        let text = "The document has 1 block that is left out.";
        assert_eq!(describe(only(1)), text);
        assert!(describe(only(2)).contains("2 blocks that are left out"));
        for (errors, failed_checks, broken_references, expected) in [
            (1, 0, 0, "1 error or unfinished calculation"),
            (
                2,
                1,
                0,
                "2 errors or unfinished calculations and 1 failed check",
            ),
            (0, 3, 0, "3 failed checks"),
            (
                1,
                1,
                2,
                "1 error or unfinished calculation, 1 failed check and 2 references that lead nowhere",
            ),
        ] {
            let problems = Problems {
                errors,
                failed_checks,
                broken_references,
                excluded: 0,
            };
            let text = format!("The document has {expected}.");
            assert_eq!(describe(problems), text);
        }
    }
}
