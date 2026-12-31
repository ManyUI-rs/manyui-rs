//! Draws public ManyUI documents as antialiased graphics, for Linux KMS.
//!
//! A second renderer for the same documents as the text console and
//! `manyui-cells`: proportional text (Noto Sans, shaped and hinted by
//! `swash`), a header, a centred content column, list rows and buttons
//! with a focus ring, progress bars and masked fields drawn as shapes, in
//! a light or dark scheme whose contrast is checked (design
//! `kms-graphical-renderer.md`, stage 1).
//!
//! # Public screens only
//!
//! The renderer gets a [`manyui_core::Document`], never a `PrivateView`,
//! and refuses a document holding a `Slot` before drawing anything
//! ([`DrawError::OnScreenOnly`]). A masked field reaches it as
//! `Widget::SecretEntry`: a count, drawn as dots. Errors carry a category,
//! never document text, and nothing is logged.
//!
//! With the `private` feature (off by default), `draw_private` draws a
//! `PrivateView`'s notice, such as a recovery key and its QR code, into a
//! `PrivateFrame` of its own, never into the public canvas (MUI-050). The
//! platform must then wipe and never export the buffers it copies the
//! frame to. See the `private` module.
//!
//! # Whole frames or nothing
//!
//! A frame is laid out and checked completely before any pixel changes:
//! text the embedded font cannot draw, right-to-left text, a widget this
//! stage does not draw (trees, tables, tiles) or a display too small for
//! the page refuses the frame, and the canvas is left as it was. The host
//! then draws that screen with `manyui-cells`.
//!
//! # Drawn is not presented
//!
//! The same rule as the cells: a [`ControllerGate`] (from `manyui-gate`)
//! owns the document and the [`RasterController`]; [`GraphicalRenderer::draw`]
//! lays out a copy and returns a [`FrameToken`]; the host passes it to
//! [`ControllerGate::presented`] only when the platform reports that very
//! frame on screen. Keys act only on the frame on screen.
//!
//! # The canvas and damage
//!
//! The renderer draws into its own public XRGB8888 canvas
//! ([`GraphicalRenderer::pixels`]). After each draw, the host asks for the
//! damage of the back buffer it is about to fill
//! ([`GraphicalRenderer::damage_into`]) and copies those rectangles: the
//! renderer keeps, per buffer, everything that changed since that buffer
//! was last brought up to date, so any sequence of draws and buffers stays
//! correct. [`GraphicalRenderer::repaint_all`] after a loss or new buffers
//! makes the next damage the whole canvas.
//!
//! # Pointer (MUI-052)
//!
//! Each draw keeps the frame's pointer targets ([`GraphicalRenderer::targets`]):
//! the host keeps them with the frame's token, hit-tests the pointer
//! against those of the frame on screen, and turns presses and releases
//! into keys with [`Clicks`]. The cursor is a sprite the renderer draws on
//! the canvas ([`GraphicalRenderer::set_cursor`]), with its damage.

mod canvas;
mod controller;
mod font;
mod layout;
mod logo;
#[cfg(feature = "private")]
mod private;
mod style;
mod text;

#[cfg(test)]
mod tests;

pub use canvas::{PixelRect, MAX_TARGET_PIXELS, MAX_TARGET_SIDE};
pub use controller::{
    wheel_keys, Clicks, RasterController, RasterKey, RasterOutcome, RasterPage, Target, Targets,
    DOUBLE_CLICK_MS, WHEEL_LINES,
};
pub use font::{FontError, Fonts, Weight, NOTO_SANS_NOTICE, NOTO_SANS_VERSION};
pub use layout::Scale;
pub use logo::MAX_LOGO_BYTES;
pub use manyui_gate::{FrameToken, GateError};
#[cfg(feature = "private")]
pub use private::{PrivateFrame, PrivatePixels};
pub use style::{Rgb, Scheme, Style, MARK_CONTRAST, TEXT_CONTRAST};

use manyui_core::{Document, Labels, Widget};
use manyui_gate::DrawFailure;
use zeno::{Command, PathBuilder};

use canvas::{Canvas, Clip};
use layout::{Look, MarkKind, Metrics, Op};
use text::TextEngine;

