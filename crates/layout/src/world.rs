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

/// The names by which Typst knows the bundled fonts. It chooses the font for math
/// itself: New Computer Modern Math.
pub const SERIF_FONT: &str = "New Computer Modern";
pub const SANS_FONT: &str = "New Computer Modern Sans";
pub const CODE_FONT: &str = "DejaVu Sans Mono";

/// The license of each font lies beside it (plan Section 18).
const FONTS: [&[u8]; 10] = [
    include_bytes!("../fonts/NewCM10-Book.otf"),
    include_bytes!("../fonts/NewCM10-BookItalic.otf"),
    include_bytes!("../fonts/NewCM10-Bold.otf"),
    include_bytes!("../fonts/NewCM10-BoldItalic.otf"),
    include_bytes!("../fonts/NewCMSans10-Book.otf"),
    include_bytes!("../fonts/NewCMSans10-BookOblique.otf"),
    include_bytes!("../fonts/NewCMSans10-Bold.otf"),
    include_bytes!("../fonts/NewCMSans10-BoldOblique.otf"),
    include_bytes!("../fonts/NewCMMath-Book.otf"),
    include_bytes!("../fonts/DejaVuSansMono.ttf"),
];

/// Loading fonts is slow, so it happens once.
pub static WORLD: LazyLock<BundledWorld> = LazyLock::new(|| {
    let fonts: Vec<Font> = FONTS
        .into_iter()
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

    /// Otherwise Typst would quietly use another font.
    #[test]
    fn sty_02_every_font_is_found_by_its_name() {
        let families: Vec<_> = WORLD.book().families().map(|(name, _)| name).collect();
        assert_eq!(WORLD.fonts.len(), FONTS.len());
        for name in [SERIF_FONT, SANS_FONT, CODE_FONT, "New Computer Modern Math"] {
            assert!(families.contains(&name), "{name} not in {families:?}");
        }
    }
}
