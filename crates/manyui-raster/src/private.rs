//! A private notice: on-screen-only text and a QR code drawn into a frame
//! of their own (MUI-050, feature `private`).
//!
//! [`GraphicalRenderer::draw_private`] draws a `PrivateView` whole into a
//! [`PrivateFrame`], never into the public canvas: the public canvas, its
//! scratch copy and the damage lists are untouched, and a private frame
//! has no damage. Its copies, and who overwrites them:
//!
//! - the slots' text is laid out without the shaper, whose reusable
//!   buffers are never zeroized: one glyph per character through the
//!   font's character map, in `Zeroizing` buffers allocated at their final
//!   size, dropped at the end of each draw. The text is limited to ASCII
//!   letters, digits, `-` and space;
//! - the QR code is painted straight from the view's module matrix, with
//!   no other copy;
//! - the glyph cache holds renderings of the font keyed by glyph ID, never
//!   order or position. The whole private alphabet is rendered before the
//!   first slot, so that what the cache holds does not depend on the key;
//! - a notice is drawn whole or not at all: a page that would scroll is
//!   refused ([`DrawError::TooSmall`]);
//! - the [`PrivateFrame`] is overwritten by [`PrivateFrame::wipe`] and on
//!   drop. Locking it in memory and keeping it out of forks and core dumps
//!   is the platform's ([`PrivateFrame::memory`]), as are the display and
//!   scanout buffers it is copied to ([`PrivatePixels`]).
//!
//! The layout keeps each slot's size and place, never its content.

use std::fmt;

use manyui_core::{Exposed, Labels, PrivateView};
use swash::FontRef;
use zeroize::Zeroizing;

use crate::canvas::{Canvas, Clip};
use crate::font::Weight;
use crate::layout::{self, Look, Op, SlotSize};
use crate::text::{Line, TextEngine};
use crate::{
    content_clip, content_dy, from_gate, paint_op, paint_plan, ControllerGate, DrawError,
    FrameToken, GraphicalRenderer, RasterPage, Rgb, Targets, MAX_TARGET_PIXELS, MAX_TARGET_SIDE,
};

/// QR modules are drawn dark on white, whatever the scheme, so that phones
/// read them.
const QR_DARK: Rgb = Rgb(0, 0, 0);
const QR_LIGHT: Rgb = Rgb(255, 255, 255);
/// The quiet zone around a QR code, in modules.
const QUIET: i32 = 4;
/// The smallest module, in pixels.
const MIN_MODULE: i32 = 4;

/// Pixels that may show on-screen-only content. Not `Clone`; `Debug`
/// prints no pixel; overwritten by [`Self::wipe`] and on drop.
pub struct PrivateFrame {
    canvas: Canvas,
}

impl fmt::Debug for PrivateFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrivateFrame")
            .field("width", &self.canvas.width())
            .field("height", &self.canvas.height())
            .finish_non_exhaustive()
    }
}

impl PrivateFrame {
    /// A blank frame of `width` × `height`, allocated once at its final
    /// size. The same bounds as the renderer's canvas.
    pub fn new(width: u32, height: u32) -> Result<Self, DrawError> {
        if width == 0
            || height == 0
            || width > MAX_TARGET_SIDE
            || height > MAX_TARGET_SIDE
            || u64::from(width) * u64::from(height) > MAX_TARGET_PIXELS
        {
            return Err(DrawError::CanvasSize);
        }
        let canvas = Canvas::new_paged(width, height, Rgb(0, 0, 0)).ok_or(DrawError::CanvasSize)?;
        Ok(Self { canvas })
    }

    /// Width, height.
    pub fn size(&self) -> (u32, u32) {
        (self.canvas.width(), self.canvas.height())
    }

    /// Hand the pixels to the platform's private target, and to nothing
    /// else: the only way they leave the frame.
    pub fn copy_to(&self, target: &mut impl PrivatePixels) {
        target.write_private(
            self.canvas.width(),
            self.canvas.height(),
            self.canvas.pixels(),
        );
    }

