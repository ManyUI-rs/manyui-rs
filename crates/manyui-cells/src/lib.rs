//! Draw **public** manyui-tui screens as a monospace bitmap cell grid.
//!
//! The screen model is manyui-tui's: a [`Document`] is laid out by a
//! [`DocumentController`] into terminal cells, exactly as on a text
//! console, and each cell is then drawn with a bitmap glyph onto a
//! [`PublicPixels`] target, such as a KMS surface.
//!
//! # Public only
//!
//! Nothing here is suitable for secrets: cells, glyph runs and the target
//! may be copied and are never zeroized. A document with a slot for
//! on-screen-only content is refused before anything is laid out, and no
//! API takes a `PrivateView`. That refusal does not prove that other text
//! holds no secret: keeping secrets out of public documents stays the
//! host's responsibility. A private path needs its own end-to-end memory,
//! scanout and clearing contract.
//!
//! # Drawn is not presented
//!
//! A CPU draw is not an acknowledgement. A [`ControllerGate`] owns the
//! document and its [`DocumentController`]; [`CellRenderer::draw`] lays
//! out a copy (which marks the focused row as shown, MUI-029) and returns
//! a [`FrameToken`] bound to the gate and its current epoch. The host
//! passes the token to [`ControllerGate::presented`] only when its
//! platform reports that very frame scanned out, for example through
//! manyui-kms's presentation gate. The copy is committed only if it is
//! still the pending frame and no key, document change or loss
//! ([`ControllerGate::invalidate`]) happened since; a late, superseded or
//! foreign acknowledgement is refused and closes keys until a current
//! frame is presented. Navigation keys are accepted while a committed
//! frame is on screen; an action (Activate, Toggle, a choice...) only
//! while no key has moved the state since that frame. Cancel and
//! Interrupt pass in any state. See `manyui-gate` for the exact rules
//! and for identity scope (one process, no fork).
//!
//! These are host obligations this crate cannot check: acknowledge only
//! a frame the platform actually scanned out, and call `invalidate` on
//! any surface, seat, VT or keyboard focus change.
//!
//! # Supported cells
//!
//! A cell is drawn only when all of these hold, else the **whole frame**
//! is refused before a single pixel is written ([`DrawError::Cell`]):
//!
//! - its symbol is exactly one Unicode scalar value. Grapheme clusters of
//!   several scalars (a base letter with a combining accent, emoji
//!   sequences) are refused, never normalized or substituted: a
//!   precomposed `é` is drawn, `e` + U+0301 is not;
//! - that character is one cell wide by `unicode-width` 0.2 (the measure
//!   ratatui lays cells out with); two-cell characters are refused;
//! - the font has a one-cell glyph for it in the cell's weight, or it is
//!   one of the [`INKLESS_SPACES`], which are drawn as background;
//! - it is not in U+2800–U+28FF: Terminus has glyphs there but states it
//!   does not support Braille;
//! - its modifiers are among bold (the bold font), dim (foreground halfway
//!   to background) and reversed (colours swapped).
//!
//! Errors carry positions and reasons only, never screen text.
//!
//! # What a frame does not prove
//!
//! Checking cells proves that the laid-out grid is drawn exactly, not
//! that the document is entirely visible. The layout is manyui-tui's paged
//! mode: a [`PageInfo`] with `max_offset > 0` shows one page. A title is
//! drawn in the frame's border and may be cut by ratatui before any cell
//! is checked. `Presentation::console` replaces characters outside Latin-1
//! by `?`. Where a screen must be seen whole (a confirmation, a long
//! title), the host checks the source text and the page bounds itself.

#![forbid(unsafe_code)]

#[cfg(test)]
mod corpus;
mod font;
mod gate;

pub use font::{CellFont, FontError, TerminusSize, Weight, TERMINUS_NOTICE, TERMINUS_VERSION};
pub use gate::{ControllerGate, FocusCause, FrameToken, GateError, TuiController};

use manyui_core::{Document, Widget};
use manyui_gate::DrawFailure;
#[cfg(doc)]
use manyui_tui::{DocumentController, PageInfo};
use manyui_tui::{Presentation, RenderError};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use ratatui::Terminal;
use unicode_width::UnicodeWidthChar;

/// Space characters of general category Zs that are one cell wide and
/// carry no ink. They are drawn as background whether or not the font has
/// a glyph for them (Terminus has none for U+202F).
pub const INKLESS_SPACES: [char; 15] = [
    '\u{0020}', '\u{00A0}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}',
    '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{202F}', '\u{205F}',
];

