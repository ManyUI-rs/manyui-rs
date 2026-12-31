//! Page layout: header, content column, action buttons and footer, as a
//! list of paint operations.
//!
//! The content column is centred and at most 46 body ems wide (about 85
//! characters of body text). Only choices the document marks as actions
//! (MUI-051: continue, back, cancel, quit) may be buttons: the trailing
//! actions, at most three after the last other widget or option, are
//! buttons at the bottom right of the column, above the footer, when they
//! are short: each label on one line and at most a quarter of the column
//! wide, and the row fits. Every other choice is a list row (design,
//! section 6.3): the options that answer a question (a language, a
//! keyboard, a disk) are always a list, whatever their number or length,
//! and a question is never refused for its options.
//!
//! OK and Back (MUI-052) are drawn on the same row, Back first and OK
//! last: they are the renderer's, not choices of the document. Every row
//! and button drawn is a pointer target of the plan.

use manyui_core::{
    elapsed_text_with, escape_untrusted, filter_text_with, link_text, pager_text, progress_amount,
    status_text, CheckState, Choice, Document, Labels, SecretRepeat, StepState, Widget,
};

use crate::controller::{Target, Zone};
use crate::font::Weight;
use crate::logo::Logo;
use crate::style::{Rgb, Scheme};
use crate::text::{Line, LineMetrics, TextEngine, TextIssue};
use crate::DrawError;

/// The display's text scale, fixed for a session: 1, 1.25, 1.5 or 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    quarters: u8,
}

impl Scale {
    /// 1×.
    pub const ONE: Scale = Scale { quarters: 4 };

    /// From the connector's physical size when it is plausible (72 to 400
    /// dots per inch), else from the mode's height: below 1080 → 1×,
    /// below 1440 → 1.25×, below 2160 → 1.5×, else 2×. A size of 0 means
    /// unknown, as under QEMU.
    pub fn for_display(width: u32, height: u32, physical_mm: Option<(u32, u32)>) -> Scale {
        let by_dpi = physical_mm
            .filter(|(w, h)| *w > 0 && *h > 0)
            .map(|(w, h)| {
                let horizontal = f64::from(width) * 25.4 / f64::from(w);
                let vertical = f64::from(height) * 25.4 / f64::from(h);
                (horizontal + vertical) / 2.0
            })
            .filter(|dpi| (72.0..=400.0).contains(dpi));
        let quarters = match by_dpi {
            Some(dpi) if dpi < 108.0 => 4,
            Some(dpi) if dpi < 132.0 => 5,
            Some(dpi) if dpi < 168.0 => 6,
            Some(_) => 8,
            None if height < 1080 => 4,
            None if height < 1440 => 5,
            None if height < 2160 => 6,
            None => 8,
        };
        Scale { quarters }
    }

    /// The factor, as 1.0, 1.25, 1.5 or 2.0.
    pub fn factor(self) -> f32 {
        f32::from(self.quarters) / 4.0
    }

    fn px(self, at_one: u32) -> i32 {
        ((at_one * u32::from(self.quarters) + 2) / 4) as i32
    }
}

/// Sizes in whole pixels for one scale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Metrics {
    pub body: u16,
    pub heading: u16,
    pub title: u16,
    pub body_line: LineMetrics,
    pub heading_line: LineMetrics,
    pub title_line: LineMetrics,
    /// The spacing unit: half a body size.
    pub unit: i32,
    pub border: i32,
    pub ring: i32,
    pub radius: f32,
}

impl Metrics {
    pub fn new(engine: &TextEngine, scale: Scale) -> Self {
        let size = |at_one| scale.px(at_one) as u16;
        let body = size(18);
        let heading = size(21);
        let title = size(28);
        Self {
            body,
            heading,
            title,
            body_line: engine.metrics(Weight::Regular, body),
            heading_line: engine.metrics(Weight::Bold, heading),
            title_line: engine.metrics(Weight::Bold, title),
            unit: scale.px(9),
            border: scale.px(1).max(1),
            ring: scale.px(2).max(2),
            radius: 6.0 * scale.factor(),
        }
    }
}

/// A mark drawn as shapes, never as a glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkKind {
    Check,
    Cross,
    Dash,
    Ring,
    /// A ring with a dot: a selected radio button, a step in progress.
    RingDot,
    Dot,
    Plus,
    /// Activity: a ring with a dot at a quarter turn per frame.
    Activity(u8),
    /// A warning triangle with an exclamation mark in `inner`.
    Warning,
}

