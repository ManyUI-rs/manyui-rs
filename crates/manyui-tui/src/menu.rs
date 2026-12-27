// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The row menu of `manyui-tui` (MUI-068 §7): the commands of the focused
//! row or tile in an overlay box, opened with F10, Shift+F10 or the Menu
//! key (CM-03), as [`crate::DocumentController`] keeps and draws it.
//!
//! A menu is renderer state, never part of the document or of an intent
//! until an entry is chosen (MUI-061 IA-23). Its entries are the commands
//! the document declares for the row, and nothing else (CM-01): the
//! widget's Copy, Cut and Paste first (SC-11), then the host's commands
//! that apply to the row (IA-02) in the host's order, then its destructive
//! ones after a separator (IA-24). They, their title and their hints come
//! from [`manyui_core::menu_entries`], [`manyui_core::menu_title`] and
//! [`manyui_core::MenuEntry::hint`], which every renderer's menu shares;
//! what this module adds is the TUI's: the keys it receives, the box, its
//! focus and its paging.
//!
//! The letters drawn in an open menu, its hints included, are deliberately
//! no accelerators inside it: CM-09 forbids access keys, so a printable
//! key does nothing while the menu is open, and a letter alone acts only
//! with the menu closed.
//!
//! Once an entry is chosen, Enter and the shortcuts act again only on a
//! new revision, or, without revisions, on another document drawn (CM-10):
//! a held Enter's repeats are presses without a keyboard protocol. A host
//! that answers every outcome with a new revision therefore sees a held
//! Enter activate the row once per revision, each on a revision the person
//! has seen, as CM-10 allows; a host that does not want this does not
//! answer a command with a revision until it has acted on it.
use crate::{
    keys,
    paging::{aligned, drawn_lines, Drawn},
    present::{drawn_width, Shown},
    KeyInput, Presentation, RenderError,
};
use manyui_core::{menu_separator_before, Document, MenuEntry, Shortcut};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

/// An open row menu.
#[derive(Clone, Debug)]
pub(crate) struct Menu {
    /// Its target, the row or tile it was opened on (CM-04).
    pub widget: String,
    pub item: String,
    pub entries: Vec<MenuEntry>,
    /// The focused entry, always an enabled one; `None` when none is.
    pub focused: Option<usize>,
    /// The focused entry of the last frame drawn showing the menu, on the
    /// revision followed: only it may be chosen (CM-10, CM-13a).
    pub drawn: Option<usize>,
    /// The first line of the box drawn, when it is paged (CM-16).
    pub offset: usize,
}

impl Menu {
    /// A menu on `item` of `widget`, its first enabled entry focused.
    pub(crate) fn new(widget: &str, item: &str, entries: Vec<MenuEntry>) -> Self {
        let focused = entries.iter().position(|entry| entry.enabled);
        Self {
            widget: widget.to_owned(),
            item: item.to_owned(),
            entries,
            focused,
            drawn: None,
            offset: 0,
        }
    }

    /// Up or Down: the previous or next enabled entry, without wrapping
    /// (CM-07, CM-09).
    pub(crate) fn step(&mut self, forward: bool) {
        let Some(current) = self.focused else {
            return;
        };
        let enabled = |index: &usize| self.entries[*index].enabled;
        let next = if forward {
            (current + 1..self.entries.len()).find(enabled)
        } else {
            (0..current).rev().find(enabled)
        };
        if next.is_some() {
            self.focused = next;
        }
    }

    /// Home or End: the first or last enabled entry (CM-09).
    pub(crate) fn edge(&mut self, last: bool) {
        let enabled = |entry: &MenuEntry| entry.enabled;
        self.focused = if last {
            self.entries.iter().rposition(enabled)
        } else {
            self.entries.iter().position(enabled)
        };
    }

    /// The entry Enter chooses: the focused one, enabled, once a frame of
    /// the revision followed has shown it focused (CM-07, CM-10, CM-13a).
    pub(crate) fn chosen(&self) -> Option<&MenuEntry> {
        let index = self.focused?;
        if self.drawn != Some(index) {
            return None;
        }
        self.entries.get(index).filter(|entry| entry.enabled)
    }
}

/// The columns `text`, a line in logical order, takes once drawn.
fn width(shown: &Shown<'_>, text: &str) -> usize {
    drawn_width(&shown.drawn(text, 0..text.len()))
}