/// Characters refused even when the font has a glyph for them.
const REFUSED: std::ops::RangeInclusive<char> = '\u{2800}'..='\u{28FF}';

/// An opaque RGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// `0x00RRGGBB`, the layout of `manyui_kms_core::surface::Color`.
    pub const fn value(self) -> u32 {
        (self.0 as u32) << 16 | (self.1 as u32) << 8 | self.2 as u32
    }

    fn halfway(self, other: Rgb) -> Rgb {
        let mid = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
        Rgb(
            mid(self.0, other.0),
            mid(self.1, other.1),
            mid(self.2, other.2),
        )
    }

    /// The ink a dim cell gets with this foreground on `background`:
    /// halfway between the two.
    pub fn dimmed(self, background: Rgb) -> Rgb {
        self.halfway(background)
    }

    /// WCAG 2 relative luminance, from 0 (black) to 1 (white).
    pub fn luminance(self) -> f64 {
        let channel = |v: u8| {
            let c = f64::from(v) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// WCAG 2 contrast ratio between two colours, from 1 to 21. Text needs
    /// at least 4.5 (AA); check dim text with [`Rgb::dimmed`].
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

/// Colours for ratatui's default and its 16 named colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// `Color::Reset` as a foreground.
    pub foreground: Rgb,
    /// `Color::Reset` as a background, and the margin around the grid.
    pub background: Rgb,
    /// Black, red, green, yellow, blue, magenta, cyan, gray, dark gray,
    /// light red, light green, light yellow, light blue, light magenta,
    /// light cyan and white, in ratatui's order.
    pub named: [Rgb; 16],
}

impl Palette {
    /// The Linux virtual console's VGA colours, light gray on black: the
    /// values manyui-tui maps theme tokens to.
    ///
    /// Not an accessible palette as is: dim text (light gray halfway to
    /// black, #555555) has a contrast of about 2.9:1 on black, below the
    /// 4.5:1 text needs. Hosts check their own palette with
    /// [`Rgb::contrast`] and [`Rgb::dimmed`], or avoid dim.
    pub const fn vga() -> Self {
        Self {
            foreground: Rgb(0xaa, 0xaa, 0xaa),
            background: Rgb(0x00, 0x00, 0x00),
            named: [
                Rgb(0x00, 0x00, 0x00),
                Rgb(0xaa, 0x00, 0x00),
                Rgb(0x00, 0xaa, 0x00),
                Rgb(0xaa, 0x55, 0x00),
                Rgb(0x00, 0x00, 0xaa),
                Rgb(0xaa, 0x00, 0xaa),
                Rgb(0x00, 0xaa, 0xaa),
                Rgb(0xaa, 0xaa, 0xaa),
                Rgb(0x55, 0x55, 0x55),
                Rgb(0xff, 0x55, 0x55),
                Rgb(0x55, 0xff, 0x55),
                Rgb(0xff, 0xff, 0x55),
                Rgb(0x55, 0x55, 0xff),
                Rgb(0xff, 0x55, 0xff),
                Rgb(0x55, 0xff, 0xff),
                Rgb(0xff, 0xff, 0xff),
            ],
        }
    }

    fn resolve(&self, color: Color, default: Rgb) -> Rgb {
        let named = |index: usize| self.named[index];
        match color {
            Color::Reset => default,
            Color::Black => named(0),
            Color::Red => named(1),
            Color::Green => named(2),
            Color::Yellow => named(3),
            Color::Blue => named(4),
            Color::Magenta => named(5),
            Color::Cyan => named(6),
            Color::Gray => named(7),
            Color::DarkGray => named(8),
            Color::LightRed => named(9),
            Color::LightGreen => named(10),
            Color::LightYellow => named(11),
            Color::LightBlue => named(12),
            Color::LightMagenta => named(13),
            Color::LightCyan => named(14),
            Color::White => named(15),
            Color::Rgb(r, g, b) => Rgb(r, g, b),
            Color::Indexed(index) => indexed(index, &self.named),
        }
    }
}

/// xterm's 256-colour table: 16 named colours, a 6 × 6 × 6 cube, 24 grays.
fn indexed(index: u8, named: &[Rgb; 16]) -> Rgb {
    match index {
        0..=15 => named[usize::from(index)],
        16..=231 => {
            let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            let i = index - 16;
            Rgb(level(i / 36), level(i / 6 % 6), level(i % 6))
        }
        232..=255 => {
            let v = 8 + 10 * (index - 232);
            Rgb(v, v, v)
        }
    }
}

/// The target refused a rectangle. Carries no pixel or screen content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetError;

/// Somewhere to draw public pixels, such as an off-screen KMS surface.
///
/// Implementations must only ever hold public content: the renderer never
/// clears or zeroizes what it drew.
pub trait PublicPixels {
    /// Width and height in pixels.
    fn size(&self) -> (u32, u32);

    /// Fill a rectangle that lies within [`Self::size`].
    fn fill_rect(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        colour: Rgb,
    ) -> Result<(), TargetError>;
}

/// Why a cell cannot be drawn.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellIssue {
    /// A grapheme cluster of several scalar values.
    Sequence,
    /// A character that is not one cell wide.
    Width,
    /// No one-cell glyph in this weight, or a refused range.
    NoGlyph,
    /// A modifier other than bold, dim and reversed.
    Modifier,
}