/// One paint operation, in the coordinates of its layer.
#[derive(Clone, Debug)]
pub(crate) enum Op {
    Rect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        colour: Rgb,
    },
    RoundRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: f32,
        colour: Rgb,
    },
    Mark {
        kind: MarkKind,
        x: i32,
        y: i32,
        size: i32,
        colour: Rgb,
        inner: Rgb,
    },
    /// The look's logo, its top-left corner here.
    Logo { x: i32, y: i32 },
    /// Room for the content of slot `index` of the private draw (MUI-050):
    /// geometry only, never the content. A public draw paints nothing here.
    #[cfg_attr(not(feature = "private"), allow(dead_code))]
    Slot { index: usize, x: i32, y: i32 },
    Text {
        x: i32,
        baseline: i32,
        line: Line,
        weight: Weight,
        size: u16,
        colour: Rgb,
    },
}

impl Op {
    fn shift(&mut self, dy: i32) {
        match self {
            Op::Rect { y, .. } | Op::RoundRect { y, .. } | Op::Mark { y, .. } => *y += dy,
            Op::Text { baseline, .. } => *baseline += dy,
            Op::Logo { y, .. } | Op::Slot { y, .. } => *y += dy,
        }
    }
}

/// How documents look on one display.
pub(crate) struct Look {
    pub metrics: Metrics,
    pub scheme: Scheme,
    /// Public text for the header.
    pub product: Option<String>,
    /// The product's logo, rasterised once.
    pub logo: Option<Logo>,
}

/// The room a slot's private content takes (MUI-050). A public draw has
/// none, so a slot refuses it.
#[derive(Clone, Debug)]
pub(crate) struct SlotSize {
    /// The slot's widget ID: public.
    pub id: String,
    pub w: i32,
    pub h: i32,
    /// Centred in the column (a QR code), else at its left edge.
    pub centred: bool,
}

/// The focus to draw: the selected choice, and whether the list has the
/// focus or OK or Back has it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Focus<'a> {
    pub selected: Option<&'a str>,
    pub zone: Zone,
}

impl<'a> From<Option<&'a str>> for Focus<'a> {
    fn from(selected: Option<&'a str>) -> Self {
        Focus {
            selected,
            zone: Zone::Choices,
        }
    }
}

/// A pointer target of a plan: a list row in content coordinates, or a
/// button in canvas coordinates.
#[derive(Clone, Debug)]
pub(crate) struct PlanTarget {
    pub target: Target,
    /// The choice's ID, or `manyui.ok` and `manyui.back`: public.
    pub id: String,
    pub rect: (i32, i32, i32, i32),
    /// In the scrolling content.
    pub content: bool,
}

/// A laid-out document.
pub(crate) struct Plan {
    /// Header, buttons and footer, in canvas coordinates.
    pub fixed: Vec<Op>,
    /// The scrolling content, from 0 at the top of the content.
    pub content: Vec<Op>,
    /// Canvas rows of the content area: `top..bottom`.
    pub area: (i32, i32),
    pub content_height: i32,
    /// The focused list row, in content coordinates: `top..bottom`.
    pub focus: Option<(i32, i32)>,
    /// The column: left edge and width.
    pub column: (i32, i32),
    /// Rows and buttons, in drawing order.
    pub targets: Vec<PlanTarget>,
    /// Every masked field's box, in canvas coordinates when fixed or
    /// content coordinates otherwise: (fixed, x, y, w, h).
    #[cfg(test)]
    pub secrets: Vec<(bool, i32, i32, i32, i32)>,
}

pub(crate) fn text_error(issue: TextIssue) -> DrawError {
    match issue {
        TextIssue::Glyph => DrawError::MissingGlyph,
        TextIssue::Bidi => DrawError::Bidirectional,
        TextIssue::Control => DrawError::ControlCharacter,
    }
}

/// The IDs of the choices that may be drawn as buttons: one to three
/// trailing choices, each marked as an action (MUI-051). An option is
/// never a button. `fitting_buttons` then checks that they are short.
pub(crate) fn buttons(document: &Document) -> Vec<String> {
    fn walk<'a>(widget: &'a Widget, out: &mut Vec<Option<&'a Choice>>) {
        match widget {
            Widget::Group {
                label, children, ..
            } => {
                if !label.is_empty() {
                    out.push(None);
                }
                for child in children {
                    walk(child, out);
                }
            }
            Widget::Choice(choice) => out.push(Some(choice)),
            _ => out.push(None),
        }
    }
    let mut sequence = Vec::new();
    walk(document.root(), &mut sequence);
    // An option ends the trailing actions, as any other widget does.
    for entry in &mut sequence {
        if entry.is_some_and(|choice| !document.is_action(&choice.id)) {
            *entry = None;
        }
    }
    let trailing: Vec<&Choice> = sequence.iter().rev().map_while(|entry| *entry).collect();
    if (1..=3).contains(&trailing.len()) {
        trailing
            .iter()
            .rev()
            .map(|choice| choice.id.clone())
            .collect()
    } else {
        Vec::new()
    }
}