/// The target of a menu in words (CM-04): the row's first cell, or the
/// tile's label, as the row draws it: escaped when the column is
/// untrusted (MUI-043), literal when it is marked so (UT-13). A tile
/// without a label is named by its ID, literal.
fn target(document: &Document, shown: &Shown<'_>, widget: &str, item: &str) -> String {
    let text = manyui_core::menu_title(document, widget, item).map(|title| {
        if title.untrusted {
            let escaped = manyui_core::escape_untrusted(&title.text);
            shown.field(&escaped, true).into_owned()
        } else {
            shown.field(&title.text, title.literal).into_owned()
        }
    });
    shown.console(&text.unwrap_or_default())
}

/// The lines of the box: the title, then one entry per line (more when it
/// is wider than the box, wrapped and never cut, CM-16), with the
/// separators; and the lines of each entry, `start..end`.
struct Laid {
    lines: Vec<Line<'static>>,
    spans: Vec<(usize, usize)>,
}

/// One entry's text in logical order: `> ` or two spaces, its label and
/// the unavailable mark (CM-07), and its hint (MK-19).
struct EntryText {
    left: String,
    hint: Option<String>,
    style: Style,
}

/// Draw `menu` over the frame `drawn` laid out in `area`, as an overlay box
/// (MUI-068 CM-15): below the focused row when it fits, else above it,
/// else over the whole page, paged around the focused entry (CM-16); and
/// the menu's hints in place of the screen's footer (CM-17). Refused with
/// [`RenderError::AreaTooSmall`] when no box fits, never cut.
pub(crate) fn draw(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    presentation: &Presentation<'_>,
    input: KeyInput,
    menu: &mut Menu,
    drawn: &Drawn,
) -> Result<(), RenderError> {
    if area.width < 3 || area.height < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let labels = &presentation.labels;
    let shown = Shown::new(document, None, presentation, false);
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width - 2,
        height: area.height - 2,
    };
    let columns = usize::from(inner.width);
    let height = usize::from(inner.height);
    // The menu's hints, where the screen's footer was.
    let hints = shown.console(&shown.field(labels.menu_hints, false));
    shown.check(&hints)?;
    let hint_lines = drawn_lines(&shown, &hints, columns)?;
    let footer = hint_lines.len().max(drawn.footer_lines);
    // A box needs its border and one line.
    if footer + 3 > height || columns < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let room = height - footer;
    // The texts, in logical order, through the console font.
    let title = target(document, &shown, &menu.widget, &menu.item);
    shown.check(&title)?;
    let unavailable = shown.console(&shown.field(labels.unavailable, false));
    // An entry's hint is that of its first key that acts here (MK-12): the
    // core refuses a letter alone on literal or untrusted text (IA-13), and
    // `keys::acts`, which routes the keys, checks it again.
    let acts = |shortcut: &Shortcut| keys::acts(input, document, shortcut);
    let mut texts = Vec::with_capacity(menu.entries.len());
    for (index, entry) in menu.entries.iter().enumerate() {
        let focused = menu.focused == Some(index);
        let label = entry.text(labels);
        let marker = if focused { "> " } else { "  " };
        let suffix = if entry.enabled {
            String::new()
        } else {
            format!(" [{unavailable}]")
        };
        let label = shown.console(&shown.field(label, false));
        let left = format!("{marker}{label}{suffix}");
        let hint = entry
            .hint(document, labels, keys::standard_key, acts)
            .map(|hint| shown.console(&shown.field(&hint, false)));
        shown.check(&left)?;
        if let Some(hint) = &hint {
            shown.check(hint)?;
        }
        let style = if focused {
            presentation.theme.selected
        } else if entry.enabled {
            Style::default()
        } else {
            Style::default().add_modifier(Modifier::DIM)
        };
        texts.push(EntryText { left, hint, style });
    }
    // The box is as wide as its widest line, within the frame.
    let natural = |text: &EntryText| {
        let hint = text.hint.as_ref().map_or(0, |hint| 2 + width(&shown, hint));
        width(&shown, &text.left) + hint
    };
    let widest = texts.iter().map(natural).max().unwrap_or(0);
    let inside = widest.max(width(&shown, &title)).clamp(1, columns - 2);
    let laid = lay_out(&shown, &title, &menu.entries, &texts, inside)?;
    // Below the focused row, else above it, else the whole page (CM-15).
    let needed = laid.lines.len() + 2;
    let (top, tall) = match drawn.focus_line {
        Some(line) if line + 1 + needed <= room => (line + 1, needed),
        Some(line) if needed <= line.min(room) => (line - needed, needed),
        None if needed <= room => (0, needed),
        _ => (0, room),
    };
    let visible = tall - 2;
    let total = laid.lines.len();
    // Paged around the focused entry (CM-16).
    let mut offset = menu.offset.min(total - visible.min(total));
    if let Some((start, end)) = menu.focused.map(|index| laid.spans[index]) {
        if start < offset || end - start > visible {
            offset = start;
        } else if end > offset + visible {
            offset = end - visible;
        }
    }
    menu.offset = offset;
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_set(presentation.border_set())
        .border_style(presentation.theme.border);
    // Lines out of view are marked, never cut silently (CM-16).
    let mark = match (offset > 0, offset + visible < total) {
        (true, true) => Some(" ^ v "),
        (true, false) => Some(" ^ "),
        (false, true) => Some(" v "),
        (false, false) => None,
    };
    if let Some(mark) = mark {
        block = block.title_bottom(mark);
    }
    let box_width = inside + 2;
    let x = if shown.rtl() {
        inner.x + inner.width - box_width as u16
    } else {
        inner.x
    };
    let rect = Rect {
        x,
        y: inner.y + top as u16,
        width: box_width as u16,
        height: tall as u16,
    };
    let lines: Vec<Line<'static>> = laid.lines.into_iter().skip(offset).take(visible).collect();
    // The lines the box spans are cleared across the frame, not only under
    // the box: no part of a row under it, such as the tail of an action's
    // hint, shows beside it (CM-15).
    let band = Rect {
        x: inner.x,
        y: rect.y,
        width: inner.width,
        height: rect.height,
    };
    frame.render_widget(Clear, band);
    frame.render_widget(Paragraph::new(lines).block(block), rect);
    // The footer: the menu's hints at its bottom, the rest cleared.
    let footer_area = Rect {
        x: inner.x,
        y: inner.y + room as u16,
        width: inner.width,
        height: footer as u16,
    };
    let mut lines = vec![Line::default(); footer - hint_lines.len()];
    lines.extend(
        hint_lines
            .into_iter()
            .map(|line| aligned(&shown, Line::from(line.into_owned()))),
    );
    frame.render_widget(Clear, footer_area);
    frame.render_widget(Paragraph::new(lines), footer_area);
    Ok(())
}

