//! Monospace bitmap fonts read from unmodified BDF files.
//!
//! Every glyph must fit the font's cell exactly: its advance is one cell
//! wide and its bitmap lies within the cell. Glyphs that do not are left
//! out, so a screen that needs them is refused rather than drawn wrongly.
//! There is no default or replacement glyph.

use std::collections::HashMap;

/// The Terminus Font version embedded in this crate.
pub const TERMINUS_VERSION: &str = "4.49.1";

/// The Terminus Font copyright and licence (SIL OFL 1.1), unmodified.
/// Ship it with every binary that embeds the font, for example in a
/// licences screen or in the package's licence directory.
pub const TERMINUS_NOTICE: &str = include_str!("../fonts/terminus-font-4.49.1/OFL.TXT");

const TER_16N: &str = include_str!("../fonts/terminus-font-4.49.1/ter-u16n.bdf");
const TER_16B: &str = include_str!("../fonts/terminus-font-4.49.1/ter-u16b.bdf");
const TER_24N: &str = include_str!("../fonts/terminus-font-4.49.1/ter-u24n.bdf");
const TER_24B: &str = include_str!("../fonts/terminus-font-4.49.1/ter-u24b.bdf");
const TER_32N: &str = include_str!("../fonts/terminus-font-4.49.1/ter-u32n.bdf");
const TER_32B: &str = include_str!("../fonts/terminus-font-4.49.1/ter-u32b.bdf");

/// Largest accepted cell, in pixels.
const MAX_CELL_WIDTH: u32 = 32;
const MAX_CELL_HEIGHT: u32 = 64;
/// Largest accepted number of glyphs in one BDF file.
const MAX_GLYPHS: usize = 70_000;

/// The embedded Terminus sizes, named by cell size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminusSize {
    /// 8 × 16 cells.
    Cell8x16,
    /// 12 × 24 cells.
    Cell12x24,
    /// 16 × 32 cells.
    Cell16x32,
}

impl TerminusSize {
    pub const ALL: [TerminusSize; 3] = [Self::Cell8x16, Self::Cell12x24, Self::Cell16x32];

    pub const fn cell(self) -> (u32, u32) {
        match self {
            Self::Cell8x16 => (8, 16),
            Self::Cell12x24 => (12, 24),
            Self::Cell16x32 => (16, 32),
        }
    }

    /// The largest size that still gives at least 80 × 24 cells on a
    /// `width` × `height` display, else the smallest size.
    pub fn for_display(width: u32, height: u32) -> Self {
        Self::ALL
            .into_iter()
            .rev()
            .find(|size| {
                let (w, h) = size.cell();
                width / w >= 80 && height / h >= 24
            })
            .unwrap_or(Self::Cell8x16)
    }

    fn sources(self) -> (&'static str, &'static str) {
        match self {
            Self::Cell8x16 => (TER_16N, TER_16B),
            Self::Cell12x24 => (TER_24N, TER_24B),
            Self::Cell16x32 => (TER_32N, TER_32B),
        }
    }
}

/// Why a BDF file was refused. Never contains file or screen content.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontError {
    /// A line or field the parser does not accept.
    Syntax,
    /// Not a character-cell or monospace font.
    NotMonospace,
    /// A cell larger than this renderer draws, or empty.
    CellSize,
    /// Two glyphs for the same character.
    Duplicate,
    TooManyGlyphs,
    /// The bold font's cell differs from the regular font's.
    WeightMismatch,
}

/// Font weight of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Bold,
}

/// One glyph: a row mask per pixel row, the most significant of the
/// `cell width` low bits being the leftmost pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Glyph {
    rows: Box<[u32]>,
}

impl Glyph {
    pub(crate) fn rows(&self) -> &[u32] {
        &self.rows
    }

    #[cfg(test)]
    pub(crate) fn has_ink(&self) -> bool {
        self.rows.iter().any(|row| *row != 0)
    }
}

/// A monospace bitmap font with a regular and an optional bold weight.
#[derive(Clone, Debug)]
pub struct CellFont {
    width: u32,
    height: u32,
    regular: HashMap<char, Glyph>,
    bold: Option<HashMap<char, Glyph>>,
}

impl CellFont {
    /// Embedded Terminus Font 4.49.1, regular and bold.
    pub fn terminus(size: TerminusSize) -> Self {
        let (regular, bold) = size.sources();
        // The embedded files are checked by this crate's tests.
        Self::from_bdf(regular, Some(bold)).expect("embedded Terminus Font parses")
    }

    /// Read a regular and an optional bold BDF font with the same cell.
    pub fn from_bdf(regular: &str, bold: Option<&str>) -> Result<Self, FontError> {
        let (width, height, regular) = parse_bdf(regular)?;
        let bold = match bold {
            None => None,
            Some(source) => {
                let (w, h, glyphs) = parse_bdf(source)?;
                if (w, h) != (width, height) {
                    return Err(FontError::WeightMismatch);
                }
                Some(glyphs)
            }
        };
        Ok(Self {
            width,
            height,
            regular,
            bold,
        })
    }