/// The text of a choice drawn as a button or a row.
fn choice_text(choice: &Choice, labels: &Labels<'_>) -> String {
    if choice.enabled {
        choice.label.clone()
    } else {
        format!("{} [{}]", choice.label, labels.unavailable)
    }
}

/// The candidate buttons, if they are short actions that fit one row of
/// the column; none otherwise, so that they are drawn as list rows.
fn fitting_buttons(
    engine: &mut TextEngine,
    m: &Metrics,
    labels: &Labels<'_>,
    document: &Document,
    column_w: i32,
) -> Result<Vec<String>, DrawError> {
    let candidates = buttons(document);
    if candidates.is_empty() {
        return Ok(candidates);
    }
    let choices = document.choice_screen().choices;
    let mut total = 0;
    for id in &candidates {
        let Some(choice) = choices.iter().find(|choice| &choice.id == id) else {
            return Ok(Vec::new());
        };
        let text = choice_text(choice, labels);
        if text.contains('\n') {
            return Ok(Vec::new());
        }
        let text_w = engine
            .width(Weight::Bold, m.body, &text)
            .map_err(text_error)?
            .ceil() as i32;
        if text_w > column_w / 4 {
            return Ok(Vec::new());
        }
        total += text_w + 4 * m.unit + m.unit + 4 * m.ring;
    }
    Ok(if total > column_w {
        Vec::new()
    } else {
        candidates
    })
}

struct Builder<'a, 'l> {
    engine: &'a mut TextEngine,
    m: Metrics,
    s: Scheme,
    labels: &'a Labels<'l>,
    x: i32,
    w: i32,
    y: i32,
    ops: Vec<Op>,
    /// The selected choice, and whether it has the focus.
    selected: Option<String>,
    list_focused: bool,
    /// Every choice's ID, in the order of `Document::choice_screen`.
    choice_ids: Vec<String>,
    targets: Vec<PlanTarget>,
    buttons: &'a [String],
    slots: &'a [SlotSize],
    focus: Option<(i32, i32)>,
    /// Laying out the footer, drawn on the surface colour.
    in_footer: bool,
    #[cfg(test)]
    secrets: Vec<(bool, i32, i32, i32, i32)>,
}

impl Builder<'_, '_> {
    fn lines(
        &mut self,
        weight: Weight,
        size: u16,
        text: &str,
        width: i32,
    ) -> Result<Vec<Line>, DrawError> {
        self.engine
            .lines(weight, size, text, width.max(1) as f32)
            .map_err(text_error)
    }

    fn line_metrics(&self, size: u16) -> LineMetrics {
        if size == self.m.title {
            self.m.title_line
        } else if size == self.m.heading {
            self.m.heading_line
        } else {
            self.m.body_line
        }
    }

    /// Emit laid-out lines from `y` down; returns the height used.
    fn emit(
        &mut self,
        lines: Vec<Line>,
        x: i32,
        y: i32,
        weight: Weight,
        size: u16,
        colour: Rgb,
    ) -> i32 {
        let metrics = self.line_metrics(size);
        let mut top = y;
        for line in lines {
            self.ops.push(Op::Text {
                x,
                baseline: top + metrics.ascent,
                line,
                weight,
                size,
                colour,
            });
            top += metrics.height;
        }
        top - y
    }

    /// A paragraph across the column, then a gap.
    fn paragraph(
        &mut self,
        text: &str,
        weight: Weight,
        size: u16,
        colour: Rgb,
    ) -> Result<(), DrawError> {
        let lines = self.lines(weight, size, text, self.w)?;
        let height = self.emit(lines, self.x, self.y, weight, size, colour);
        self.y += height + self.m.unit;
        Ok(())
    }