    /// Overwrite every pixel, and the padding around them, with zero
    /// (volatile writes). The frame stays allocated and can be drawn again.
    pub fn wipe(&mut self) {
        self.canvas.zeroize_store();
    }

    /// The whole 4 KiB pages under the frame's pixels: address and length
    /// in bytes, both multiples of 4096. They belong to this frame alone,
    /// so the platform SHALL lock them (`mlock`) and keep them out of forks
    /// and core dumps (`MADV_DONTFORK`, `MADV_DONTDUMP`) without touching
    /// another allocation (MUI-050). They never move. After the last
    /// [`Self::wipe`], before dropping the frame, the platform SHALL undo
    /// them (`munlock`, `MADV_DOFORK`, `MADV_DODUMP`), so that the pages go
    /// back to the allocator as ordinary memory.
    pub fn memory(&self) -> (*const u8, usize) {
        let pages = self.canvas.pages();
        (pages.as_ptr().cast(), std::mem::size_of_val(pages))
    }
}

impl Drop for PrivateFrame {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// A target that keeps private pixels private: the platform's display
/// whose every copy is inventoried and overwritten when the screen is left
/// and at exit, and never exported (MUI-050). Never a public surface.
pub trait PrivatePixels {
    /// Overwrite the whole target with `pixels`: XRGB8888, row-major,
    /// `width` pixels per row, `height` rows.
    fn write_private(&mut self, width: u32, height: u32, pixels: &[u32]);
}

/// One slot's content, laid out.
enum Block {
    /// Private text: glyph IDs, their pen positions, and where each line
    /// starts, all zeroized on drop.
    Text {
        ids: Zeroizing<Vec<u16>>,
        xs: Zeroizing<Vec<f32>>,
        starts: Zeroizing<Vec<u32>>,
        size: u16,
        ascent: i32,
        line: i32,
    },
    /// A QR code, painted from the view's matrix at `module` pixels.
    Qr { width: usize, module: i32 },
    /// A matrix too large for the display: its public fallback text,
    /// shaped as usual.
    Fallback(Vec<Line>),
}

impl GraphicalRenderer {
    /// Draw `view`, whose document must be the gate's, into `frame`, which
    /// must be the canvas's size (MUI-050). The public canvas and its
    /// damage are untouched. Returns the token to acknowledge once the
    /// frame is on screen; on any error `frame` is unchanged.
    ///
    /// The public parts of the page are laid out as in [`Self::draw`].
    /// Each slot's text is drawn in bold at the heading size, without the
    /// shaper; a character outside ASCII letters, digits, `-` and space
    /// refuses the frame ([`DrawError::PrivateText`]). A QR code is drawn
    /// dark on white, at a whole number of pixels per module (at least 4)
    /// with a quiet zone of 4 modules, or as its fallback text when it does
    /// not fit the column.
    pub fn draw_private(
        &mut self,
        gate: &mut ControllerGate,
        view: &PrivateView,
        labels: &Labels<'_>,
        frame: &mut PrivateFrame,
    ) -> Result<FrameToken, DrawError> {
        if gate.document() != view.document() {
            return Err(DrawError::ViewMismatch);
        }
        if frame.size() != self.size() {
            return Err(DrawError::CanvasSize);
        }
        let (token, targets) = gate
            .draw(|draft| -> Result<(RasterPage, Targets), DrawError> {
                let document = draft.document();
                warm_alphabet(&mut self.engine, self.look.metrics.heading);
                let (sizes, blocks) = self.lay_out_slots(view)?;
                let (plan, page) = self.lay_out(draft.controller(), labels, document, &sizes)?;
                // The key and its QR code are shown whole, never in part.
                if page.max_offset > 0 {
                    return Err(DrawError::TooSmall);
                }
                // From here on the frame no longer holds the pending one.
                draft.before_writing();
                let canvas = &mut frame.canvas;
                paint_plan(canvas, &mut self.engine, &self.look, &plan, page);
                let content = content_clip(canvas, &plan);
                let dy = content_dy(&plan, page);
                let full = canvas.full();
                let layers = [(&plan.content, dy, content), (&plan.fixed, 0, full)];
                for (ops, dy, clip) in layers {
                    for op in ops {
                        if let Op::Slot { index, x, y, .. } = *op {
                            let slot = (sizes[index].id.as_str(), &blocks[index]);
                            let at = (x, y + dy);
                            let engine = &mut self.engine;
                            paint_block(canvas, engine, &self.look, view, slot, at, clip);
                        }
                    }
                }
                Ok((page, self.targets_of(document, &plan, page)))
            })
            .map_err(from_gate)?;
        self.targets = targets;
        Ok(token)
    }

