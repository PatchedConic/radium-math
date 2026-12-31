//! Reads and writes documents on disk, reads images and writes PDF files. Only this
//! file and `recovery.rs` touch the file system (SEC-09).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use radium_core::design::Design;
use radium_core::doc::{BlockKind, Document};
use radium_core::format::{self, MAX_FILE_SIZE};
use radium_core::image::MAX_IMAGE_BYTES;

pub const EXTENSION: &str = "rmath";
pub const PDF_EXTENSION: &str = "pdf";
pub const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "svg"];

/// The tutorial is part of the program, so it needs no file at run time.
const TUTORIAL: &[u8] = include_bytes!("../../../examples/feature-tour.rmath");

/// The tutorial as it was when the app was built. The error is a message for the
/// user.
pub fn tutorial() -> Result<Document, String> {
    format::read(TUTORIAL).map_err(|error| format!("The tutorial was not opened. {error}"))
}

/// The name of a file, for messages and the window title.
pub fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Reads a document. The error is a message for the user.
pub fn open(path: &Path) -> Result<Document, String> {
    let failed = |error: String| format!("{} was not opened. {error}", name(path));
    let bytes = read(path, MAX_FILE_SIZE).map_err(|error| failed(error.to_string()))?;
    format::read(&bytes).map_err(|error| failed(error.to_string()))
}

/// Reads an image and makes a block of it, for a page of this design. The error is a message for the user.
pub fn open_image(path: &Path, design: &Design) -> Result<BlockKind, String> {
    let failed = |error: String| format!("{} was not inserted. {error}", name(path));
    let bytes = read(path, MAX_IMAGE_BYTES as u64).map_err(|error| failed(error.to_string()))?;
    if bytes.len() > MAX_IMAGE_BYTES {
        let limit = MAX_IMAGE_BYTES / (1024 * 1024);
        return Err(failed(format!("It is larger than {limit} MB.")));
    }
    radium_layout::read_image(bytes, design).map_err(failed)
}