/// The gate of the graphical renderer.
pub type ControllerGate = manyui_gate::ControllerGate<RasterController>;

/// Why a frame was not drawn. Never contains screen text. On every error
/// the canvas is unchanged.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawError {
    /// The document has a slot for on-screen-only content.
    OnScreenOnly,
    /// A widget this stage does not draw: a tree, table or tiles, a
    /// drawing, an instrument, a text entry or a text area.
    Unsupported,
    /// Text needs a character the embedded font has no glyph for.
    MissingGlyph,
    /// Right-to-left text or a bidirectional control character.
    Bidirectional,
    /// A control character other than a line feed.
    ControlCharacter,
    /// The display is too small for the page: the column, the footer, the
    /// buttons or the content area do not fit.
    TooSmall,
    /// The canvas size is zero, or above [`MAX_TARGET_SIDE`] or
    /// [`MAX_TARGET_PIXELS`].
    CanvasSize,
    /// The gate is closed for good ([`GateError::Exhausted`]).
    Exhausted,
    /// The gate refused the host's focused choice
    /// ([`GateError::UnknownChoice`]); nothing was drawn.
    FocusRefused,
    /// A private draw's view is not of the gate's document.
    ViewMismatch,
    /// A slot's private text holds a character outside the private set:
    /// ASCII letters, digits, `-` and space (MUI-050).
    PrivateText,
}

/// How many back buffers damage is tracked for.
pub const BUFFERS: usize = 3;

/// Above this many rectangles, a buffer's damage becomes their bounds.
const MAX_RECTS: usize = 64;

/// The cursor on the canvas: where it points, and the pixels under it.
struct Cursor {
    at: (u32, u32),
    rect: PixelRect,
    under: Vec<u32>,
}

/// The cursor's arrow at scale 1, its tip at (0, 0): about 12 × 19.
const ARROW: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.0, 16.0),
    (4.0, 12.5),
    (7.0, 18.5),
    (9.5, 17.5),
    (6.5, 11.5),
    (11.5, 11.5),
];

#[derive(Default)]
struct Damage {
    full: bool,
    rects: Vec<PixelRect>,
}

/// Lays documents out and draws them on a canvas of fixed size.
pub struct GraphicalRenderer {
    engine: TextEngine,
    look: Look,
    scale: Scale,
    canvas: Canvas,
    scratch: Canvas,
    changed: Vec<PixelRect>,
    damage: [Damage; BUFFERS],
    targets: Targets,
    cursor: Option<Cursor>,
}

impl GraphicalRenderer {
    /// A renderer for a `width` × `height` canvas. `physical_mm` is the
    /// connector's size in millimetres when known (0 or `None`: unknown);
    /// it chooses the text scale ([`Scale::for_display`]). The scheme's
    /// failing colour pairs are replaced ([`Scheme::accessible`]).
    pub fn new(
        fonts: Fonts,
        style: Style,
        width: u32,
        height: u32,
        physical_mm: Option<(u32, u32)>,
    ) -> Result<Self, DrawError> {
        if width == 0
            || height == 0
            || width > MAX_TARGET_SIDE
            || height > MAX_TARGET_SIDE
            || u64::from(width) * u64::from(height) > MAX_TARGET_PIXELS
        {
            return Err(DrawError::CanvasSize);
        }
        let engine = TextEngine::new(fonts);
        let scale = Scale::for_display(width, height, physical_mm);
        let scheme = style.scheme.accessible();
        let metrics = Metrics::new(&engine, scale);
        let logo_h = (metrics.heading_line.height * 7 / 5).max(1) as u32;
        let logo = style
            .logo_svg
            .as_deref()
            .and_then(|svg| logo::rasterise(svg, logo_h));
        let look = Look {
            metrics,
            scheme,
            product: style.product,
            logo,
        };
        let canvas = Canvas::new(width, height, scheme.background);
        Ok(Self {
            engine,
            look,
            scale,
            scratch: canvas.clone(),
            canvas,
            changed: Vec::new(),
            damage: std::array::from_fn(|_| Damage {
                full: true,
                rects: Vec::new(),
            }),
            targets: Targets::default(),
            cursor: None,
        })
    }