    /// Cell width and height in pixels.
    pub fn cell(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Whether the font has a one-cell glyph for `c` in `weight`.
    pub fn has_glyph(&self, c: char, weight: Weight) -> bool {
        self.glyph(c, weight).is_some()
    }

    pub(crate) fn glyph(&self, c: char, weight: Weight) -> Option<&Glyph> {
        match weight {
            Weight::Regular => self.regular.get(&c),
            Weight::Bold => self.bold.as_ref()?.get(&c),
        }
    }
}

struct Header {
    width: u32,
    height: u32,
    ascent: i64,
}

fn number(field: Option<&str>) -> Result<i64, FontError> {
    field
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or(FontError::Syntax)
}

fn parse_bdf(source: &str) -> Result<(u32, u32, HashMap<char, Glyph>), FontError> {
    let mut lines = source.lines();
    match lines
        .next()
        .map(str::split_whitespace)
        .and_then(|mut f| f.next())
    {
        Some("STARTFONT") => {}
        _ => return Err(FontError::Syntax),
    }
    let mut ascent = None;
    let mut descent = None;
    let mut spacing = None;
    let mut bounding = None;
    for line in lines.by_ref() {
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("FONTBOUNDINGBOX") => {
                let w = number(fields.next())?;
                let h = number(fields.next())?;
                bounding = Some((w, h));
            }
            Some("FONT_ASCENT") => ascent = Some(number(fields.next())?),
            Some("FONT_DESCENT") => descent = Some(number(fields.next())?),
            Some("SPACING") => spacing = fields.next().map(|s| s.trim_matches('"').to_owned()),
            Some("CHARS") => break,
            _ => {}
        }
    }
    if !matches!(spacing.as_deref(), Some("C") | Some("M")) {
        return Err(FontError::NotMonospace);
    }
    let (ascent, descent) = ascent.zip(descent).ok_or(FontError::Syntax)?;
    let (box_width, _) = bounding.ok_or(FontError::Syntax)?;
    let height = ascent.checked_add(descent).ok_or(FontError::CellSize)?;
    let width = u32::try_from(box_width).map_err(|_| FontError::CellSize)?;
    let height = u32::try_from(height).map_err(|_| FontError::CellSize)?;
    if width == 0 || height == 0 || width > MAX_CELL_WIDTH || height > MAX_CELL_HEIGHT {
        return Err(FontError::CellSize);
    }
    let header = Header {
        width,
        height,
        ascent,
    };

    let mut glyphs = HashMap::new();
    while let Some(line) = lines.next() {
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("STARTCHAR") => {
                if glyphs.len() >= MAX_GLYPHS {
                    return Err(FontError::TooManyGlyphs);
                }
                if let Some((c, glyph)) = parse_glyph(&mut lines, &header)? {
                    if glyphs.insert(c, glyph).is_some() {
                        return Err(FontError::Duplicate);
                    }
                }
            }
            Some("ENDFONT") => return Ok((width, height, glyphs)),
            _ => {}
        }
    }
    Err(FontError::Syntax)
}