/// Why a screen was not drawn. Never contains screen text.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawError {
    /// The document has a slot for on-screen-only content.
    OnScreenOnly,
    /// manyui-tui could not lay the document out on this grid.
    Render(RenderError),
    /// A cell this renderer cannot draw exactly; nothing was drawn.
    Cell {
        column: u16,
        row: u16,
        issue: CellIssue,
    },
    /// The target is smaller than one cell, or larger than
    /// [`MAX_TARGET_SIDE`] or [`MAX_TARGET_PIXELS`].
    GridSize,
    /// The target's size changed since the renderer was made.
    TargetResized,
    /// The target refused a rectangle; it may hold a partial frame and
    /// must not be presented.
    Target,
    /// The gate is closed for good ([`GateError::Exhausted`]).
    Exhausted,
    /// The gate refused the host's focused choice
    /// ([`GateError::UnknownChoice`]); nothing was drawn.
    FocusRefused,
}

/// Largest accepted target width or height, in pixels.
pub const MAX_TARGET_SIDE: u32 = 16_384;
/// Largest accepted target area, in pixels: 8K UHD (7680 × 4320).
pub const MAX_TARGET_PIXELS: u64 = 7_680 * 4_320;

/// Lays documents out in cells and draws them on a target of fixed size.
pub struct CellRenderer {
    font: CellFont,
    palette: Palette,
    size: (u32, u32),
    terminal: Terminal<TestBackend>,
}

impl CellRenderer {
    /// A renderer for a `width` × `height` pixel target. The grid is as
    /// many whole cells as fit, centred, with a background margin.
    pub fn new(
        font: CellFont,
        palette: Palette,
        width: u32,
        height: u32,
    ) -> Result<Self, DrawError> {
        if width > MAX_TARGET_SIDE
            || height > MAX_TARGET_SIDE
            || u64::from(width) * u64::from(height) > MAX_TARGET_PIXELS
        {
            return Err(DrawError::GridSize);
        }
        let (cell_width, cell_height) = font.cell();
        let columns = u16::try_from(width / cell_width).map_err(|_| DrawError::GridSize)?;
        let rows = u16::try_from(height / cell_height).map_err(|_| DrawError::GridSize)?;
        if columns == 0 || rows == 0 {
            return Err(DrawError::GridSize);
        }
        let terminal =
            Terminal::new(TestBackend::new(columns, rows)).map_err(|_| DrawError::GridSize)?;
        Ok(Self {
            font,
            palette,
            size: (width, height),
            terminal,
        })
    }

    /// The grid in cells: columns, rows.
    pub fn grid(&self) -> (u16, u16) {
        let area = self.terminal.backend().buffer().area;
        (area.width, area.height)
    }