    /// The text scale chosen for this display.
    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// Whether the style's logo was accepted and is drawn. A logo that
    /// is too large, unreadable or too wide is left out.
    pub fn has_logo(&self) -> bool {
        self.look.logo.is_some()
    }

    /// The scheme drawn with, after the contrast check.
    pub fn scheme(&self) -> Scheme {
        self.look.scheme
    }

    /// The canvas size: width, height.
    pub fn size(&self) -> (u32, u32) {
        (self.canvas.width(), self.canvas.height())
    }

    /// The canvas: XRGB8888, row-major, `width` pixels per row.
    pub fn pixels(&self) -> &[u32] {
        self.canvas.pixels()
    }

    /// Everything that changed since back buffer `buffer` was last brought
    /// up to date, as rectangles appended to `out`; the buffer then counts
    /// as up to date. A buffer index of [`BUFFERS`] or more always gets the
    /// whole canvas.
    pub fn damage_into(&mut self, buffer: usize, out: &mut Vec<PixelRect>) {
        let whole = PixelRect {
            x: 0,
            y: 0,
            width: self.canvas.width(),
            height: self.canvas.height(),
        };
        match self.damage.get_mut(buffer) {
            Some(damage) if !damage.full => out.append(&mut damage.rects),
            Some(damage) => {
                damage.full = false;
                damage.rects.clear();
                out.push(whole);
            }
            None => out.push(whole),
        }
    }

    /// The buffers' contents are unknown (a loss, a VT switch, new
    /// buffers): the next damage of every buffer is the whole canvas.
    pub fn repaint_all(&mut self) {
        for damage in &mut self.damage {
            damage.full = true;
            damage.rects.clear();
        }
    }

    /// Lay the gate's document out with a copy of its controller and
    /// `labels`, then draw it on the canvas. Returns the token to
    /// acknowledge once this frame is presented; the gate's controller is
    /// unchanged until then. On any error the canvas is unchanged and the
    /// gate is as it was.
    pub fn draw(
        &mut self,
        gate: &mut ControllerGate,
        labels: &Labels<'_>,
    ) -> Result<FrameToken, DrawError> {
        if has_slot(gate.document()) {
            return Err(DrawError::OnScreenOnly);
        }
        let (token, targets) = gate
            .draw(|draft| -> Result<(RasterPage, Targets), DrawError> {
                let document = draft.document();
                let (plan, page) = self.lay_out(draft.controller(), labels, document, &[])?;
                paint_plan(&mut self.scratch, &mut self.engine, &self.look, &plan, page);
                let targets = self.targets_of(document, &plan, page);
                // From here on the canvas no longer holds the pending frame.
                draft.before_writing();
                // The cursor stays where it is: lifted for the comparison,
                // then drawn again on the new frame.
                let at = self.lift_cursor();
                self.changed.clear();
                self.canvas.take_from(&self.scratch, &mut self.changed);
                self.record_changed();
                if let Some(at) = at {
                    self.place_cursor(at);
                }
                Ok((page, targets))
            })
            .map_err(from_gate)?;
        self.targets = targets;
        Ok(token)
    }

    /// The pointer targets of the last frame drawn, public or private.
    /// Keep a copy with its token: hit-test against the frame on screen.
    pub fn targets(&self) -> &Targets {
        &self.targets
    }

    /// Show the cursor with its tip at (`x`, `y`), or hide it (`None`):
    /// shown on a pointer event, hidden after a key. Its pixels count as
    /// damage. The private frame has no cursor.
    pub fn set_cursor(&mut self, at: Option<(u32, u32)>) {
        if self.cursor.as_ref().map(|cursor| cursor.at) == at {
            return;
        }
        self.changed.clear();
        if let Some(cursor) = self.cursor.take() {
            self.canvas.write_rect(cursor.rect, &cursor.under);
            self.changed.push(cursor.rect);
        }
        if let Some(at) = at {
            self.place_cursor(at);
            if let Some(cursor) = &self.cursor {
                self.changed.push(cursor.rect);
            }
        }
        self.record_changed();
    }

    /// Where the cursor points, when shown.
    pub fn cursor(&self) -> Option<(u32, u32)> {
        self.cursor.as_ref().map(|cursor| cursor.at)
    }

