//! Typst's environment: the bundled fonts, and nothing else.
//!
//! Typst asks its `World` for every file and font. This one refuses all files,
//! so a document cannot reach the disk or the network (SEC-06, SEC-07).

use std::sync::LazyLock;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

pub struct BundledWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    main: FileId,
}

/// For testing Asian text in M1-T2. Typst falls back to it for characters that
/// the other fonts lack.
const JAPANESE_FONT: &[u8] = include_bytes!("../fonts/NotoSansJP-Regular.otf");

/// Loading fonts is slow, so it happens once.
pub static WORLD: LazyLock<BundledWorld> = LazyLock::new(|| {
    let fonts: Vec<Font> = typst_assets::fonts()
        .chain([JAPANESE_FONT])
        .flat_map(|data| Font::iter(Bytes::new(data)))
        .collect();
    let path = VirtualPath::new("document").expect("a fixed, valid path");
    BundledWorld {
        library: LazyHash::new(Library::default()),
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
        main: RootedPath::new(VirtualRoot::Project, path).intern(),
    }
});

impl World for BundledWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    /// An ID for our spans to carry. No file exists behind it.
    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, _id: FileId) -> FileResult<Source> {
        Err(FileError::AccessDenied)
    }

    fn file(&self, _id: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_06_world_refuses_every_file() {
        assert!(WORLD.source(WORLD.main()).is_err());
        assert!(WORLD.file(WORLD.main()).is_err());
    }
}