    /// Lay the gate's document out with a copy of its controller and
    /// `presentation`, as the text console would, then draw every cell on
    /// `target`. Returns the token to acknowledge once this frame is
    /// actually presented; the gate's controller is unchanged until then.
    ///
    /// The whole grid is checked before drawing: on any error but
    /// [`DrawError::Target`], `target` is left unchanged. On
    /// [`DrawError::Target`] it may hold a partial frame that must not be
    /// presented. A draw that fails before writing leaves the gate as it
    /// was; once it starts writing, the pending frame is discarded, so its
    /// late acknowledgement is refused and closes keys.
    ///
    /// The target must be distinct from every buffer displayed or in
    /// flight for scanout, and stay unchanged from this draw until its
    /// acknowledgement. Bind the token to the platform's own submission
    /// (flip cookie, CRTC, generation); neither the token nor
    /// [`ControllerGate::can_act`] is a hardware event.
    pub fn draw(
        &mut self,
        gate: &mut ControllerGate,
        presentation: &Presentation<'_>,
        target: &mut impl PublicPixels,
    ) -> Result<FrameToken, DrawError> {
        if has_slot(gate.document()) {
            return Err(DrawError::OnScreenOnly);
        }
        if target.size() != self.size {
            return Err(DrawError::TargetResized);
        }
        let (token, ()) = gate
            .draw(|draft| -> Result<(manyui_tui::PageInfo, ()), DrawError> {
                let document = draft.document();
                let copy = &mut draft.controller().0;
                let mut laid_out = Err(RenderError::AreaTooSmall);
                self.terminal
                    .draw(|frame| {
                        laid_out = copy.render_with(frame, frame.area(), document, presentation);
                    })
                    .map_err(|_| DrawError::GridSize)?;
                let page = laid_out.map_err(DrawError::Render)?;
                draw_buffer(
                    self.terminal.backend().buffer(),
                    &self.font,
                    &self.palette,
                    self.size,
                    target,
                    // From the first write on, the target no longer holds
                    // the pending frame's pixels, even if this draw then
                    // fails.
                    || draft.before_writing(),
                )?;
                Ok((page, ()))
            })
            .map_err(|failure| match failure {
                DrawFailure::Draw(error) => error,
                DrawFailure::Gate(GateError::UnknownChoice) => DrawError::FocusRefused,
                DrawFailure::Gate(_) => DrawError::Exhausted,
            })?;
        Ok(token)
    }
}

/// Whether the body or the footer has a slot, at any depth.
fn has_slot(document: &Document) -> bool {
    let mut pending: Vec<&Widget> = vec![document.root()];
    pending.extend(document.footer());
    while let Some(widget) = pending.pop() {
        match widget {
            Widget::Slot { .. } => return true,
            Widget::Group { children, .. } => pending.extend(children),
            _ => {}
        }
    }
    false
}

/// One checked cell, ready to draw.
struct Plan<'a> {
    glyph: Option<&'a font::Glyph>,
    foreground: Rgb,
    background: Rgb,
}

fn plan_cell<'a>(
    cell: &ratatui::buffer::Cell,
    font: &'a CellFont,
    palette: &Palette,
) -> Result<Plan<'a>, CellIssue> {
    let allowed = Modifier::BOLD | Modifier::DIM | Modifier::REVERSED;
    if !allowed.contains(cell.modifier) {
        return Err(CellIssue::Modifier);
    }
    let mut chars = cell.symbol().chars();
    let c = match (chars.next(), chars.next()) {
        (Some(c), None) => c,
        (None, _) => ' ',
        (Some(_), Some(_)) => return Err(CellIssue::Sequence),
    };
    if c.width() != Some(1) {
        return Err(CellIssue::Width);
    }
    let weight = if cell.modifier.contains(Modifier::BOLD) {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let glyph = if INKLESS_SPACES.contains(&c) {
        None
    } else if REFUSED.contains(&c) {
        return Err(CellIssue::NoGlyph);
    } else {
        Some(font.glyph(c, weight).ok_or(CellIssue::NoGlyph)?)
    };
    let mut foreground = palette.resolve(cell.fg, palette.foreground);
    let mut background = palette.resolve(cell.bg, palette.background);
    if cell.modifier.contains(Modifier::REVERSED) {
        std::mem::swap(&mut foreground, &mut background);
    }
    if cell.modifier.contains(Modifier::DIM) {
        foreground = foreground.halfway(background);
    }
    Ok(Plan {
        glyph,
        foreground,
        background,
    })
}