    fn widget(&mut self, widget: &Widget) -> Result<(), DrawError> {
        let (body, s, labels) = (self.m.body, self.s, self.labels);
        match widget {
            Widget::Group {
                label, children, ..
            } => {
                if !label.is_empty() {
                    self.paragraph(label, Weight::Bold, self.m.heading, s.text)?;
                }
                for child in children {
                    self.widget(child)?;
                }
            }
            Widget::Text { text, .. } => self.paragraph(text, Weight::Regular, body, s.text)?,
            Widget::Muted { text, .. } => self.paragraph(text, Weight::Regular, body, s.muted)?,
            Widget::Warning { text, .. } => self.warning(text)?,
            Widget::Field { label, value, .. } => {
                let label_w = self.w * 2 / 5;
                let value_x = self.x + label_w + self.m.unit;
                let value_w = self.w - label_w - self.m.unit;
                let left = self.lines(Weight::Regular, body, label, label_w)?;
                let right = self.lines(Weight::Regular, body, value.display(labels), value_w)?;
                let a = self.emit(left, self.x, self.y, Weight::Regular, body, s.muted);
                let b = self.emit(right, value_x, self.y, Weight::Regular, body, s.text);
                self.y += a.max(b) + self.m.unit / 2;
            }
            Widget::Check { label, state, .. } => {
                let (kind, colour) = match state {
                    CheckState::Passed => (MarkKind::Check, s.accent),
                    CheckState::Failed => (MarkKind::Cross, s.error),
                    CheckState::Skipped => (MarkKind::Dash, s.muted),
                    CheckState::Pending => (MarkKind::Ring, s.muted),
                };
                let text = format!("{label}{}{}", labels.separator, state.display(labels));
                self.marked(kind, colour, &text)?;
            }
            Widget::Step { label, state, .. } => {
                let (kind, colour) = match state {
                    StepState::Done => (MarkKind::Check, s.accent),
                    StepState::Failed => (MarkKind::Cross, s.error),
                    StepState::Started => (MarkKind::RingDot, s.accent),
                };
                self.marked(kind, colour, label)?;
            }
            Widget::Choice(choice) => {
                if !self.buttons.contains(&choice.id) {
                    self.row(choice)?;
                }
            }
            Widget::Progress {
                label,
                done,
                total,
                unit,
                ..
            } => self.progress(label, *done, *total, unit.as_deref())?,
            Widget::Elapsed {
                label,
                seconds,
                running,
                frame,
                ..
            } => {
                // The time as text; the activity mark drawn, from `frame`.
                let time = elapsed_text_with(labels, label, *seconds, false, 0);
                if *running {
                    self.marked(MarkKind::Activity(*frame % 4), s.accent, &time)?;
                } else {
                    self.paragraph(&time, Weight::Regular, body, s.text)?;
                }
            }
            Widget::SecretEntry {
                label,
                repeat,
                length,
                cursor,
                ..
            } => self.secret(label, *repeat, *length, *cursor)?,
            Widget::Link { label, target, .. } => {
                self.paragraph(&link_text(label, target), Weight::Regular, body, s.link)?;
            }
            Widget::Status {
                label, value, tone, ..
            } => self.paragraph(
                &status_text(label, value, *tone, labels),
                Weight::Regular,
                body,
                s.text,
            )?,
            Widget::Filter {
                label,
                options,
                selected,
                ..
            } => self.paragraph(
                &filter_text_with(labels, label, options, selected.as_deref()),
                Weight::Regular,
                body,
                s.text,
            )?,
            Widget::Pager {
                label,
                previous,
                next,
                ..
            } => self.paragraph(
                &pager_text(label, *previous, *next),
                Weight::Regular,
                body,
                s.text,
            )?,
            Widget::Untrusted { label, lines, .. } => {
                let heading = format!(
                    "{label} ({}){}",
                    labels.untrusted,
                    labels.separator.trim_end()
                );
                self.paragraph(&heading, Weight::Bold, body, s.muted)?;
                for line in lines {
                    self.paragraph(&escape_untrusted(line), Weight::Regular, body, s.muted)?;
                }
            }
            Widget::Slot { id } => {
                let slots = self.slots;
                let Some(index) = slots.iter().position(|slot| slot.id == *id) else {
                    return Err(DrawError::OnScreenOnly);
                };
                let slot = &slots[index];
                let x = if slot.centred {
                    self.x + (self.w - slot.w).max(0) / 2
                } else {
                    self.x
                };
                self.ops.push(Op::Slot {
                    index,
                    x,
                    y: self.y,
                });
                self.y += slot.h + self.m.unit;
            }
            // This copy draws no collection, no drawing area, no
            // instrument, no text entry and no text area; the manyui-raster
            // repository does (MUI-053, MUI-055, MUI-056, MUI-048), and
            // draws text areas from MUI-059's stage 1, part 2.
            Widget::Tree { .. }
            | Widget::Table { .. }
            | Widget::Tiles { .. }
            | Widget::Drawing { .. }
            | Widget::Instrument { .. }
            | Widget::TextEntry { .. }
            | Widget::TextArea { .. } => return Err(DrawError::Unsupported),
        }
        Ok(())
    }