    /// Lay every slot of `view` out: its room for the page, and its content
    /// for painting.
    fn lay_out_slots(
        &mut self,
        view: &PrivateView,
    ) -> Result<(Vec<SlotSize>, Vec<Block>), DrawError> {
        let m = self.look.metrics;
        let (_, column_w) = layout::column(&m, self.canvas.width())?;
        let mut sizes = Vec::new();
        let mut blocks = Vec::new();
        let document = view.document();
        let slots = document
            .display_entries()
            .into_iter()
            .chain(document.footer_entries())
            .filter_map(|entry| match entry.widget {
                manyui_core::Widget::Slot { id } => Some(id.clone()),
                _ => None,
            });
        for id in slots {
            let Some(content) = view.slot(&id) else {
                return Err(DrawError::ViewMismatch);
            };
            let (size, block) = match content.expose_for_display() {
                Exposed::Text(text) => {
                    let block = private_text(&self.engine, m.heading, text, column_w)?;
                    let Block::Text { starts, line, .. } = &block else {
                        unreachable!("private_text gives text");
                    };
                    (
                        SlotSize {
                            id,
                            w: column_w,
                            h: starts.len() as i32 * line,
                            centred: false,
                        },
                        block,
                    )
                }
                Exposed::Matrix {
                    width, fallback, ..
                } => {
                    let side = i32::try_from(width)
                        .unwrap_or(i32::MAX)
                        .saturating_add(2 * QUIET);
                    let module = (column_w / side).min(m.unit);
                    if module >= MIN_MODULE {
                        let w = side * module;
                        let size = SlotSize {
                            id,
                            w,
                            h: w,
                            centred: true,
                        };
                        (size, Block::Qr { width, module })
                    } else {
                        // Public text, laid out as usual.
                        let lines = self
                            .engine
                            .lines(Weight::Regular, m.body, fallback, column_w as f32)
                            .map_err(layout::text_error)?;
                        let h = lines.len() as i32 * m.body_line.height;
                        let size = SlotSize {
                            id,
                            w: column_w,
                            h,
                            centred: false,
                        };
                        (size, Block::Fallback(lines))
                    }
                }
            };
            sizes.push(size);
            blocks.push(block);
        }
        Ok((sizes, blocks))
    }
}

/// Whether `c` may be drawn as private text.
fn private_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == ' '
}

/// Render every character private text may hold, so that the glyph cache
/// holds the same renderings whatever the key.
fn warm_alphabet(engine: &mut TextEngine, size: u16) {
    let charmap = engine.font(Weight::Bold).charmap();
    let alphabet = ('a'..='z')
        .chain('A'..='Z')
        .chain('0'..='9')
        .chain(['-', ' ']);
    for c in alphabet {
        let id = charmap.map(c);
        if id != 0 {
            engine.glyph(Weight::Bold, size, id);
        }
    }
}