/// Read one glyph up to `ENDCHAR`. `None` for glyphs that are not a
/// Unicode scalar value or do not fit the cell exactly.
fn parse_glyph<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    header: &Header,
) -> Result<Option<(char, Glyph)>, FontError> {
    let mut encoding = None;
    let mut advance = None;
    let mut bbx = None;
    loop {
        let line = lines.next().ok_or(FontError::Syntax)?;
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("ENCODING") => encoding = Some(number(fields.next())?),
            Some("DWIDTH") => advance = Some(number(fields.next())?),
            Some("BBX") => {
                bbx = Some((
                    number(fields.next())?,
                    number(fields.next())?,
                    number(fields.next())?,
                    number(fields.next())?,
                ))
            }
            Some("BITMAP") => break,
            Some("ENDCHAR") => return Err(FontError::Syntax),
            _ => {}
        }
    }
    let (w, h, x_offset, y_offset) = bbx.ok_or(FontError::Syntax)?;
    if !(0..=i64::from(MAX_CELL_WIDTH)).contains(&w)
        || !(0..=i64::from(MAX_CELL_HEIGHT)).contains(&h)
    {
        return Err(FontError::Syntax);
    }
    let bytes_per_row = usize::try_from((w + 7) / 8).map_err(|_| FontError::Syntax)?;
    let mut bitmap = Vec::with_capacity(h as usize);
    loop {
        let line = lines.next().ok_or(FontError::Syntax)?.trim();
        if line == "ENDCHAR" {
            break;
        }
        if bitmap.len() == h as usize || line.len() != bytes_per_row * 2 {
            return Err(FontError::Syntax);
        }
        let value = u64::from_str_radix(line, 16).map_err(|_| FontError::Syntax)?;
        // Left-align the row on `w` bits: drop the BDF padding bits.
        let padding = bytes_per_row as u32 * 8 - w as u32;
        bitmap.push(value >> padding);
    }
    if bitmap.len() != h as usize {
        return Err(FontError::Syntax);
    }

    let c = match encoding
        .and_then(|code| u32::try_from(code).ok())
        .and_then(char::from_u32)
    {
        Some(c) => c,
        None => return Ok(None),
    };
    // Wide arithmetic: offsets come from the file and may be extreme.
    let width = i128::from(header.width);
    let (w, h, x_offset) = (i128::from(w), i128::from(h), i128::from(x_offset));
    let top = i128::from(header.ascent) - (i128::from(y_offset) + h);
    let fits = advance.map(i128::from) == Some(width)
        && x_offset >= 0
        && x_offset + w <= width
        && top >= 0
        && top + h <= i128::from(header.height);
    if !fits {
        return Ok(None);
    }
    let mut rows = vec![0u32; header.height as usize];
    let shift = (width - x_offset - w) as u32;
    for (index, row) in bitmap.into_iter().enumerate() {
        rows[top as usize + index] = (row << shift) as u32;
    }
    Ok(Some((
        c,
        Glyph {
            rows: rows.into_boxed_slice(),
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: &str = "STARTFONT 2.1\nFONT tiny\nSIZE 4 75 75\nFONTBOUNDINGBOX 4 4 0 -1\n\
        STARTPROPERTIES 3\nFONT_ASCENT 3\nFONT_DESCENT 1\nSPACING \"C\"\nENDPROPERTIES\nCHARS 3\n\
        STARTCHAR A\nENCODING 65\nSWIDTH 500 0\nDWIDTH 4 0\nBBX 4 4 0 -1\nBITMAP\n60\n90\nF0\n90\nENDCHAR\n\
        STARTCHAR dot\nENCODING 46\nDWIDTH 4 0\nBBX 1 1 1 0\nBITMAP\n80\nENDCHAR\n\
        STARTCHAR wide\nENCODING 87\nDWIDTH 8 0\nBBX 8 4 0 -1\nBITMAP\nFF\nFF\nFF\nFF\nENDCHAR\n\
        ENDFONT\n";

    #[test]
    fn places_bitmaps_by_their_bounding_box() {
        let font = CellFont::from_bdf(TINY, None).unwrap();
        assert_eq!(font.cell(), (4, 4));
        let a = font.glyph('A', Weight::Regular).unwrap();
        assert_eq!(a.rows(), &[0b0110, 0b1001, 0b1111, 0b1001]);
        // One pixel at x = 1 on the baseline row (the third, above descent).
        let dot = font.glyph('.', Weight::Regular).unwrap();
        assert_eq!(dot.rows(), &[0, 0, 0b0100, 0]);
    }

    #[test]
    fn leaves_out_glyphs_wider_than_a_cell() {
        let font = CellFont::from_bdf(TINY, None).unwrap();
        assert!(!font.has_glyph('W', Weight::Regular));
        assert!(!font.has_glyph('A', Weight::Bold));
    }

    #[test]
    fn refuses_proportional_fonts_and_bad_bitmaps() {
        let proportional = TINY.replace("SPACING \"C\"", "SPACING \"P\"");
        assert_eq!(
            CellFont::from_bdf(&proportional, None).unwrap_err(),
            FontError::NotMonospace
        );
        let short_row = TINY.replace("\n60\n", "\n6\n");
        assert_eq!(
            CellFont::from_bdf(&short_row, None).unwrap_err(),
            FontError::Syntax
        );
        let duplicate = TINY.replace("ENCODING 46", "ENCODING 65");
        assert_eq!(
            CellFont::from_bdf(&duplicate, None).unwrap_err(),
            FontError::Duplicate
        );
        let truncated = &TINY[..TINY.len() - 8];
        assert_eq!(
            CellFont::from_bdf(truncated, None).unwrap_err(),
            FontError::Syntax
        );
    }

    #[test]
    fn every_embedded_terminus_size_parses_with_its_cell() {
        for size in TerminusSize::ALL {
            let font = CellFont::terminus(size);
            assert_eq!(font.cell(), size.cell());
        }
    }

    #[test]
    fn picks_the_largest_size_with_80_by_24_cells() {
        assert_eq!(TerminusSize::for_display(640, 480), TerminusSize::Cell8x16);
        assert_eq!(TerminusSize::for_display(800, 600), TerminusSize::Cell8x16);
        // QEMU's default VGA mode.
        assert_eq!(
            TerminusSize::for_display(1024, 768),
            TerminusSize::Cell12x24
        );
        // 80 × 25 cells of 16 × 32.
        assert_eq!(
            TerminusSize::for_display(1280, 800),
            TerminusSize::Cell16x32
        );
        assert_eq!(
            TerminusSize::for_display(1279, 800),
            TerminusSize::Cell12x24
        );
        assert_eq!(
            TerminusSize::for_display(1920, 1080),
            TerminusSize::Cell16x32
        );
        assert_eq!(TerminusSize::for_display(320, 200), TerminusSize::Cell8x16);
    }

    #[test]
    fn the_notice_is_the_unmodified_licence() {
        assert!(TERMINUS_NOTICE.starts_with("Copyright (C) 2020 Dimitar Toshkov Zhekov,"));
        assert!(TERMINUS_NOTICE.contains("with Reserved Font Name \"Terminus Font\"."));
        assert!(TERMINUS_NOTICE.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
    }
}