    /// A mark, then text beside it.
    fn marked(&mut self, kind: MarkKind, colour: Rgb, text: &str) -> Result<(), DrawError> {
        let line = self.m.body_line.height;
        let size = line * 4 / 5;
        let indent = line + self.m.unit / 2;
        let lines = self.lines(Weight::Regular, self.m.body, text, self.w - indent)?;
        self.ops.push(Op::Mark {
            kind,
            x: self.x,
            y: self.y + (line - size) / 2,
            size,
            colour,
            inner: colour,
        });
        let height = self.emit(
            lines,
            self.x + indent,
            self.y,
            Weight::Regular,
            self.m.body,
            self.s.text,
        );
        self.y += height + self.m.unit / 2;
        Ok(())
    }

    fn warning(&mut self, text: &str) -> Result<(), DrawError> {
        let (m, s) = (self.m, self.s);
        let text = if self.labels.warning.is_empty() {
            text.to_owned()
        } else {
            format!("{}{}{text}", self.labels.warning, self.labels.separator)
        };
        let icon = m.body_line.height;
        let stripe = m.ring * 2;
        // A box that stands out from the band it is in.
        let box_colour = if self.in_footer {
            s.background
        } else {
            s.surface
        };
        let text_x = self.x + stripe + m.unit + icon + m.unit;
        let lines = self.lines(
            Weight::Regular,
            m.body,
            &text,
            self.x + self.w - m.unit - text_x,
        )?;
        let height = (lines.len() as i32 * m.body_line.height).max(icon) + 2 * m.unit;
        self.ops.push(Op::RoundRect {
            x: self.x,
            y: self.y,
            w: self.w,
            h: height,
            radius: m.radius,
            colour: box_colour,
        });
        self.ops.push(Op::Rect {
            x: self.x,
            y: self.y,
            w: stripe,
            h: height,
            colour: s.warning,
        });
        self.ops.push(Op::Mark {
            kind: MarkKind::Warning,
            x: self.x + stripe + m.unit,
            y: self.y + m.unit,
            size: icon,
            colour: s.warning,
            inner: box_colour,
        });
        let y = self.y + m.unit;
        self.emit(lines, text_x, y, Weight::Regular, m.body, s.text);
        self.y += height + m.unit;
        Ok(())
    }

    /// A choice as a full-width list row.
    fn row(&mut self, choice: &Choice) -> Result<(), DrawError> {
        let (m, s) = (self.m, self.s);
        let selected = choice.enabled && self.selected.as_deref() == Some(choice.id.as_str());
        let focused = selected && self.list_focused;
        let text = choice_text(choice, self.labels);
        let dot = m.body_line.height * 3 / 4;
        let text_x = self.x + m.unit + dot + m.unit;
        let lines = self.lines(
            Weight::Regular,
            m.body,
            &text,
            self.x + self.w - m.unit - text_x,
        )?;
        let height = lines.len() as i32 * m.body_line.height + m.unit;
        // Selected while OK or Back has the focus: the radio mark only.
        let (fill, colour, mark, mark_colour) = match (choice.enabled, focused, selected) {
            (true, true, _) => (Some(s.accent), s.on_accent, MarkKind::RingDot, s.on_accent),
            (true, false, true) => (Some(s.surface), s.text, MarkKind::RingDot, s.accent),
            (true, false, false) => (Some(s.surface), s.text, MarkKind::Ring, s.text),
            (false, _, _) => (None, s.muted, MarkKind::Ring, s.muted),
        };
        let index = self.choice_ids.iter().position(|id| *id == choice.id);
        if let Some(index) = index.filter(|_| choice.enabled) {
            self.targets.push(PlanTarget {
                target: Target::Row(index),
                id: choice.id.clone(),
                rect: (self.x, self.y, self.w, height),
                content: true,
            });
        }
        // Keep the ring outside the row inside the column.
        let ring = m.ring;
        if focused {
            self.focus_ring(self.x, self.y, self.w, height);
            self.focus = Some((self.y - 2 * ring, self.y + height + 2 * ring));
        }
        if let Some(fill) = fill {
            self.ops.push(Op::RoundRect {
                x: self.x,
                y: self.y,
                w: self.w,
                h: height,
                radius: m.radius,
                colour: fill,
            });
        }
        self.ops.push(Op::Mark {
            kind: mark,
            x: self.x + m.unit,
            y: self.y + (m.unit + m.body_line.height - dot) / 2,
            size: dot,
            colour: mark_colour,
            inner: mark_colour,
        });
        let y = self.y + m.unit / 2;
        self.emit(lines, text_x, y, Weight::Regular, m.body, colour);
        self.y += height + m.unit / 2 + 2 * ring;
        Ok(())
    }