/// Lay private text out in bold at `size`, without the shaper: one glyph
/// per character, advanced by its horizontal metrics, lines broken after a
/// space or a `-`. A word wider than `max_width` does not fit.
fn private_text(
    engine: &TextEngine,
    size: u16,
    text: &str,
    max_width: i32,
) -> Result<Block, DrawError> {
    if !text.chars().all(private_char) {
        return Err(DrawError::PrivateText);
    }
    let font: FontRef<'_> = engine.font(Weight::Bold);
    let charmap = font.charmap();
    let metrics = font.glyph_metrics(&[]).scale(f32::from(size));
    let line_metrics = engine.metrics(Weight::Bold, size);
    // ASCII only: one byte per character, so these never grow.
    let count = text.len();
    let mut ids = Zeroizing::new(Vec::with_capacity(count));
    let mut xs = Zeroizing::new(Vec::with_capacity(count));
    let mut starts = Zeroizing::new(Vec::with_capacity(count + 1));
    starts.push(0u32);
    let max_width = max_width as f32;
    let mut pen = 0.0f32;
    let mut line_start = 0usize;
    // The first glyph after the last break of this line, and its pen.
    let mut last_break: Option<(usize, f32)> = None;
    for c in text.chars() {
        let id = charmap.map(c);
        if id == 0 {
            return Err(DrawError::MissingGlyph);
        }
        let advance = metrics.advance_width(id);
        if c != ' ' && pen + advance > max_width {
            match last_break {
                Some((at, from)) if at > line_start => {
                    for x in &mut xs[at..] {
                        *x -= from;
                    }
                    pen -= from;
                    starts.push(at as u32);
                    line_start = at;
                    last_break = None;
                }
                _ if ids.len() > line_start => return Err(DrawError::TooSmall),
                // A single glyph wider than the line: drawn clipped.
                _ => {}
            }
        }
        ids.push(id);
        xs.push(pen);
        pen += advance;
        if c == ' ' || c == '-' {
            last_break = Some((ids.len(), pen));
        }
    }
    Ok(Block::Text {
        ids,
        xs,
        starts,
        size,
        ascent: line_metrics.ascent,
        line: line_metrics.height,
    })
}