    /// Take the cursor off the canvas without counting damage; returns
    /// where it pointed.
    fn lift_cursor(&mut self) -> Option<(u32, u32)> {
        let cursor = self.cursor.take()?;
        self.canvas.write_rect(cursor.rect, &cursor.under);
        Some(cursor.at)
    }

    /// Draw the cursor at `at`, keeping the pixels under it, without
    /// counting damage.
    fn place_cursor(&mut self, (x, y): (u32, u32)) {
        let f = self.scale.factor();
        let margin = (f * 1.5).ceil() as u32 + 1;
        let (width, height) = (self.canvas.width(), self.canvas.height());
        if x >= width || y >= height {
            return;
        }
        let x0 = x.saturating_sub(margin);
        let y0 = y.saturating_sub(margin);
        let x1 = (x + (12.0 * f).ceil() as u32 + margin).min(width);
        let y1 = (y + (19.0 * f).ceil() as u32 + margin).min(height);
        let rect = PixelRect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        };
        let under = self.canvas.read_rect(rect);
        let mut path: Vec<Command> = Vec::new();
        let point = |(px, py): (f32, f32)| [x as f32 + px * f, y as f32 + py * f];
        path.move_to(point(ARROW[0]));
        for corner in &ARROW[1..] {
            path.line_to(point(*corner));
        }
        path.close();
        let clip = Clip {
            x0: x0 as i32,
            y0: y0 as i32,
            x1: x1 as i32,
            y1: y1 as i32,
        };
        self.canvas
            .stroke_path(&path, 2.0 * f, Rgb(0xFF, 0xFF, 0xFF), clip);
        self.canvas.fill_path(&path, Rgb(0, 0, 0), clip);
        self.cursor = Some(Cursor {
            at: (x, y),
            rect,
            under,
        });
    }

    /// Add `changed` to the damage of every buffer not already whole.
    fn record_changed(&mut self) {
        for damage in &mut self.damage {
            if damage.full {
                continue;
            }
            damage.rects.extend_from_slice(&self.changed);
            if damage.rects.len() > MAX_RECTS {
                let bounds = damage
                    .rects
                    .iter()
                    .copied()
                    .reduce(PixelRect::union)
                    .unwrap_or(PixelRect {
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 0,
                    });
                damage.rects.clear();
                damage.rects.push(bounds);
            }
        }
    }

    /// The plan's targets on the canvas: rows clipped to the content area,
    /// left out when scrolled away.
    fn targets_of(&self, document: &Document, plan: &layout::Plan, page: RasterPage) -> Targets {
        let (width, height) = (self.canvas.width() as i32, self.canvas.height() as i32);
        let dy = content_dy(plan, page);
        let entries = plan
            .targets
            .iter()
            .filter_map(|target| {
                let (x, y, w, h) = target.rect;
                let (top, bottom) = if target.content {
                    (plan.area.0, plan.area.1)
                } else {
                    (0, height)
                };
                let y = if target.content { y + dy } else { y };
                let x0 = x.max(0);
                let x1 = (x + w).min(width);
                let y0 = y.max(top).max(0);
                let y1 = (y + h).min(bottom).min(height);
                (x1 > x0 && y1 > y0).then(|| {
                    let rect = PixelRect {
                        x: x0 as u32,
                        y: y0 as u32,
                        width: (x1 - x0) as u32,
                        height: (y1 - y0) as u32,
                    };
                    (target.target, target.id.clone(), rect)
                })
            })
            .collect();
        Targets::new(document.screen_id().to_owned(), entries)
    }

    /// Lay `document` out with `controller`, a copy the gate lent, and
    /// choose the scroll offset; the copy records the page.
    fn lay_out(
        &mut self,
        controller: &mut RasterController,
        labels: &Labels<'_>,
        document: &Document,
        slots: &[layout::SlotSize],
    ) -> Result<(layout::Plan, RasterPage), DrawError> {
        controller.follow(document);
        let size = (self.canvas.width(), self.canvas.height());
        let plan = layout::plan(
            &mut self.engine,
            &self.look,
            labels,
            (document, slots),
            layout::Focus {
                selected: manyui_gate::Controller::focused_choice(controller),
                zone: controller.zone(),
            },
            size,
        )?;
        let visible = (plan.area.1 - plan.area.0).max(0) as u32;
        let max_offset = (plan.content_height - (plan.area.1 - plan.area.0)).max(0) as u32;
        let mut offset = controller.offset().min(max_offset);
        if controller.reveal() {
            if let Some((top, bottom)) = plan.focus {
                let (top, bottom) = (top.max(0) as u32, bottom.max(0) as u32);
                if top < offset {
                    offset = top;
                } else if bottom > offset + visible {
                    offset = (bottom - visible).min(max_offset);
                }
            }
        }
        let page = RasterPage {
            offset,
            max_offset,
            visible,
            line: self.look.metrics.body_line.height as u32,
        };
        controller.laid_out(page);
        Ok((plan, page))
    }
}

