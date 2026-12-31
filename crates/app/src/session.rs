//! Which file the document belongs to, and the steps of opening, saving and
//! closing it (EDT-01). Nothing here loses changes without asking, except those to
//! the tutorial, which are not kept.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, ViewportCommand};
use radium_core::doc::Document;
use radium_core::edit::{History, State};

use crate::dialogs::{Ask, ask};
use crate::files::{self, EXTENSION, PDF_EXTENSION};
use crate::recovery::Restored;

/// What to do once unsaved changes are saved or given up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    New,
    Open,
    Tutorial,
    Quit,
}

/// Shows a file dialog. Tests put their own in its place.
pub type Picker =
    Box<dyn FnMut(Ask, &egui::Context, Option<&eframe::Frame>) -> Receiver<Option<PathBuf>>>;

struct Dialog {
    ask: Ask,
    answer: Receiver<Option<PathBuf>>,
    /// Whether the window has lost the keyboard to the dialog. If it never does,
    /// there was no dialog, which `rfd` does not tell.
    is_seen: bool,
}

pub struct Session {
    /// `None` if the document was never saved.
    path: Option<PathBuf>,
    /// The name to suggest for a document that has no file.
    suggested: Option<String>,
    /// The document as it is in the file. `None` if it is in no file as it is.
    saved: Option<Document>,
    /// Whether this is the tutorial. It can be edited, but its changes do not count
    /// as unsaved work. Once saved to a file, it is a document like any other.
    is_tutorial: bool,
    picker: Picker,
    /// A dialog to show in the next frame.
    wanted: Option<Ask>,
    dialog: Option<Dialog>,
    /// The question about unsaved changes, while it is shown.
    question: Option<Next>,
    after_save: Option<Next>,
    /// The document whose changes the user gave up in order to open another. It
    /// stays until that one is chosen, because the file dialog can be cancelled.
    given_up: Option<Document>,
    may_quit: bool,
    title: String,
}

/// What the rest of the window must do.
#[derive(Default)]
pub struct Update {
    /// The history now belongs to another document.
    pub is_replaced: bool,
    pub message: Option<String>,
    /// The user chose this image to be inserted.
    pub image: Option<PathBuf>,
    /// The user chose this file for the PDF.
    pub export: Option<PathBuf>,
}

impl Session {
    pub fn new(doc: &Document, picker: Picker) -> Session {
        Session {
            path: None,
            suggested: None,
            saved: Some(doc.clone()),
            is_tutorial: false,
            picker,
            wanted: None,
            dialog: None,
            question: None,
            after_save: None,
            given_up: None,
            may_quit: false,
            title: String::new(),
        }
    }

    pub fn is_modified(&self, doc: &Document) -> bool {
        !self.is_tutorial && self.saved.as_ref() != Some(doc)
    }

