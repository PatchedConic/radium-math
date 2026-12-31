//! How the document looks: its paper (STY-01) and its theme (STY-02). Nothing here
//! changes a result.

use crate::doc::MAX_HEADING_LEVEL;

/// Lengths of the page are in micrometers, in which hundredths of an inch and
/// millimeters are both whole numbers.
pub type Micrometers = u32;

pub const INCH: Micrometers = 25_400;
pub const MILLIMETER: Micrometers = 1_000;

/// The margins stay between these, so that there is always room for text.
pub const MIN_MARGIN: Micrometers = 5 * MILLIMETER;
pub const MAX_MARGIN: Micrometers = 75 * MILLIMETER;

fn points(length: Micrometers) -> f64 {
    f64::from(length) / f64::from(INCH) * 72.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Design {
    pub page: PageSetup,
    pub theme: Theme,
    pub numbering: Numbering,
}

/// What is numbered (STY-04, IMG-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numbering {
    /// Except those that are switched off themselves.
    pub equations: bool,
    /// Images with a caption.
    pub figures: bool,
    /// The heading level that sections begin at. `None` if they have no numbers.
    pub sections: Option<u8>,
}

impl Default for Numbering {
    fn default() -> Numbering {
        Numbering {
            equations: false,
            figures: true,
            sections: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paper {
    #[default]
    Letter,
    A4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSetup {
    pub paper: Paper,
    pub is_landscape: bool,
    pub margins: Margins,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Margins {
    pub left: Micrometers,
    pub right: Micrometers,
    pub top: Micrometers,
    pub bottom: Micrometers,
}

impl Default for PageSetup {
    /// Letter paper with margins of one inch.
    fn default() -> PageSetup {
        PageSetup {
            paper: Paper::Letter,
            is_landscape: false,
            margins: Margins {
                left: INCH,
                right: INCH,
                top: INCH,
                bottom: INCH,
            },
        }
    }
}

impl PageSetup {
    /// The width and height of the paper, as it is turned.
    fn paper_size(&self) -> (Micrometers, Micrometers) {
        let (short, long) = match self.paper {
            Paper::Letter => (17 * INCH / 2, 11 * INCH),
            Paper::A4 => (210 * MILLIMETER, 297 * MILLIMETER),
        };
        if self.is_landscape {
            (long, short)
        } else {
            (short, long)
        }
    }

    /// The width and height of the paper, in points (1/72 inch).
    pub fn paper_points(&self) -> (f64, f64) {
        let (width, height) = self.paper_size();
        (points(width), points(height))
    }

    /// The left and top margin, in points: where the text begins.
    pub fn corner(&self) -> (f64, f64) {
        (points(self.margins.left), points(self.margins.top))
    }

    /// The width of the text, in points.
    pub fn text_width(&self) -> f64 {
        let Margins { left, right, .. } = self.margins;
        points(self.paper_size().0.saturating_sub(left + right))
    }

    /// The height of the text on a full page, in points.
    pub fn text_height(&self) -> f64 {
        let Margins { top, bottom, .. } = self.margins;
        points(self.paper_size().1.saturating_sub(top + bottom))
    }
}

/// The bundled font families. Math and code have fonts of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontFamily {
    Serif,
    Sans,
}

/// Red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 3]);

/// A font size in half points, so that 10.5 pt is a whole number.
pub type HalfPoints = u8;

pub const MIN_SIZE: HalfPoints = 16;
/// The largest size of ordinary text.
pub const MAX_TEXT_SIZE: HalfPoints = 32;
pub const MAX_HEADING_SIZE: HalfPoints = 72;
/// In percent of the usual distance between lines.
pub const MAX_LINE_SPACING: u8 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadingStyle {
    pub size: HalfPoints,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub text_font: FontFamily,
    pub text_size: HalfPoints,
    /// In percent, from 100 to `MAX_LINE_SPACING`.
    pub line_spacing: u8,
    pub heading_font: FontFamily,
    pub heading_color: Color,
    /// For levels 1 to 4.
    pub headings: [HeadingStyle; 4],
    pub link_color: Color,
}

const fn bold(size: HalfPoints) -> HeadingStyle {
    HeadingStyle {
        size,
        bold: true,
        italic: false,
    }
}

const STANDARD: Theme = Theme {
    text_font: FontFamily::Serif,
    text_size: 22,
    line_spacing: 100,
    heading_font: FontFamily::Serif,
    heading_color: Color([0, 0, 0]),
    headings: [bold(36), bold(28), bold(24), bold(22)],
    link_color: Color([0x1a, 0x4f, 0xa0]),
};

/// Themes to start from. The first is that of a new document.
pub const THEMES: [(&str, Theme); 3] = [
    ("Standard", STANDARD),
    (
        "Modern",
        Theme {
            text_font: FontFamily::Sans,
            line_spacing: 110,
            heading_font: FontFamily::Sans,
            heading_color: Color([0x1f, 0x3a, 0x5f]),
            ..STANDARD
        },
    ),
    (
        "Compact",
        Theme {
            text_size: 19,
            headings: [bold(28), bold(24), bold(21), bold(19)],
            ..STANDARD
        },
    ),
];

impl Default for Theme {
    fn default() -> Theme {
        STANDARD
    }
}

impl Design {
    /// The same with every number brought into its limits.
    pub fn clamped(mut self) -> Design {
        let Margins {
            left,
            right,
            top,
            bottom,
        } = &mut self.page.margins;
        for margin in [left, right, top, bottom] {
            *margin = (*margin).clamp(MIN_MARGIN, MAX_MARGIN);
        }
        if let Some(level) = &mut self.numbering.sections {
            *level = (*level).clamp(1, MAX_HEADING_LEVEL);
        }
        let theme = &mut self.theme;
        theme.text_size = theme.text_size.clamp(MIN_SIZE, MAX_TEXT_SIZE);
        theme.line_spacing = theme.line_spacing.clamp(100, MAX_LINE_SPACING);
        for heading in &mut theme.headings {
            heading.size = heading.size.clamp(MIN_SIZE, MAX_HEADING_SIZE);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sty_01_the_room_for_text_follows_paper_and_margins() {
        let mut page = PageSetup::default();
        assert_eq!((page.text_width(), page.text_height()), (468.0, 648.0));
        assert_eq!(page.corner(), (72.0, 72.0));
        page.is_landscape = true;
        assert_eq!((page.text_width(), page.text_height()), (648.0, 468.0));
        assert_eq!(page.paper_points(), (792.0, 612.0));
        page.paper = Paper::A4;
        page.margins.left = 20 * MILLIMETER;
        page.margins.right = 27 * MILLIMETER;
        // 250 mm in points.
        assert!((page.text_width() - 708.661_417).abs() < 1e-5);
    }

    #[test]
    fn sty_01_there_is_room_for_text_with_any_margins() {
        let huge = Margins {
            left: u32::MAX,
            right: u32::MAX,
            top: u32::MAX,
            bottom: u32::MAX,
        };
        for paper in [Paper::Letter, Paper::A4] {
            for is_landscape in [false, true] {
                let page = PageSetup {
                    paper,
                    is_landscape,
                    margins: huge,
                };
                let design = Design {
                    page,
                    ..Design::default()
                };
                let page = design.clamped().page;
                assert!(page.text_width() > 170.0 && page.text_height() > 170.0);
            }
        }
    }

    #[test]
    fn sty_02_the_built_in_themes_are_within_the_limits() {
        assert_eq!(THEMES[0].1, Theme::default());
        for (name, theme) in THEMES {
            let design = Design {
                theme,
                ..Design::default()
            };
            assert_eq!(design.clamped(), design, "{name}");
        }
    }
}
