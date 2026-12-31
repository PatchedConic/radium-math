//! Questions in the window, and the system's own file dialogs. Those run on a
//! thread of their own, so that the window keeps working.

use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::task::{Context, Poll, Wake};
use std::thread::{self, Thread};

use eframe::egui::{self, Id, Key, Modal};
use rfd::AsyncFileDialog;

use crate::files::{EXTENSION, IMAGE_EXTENSIONS, PDF_EXTENSION};

/// Asks a question in front of the document. Returns the number of the button that
/// was chosen. The last one is for doing nothing, and Escape chooses it too.
pub fn ask<const N: usize>(
    context: &egui::Context,
    title: &str,
    text: &str,
    names: [&str; N],
) -> Option<usize> {
    let mut chosen = None;
    Modal::new(Id::unique("question")).show(context, |ui| {
        ui.set_max_width(440.0);
        ui.heading(title);
        if !text.is_empty() {
            ui.add_space(8.0);
            ui.label(text);
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let buttons = names.map(|name| ui.button(name));
            // So that Enter takes the first one, and Tab goes through them.
            if !buttons.iter().any(|button| button.has_focus()) {
                buttons[0].request_focus();
            }
            chosen = buttons.iter().position(|button| button.clicked());
        });
    });
    let is_escape = context.input(|input| input.key_pressed(Key::Escape));
    chosen.or(is_escape.then_some(names.len() - 1))
}

/// What a dialog is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Open,
    /// With a suggested file name.
    Save(String),
    /// An image to insert.
    Image,
    /// A PDF file to write, with a suggested file name.
    Export(String),
}

/// Shows a dialog. The answer is `None` if the user cancels it.
pub fn show(
    ask: Ask,
    context: &egui::Context,
    parent: Option<&eframe::Frame>,
) -> Receiver<Option<PathBuf>> {
    let mut dialog = AsyncFileDialog::new();
    dialog = match ask {
        Ask::Open | Ask::Save(_) => dialog.add_filter("Radium Notebook document", &[EXTENSION]),
        Ask::Image => dialog.add_filter("Image", &IMAGE_EXTENSIONS),
        Ask::Export(_) => dialog.add_filter("PDF", &[PDF_EXTENSION]),
    };
    if let Some(parent) = parent {
        dialog = dialog.set_parent(parent);
    }
    let (sender, answer) = channel();
    let context = context.clone();
    // macOS allows a dialog to be made only on the main thread, which is this one.
    // Waiting for it may happen anywhere.
    let future = match ask {
        Ask::Open | Ask::Image => wait_later(dialog.pick_file()),
        Ask::Save(name) | Ask::Export(name) => wait_later(dialog.set_file_name(name).save_file()),
    };
    // If the thread does not start, the answer never comes, which counts as
    // cancelled.
    let _ = thread::Builder::new().name("dialog".into()).spawn(move || {
        let _ = sender.send(future());
        context.request_repaint();
    });
    answer
}

fn wait_later(
    future: impl Future<Output = Option<rfd::FileHandle>> + Send + 'static,
) -> Box<dyn FnOnce() -> Option<PathBuf> + Send> {
    Box::new(|| wait(future).map(|file| file.path().to_owned()))
}

/// Runs a future to its end on this thread, which sleeps in between.
fn wait<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edt_01_waiting_ends_when_the_answer_comes() {
        let mut is_first = true;
        let future = std::future::poll_fn(move |context| {
            if std::mem::take(&mut is_first) {
                let waker = context.waker().clone();
                thread::spawn(move || waker.wake());
                return Poll::Pending;
            }
            Poll::Ready(5)
        });
        assert_eq!(wait(future), 5);
    }
}