fn draw_buffer(
    buffer: &Buffer,
    font: &CellFont,
    palette: &Palette,
    (width, height): (u32, u32),
    target: &mut impl PublicPixels,
    before_writing: impl FnOnce(),
) -> Result<(), DrawError> {
    let area = buffer.area;
    let mut plans = Vec::with_capacity(buffer.content.len());
    for row in 0..area.height {
        for column in 0..area.width {
            let cell = &buffer[(area.x + column, area.y + row)];
            let plan = plan_cell(cell, font, palette).map_err(|issue| DrawError::Cell {
                column,
                row,
                issue,
            })?;
            plans.push(plan);
        }
    }

    before_writing();
    let (cell_width, cell_height) = font.cell();
    let grid_width = u32::from(area.width) * cell_width;
    let grid_height = u32::from(area.height) * cell_height;
    let left = (width - grid_width) / 2;
    let top = (height - grid_height) / 2;
    let mut fill = |x, y, w, h, colour| {
        if w == 0 || h == 0 {
            return Ok(());
        }
        target
            .fill_rect(x, y, w, h, colour)
            .map_err(|_| DrawError::Target)
    };
    let margin = palette.background;
    fill(0, 0, width, top, margin)?;
    fill(
        0,
        top + grid_height,
        width,
        height - top - grid_height,
        margin,
    )?;
    fill(0, top, left, grid_height, margin)?;
    fill(
        left + grid_width,
        top,
        width - left - grid_width,
        grid_height,
        margin,
    )?;

    for (index, plan) in plans.iter().enumerate() {
        let column = (index % usize::from(area.width)) as u32;
        let row = (index / usize::from(area.width)) as u32;
        let x = left + column * cell_width;
        let y = top + row * cell_height;
        fill(x, y, cell_width, cell_height, plan.background)?;
        let Some(glyph) = plan.glyph else { continue };
        for (line, mask) in glyph.rows().iter().enumerate() {
            // Runs of ink, left to right; bit `cell_width - 1` is x = 0.
            let mut start = None;
            for px in 0..=cell_width {
                let ink = px < cell_width && mask >> (cell_width - 1 - px) & 1 == 1;
                match (ink, start) {
                    (true, None) => start = Some(px),
                    (false, Some(from)) => {
                        fill(x + from, y + line as u32, px - from, 1, plan.foreground)?;
                        start = None;
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

/// An in-memory public image, for tests and hosts without a display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicImage {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

impl PublicImage {
    /// A black image, refused above `max_pixels` or when empty.
    pub fn new(width: u32, height: u32, max_pixels: usize) -> Option<Self> {
        let len = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)
            .filter(|len| *len > 0 && *len <= max_pixels)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).ok()?;
        pixels.resize(len, 0);
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Row-major `0x00RRGGBB` values.
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<u32> {
        (x < self.width && y < self.height)
            .then(|| self.pixels[y as usize * self.width as usize + x as usize])
    }
}

impl PublicPixels for PublicImage {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn fill_rect(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        colour: Rgb,
    ) -> Result<(), TargetError> {
        let right = x
            .checked_add(width)
            .filter(|r| *r <= self.width)
            .ok_or(TargetError)?;
        let bottom = y
            .checked_add(height)
            .filter(|b| *b <= self.height)
            .ok_or(TargetError)?;
        let stride = self.width as usize;
        for row in y..bottom {
            let start = row as usize * stride;
            self.pixels[start + x as usize..start + right as usize].fill(colour.value());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xterm_indexed_colours() {
        let named = Palette::vga().named;
        assert_eq!(indexed(1, &named), Rgb(0xaa, 0, 0));
        assert_eq!(indexed(16, &named), Rgb(0, 0, 0));
        assert_eq!(indexed(231, &named), Rgb(255, 255, 255));
        assert_eq!(indexed(196, &named), Rgb(255, 0, 0));
        assert_eq!(indexed(232, &named), Rgb(8, 8, 8));
        assert_eq!(indexed(255, &named), Rgb(238, 238, 238));
    }

    #[test]
    fn wcag_contrast() {
        let black = Rgb(0, 0, 0);
        let white = Rgb(255, 255, 255);
        assert!((black.contrast(white) - 21.0).abs() < 1e-9);
        assert!((white.contrast(white) - 1.0).abs() < 1e-9);
        let vga = Palette::vga();
        let dim = vga.foreground.dimmed(vga.background);
        assert_eq!(dim, Rgb(0x55, 0x55, 0x55));
        let ratio = dim.contrast(vga.background);
        assert!(ratio > 2.8 && ratio < 3.0, "{ratio}");
        assert!(vga.foreground.contrast(vga.background) >= 4.5);
    }

    #[test]
    fn rgb_value_matches_the_kms_layout() {
        assert_eq!(Rgb(0x12, 0x34, 0x56).value(), 0x0012_3456);
    }
}
