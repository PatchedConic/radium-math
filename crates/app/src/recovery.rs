//! Copies of unsaved work, to restore it after a crash (EDT-05).
//!
//! Every running copy of the app owns a numbered slot in the recovery folder:
//! `1.lock` and, while there is unsaved work, `1.rmath`. The operating system frees
//! the lock when the app ends, in whatever way. So a slot that nobody has locked
//! and that still has a document was left by a crash.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use radium_core::doc::Document;

use crate::dialogs::ask;
use crate::files;

/// How often unsaved work is copied (Q9, autosave interval).
pub const INTERVAL: Duration = Duration::from_secs(30);

/// Far more than anyone has open at once.
const MAX_SLOTS: u32 = 100;

/// The longest path that is read from a lock file, in bytes.
const MAX_PATH: u64 = 32 * 1024;

struct Slot {
    /// Locked until it is dropped.
    lock: File,
    copy: PathBuf,
}

/// Work that a crash has left.
struct Found {
    slot: Slot,
    /// The file that the document belonged to. Only shown, never written to.
    original: Option<PathBuf>,
}

pub struct Recovery {
    slot: Option<Slot>,
    found: Vec<Found>,
    interval: Duration,
    /// When to write the next copy. `None` while there is nothing to write.
    due: Option<Instant>,
    /// The document in the copy.
    written: Option<Document>,
    writing: Option<JoinHandle<Result<(), String>>>,
    problem: Option<String>,
}

/// A document from a crash, and the name of the file it belonged to.
pub struct Restored {
    pub doc: Document,
    pub name: Option<String>,
}

