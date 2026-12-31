//! The `.rmath` file: bytes to a document and back (plan Section 17).
//!
//! A file is a zip with a fixed layout, and nothing in it is compressed, so a
//! small file can never unpack into a huge one (SEC-11). Everything is checked
//! before a document comes out: a file is read completely or not at all
//! (SEC-10). The same document always gives the same bytes (FIL-05).

mod archive;
mod schema;

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use self::archive::Entry;
use crate::doc::{BlockId, Document, MAX_BLOCKS};
use crate::image::{ImageData, MAX_IMAGE_BYTES, MAX_IMAGES};

/// The version of the layout and schema that this app writes. Version 2 came with
/// M4. It adds optional fields to version 1, and gives one character a meaning.
/// Version 3 comes with M5, and adds images.
const SCHEMA_VERSION: u32 = 3;

const FORMAT_NAME: &str = "radium-math";
const MANIFEST: &str = "manifest.json";
const DOCUMENT: &str = "document.json";
/// The folder of the images.
const ASSETS: &str = "assets/";

/// The largest file that is opened, in bytes. Callers check it before they load a
/// file into memory.
pub const MAX_FILE_SIZE: u64 = 100 * 1024 * 1024;
const MAX_DOCUMENT_SIZE: u64 = 32 * 1024 * 1024;
/// The manifest, the document and its images.
const MAX_ENTRIES: usize = 2 + MAX_IMAGES;

/// Why a file cannot be read or written, for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    /// Another kind of file.
    NotRadium,
    /// Made by a newer version of the app (FIL-02).
    Newer {
        app_version: String,
    },
    TooLarge,
    /// The text says what is wrong.
    Damaged(String),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileError::NotRadium => f.write_str("This is not a Radium Notebook document."),
            FileError::Newer { app_version } => write!(
                f,
                "This document was made with a newer version of Radium Notebook ({app_version}). \
                 Update the app to open it."
            ),
            FileError::TooLarge => {
                f.write_str("This document is larger than Radium Notebook allows.")
            }
            FileError::Damaged(problem) => write!(f, "This document is damaged: {problem}."),
        }
    }
}

impl std::error::Error for FileError {}

fn damaged<T>(problem: impl Into<String>) -> Result<T, FileError> {
    Err(FileError::Damaged(problem.into()))
}

/// Unknown fields are allowed here only, so that the version can be read from the
/// manifest of any later version.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: String,
    schema_version: u32,
    app_version: String,
}

pub fn write(doc: &Document) -> Result<Vec<u8>, FileError> {
    // It could not be opened again.
    if doc.blocks.len() > MAX_BLOCKS {
        return Err(FileError::TooLarge);
    }
    let manifest = to_json(&Manifest {
        format: FORMAT_NAME.into(),
        schema_version: SCHEMA_VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
    })?;
    let document = to_json(&schema::Document::from(doc))?;
    if document.len() as u64 > MAX_DOCUMENT_SIZE {
        return Err(FileError::TooLarge);
    }
    let entry = |name, content| Entry { name, content };
    let mut entries = vec![entry(MANIFEST, &manifest), entry(DOCUMENT, &document)];
    let assets = assets(doc);
    let bytes: usize = assets.iter().map(|(_, image)| image.bytes().len()).sum();
    if assets.len() > MAX_IMAGES || bytes > MAX_IMAGE_BYTES {
        return Err(FileError::TooLarge);
    }
    let names: Vec<String> = assets
        .iter()
        .map(|(name, _)| format!("{ASSETS}{name}"))
        .collect();
    for (name, (_, image)) in names.iter().zip(&assets) {
        entries.push(entry(name, image.bytes()));
    }
    archive::write(&entries).ok_or(FileError::TooLarge)
}

/// The images with their file names. Each is stored once, and named after the first
/// block that shows it.
fn assets(doc: &Document) -> Vec<(String, &Arc<ImageData>)> {
    let name =
        |(id, image): (BlockId, &ImageData)| format!("{}.{}", id.0, image.format().extension());
    let images = doc.images().into_iter();
    images
        .map(|(id, image)| (name((id, image)), image))
        .collect()
}

/// Indented and in a fixed order, so that two versions of a document can be
/// compared line by line.
fn to_json(value: &impl Serialize) -> Result<Vec<u8>, FileError> {
    let json = serde_json::to_vec_pretty(value);
    let mut json = json.map_err(|error| FileError::Damaged(error.to_string()))?;
    json.push(b'\n');
    Ok(json)
}

pub fn read(bytes: &[u8]) -> Result<Document, FileError> {
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(FileError::TooLarge);
    }
    // Every version of the format begins with the manifest, uncompressed.
    let manifest = archive::first(bytes).filter(|entry| entry.name == MANIFEST);
    let manifest = manifest.ok_or(FileError::NotRadium)?.content;
    let manifest: Manifest = serde_json::from_slice(manifest).map_err(|_| FileError::NotRadium)?;
    if manifest.format != FORMAT_NAME {
        return Err(FileError::NotRadium);
    }
    // The same structs read all versions. A version that changes what older files mean
    // adds a function here that turns those into its own.
    let version = manifest.schema_version;
    match version {
        1..=SCHEMA_VERSION => {}
        newer if newer > SCHEMA_VERSION => {
            // It ends up in a message, so it must look like a version.
            let is_version = |c: &char| c.is_ascii_alphanumeric() || ".-+".contains(*c);
            let app_version = manifest.app_version.chars().filter(is_version).take(20);
            let app_version = app_version.collect();
            return Err(FileError::Newer { app_version });
        }
        _ => return damaged("its version is not valid"),
    }
    let Some(entries) = archive::read(bytes, MAX_ENTRIES) else {
        return damaged("some of it is missing or was changed outside Radium Notebook");
    };
    // Only names from the fixed layout, so no name can lead anywhere else.
    let [_, document, files @ ..] = entries.as_slice() else {
        return damaged("it does not contain the right files");
    };
    if document.name != DOCUMENT {
        return damaged(format!("{DOCUMENT} is missing"));
    }
    if document.content.len() as u64 > MAX_DOCUMENT_SIZE {
        return Err(FileError::TooLarge);
    }
    let document: schema::Document = serde_json::from_slice(document.content)
        .map_err(|error| FileError::Damaged(format!("{DOCUMENT} is not valid ({error})")))?;
    let document = if version == 1 {
        document.upgraded_from_1()
    } else {
        document
    };
    let mut images = Vec::new();
    for Entry { name, content } in files {
        let name = name.strip_prefix(ASSETS);
        match (name, ImageData::new(content.to_vec())) {
            (Some(name), Some(image)) => images.push((name, Arc::new(image))),
            _ => return damaged("it holds a file that is not an image"),
        }
    }
    let doc = document.read(&images)?;
    // The names are as this app gives them, and no image is left over.
    let expected = assets(&doc);
    let expected = expected.iter().map(|(name, _)| name.as_str());
    if !expected.eq(images.iter().map(|(name, _)| *name)) {
        return damaged("its images are not the ones it shows");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests;