/// A gate's refusal as a draw error.
fn from_gate(failure: DrawFailure<DrawError>) -> DrawError {
    match failure {
        DrawFailure::Draw(error) => error,
        DrawFailure::Gate(GateError::UnknownChoice) => DrawError::FocusRefused,
        DrawFailure::Gate(_) => DrawError::Exhausted,
    }
}

/// Paint `plan` on `canvas`, whole: the background, the scrolling
/// content, its scroll bar, then the fixed parts. Slots are left empty.
fn paint_plan(
    canvas: &mut Canvas,
    engine: &mut TextEngine,
    look: &Look,
    plan: &layout::Plan,
    page: RasterPage,
) {
    let scheme = look.scheme;
    canvas.clear(scheme.background);
    let content = content_clip(canvas, plan);
    let dy = content_dy(plan, page);
    for op in &plan.content {
        paint_op(canvas, engine, look, op, dy, content);
    }
    // A scroll bar when the content does not fit.
    if page.max_offset > 0 {
        let m = look.metrics;
        let track_h = plan.area.1 - plan.area.0 - 2 * m.unit;
        let total = page.max_offset + page.visible;
        let thumb_h = ((i64::from(track_h) * i64::from(page.visible)) / i64::from(total.max(1)))
            .max(i64::from(m.unit)) as i32;
        let thumb_y = plan.area.0
            + m.unit
            + ((i64::from(track_h - thumb_h) * i64::from(page.offset)) / i64::from(page.max_offset))
                as i32;
        let x = (plan.column.0 + plan.column.1 + m.unit).min(canvas.width() as i32 - m.unit);
        let full = canvas.full();
        canvas.round_rect(
            (x, thumb_y, m.unit / 2, thumb_h),
            m.unit as f32 / 4.0,
            scheme.muted,
            full,
        );
    }
    let full = canvas.full();
    for op in &plan.fixed {
        paint_op(canvas, engine, look, op, 0, full);
    }
}

/// Where the scrolling content may be painted.
fn content_clip(canvas: &Canvas, plan: &layout::Plan) -> Clip {
    Clip {
        x0: 0,
        y0: plan.area.0,
        x1: canvas.width() as i32,
        y1: plan.area.1,
    }
}

/// How far content coordinates move down on the canvas.
fn content_dy(plan: &layout::Plan, page: RasterPage) -> i32 {
    plan.area.0 - page.offset as i32
}

fn paint_op(
    canvas: &mut Canvas,
    engine: &mut TextEngine,
    look: &Look,
    op: &Op,
    dy: i32,
    clip: Clip,
) {
    match op {
        // Painted by the private draw only, from the slot's content.
        Op::Slot { .. } => {}
        Op::Logo { x, y } => {
            if let Some(logo) = &look.logo {
                canvas.composite((*x, y + dy), (logo.width, logo.height), &logo.rgba, clip);
            }
        }
        Op::Rect { x, y, w, h, colour } => canvas.fill_rect(*x, y + dy, *w, *h, *colour, clip),
        Op::RoundRect {
            x,
            y,
            w,
            h,
            radius,
            colour,
        } => canvas.round_rect((*x, y + dy, *w, *h), *radius, *colour, clip),
        Op::Mark {
            kind,
            x,
            y,
            size,
            colour,
            inner,
        } => paint_mark(
            canvas,
            *kind,
            (*x as f32, (y + dy) as f32),
            *size as f32,
            (*colour, *inner),
            clip,
        ),
        Op::Text {
            x,
            baseline,
            line,
            weight,
            size,
            colour,
        } => {
            let baseline = baseline + dy;
            for glyph in &line.glyphs {
                let mask = engine.glyph(*weight, *size, glyph.id);
                if mask.width == 0 || mask.height == 0 {
                    continue;
                }
                let left = x + glyph.x.round() as i32 + mask.left;
                let top = baseline - glyph.y.round() as i32 - mask.top;
                canvas.blend_mask(
                    (left, top),
                    (mask.width, mask.height),
                    &mask.data,
                    *colour,
                    clip,
                );
            }
        }
    }
}