/// The app's own folder for these files. `variable` reads an environment variable.
pub fn folder(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let path = |name: &str| {
        variable(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let data = if cfg!(windows) {
        path("LOCALAPPDATA")?.join("Radium Math")
    } else if cfg!(target_os = "macos") {
        path("HOME")?.join("Library/Application Support/Radium Math")
    } else {
        path("XDG_DATA_HOME")
            .or_else(|| Some(path("HOME")?.join(".local/share")))?
            .join("radium-math")
    };
    Some(data.join("recovery"))
}

impl Recovery {
    /// Takes a slot, and looks for work that a crash has left.
    pub fn new(folder: Option<&Path>, interval: Duration) -> Recovery {
        let mut recovery = Recovery {
            slot: None,
            found: Vec::new(),
            interval,
            due: None,
            written: None,
            writing: None,
            problem: None,
        };
        let result = match folder {
            Some(folder) => recovery.take_slots(folder).map_err(|e| e.to_string()),
            None => Err("The folder for it was not found.".into()),
        };
        if let Err(error) = result {
            recovery.problem = Some(without_copies(&error));
        }
        recovery
    }

    /// Keeps no copies, and does not say so.
    #[cfg(test)]
    pub fn off() -> Recovery {
        Recovery {
            problem: None,
            ..Recovery::new(None, INTERVAL)
        }
    }

    fn take_slots(&mut self, folder: &Path) -> std::io::Result<()> {
        create_private(folder)?;
        for number in 1..=MAX_SLOTS {
            let mut lock = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(folder.join(format!("{number}.lock")))?;
            match lock.try_lock() {
                Ok(()) => {}
                // Another copy of the app is running.
                Err(TryLockError::WouldBlock) => continue,
                Err(TryLockError::Error(error)) => return Err(error),
            }
            let copy = folder.join(format!("{number}.{}", files::EXTENSION));
            if copy.exists() {
                let mut original = String::new();
                // Without a readable name the work can still be restored.
                let _ = (&mut lock).take(MAX_PATH).read_to_string(&mut original);
                self.found.push(Found {
                    slot: Slot { lock, copy },
                    original: Some(original).filter(|o| !o.is_empty()).map(PathBuf::from),
                });
            } else {
                self.slot = Some(Slot { lock, copy });
                return Ok(());
            }
        }
        Err(std::io::Error::other("All places for copies are taken."))
    }

    /// True while a question is shown. The document then gets no input.
    pub fn is_asking(&self) -> bool {
        !self.found.is_empty()
    }

    /// Asks what to do with the work that was found, one document at a time.
    pub fn show_question(&mut self, context: &egui::Context) -> Option<Result<Restored, String>> {
        let found = self.found.first()?;
        let name = match &found.original {
            Some(path) => path.display().to_string(),
            None => "a new document".into(),
        };
        let age = fs::metadata(&found.slot.copy)
            .and_then(|data| data.modified())
            .ok()
            .and_then(|time| SystemTime::now().duration_since(time).ok())
            .map_or(String::new(), |age| format!(", from {} ago", in_words(age)));
        let text = format!(
            "Radium Notebook ended before the changes to {name} were saved. There is a copy{age}. \
             A restored copy is not saved until you save it."
        );
        match ask(
            context,
            "Restore unsaved work?",
            &text,
            ["Restore", "Delete the copy", "Ask later"],
        )? {
            0 => Some(self.restore()),
            1 => {
                let found = self.found.remove(0);
                remove(&found.slot.copy).err().map(Err)
            }
            _ => {
                // This frees the locks, so the next start asks again.
                self.found.clear();
                None
            }
        }
    }

    fn restore(&mut self) -> Result<Restored, String> {
        let result = files::open(&self.found[0].slot.copy);
        let found = self.found.remove(0);
        // Any others are offered at the next start, because a window shows one
        // document. So is this one if it cannot be read.
        self.found.clear();
        let doc = result?;
        // Its copy stays until the document is saved.
        self.slot = Some(found.slot);
        self.written = Some(doc.clone());
        let name = found.original.as_deref().map(files::name);
        Ok(Restored { doc, name })
    }

    /// Call this often. It writes a copy if there is unsaved work and the last copy
    /// is old enough, and removes the copy if there is none. Returns a message if
    /// something is wrong.
    pub fn update(
        &mut self,
        context: &egui::Context,
        doc: &Document,
        is_modified: bool,
        original: Option<&Path>,
    ) -> Option<String> {
        if self.writing.as_ref().is_some_and(JoinHandle::is_finished) {
            self.finish_writing();
        }
        if !is_modified {
            self.clear();
        } else if self.slot.is_some() {
            let now = Instant::now();
            let due = *self.due.get_or_insert(now + self.interval);
            if now < due {
                context.request_repaint_after(due - now);
            } else {
                self.due = Some(now + self.interval);
                context.request_repaint_after(self.interval);
                if self.writing.is_none() && self.written.as_ref() != Some(doc) {
                    self.start_writing(doc, original);
                }
            }
        }
        self.problem.take()
    }

    /// Writes on another thread, because a slow disk must not stop the typing.
    fn start_writing(&mut self, doc: &Document, original: Option<&Path>) {
        let Some(slot) = &mut self.slot else { return };
        let original = original.map_or(String::new(), |path| path.display().to_string());
        let mut write_name = || {
            slot.lock.set_len(0)?;
            slot.lock.rewind()?;
            slot.lock.write_all(original.as_bytes())
        };
        // Without the name the copy is still useful.
        let _ = write_name();
        self.written = Some(doc.clone());
        let (doc, copy) = (doc.clone(), slot.copy.clone());
        let thread = thread::Builder::new().name("autosave".into());
        match thread.spawn(move || files::save(&doc, &copy)) {
            Ok(handle) => self.writing = Some(handle),
            Err(error) => self.failed(&error.to_string()),
        }
    }

    fn finish_writing(&mut self) {
        match self.writing.take().map(JoinHandle::join) {
            None | Some(Ok(Ok(()))) => {}
            Some(Ok(Err(error))) => self.failed(&error),
            Some(Err(_)) => self.failed("The copy could not be made."),
        }
    }

    fn failed(&mut self, error: &str) {
        // So that the next try writes it even if nothing changes until then.
        self.written = None;
        self.problem = Some(without_copies(error));
    }

    /// Removes the copy, because the work is saved or given up.
    fn clear(&mut self) {
        self.due = None;
        if self.writing.is_some() {
            self.finish_writing();
        } else if self.written.is_none() {
            return;
        }
        self.written = None;
        if let Some(slot) = &self.slot
            && let Err(error) = remove(&slot.copy)
        {
            self.problem = Some(error);
        }
    }

    /// Call at the end. `unsaved` is work that would be lost, which happens if the
    /// window goes away without the usual question.
    pub fn close(&mut self, unsaved: Option<(&Document, Option<&Path>)>) {
        match unsaved {
            Some((doc, original)) => {
                self.finish_writing();
                if self.written.as_ref() != Some(doc) {
                    self.start_writing(doc, original);
                    self.finish_writing();
                }
            }
            None => self.clear(),
        }
    }
}

fn without_copies(error: &str) -> String {
    format!("Unsaved work would be lost in a crash, because no copy of it can be kept. {error}")
}

fn remove(copy: &Path) -> Result<(), String> {
    match fs::remove_file(copy) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!(
            "The copy of unsaved work was not deleted ({}). {error}.",
            copy.display()
        )),
        _ => Ok(()),
    }
}