/// Reads a file, but at most one byte more than `limit`. That is enough to know that
/// it is too large.
fn read(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = File::open(path)?;
    file.take(limit + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Writes a document so that a crash at any moment leaves either the old file or
/// the new one, complete (REL-01). The error is a message for the user.
pub fn save(doc: &Document, path: &Path) -> Result<(), String> {
    write(doc, path).map_err(|error| {
        format!(
            "{} was not saved. {error} The file on disk is unchanged.",
            name(path)
        )
    })
}

/// Writes a PDF file in the same way. The error is a message for the user.
pub fn export(pdf: &[u8], path: &Path) -> Result<(), String> {
    let is_same = |written: &[u8]| written == pdf;
    replace(pdf, path, &is_same)
        .map_err(|error| format!("{} was not exported. {error}", name(path)))
}

fn write(doc: &Document, path: &Path) -> Result<(), String> {
    let bytes = format::write(doc).map_err(|error| error.to_string())?;
    replace(&bytes, path, &|written| is_good(written, &bytes))
}

/// `is_good` looks at what was written, before it replaces the only good copy.
fn replace(bytes: &[u8], path: &Path, is_good: &dyn Fn(&[u8]) -> bool) -> Result<(), String> {
    let text = |error: std::io::Error| format!("{error}.");
    // Follow a link, so that the file it leads to is replaced and not the link.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let old = fs::metadata(&path).ok().map(|data| data.permissions());
    // Renaming would replace even a file that may not be changed.
    if old.as_ref().is_some_and(fs::Permissions::readonly) {
        return Err("It is read-only.".into());
    }
    let folder = path.parent().ok_or("This is not a file name.")?;
    // In the same folder, because a rename cannot move a file to another disk.
    let mut builder = tempfile::Builder::new();
    builder.prefix(".radium-").suffix(".tmp");
    #[cfg(unix)]
    {
        // The usual permissions of a new file, instead of private ones.
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    // If anything fails from here on, the temporary file is deleted.
    let mut file = builder.tempfile_in(folder).map_err(text)?;
    file.write_all(bytes).map_err(text)?;
    // Wait until the data is on the disk. Otherwise the rename could get there
    // first, and a power failure would leave an empty file.
    file.as_file().sync_all().map_err(text)?;
    if !is_good(&fs::read(file.path()).map_err(text)?) {
        return Err("What was written could not be read back.".into());
    }
    if let Some(old) = old {
        file.as_file().set_permissions(old).map_err(text)?;
    }
    file.persist(&path).map_err(|error| text(error.error))?;
    // The rename itself must reach the disk too. Windows cannot open a folder.
    #[cfg(unix)]
    File::open(folder)
        .and_then(|folder| folder.sync_all())
        .map_err(text)?;
    Ok(())
}

/// True if a file has the bytes it should have, and they are a document again.
fn is_good(written: &[u8], expected: &[u8]) -> bool {
    // Compared as bytes, because a tree can be read back in a different but equal
    // shape (`math::text`).
    let again = format::read(written).and_then(|doc| format::write(&doc));
    written == expected && again.as_deref() == Ok(expected)
}

/// The path with an extension, which is added if it is not there.
pub fn with_extension(path: PathBuf, wanted: &str) -> PathBuf {
    let is_there = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted));
    if is_there {
        return path;
    }
    // `set_extension` would take away part of a name such as `Report 1.2`.
    let mut path = path.into_os_string();
    path.push(".");
    path.push(wanted);
    path.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        Document::new(Default::default(), radium_core::markdown::read(text))
    }

    fn files_in(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        entries.map(|entry| name(&entry.unwrap().path())).collect()
    }

    #[test]
    fn edt_01_a_saved_document_is_opened_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.rmath");
        for text in ["# One\n\n$$x:=2$$", "Two"] {
            save(&doc(text), &path).unwrap();
            assert_eq!(open(&path), Ok(doc(text)));
        }
        // Nothing temporary is left.
        assert_eq!(files_in(folder.path()), ["a.rmath"]);
    }

    #[test]
    fn rel_01_a_failed_save_leaves_the_old_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.rmath");
        save(&doc("old"), &path).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        let error = save(&doc("new"), &path).unwrap_err();
        assert!(error.contains("a.rmath was not saved. It is read-only."));
        assert_eq!(open(&path), Ok(doc("old")));
        assert_eq!(files_in(folder.path()), ["a.rmath"]);
        // No such folder, and a folder in place of the file.
        assert!(save(&doc("new"), &folder.path().join("b/c.rmath")).is_err());
        assert!(save(&doc("new"), folder.path()).is_err());
        assert_eq!(files_in(folder.path()), ["a.rmath"]);
    }

    #[test]
    fn rel_01_a_file_that_reads_back_differently_is_refused() {
        let bytes = format::write(&doc("text")).unwrap();
        assert!(is_good(&bytes, &bytes));
        assert!(!is_good(&bytes[..bytes.len() - 1], &bytes));
        // The old file stays, and nothing temporary is left.
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a");
        fs::write(&path, "old").unwrap();
        assert!(replace(b"new", &path, &|_| false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(files_in(folder.path()), ["a"]);
    }

    #[cfg(unix)]
    #[test]
    fn rel_01_a_save_keeps_links_and_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().unwrap();
        let (path, link) = (folder.path().join("a.rmath"), folder.path().join("l.rmath"));
        save(&doc("old"), &path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&path, &link).unwrap();
        save(&doc("new"), &link).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(open(&path), Ok(doc("new")));
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn sec_10_a_file_that_is_not_a_document_gives_a_message() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.rmath");
        assert!(open(&path).unwrap_err().contains("a.rmath was not opened"));
        fs::write(&path, "text").unwrap();
        let error = open(&path).unwrap_err();
        assert!(error.contains("not a Radium Notebook document"), "{error}");
        assert!(open(folder.path()).is_err());
    }

    #[test]
    fn edt_01_a_document_gets_its_extension() {
        for (chosen, expected) in [
            ("a", "a.rmath"),
            ("Report 1.2", "Report 1.2.rmath"),
            ("a.rmath", "a.rmath"),
            ("a.RMATH", "a.RMATH"),
        ] {
            assert_eq!(
                with_extension(chosen.into(), EXTENSION),
                PathBuf::from(expected)
            );
        }
    }
}
