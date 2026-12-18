//! The embedded Noto Sans, Regular and Bold (OFL-1.1, unmodified).

use swash::FontRef;

/// Upstream release of the embedded font files.
pub const NOTO_SANS_VERSION: &str = "2.015";

/// The SIL Open Font License 1.1 text and copyright notice that must ship
/// with any binary embedding this crate's font (`OFL.txt`, unmodified).
pub const NOTO_SANS_NOTICE: &str = include_str!("../fonts/noto-sans-2.015/OFL.txt");

static REGULAR: &[u8] = include_bytes!("../fonts/noto-sans-2.015/NotoSans-Regular.ttf");
static BOLD: &[u8] = include_bytes!("../fonts/noto-sans-2.015/NotoSans-Bold.ttf");

/// The two weights the renderer uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Bold,
}

/// Why the fonts cannot be used. The host then draws the whole session
/// with the cells.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontError {
    /// A font file is not a readable font, or lacks a required glyph.
    Unreadable,
}

/// The embedded font, in both weights.
#[derive(Clone, Copy)]
pub struct Fonts {
    regular: FontRef<'static>,
    bold: FontRef<'static>,
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fonts(Noto Sans)")
    }
}

impl Fonts {
    /// Noto Sans Regular and Bold, checked to cover the required text (`required`).
    pub fn noto_sans() -> Result<Self, FontError> {
        let regular = FontRef::from_index(REGULAR, 0).ok_or(FontError::Unreadable)?;
        let bold = FontRef::from_index(BOLD, 0).ok_or(FontError::Unreadable)?;
        let fonts = Self { regular, bold };
        for weight in [Weight::Regular, Weight::Bold] {
            let font = fonts.get(weight);
            if font.metrics(&[]).units_per_em == 0 || required().any(|c| font.charmap().map(c) == 0)
            {
                return Err(FontError::Unreadable);
            }
        }
        Ok(fonts)
    }

    pub(crate) fn get(&self, weight: Weight) -> FontRef<'static> {
        match weight {
            Weight::Regular => self.regular,
            Weight::Bold => self.bold,
        }
    }

    /// Whether `c` has a glyph in `weight`.
    pub fn has_glyph(&self, c: char, weight: Weight) -> bool {
        self.get(weight).charmap().map(c) != 0
    }
}

fn range(from: u32, to: u32) -> impl Iterator<Item = char> {
    (from..=to).filter_map(char::from_u32)
}

/// The text both weights must draw: ASCII, Latin-1 (but the soft hyphen,
/// which is never drawn), Latin Extended-A and French typography.
pub(crate) fn required() -> impl Iterator<Item = char> {
    range(0x20, 0x7E)
        .chain(range(0xA0, 0xFF).filter(|c| *c != '\u{AD}'))
        .chain(range(0x100, 0x17F))
        .chain("‘’‚“”„‹›‐‑–—…€\u{202F}\u{2009}−•·".chars())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_weights_load_and_cover_the_required_text() {
        let fonts = Fonts::noto_sans().unwrap();
        for weight in [Weight::Regular, Weight::Bold] {
            let missing: Vec<String> = required()
                .filter(|c| !fonts.has_glyph(*c, weight))
                .map(|c| format!("U+{:04X}", u32::from(c)))
                .collect();
            assert!(missing.is_empty(), "{weight:?}: {missing:?}");
        }
    }

    #[test]
    fn marks_are_not_glyphs_of_this_font() {
        // Drawn as shapes instead; text holding them is refused.
        let fonts = Fonts::noto_sans().unwrap();
        for c in "✓✗●←↑→↓⏎◀▶".chars() {
            assert!(
                !fonts.has_glyph(c, Weight::Regular),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    #[test]
    fn the_notice_is_the_upstream_licence() {
        assert!(NOTO_SANS_NOTICE
            .starts_with("Copyright 2022 The Noto Project Authors (https://github.com/notofonts/latin-greek-cyrillic)"));
        assert!(NOTO_SANS_NOTICE.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
    }
}