fn paint_mark(
    canvas: &mut Canvas,
    kind: MarkKind,
    (x, y): (f32, f32),
    s: f32,
    (colour, inner): (Rgb, Rgb),
    clip: Clip,
) {
    let stroke = (s * 0.14).max(1.5);
    let mut path: Vec<Command> = Vec::new();
    match kind {
        MarkKind::Check => {
            path.move_to([x + 0.15 * s, y + 0.55 * s])
                .line_to([x + 0.42 * s, y + 0.8 * s])
                .line_to([x + 0.88 * s, y + 0.22 * s]);
            canvas.stroke_path(&path, stroke, colour, clip);
        }
        MarkKind::Cross => {
            path.move_to([x + 0.2 * s, y + 0.2 * s])
                .line_to([x + 0.8 * s, y + 0.8 * s])
                .move_to([x + 0.8 * s, y + 0.2 * s])
                .line_to([x + 0.2 * s, y + 0.8 * s]);
            canvas.stroke_path(&path, stroke, colour, clip);
        }
        MarkKind::Dash => {
            path.move_to([x + 0.2 * s, y + 0.5 * s])
                .line_to([x + 0.8 * s, y + 0.5 * s]);
            canvas.stroke_path(&path, stroke, colour, clip);
        }
        MarkKind::Plus => {
            path.move_to([x + 0.15 * s, y + 0.5 * s])
                .line_to([x + 0.85 * s, y + 0.5 * s])
                .move_to([x + 0.5 * s, y + 0.15 * s])
                .line_to([x + 0.5 * s, y + 0.85 * s]);
            canvas.stroke_path(&path, stroke, colour, clip);
        }
        MarkKind::Ring | MarkKind::RingDot => {
            let r = s / 2.0 - stroke / 2.0;
            path.add_circle([x + s / 2.0, y + s / 2.0], r);
            canvas.stroke_path(&path, stroke, colour, clip);
            if kind == MarkKind::RingDot {
                canvas.circle(x + s / 2.0, y + s / 2.0, s * 0.22, inner, clip);
            }
        }
        MarkKind::Activity(frame) => {
            let r = s / 2.0 - stroke / 2.0;
            path.add_circle([x + s / 2.0, y + s / 2.0], r);
            canvas.stroke_path(&path, stroke * 0.6, colour, clip);
            // A quarter turn per frame, from the top, clockwise.
            let (dx, dy) =
                [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)][usize::from(frame % 4)];
            canvas.circle(
                x + s / 2.0 + dx * r,
                y + s / 2.0 + dy * r,
                stroke * 1.4,
                inner,
                clip,
            );
        }
        MarkKind::Dot => canvas.circle(x + s / 2.0, y + s / 2.0, s / 2.0, colour, clip),
        MarkKind::Warning => {
            path.move_to([x + s / 2.0, y + 0.05 * s])
                .line_to([x + 0.98 * s, y + 0.92 * s])
                .line_to([x + 0.02 * s, y + 0.92 * s])
                .close();
            canvas.fill_path(&path, colour, clip);
            let bar = (s * 0.11).max(1.5);
            let mut mark: Vec<Command> = Vec::new();
            mark.add_rect([x + s / 2.0 - bar / 2.0, y + 0.33 * s], bar, 0.32 * s);
            canvas.fill_path(&mark, inner, clip);
            canvas.circle(x + s / 2.0, y + 0.77 * s, bar * 0.6, inner, clip);
        }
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
