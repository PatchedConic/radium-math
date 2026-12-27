//! Which file the document belongs to, and the steps of opening, saving and
//! closing it (EDT-01). Nothing here loses changes without asking.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, Id, Key, Modal, ViewportCommand};
use radium_core::doc::Document;
use radium_core::edit::{History, State};

use crate::dialogs::Ask;
use crate::files;

/// What to do once unsaved changes are saved or given up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    New,
    Open,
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
    /// The document as it is in the file. `None` if it is in no file as it is.
    saved: Option<Document>,
    picker: Picker,
    /// A dialog to show in the next frame.
    wanted: Option<Ask>,
    dialog: Option<Dialog>,
    /// The question about unsaved changes, while it is shown.
    question: Option<Next>,
    after_save: Option<Next>,
    may_quit: bool,
    title: String,
}

/// What the rest of the window must do.
#[derive(Default)]
pub struct Update {
    /// The history now belongs to another document.
    pub is_replaced: bool,
    pub message: Option<String>,
}

impl Session {
    pub fn new(doc: &Document, picker: Picker) -> Session {
        Session {
            path: None,
            saved: Some(doc.clone()),
            picker,
            wanted: None,
            dialog: None,
            question: None,
            after_save: None,
            may_quit: false,
            title: String::new(),
        }
    }

    pub fn is_modified(&self, doc: &Document) -> bool {
        self.saved.as_ref() != Some(doc)
    }

    /// True while a question is shown. The document then gets no input.
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    fn name(&self) -> String {
        let name = self.path.as_deref().map(files::name);
        name.unwrap_or_else(|| "Untitled".into())
    }

    pub fn new_document(&mut self, history: &mut History) -> Update {
        self.go_or_ask(Next::New, history)
    }

    pub fn open(&mut self, history: &mut History) -> Update {
        self.go_or_ask(Next::Open, history)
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

    /// Opens a file without a dialog, as at the start of the app. If there is no
    /// such file, the document will be saved there.
    pub fn open_path(&mut self, path: PathBuf, history: &mut History) -> Update {
        if !path.exists() {
            self.path = Some(path);
            return Update::default();
        }
        match files::open(&path) {
            Ok(doc) => self.replace(Some(path), doc, history),
            Err(message) => Update {
                message: Some(message),
                is_replaced: false,
            },
        }
    }

    fn replace(&mut self, path: Option<PathBuf>, doc: Document, history: &mut History) -> Update {
        self.path = path;
        self.saved = Some(doc.clone());
        *history = History::new(State::new(doc));
        Update {
            is_replaced: true,
            message: None,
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
                is_replaced: false,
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
                Update::default()
            }
            Err(message) => {
                self.after_save = None;
                Update {
                    message: Some(message),
                    is_replaced: false,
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
        let message = |text: String| Update {
            message: Some(text),
            is_replaced: false,
        };
        match (ask, path) {
            (Ask::Open, Some(path)) => {
                // Changes made while the dialog was open are not lost either.
                if self.is_modified(&history.state().doc) {
                    let text = "The document was changed meanwhile, so the other one was not \
                                opened. Save the changes first.";
                    return message(text.into());
                }
                self.open_path(path, history)
            }
            (Ask::Save(_), Some(chosen)) => {
                let path = files::with_extension(chosen.clone());
                // The dialog asked only about the name without the extension.
                if path != chosen && path.exists() {
                    self.after_save = None;
                    let name = files::name(&path);
                    return message(format!(
                        "Nothing was saved, because {name} already exists. Choose that file to \
                         replace it."
                    ));
                }
                self.save_to(path, &history.state().doc)
            }
            (Ask::Open | Ask::Save(_), None) => {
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
        let [mut save, mut discard, mut cancel] = [false; 3];
        let modal = Modal::new(Id::unique("unsaved")).show(context, |ui| {
            ui.heading(format!("Save the changes to {}?", self.name()));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let buttons = ["Save", "Don't save", "Cancel"].map(|text| ui.button(text));
                // So that Enter saves, and Tab goes through the buttons.
                if !buttons.iter().any(|button| button.has_focus()) {
                    buttons[0].request_focus();
                }
                [save, discard, cancel] = buttons.map(|button| button.clicked());
            });
        });
        cancel |= modal.should_close() || context.input(|input| input.key_pressed(Key::Escape));
        if save || discard || cancel {
            self.question = None;
        }
        Some(if save {
            self.after_save = Some(next);
            self.save(&history.state().doc)
        } else if discard {
            self.go(next, history)
        } else {
            return None;
        })
    }

    fn show_title(&mut self, context: &egui::Context, doc: &Document) {
        let mark = if self.is_modified(doc) { "*" } else { "" };
        let title = format!("{}{mark} - Radium Math", self.name());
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