    /// A ring around a box, with a gap of background: focus never relies
    /// on the fill colour alone.
    fn focus_ring(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let (ring, radius) = (self.m.ring, self.m.radius);
        self.ops.push(Op::RoundRect {
            x: x - 2 * ring,
            y: y - 2 * ring,
            w: w + 4 * ring,
            h: h + 4 * ring,
            radius: radius + 2.0 * ring as f32,
            colour: self.s.focus,
        });
        self.ops.push(Op::RoundRect {
            x: x - ring,
            y: y - ring,
            w: w + 2 * ring,
            h: h + 2 * ring,
            radius: radius + ring as f32,
            colour: self.s.background,
        });
    }

    fn progress(
        &mut self,
        label: &str,
        done: u64,
        total: Option<u64>,
        unit: Option<&str>,
    ) -> Result<(), DrawError> {
        let (m, s) = (self.m, self.s);
        if !label.is_empty() {
            let lines = self.lines(Weight::Regular, m.body, label, self.w)?;
            self.y += self.emit(lines, self.x, self.y, Weight::Regular, m.body, s.text);
        }
        let amount = progress_amount(done, total, unit);
        let amount_w = self
            .engine
            .width(Weight::Regular, m.body, &amount)
            .map_err(text_error)?
            .ceil() as i32;
        let bar_w = self.w - amount_w - m.unit;
        if bar_w < 4 * m.unit {
            return Err(DrawError::TooSmall);
        }
        let line = m.body_line.height;
        let bar_h = m.unit;
        let bar_y = self.y + (line - bar_h) / 2;
        self.ops.push(Op::RoundRect {
            x: self.x,
            y: bar_y,
            w: bar_w,
            h: bar_h,
            radius: bar_h as f32 / 2.0,
            colour: s.muted,
        });
        self.ops.push(Op::RoundRect {
            x: self.x + m.border,
            y: bar_y + m.border,
            w: bar_w - 2 * m.border,
            h: bar_h - 2 * m.border,
            radius: (bar_h - 2 * m.border) as f32 / 2.0,
            colour: s.surface,
        });
        if let Some(total) = total.filter(|total| *total > 0) {
            let done = done.min(total);
            let filled = (u128::from(bar_w as u64) * u128::from(done) / u128::from(total)) as i32;
            if filled > 0 {
                self.ops.push(Op::RoundRect {
                    x: self.x,
                    y: bar_y,
                    w: filled,
                    h: bar_h,
                    radius: bar_h as f32 / 2.0,
                    colour: s.accent,
                });
            }
        }
        let lines = self.lines(Weight::Regular, m.body, &amount, amount_w + 1)?;
        self.emit(
            lines,
            self.x + self.w - amount_w,
            self.y,
            Weight::Regular,
            m.body,
            s.text,
        );
        self.y += line + m.unit;
        Ok(())
    }

    /// A masked field: its label, then a box with one dot per character
    /// typed, drawn as shapes (MUI-047). Only the count reaches here.
    fn secret(
        &mut self,
        label: &str,
        repeat: Option<SecretRepeat>,
        length: u32,
        cursor: bool,
    ) -> Result<(), DrawError> {
        let (m, s) = (self.m, self.s);
        let entry = match repeat {
            None => "",
            Some(SecretRepeat::First) => " (1/2)",
            Some(SecretRepeat::Second) => " (2/2)",
        };
        if !label.is_empty() {
            let text = format!("{label}{entry}");
            let lines = self.lines(Weight::Regular, m.body, &text, self.w)?;
            self.y += self.emit(lines, self.x, self.y, Weight::Regular, m.body, s.text);
        }
        let line = m.body_line.height;
        let h = line + m.unit;
        let (x, y, w) = (self.x, self.y, self.w);
        // While OK or Back has the focus, the box loses its focus colour,
        // so that Enter's target is never in doubt; the caret stays, since
        // typing still goes to the field.
        let ringed = cursor && self.list_focused;
        let edge = if ringed { m.ring } else { m.border };
        self.ops.push(Op::RoundRect {
            x,
            y,
            w,
            h,
            radius: m.radius,
            colour: if ringed { s.focus } else { s.muted },
        });
        self.ops.push(Op::RoundRect {
            x: x + edge,
            y: y + edge,
            w: w - 2 * edge,
            h: h - 2 * edge,
            radius: (m.radius - edge as f32).max(0.0),
            colour: s.background,
        });
        let dot = (i32::from(m.body) / 2).max(4);
        let step = dot + dot * 3 / 5;
        let caret = m.ring;
        let room = w - 2 * m.unit - caret - m.unit;
        let fit = (room / step).max(1) as u32;
        let (dots, plus) = if length > fit {
            (fit - 1, true)
        } else {
            (length, false)
        };
        let dot_y = y + (h - dot) / 2;
        let mut pen = x + m.unit;
        for _ in 0..dots {
            self.ops.push(Op::Mark {
                kind: MarkKind::Dot,
                x: pen,
                y: dot_y,
                size: dot,
                colour: s.text,
                inner: s.text,
            });
            pen += step;
        }
        if plus {
            self.ops.push(Op::Mark {
                kind: MarkKind::Plus,
                x: pen,
                y: dot_y,
                size: dot,
                colour: s.text,
                inner: s.text,
            });
            pen += step;
        }
        if cursor {
            let caret_h = line * 4 / 5;
            self.ops.push(Op::Rect {
                x: pen,
                y: y + (h - caret_h) / 2,
                w: caret,
                h: caret_h,
                colour: s.text,
            });
        }
        #[cfg(test)]
        self.secrets.push((false, x, y, w, h));
        self.y += h + m.unit;
        Ok(())
    }
}