/// Paint slot `id`'s content at `(x, y)` on the canvas.
fn paint_block(
    canvas: &mut Canvas,
    engine: &mut TextEngine,
    look: &Look,
    view: &PrivateView,
    (id, block): (&str, &Block),
    (x, y): (i32, i32),
    clip: Clip,
) {
    let Some(content) = view.slot(id) else {
        return;
    };
    match (block, content.expose_for_display()) {
        (
            Block::Text {
                ids,
                xs,
                starts,
                size,
                ascent,
                line,
            },
            Exposed::Text(_),
        ) => {
            let colour = look.scheme.text;
            for (row, start) in starts.iter().enumerate() {
                let start = *start as usize;
                let end = starts.get(row + 1).map_or(ids.len(), |end| *end as usize);
                let baseline = y + row as i32 * line + ascent;
                for (id, pen) in ids[start..end].iter().zip(&xs[start..end]) {
                    let mask = engine.glyph(Weight::Bold, *size, *id);
                    if mask.width == 0 || mask.height == 0 {
                        continue;
                    }
                    let left = x + pen.round() as i32 + mask.left;
                    let top = baseline - mask.top;
                    canvas.blend_mask(
                        (left, top),
                        (mask.width, mask.height),
                        &mask.data,
                        colour,
                        clip,
                    );
                }
            }
        }
        (
            Block::Qr {
                width: blocked,
                module,
            },
            Exposed::Matrix { width, modules, .. },
        ) if *blocked == width => {
            let side = (width as i32 + 2 * QUIET) * module;
            canvas.fill_rect(x, y, side, side, QR_LIGHT, clip);
            for (index, dark) in modules.iter().enumerate() {
                if *dark {
                    let (row, column) = ((index / width) as i32, (index % width) as i32);
                    canvas.fill_rect(
                        x + (QUIET + column) * module,
                        y + (QUIET + row) * module,
                        *module,
                        *module,
                        QR_DARK,
                        clip,
                    );
                }
            }
        }
        (Block::Fallback(lines), Exposed::Matrix { .. }) => {
            let m = look.metrics;
            for (row, line) in lines.iter().enumerate() {
                let op = Op::Text {
                    x,
                    baseline: y + row as i32 * m.body_line.height + m.body_line.ascent,
                    line: line.clone(),
                    weight: Weight::Regular,
                    size: m.body,
                    colour: look.scheme.text,
                };
                paint_op(canvas, engine, look, &op, 0, clip);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fonts, RasterKey, RasterOutcome, Style};
    use manyui_core::{Choice, Document, OnScreen, Widget};

    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 800;
    const KEY: &str = "cbdefghi-jklnrtuv-cbdefghi-jklnrtuv";

    /// Records what reaches the platform's private target.
    struct Target(Vec<u32>);

    impl PrivatePixels for Target {
        fn write_private(&mut self, width: u32, height: u32, pixels: &[u32]) {
            assert_eq!(pixels.len(), width as usize * height as usize);
            self.0 = pixels.to_vec();
        }
    }

    fn notice(qr: Option<(usize, Vec<bool>)>, text: &str) -> PrivateView {
        let mut children = vec![
            Widget::Text {
                id: "intro".into(),
                text: "Notez la clé de récupération : elle ne sera plus affichée.".into(),
            },
            Widget::Slot {
                id: "line-0".into(),
            },
        ];
        if qr.is_some() {
            children.push(Widget::Slot { id: "qr".into() });
        }
        children.push(Widget::Choice(Choice {
            id: "ack".into(),
            label: "Je l’ai notée".into(),
            enabled: true,
        }));
        let document = Document::new(
            "luks.recovery".into(),
            "Clé de récupération".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children,
            },
        )
        .unwrap()
        .with_action("ack")
        .unwrap();
        let mut slots = vec![("line-0".to_owned(), OnScreen::text(text.to_owned()))];
        if let Some((width, modules)) = qr {
            let matrix =
                OnScreen::matrix(width, modules, "QR code too large for this display".into())
                    .unwrap();
            slots.push(("qr".to_owned(), matrix));
        }
        PrivateView::new(document, slots).unwrap()
    }

    /// A 21 × 21 matrix with a recognisable number of dark modules.
    fn matrix() -> (usize, Vec<bool>) {
        let modules: Vec<bool> = (0..21 * 21).map(|index| index % 3 == 0).collect();
        (21, modules)
    }

    fn renderer() -> GraphicalRenderer {
        GraphicalRenderer::new(
            Fonts::noto_sans().unwrap(),
            Style::light(),
            WIDTH,
            HEIGHT,
            None,
        )
        .unwrap()
    }

    fn black(pixels: &[u32]) -> usize {
        pixels.iter().filter(|pixel| **pixel == 0).count()
    }

    #[test]
    fn a_private_draw_leaves_the_public_canvas_and_its_damage_alone() {
        let mut renderer = renderer();
        let mut damage = Vec::new();
        renderer.damage_into(0, &mut damage);
        let before = renderer.pixels().to_vec();
        let view = notice(Some(matrix()), KEY);
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
        let token = renderer
            .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
            .unwrap();
        gate.presented(token).unwrap();
        assert_eq!(renderer.pixels(), before.as_slice());
        damage.clear();
        renderer.damage_into(0, &mut damage);
        assert!(damage.is_empty(), "{damage:?}");
        // The frame holds the page: not blank.
        let mut target = Target(Vec::new());
        frame.copy_to(&mut target);
        assert!(target.0.iter().any(|pixel| *pixel != 0));
        // The public draw still refuses the document.
        assert_eq!(
            renderer.draw(&mut gate, &Labels::english()),
            Err(DrawError::OnScreenOnly)
        );
    }

    #[test]
    fn the_qr_code_has_whole_modules_and_a_white_quiet_zone() {
        let mut renderer = renderer();
        let (width, modules) = matrix();
        let dark = modules.iter().filter(|dark| **dark).count();
        let view = notice(Some((width, modules)), KEY);
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
        let _token = renderer
            .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
            .unwrap();
        let mut target = Target(Vec::new());
        frame.copy_to(&mut target);
        // Only the QR code is pure black: each dark module is a whole
        // square of at least 4 × 4 pixels.
        let count = black(&target.0);
        assert_eq!(count % dark, 0, "{count}");
        let module = ((count / dark) as f64).sqrt() as usize;
        assert_eq!(module * module * dark, count);
        assert!(module >= MIN_MODULE as usize, "{module}");
        // The quiet zone is white: the row above the first dark module.
        let first = target.0.iter().position(|pixel| *pixel == 0).unwrap();
        let (x, y) = (first % WIDTH as usize, first / WIDTH as usize);
        assert_eq!(target.0[(y - 1) * WIDTH as usize + x], 0x00FF_FFFF);
    }

    #[test]
    fn a_matrix_too_large_is_drawn_as_its_fallback() {
        let mut renderer = renderer();
        let width = 400;
        let view = notice(Some((width, vec![true; width * width])), KEY);
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
        let _token = renderer
            .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
            .unwrap();
        let mut target = Target(Vec::new());
        frame.copy_to(&mut target);
        assert_eq!(black(&target.0), 0);
    }

    #[test]
    fn private_text_outside_the_set_is_refused_and_the_frame_kept() {
        let mut renderer = renderer();
        for text in ["clé", "a:b", "a\nb", "a\u{202E}b"] {
            let view = notice(None, text);
            let mut gate = ControllerGate::new(view.document().clone()).unwrap();
            let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
            let before = frame.canvas.pixels().to_vec();
            assert_eq!(
                renderer.draw_private(&mut gate, &view, &Labels::english(), &mut frame),
                Err(DrawError::PrivateText),
                "{text:?}"
            );
            assert_eq!(frame.canvas.pixels(), before.as_slice());
        }
    }

    #[test]
    fn a_notice_that_would_scroll_is_refused() {
        let mut renderer = GraphicalRenderer::new(
            Fonts::noto_sans().unwrap(),
            Style::light(),
            WIDTH,
            360,
            None,
        )
        .unwrap();
        let view = notice(Some(matrix()), KEY);
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, 360).unwrap();
        let before = frame.canvas.pixels().to_vec();
        assert_eq!(
            renderer.draw_private(&mut gate, &view, &Labels::english(), &mut frame),
            Err(DrawError::TooSmall)
        );
        assert_eq!(frame.canvas.pixels(), before.as_slice());
    }

    #[test]
    fn the_glyph_cache_does_not_depend_on_the_key() {
        let mut cached = Vec::new();
        for key in ["cccc-cccc", "bdef-ghij-klnr-tuvc"] {
            let mut renderer = renderer();
            let view = notice(None, key);
            let mut gate = ControllerGate::new(view.document().clone()).unwrap();
            let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
            let _token = renderer
                .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
                .unwrap();
            cached.push(renderer.engine.cached());
        }
        assert_eq!(cached[0], cached[1]);
    }

    #[test]
    fn the_frame_owns_whole_pages() {
        for (width, height) in [(WIDTH, HEIGHT), (3, 5), (1024, 1)] {
            let frame = PrivateFrame::new(width, height).unwrap();
            let (address, length) = frame.memory();
            assert_eq!(address as usize % 4096, 0);
            assert_eq!(length % 4096, 0);
            assert!(length >= width as usize * height as usize * 4);
            assert_eq!(frame.canvas.pixels().as_ptr().cast::<u8>(), address);
        }
    }

    #[test]
    fn a_long_key_breaks_after_its_groups() {
        let engine = TextEngine::new(Fonts::noto_sans().unwrap());
        let key = "cbdefghi-".repeat(12);
        let Ok(Block::Text { starts, ids, .. }) = private_text(&engine, 21, &key, 400) else {
            panic!("laid out");
        };
        assert!(starts.len() > 1);
        // Every line after the first starts a group, after a `-`.
        for start in &starts[1..] {
            assert_eq!(*start as usize % 9, 0, "{starts:?}");
        }
        assert_eq!(ids.len(), key.len());
        // A group wider than the line does not fit.
        assert_eq!(
            private_text(&engine, 21, &"c".repeat(200), 400).err(),
            Some(DrawError::TooSmall)
        );
    }

    #[test]
    fn a_view_of_another_document_or_size_is_refused() {
        let mut renderer = renderer();
        let view = notice(None, KEY);
        let other = notice(Some(matrix()), KEY);
        let mut gate = ControllerGate::new(other.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
        assert_eq!(
            renderer.draw_private(&mut gate, &view, &Labels::english(), &mut frame),
            Err(DrawError::ViewMismatch)
        );
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut small = PrivateFrame::new(WIDTH / 2, HEIGHT).unwrap();
        assert_eq!(
            renderer.draw_private(&mut gate, &view, &Labels::english(), &mut small),
            Err(DrawError::CanvasSize)
        );
    }

    #[test]
    fn wipe_zeroes_every_pixel_and_debug_shows_none() {
        let mut renderer = renderer();
        let view = notice(Some(matrix()), KEY);
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
        let _token = renderer
            .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
            .unwrap();
        assert!(frame.canvas.pixels().iter().any(|pixel| *pixel != 0));
        let (address, length) = frame.memory();
        assert!(!address.is_null());
        assert_eq!(
            length,
            (WIDTH as usize * HEIGHT as usize * 4).div_ceil(4096) * 4096
        );
        frame.wipe();
        assert!(frame.canvas.pixels().iter().all(|pixel| *pixel == 0));
        assert_eq!(
            format!("{frame:?}"),
            "PrivateFrame { width: 1280, height: 800, .. }"
        );
    }

    #[test]
    fn drawing_twice_gives_the_same_pixels() {
        let mut renderer = renderer();
        let view = notice(Some(matrix()), KEY);
        let mut frames = Vec::new();
        for _ in 0..2 {
            let mut gate = ControllerGate::new(view.document().clone()).unwrap();
            let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
            let _token = renderer
                .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
                .unwrap();
            frames.push(frame.canvas.pixels().to_vec());
        }
        assert_eq!(frames[0], frames[1]);
    }

    #[test]
    fn only_the_acknowledgement_and_cancel_act() {
        let mut renderer = renderer();
        let view = notice(None, KEY);
        let mut gate = ControllerGate::new(view.document().clone()).unwrap();
        let mut frame = PrivateFrame::new(WIDTH, HEIGHT).unwrap();
        let token = renderer
            .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
            .unwrap();
        gate.presented(token).unwrap();
        assert_eq!(gate.focused_choice(), Some("ack"));
        for key in [RasterKey::Previous, RasterKey::Next] {
            assert_eq!(gate.handle(key), Ok(RasterOutcome::Continue));
            assert_eq!(gate.focused_choice(), Some("ack"));
        }
        let token = renderer
            .draw_private(&mut gate, &view, &Labels::english(), &mut frame)
            .unwrap();
        gate.presented(token).unwrap();
        let Ok(RasterOutcome::Select(select)) = gate.handle(RasterKey::Activate) else {
            panic!("the acknowledgement");
        };
        assert_eq!(select.choice_id, "ack");
        assert_eq!(gate.handle(RasterKey::Cancel), Ok(RasterOutcome::Cancel));
    }
}