    /// True while a question is shown. The document then gets no input.
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    fn name(&self) -> String {
        let name = self.path.as_deref().map(files::name);
        name.or_else(|| self.suggested.clone())
            .unwrap_or_else(|| "Untitled".into())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// True once the user has saved or given up all changes in order to quit.
    pub fn may_quit(&self) -> bool {
        self.may_quit
    }

    /// Shows a document from a crash. It has no file until the user saves it, so
    /// that it cannot replace a newer one unasked.
    pub fn restore(&mut self, restored: Restored, history: &mut History) -> Update {
        let update = self.replace(None, restored.doc, history);
        self.saved = None;
        self.suggested = restored.name;
        update
    }

    pub fn new_document(&mut self, history: &mut History) -> Update {
        self.go_or_ask(Next::New, history)
    }

    pub fn open(&mut self, history: &mut History) -> Update {
        self.go_or_ask(Next::Open, history)
    }

    /// Shows a fresh copy of the tutorial.
    pub fn tutorial(&mut self, history: &mut History) -> Update {
        self.go_or_ask(Next::Tutorial, history)
    }

    pub fn quit(&mut self, history: &mut History) -> Update {
        self.go_or_ask(Next::Quit, history)
    }

    pub fn save(&mut self, doc: &Document) -> Update {
        match self.path.clone() {
            Some(path) => self.save_to(path, doc),
            None => self.save_as(),
        }
    }

    pub fn save_as(&mut self) -> Update {
        self.ask(Ask::Save(self.name()))
    }

    /// Asks for an image to insert.
    pub fn choose_image(&mut self) -> Update {
        self.ask(Ask::Image)
    }

    /// Asks for a PDF file to write.
    pub fn choose_export(&mut self) -> Update {
        let name = self.name();
        let name = name.strip_suffix(&format!(".{EXTENSION}")).unwrap_or(&name);
        self.ask(Ask::Export(format!("{name}.{PDF_EXTENSION}")))
    }

    /// Opens a file without a dialog, as at the start of the app. If there is no
    /// such file, the document will be saved there.
    pub fn open_path(&mut self, path: PathBuf, history: &mut History) -> Update {
        let path = std::path::absolute(&path).unwrap_or(path);
        if !path.exists() {
            self.path = Some(path);
            return Update::default();
        }
        match files::open(&path) {
            Ok(doc) => self.replace(Some(path), doc, history),
            Err(message) => Update {
                message: Some(message),
                ..Update::default()
            },
        }
    }

    fn replace(&mut self, path: Option<PathBuf>, doc: Document, history: &mut History) -> Update {
        self.path = path;
        self.suggested = None;
        self.saved = Some(doc.clone());
        self.is_tutorial = false;
        *history = History::new(State::new(doc));
        Update {
            is_replaced: true,
            ..Update::default()
        }
    }

    fn go_or_ask(&mut self, next: Next, history: &mut History) -> Update {
        self.after_save = None;
        if self.is_modified(&history.state().doc) {
            self.question = Some(next);
            Update::default()
        } else {
            self.go(next, history)
        }
    }

    fn go(&mut self, next: Next, history: &mut History) -> Update {
        match next {
            Next::New => self.replace(None, Document::default(), history),
            Next::Open => self.ask(Ask::Open),
            Next::Tutorial => match files::tutorial() {
                Ok(doc) => {
                    let update = self.replace(None, doc, history);
                    self.suggested = Some("Tutorial".into());
                    self.is_tutorial = true;
                    update
                }
                Err(message) => Update {
                    message: Some(message),
                    ..Update::default()
                },
            },
            Next::Quit => {
                self.may_quit = true;
                Update::default()
            }
        }
    }

    /// One dialog at a time.
    fn ask(&mut self, ask: Ask) -> Update {
        if self.dialog.is_some() {
            self.after_save = None;
            return Update {
                message: Some("A file dialog is already open, or about to open.".into()),
                ..Update::default()
            };
        }
        self.wanted = Some(ask);
        Update::default()
    }

    fn save_to(&mut self, path: PathBuf, doc: &Document) -> Update {
        match files::save(doc, &path) {
            Ok(()) => {
                self.path = Some(path);
                self.saved = Some(doc.clone());
                self.is_tutorial = false;
                Update::default()
            }
            Err(message) => {
                self.after_save = None;
                Update {
                    message: Some(message),
                    ..Update::default()
                }
            }
        }
    }

    /// Call once per frame, before the document is drawn.
    pub fn update(
        &mut self,
        context: &egui::Context,
        frame: Option<&eframe::Frame>,
        history: &mut History,
    ) -> Update {
        let is_modified = self.is_modified(&history.state().doc);
        if context.input(|input| input.viewport().close_requested())
            && is_modified
            && !self.may_quit
        {
            context.send_viewport_cmd(ViewportCommand::CancelClose);
            self.question = Some(Next::Quit);
        }
        if let Some(ask) = self.wanted.take() {
            self.dialog = Some(Dialog {
                answer: (self.picker)(ask.clone(), context, frame),
                ask,
                is_seen: false,
            });
        }
        if let Some(dialog) = &mut self.dialog {
            dialog.is_seen |= !context.input(|input| input.focused);
        }
        let mut update = self.take_answer(history);
        if update.message.is_none()
            && let Some(answered) = self.show_question(context, history)
        {
            update = answered;
        }
        // The rest of an answer such as "save, then quit".
        if let Some(next) = self.after_save
            && !self.is_modified(&history.state().doc)
        {
            self.after_save = None;
            update = self.go(next, history);
        }
        if self.may_quit {
            context.send_viewport_cmd(ViewportCommand::Close);
        }
        self.show_title(context, &history.state().doc);
        update
    }

    fn take_answer(&mut self, history: &mut History) -> Update {
        let Some(dialog) = &self.dialog else {
            return Update::default();
        };
        let path = match dialog.answer.try_recv() {
            Ok(path) => path,
            Err(TryRecvError::Empty) => return Update::default(),
            Err(TryRecvError::Disconnected) => None,
        };
        let is_seen = dialog.is_seen;
        let ask = dialog.ask.clone();
        self.dialog = None;
        let given_up = self.given_up.take();
        let message = |text: String| Update {
            message: Some(text),
            ..Update::default()
        };
        match (ask, path) {
            (Ask::Open, Some(path)) => {
                // Changes made while the dialog was open are not lost either.
                let doc = &history.state().doc;
                if self.is_modified(doc) && given_up.as_ref() != Some(doc) {
                    let text = "The document was changed meanwhile, so the other one was not \
                                opened. Save the changes first.";
                    return message(text.into());
                }
                self.open_path(path, history)
            }
            (ask @ (Ask::Save(_) | Ask::Export(_)), Some(chosen)) => {
                let is_export = matches!(ask, Ask::Export(_));
                let extension = if is_export { PDF_EXTENSION } else { EXTENSION };
                let path = files::with_extension(chosen.clone(), extension);
                // The dialog asked only about the name without the extension.
                if path != chosen && path.exists() {
                    self.after_save = None;
                    let name = files::name(&path);
                    return message(format!(
                        "Nothing was saved, because {name} already exists. Choose that file to \
                         replace it."
                    ));
                }
                if is_export {
                    return Update {
                        export: Some(path),
                        ..Update::default()
                    };
                }
                self.save_to(path, &history.state().doc)
            }
            (Ask::Image, image @ Some(_)) => Update {
                image,
                ..Update::default()
            },
            (Ask::Open | Ask::Save(_) | Ask::Image | Ask::Export(_), None) => {
                self.after_save = None;
                if is_seen {
                    return Update::default();
                }
                let text = "No file dialog appeared. On Linux, install zenity or the dialog \
                            service of your desktop (xdg-desktop-portal).";
                message(text.into())
            }
        }
    }

    /// Asks what to do with unsaved changes. `None` if there is no question.
    fn show_question(&mut self, context: &egui::Context, history: &mut History) -> Option<Update> {
        let next = self.question?;
        let title = format!("Save the changes to {}?", self.name());
        let chosen = ask(context, &title, "", ["Save", "Don't save", "Cancel"])?;
        self.question = None;
        match chosen {
            0 => {
                self.after_save = Some(next);
                Some(self.save(&history.state().doc))
            }
            1 => {
                if next == Next::Open {
                    self.given_up = Some(history.state().doc.clone());
                }
                Some(self.go(next, history))
            }
            _ => None,
        }
    }

    fn show_title(&mut self, context: &egui::Context, doc: &Document) {
        let mark = if self.is_modified(doc) { "*" } else { "" };
        let title = format!("{}{mark} - {}", self.name(), crate::APP_NAME);
        if title != self.title {
            context.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    #[cfg(test)]
    pub fn set_picker(&mut self, picker: Picker) {
        self.picker = picker;
    }
}