/// The box's lines, `inside` columns wide.
fn lay_out(
    shown: &Shown<'_>,
    title: &str,
    entries: &[MenuEntry],
    texts: &[EntryText],
    inside: usize,
) -> Result<Laid, RenderError> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines = Vec::new();
    for line in drawn_lines(shown, title, inside)? {
        lines.push(aligned(shown, Line::styled(line.into_owned(), bold)));
    }
    let mut spans = Vec::with_capacity(texts.len());
    for (index, text) in texts.iter().enumerate() {
        // A separator line of `-` between sections (IA-24, SC-11).
        if menu_separator_before(entries, index) {
            lines.push(Line::from("-".repeat(inside)));
        }
        let left = width(shown, &text.left);
        let right = text.hint.as_deref().map_or(0, |hint| width(shown, hint));
        // The label on the left and the hint on the right, the line
        // padded so that the focused entry is reversed across the box.
        let row = match &text.hint {
            Some(hint) if left + 2 + right <= inside => {
                let pad = " ".repeat(inside - left - right);
                format!("{}{pad}{hint}", text.left)
            }
            Some(hint) => format!("{}  {hint}", text.left),
            None if left <= inside => format!("{}{}", text.left, " ".repeat(inside - left)),
            None => text.left.clone(),
        };
        let start = lines.len();
        for line in drawn_lines(shown, &row, inside)? {
            lines.push(aligned(shown, Line::styled(line.into_owned(), text.style)));
        }
        spans.push((start, lines.len()));
    }
    Ok(Laid { lines, spans })
}

/// Say once, at the bottom of the frame, why the menu closed by itself
/// (MUI-068 CM-13): `Labels::menu_closed`, in place of the footer's last
/// lines.
pub(crate) fn draw_closed(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    presentation: &Presentation<'_>,
) -> Result<(), RenderError> {
    if area.width < 3 || area.height < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let shown = Shown::new(document, None, presentation, false);
    let text = shown.console(&shown.field(presentation.labels.menu_closed, false));
    shown.check(&text)?;
    let columns = usize::from(area.width - 2);
    let lines = drawn_lines(&shown, &text, columns)?;
    let height = usize::from(area.height - 2);
    if lines.len() > height {
        return Err(RenderError::AreaTooSmall);
    }
    let rect = Rect {
        x: area.x + 1,
        y: area.y + 1 + (height - lines.len()) as u16,
        width: area.width - 2,
        height: lines.len() as u16,
    };
    let lines: Vec<Line<'static>> = lines
        .into_iter()
        .map(|line| aligned(&shown, Line::from(line.into_owned())))
        .collect();
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines), rect);
    Ok(())
}