/// Only the user can look into the folder, because documents may be private.
fn create_private(folder: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

fn in_words(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    let (count, unit) = match minutes {
        0 => return "less than a minute".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        Document::new(Default::default(), radium_core::markdown::read(text))
    }

    /// Writes a copy at once.
    fn keep(recovery: &mut Recovery, text: &str, original: Option<&Path>) {
        let context = egui::Context::default();
        assert_eq!(recovery.update(&context, &doc(text), true, original), None);
        recovery.finish_writing();
        assert_eq!(recovery.problem, None);
    }

    fn start(folder: &Path) -> Recovery {
        Recovery::new(Some(folder), Duration::ZERO)
    }

    #[test]
    fn edt_05_work_is_found_after_a_crash_only() {
        let folder = tempfile::tempdir().unwrap();
        let original = Path::new("/a/b.rmath");
        let mut first = start(folder.path());
        keep(&mut first, "one", Some(original));
        keep(&mut first, "two", Some(original));
        // While it runs, another copy of the app leaves it alone.
        let mut second = start(folder.path());
        assert!(second.found.is_empty());
        keep(&mut second, "other", None);
        // Dropped without `close`, as in a crash.
        drop(first);
        let mut third = start(folder.path());
        assert_eq!(third.found.len(), 1);
        assert_eq!(third.found[0].original.as_deref(), Some(original));
        // Now the third has it, so a fourth is not offered it.
        assert!(start(folder.path()).found.is_empty());
        let restored = third.restore().unwrap();
        assert_eq!(restored.doc, doc("two"));
        assert_eq!(restored.name.as_deref(), Some("b.rmath"));
        // It crashes again before anything is saved or changed.
        drop(third);
        assert_eq!(start(folder.path()).found.len(), 1);
        // The usual end leaves nothing.
        second.close(None);
        drop(second);
        let mut last = start(folder.path());
        assert_eq!(last.found.len(), 1);
        last.restore().unwrap();
        last.close(None);
        drop(last);
        assert!(start(folder.path()).found.is_empty());
    }

    #[test]
    fn edt_05_the_copy_goes_when_the_work_is_saved() {
        let folder = tempfile::tempdir().unwrap();
        let mut recovery = start(folder.path());
        keep(&mut recovery, "one", None);
        let copy = recovery.slot.as_ref().unwrap().copy.clone();
        assert!(copy.exists());
        let context = egui::Context::default();
        assert_eq!(recovery.update(&context, &doc("one"), false, None), None);
        assert!(!copy.exists());
        // The next change makes a new one.
        keep(&mut recovery, "one", None);
        assert!(copy.exists());
    }

    #[test]
    fn edt_05_copies_wait_for_the_interval() {
        let folder = tempfile::tempdir().unwrap();
        let mut recovery = Recovery::new(Some(folder.path()), INTERVAL);
        keep(&mut recovery, "one", None);
        assert_eq!(recovery.written, None);
        recovery.due = Some(Instant::now());
        keep(&mut recovery, "one", None);
        assert_eq!(recovery.written, Some(doc("one")));
        keep(&mut recovery, "two", None);
        assert_eq!(recovery.written, Some(doc("one")));
        // An end without the usual question does not wait.
        recovery.close(Some((&doc("two"), None)));
        drop(recovery);
        assert_eq!(start(folder.path()).restore().unwrap().doc, doc("two"));
    }

    #[test]
    fn edt_05_a_problem_is_told_and_stops_nothing() {
        let context = egui::Context::default();
        let mut recovery = Recovery::new(None, Duration::ZERO);
        let message = recovery.update(&context, &doc("one"), true, None);
        assert!(message.unwrap().contains("would be lost"));
        // Only once.
        assert_eq!(recovery.update(&context, &doc("one"), true, None), None);
        // The folder is a file.
        let file = tempfile::NamedTempFile::new().unwrap();
        assert!(start(file.path()).problem.is_some());
        // The folder disappears.
        let folder = tempfile::tempdir().unwrap();
        let mut recovery = start(folder.path());
        drop(folder);
        recovery.update(&context, &doc("one"), true, None);
        recovery.finish_writing();
        assert!(recovery.problem.is_some());
        assert_eq!(recovery.written, None);
    }

    #[test]
    fn sec_10_a_damaged_copy_gives_a_message() {
        let folder = tempfile::tempdir().unwrap();
        let mut recovery = start(folder.path());
        keep(&mut recovery, "one", None);
        fs::write(&recovery.slot.as_ref().unwrap().copy, "damaged").unwrap();
        drop(recovery);
        let mut recovery = start(folder.path());
        assert!(recovery.restore().is_err());
        assert!(!recovery.is_asking());
        // The app goes on with a slot of its own.
        keep(&mut recovery, "two", None);
    }

    #[test]
    fn sec_09_the_folder_comes_from_the_environment() {
        assert_eq!(folder(|_| None), None);
        assert_eq!(folder(|_| Some("relative".into())), None);
        let root = std::env::temp_dir();
        let found = folder(|_| Some(root.clone().into())).unwrap();
        assert!(found.starts_with(&root) && found.ends_with("recovery"));
    }

    #[test]
    fn edt_05_ages_are_in_words() {
        for (seconds, words) in [
            (59, "less than a minute"),
            (60, "1 minute"),
            (7200, "2 hours"),
            (86400, "1 day"),
        ] {
            assert_eq!(in_words(Duration::from_secs(seconds)), words);
        }
    }
}