/// The content column for a canvas `width` pixels wide: left edge and
/// width.
pub(crate) fn column(m: &Metrics, width: u32) -> Result<(i32, i32), DrawError> {
    let width = width as i32;
    let margin = (m.unit * 3).min(width / 16).max(m.unit);
    let column_w = (i32::from(m.body) * 46).min(width - 2 * margin);
    if column_w < i32::from(m.body) * 12 {
        return Err(DrawError::TooSmall);
    }
    Ok(((width - column_w) / 2, column_w))
}

/// Lay `document` out for a `width` × `height` canvas. `slots` gives the
/// room of each slot's private content; without it, a slot is refused.
pub(crate) fn plan<'f>(
    engine: &mut TextEngine,
    look: &Look,
    labels: &Labels<'_>,
    (document, slots): (&Document, &[SlotSize]),
    focus: impl Into<Focus<'f>>,
    (width, height): (u32, u32),
) -> Result<Plan, DrawError> {
    let focus = focus.into();
    let choices = document.choice_screen().choices;
    let (ok, back) = crate::controller::chrome(document);
    let (m, scheme, product) = (look.metrics, look.scheme, look.product.as_deref());
    let (column_x, column_w) = column(&m, width)?;
    let (width, height) = (width as i32, height as i32);
    let buttons = fitting_buttons(engine, &m, labels, document, column_w)?;
    let mut builder = Builder {
        engine,
        m,
        s: scheme,
        labels,
        x: column_x,
        w: column_w,
        y: 0,
        ops: Vec::new(),
        selected: focus.selected.map(str::to_owned),
        list_focused: focus.zone == Zone::Choices,
        choice_ids: choices.iter().map(|choice| choice.id.clone()).collect(),
        targets: Vec::new(),
        buttons: &buttons,
        slots,
        focus: None,
        in_footer: false,
        #[cfg(test)]
        secrets: Vec::new(),
    };

    // Header: the logo and the product's name on the surface colour.
    let mut fixed = Vec::new();
    let mut header_h = 0;
    let product = product.filter(|p| !p.is_empty());
    if product.is_some() || look.logo.is_some() {
        let (logo_w, logo_h) = look.logo.as_ref().map_or((0, 0), |logo| {
            (logo.width as i32 + m.unit, logo.height as i32)
        });
        let lines = match product {
            Some(product) => builder.lines(Weight::Bold, m.heading, product, column_w - logo_w)?,
            None => Vec::new(),
        };
        let text_h = lines.len() as i32 * m.heading_line.height;
        let inner = text_h.max(logo_h);
        header_h = inner + 2 * m.unit;
        if look.logo.is_some() {
            builder.ops.push(Op::Logo {
                x: column_x,
                y: m.unit + (inner - logo_h) / 2,
            });
        }
        fixed.push(Op::Rect {
            x: 0,
            y: 0,
            w: width,
            h: header_h,
            colour: scheme.surface,
        });
        fixed.push(Op::Rect {
            x: 0,
            y: header_h - m.border,
            w: width,
            h: m.border,
            colour: scheme.muted,
        });
        let mut header = std::mem::take(&mut builder.ops);
        builder.emit(
            lines,
            column_x + logo_w,
            m.unit + (inner - text_h) / 2,
            Weight::Bold,
            m.heading,
            scheme.text,
        );
        fixed.append(&mut header);
        fixed.append(&mut builder.ops);
    }

    // Footer: always shown whole, at the bottom.
    let mut footer_h = 0;
    if !document.footer().is_empty() {
        builder.y = m.unit;
        builder.in_footer = true;
        for widget in document.footer() {
            builder.widget(widget)?;
        }
        builder.in_footer = false;
        footer_h = builder.y;
        let top = height - footer_h;
        let mut ops = std::mem::take(&mut builder.ops);
        for op in &mut ops {
            op.shift(top);
        }
        fixed.push(Op::Rect {
            x: 0,
            y: top,
            w: width,
            h: footer_h,
            colour: scheme.surface,
        });
        fixed.push(Op::Rect {
            x: 0,
            y: top,
            w: width,
            h: m.border,
            colour: scheme.muted,
        });
        #[cfg(test)]
        for secret in &mut builder.secrets {
            *secret = (true, secret.1, secret.2 + top, secret.3, secret.4);
        }
        fixed.append(&mut ops);
    }

    // Buttons: at the bottom right of the column, above the footer: Back,
    // the document's actions, then OK.
    let mut actions_h = 0;
    if !buttons.is_empty() || ok || back {
        // Each: target, ID, text, enabled, focused.
        let mut entries: Vec<(Target, String, String, bool, bool)> = Vec::new();
        if back {
            entries.push((
                Target::Back,
                "manyui.back".into(),
                labels.back.to_owned(),
                true,
                focus.zone == Zone::Back,
            ));
        }
        for id in &buttons {
            let Some(index) = choices.iter().position(|choice| &choice.id == id) else {
                continue;
            };
            let choice = &choices[index];
            let focused = choice.enabled
                && focus.zone == Zone::Choices
                && focus.selected == Some(choice.id.as_str());
            entries.push((
                Target::Button(index),
                choice.id.clone(),
                choice_text(choice, labels),
                choice.enabled,
                focused,
            ));
        }
        if ok {
            entries.push((
                Target::Ok,
                "manyui.ok".into(),
                labels.ok.to_owned(),
                true,
                focus.zone == Zone::Ok,
            ));
        }
        let mut laid = Vec::new();
        for (target, id, text, enabled, focused) in entries {
            let lines = builder.lines(Weight::Bold, m.body, &text, column_w)?;
            if lines.len() != 1 {
                return Err(DrawError::TooSmall);
            }
            let text_w = lines[0].width.ceil() as i32;
            laid.push((target, id, enabled, focused, lines, text_w + 4 * m.unit));
        }
        let button_h = m.body_line.height + m.unit + m.unit / 2;
        actions_h = button_h + 2 * m.unit + 4 * m.ring;
        let total: i32 = laid.iter().map(|entry| entry.5 + m.unit + 4 * m.ring).sum();
        if total > column_w {
            return Err(DrawError::TooSmall);
        }
        let y = height - footer_h - actions_h + m.unit + 2 * m.ring;
        let mut x = column_x + column_w - total + m.unit + 2 * m.ring;
        for (target, id, enabled, focused, lines, w) in laid {
            if focused {
                builder.focus_ring(x, y, w, button_h);
            }
            let (fill, colour) = match (enabled, focused) {
                (true, true) => (scheme.accent, scheme.on_accent),
                (true, false) => (scheme.surface, scheme.text),
                (false, _) => (scheme.surface, scheme.muted),
            };
            if !focused {
                builder.ops.push(Op::RoundRect {
                    x,
                    y,
                    w,
                    h: button_h,
                    radius: m.radius,
                    colour: scheme.muted,
                });
            }
            let inset = if focused { 0 } else { m.border };
            builder.ops.push(Op::RoundRect {
                x: x + inset,
                y: y + inset,
                w: w - 2 * inset,
                h: button_h - 2 * inset,
                radius: (m.radius - inset as f32).max(0.0),
                colour: fill,
            });
            let text_w = lines[0].width.ceil() as i32;
            builder.emit(
                lines,
                x + (w - text_w) / 2,
                y + (button_h - m.body_line.height) / 2,
                Weight::Bold,
                m.body,
                colour,
            );
            if enabled {
                builder.targets.push(PlanTarget {
                    target,
                    id,
                    rect: (x, y, w, button_h),
                    content: false,
                });
            }
            x += w + m.unit + 4 * m.ring;
        }
        fixed.append(&mut builder.ops);
    }
    // The buttons' targets go after the rows', in drawing order.
    let button_targets = std::mem::take(&mut builder.targets);

    let area = (header_h, height - footer_h - actions_h);
    if area.1 - area.0 < 3 * m.body_line.height {
        return Err(DrawError::TooSmall);
    }

    // Content: the title, then the body.
    builder.y = m.unit * 2;
    builder.paragraph(document.title(), Weight::Bold, m.title, scheme.text)?;
    builder.widget(document.root())?;
    let content_height = builder.y + m.unit;
    builder.targets.extend(button_targets);

    Ok(Plan {
        fixed,
        content: builder.ops,
        area,
        content_height,
        focus: builder.focus,
        column: (column_x, column_w),
        targets: builder.targets,
        #[cfg(test)]
        secrets: builder.secrets,
    })
}
