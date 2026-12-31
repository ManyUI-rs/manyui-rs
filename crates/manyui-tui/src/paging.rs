//! Explicit paging of public documents; the active choice remains visible.
use std::borrow::Cow;

use crate::{
    area::{self, AreaDrawn, AreaParts, AreaState},
    present::{self, drawn_width, Deferred, Focus, Presentation, Row, RowKind, Shown},
    regions::{self, Arrangement, Place, Plan, Region},
    KeyInput, RenderError,
};
use manyui_cli::bidi;
use manyui_core::{Document, Labels, PrivateView, RegionRole};
use ratatui::{
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use zeroize::Zeroizing;

/// Scroll position and dimensions, containing no document text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageInfo {
    /// Effective first content row after clamping the requested offset.
    pub offset: usize,
    /// Largest useful offset. The caller can request a larger offset safely.
    pub max_offset: usize,
    /// Number of wrapped rows outside the pinned choice.
    pub content_rows: usize,
    /// Number of content rows in this viewport.
    pub visible_content_rows: usize,
}

/// The cells a `Tiles` widget gets when a document is rendered in `area`
/// by a paged view: `(columns, rows)`, or `None` when the area is too
/// small to render. Hosts lay out tiles for this size (MUI-037) and lay
/// them out again when it changes, so that their aspect ratio matches.
/// Half the inner height below 30 rows, two thirds above, at least three.
pub fn tiles_size(area: Rect) -> Option<(u16, u16)> {
    if area.height < 3 || area.width < 3 {
        return None;
    }
    let height = area.height - 2;
    let share = if area.height < 30 {
        height / 2
    } else {
        height * 2 / 3
    };
    Some((area.width - 2, share.max(3).min(height)))
}

/// Render a page of a public document without executing any action.
///
/// Offset counts wrapped display rows. The caller owns scroll keys and can
/// render offsets from zero through `PageInfo::max_offset`. An enabled focused
/// choice stays visible independent of offset: in reading order when its
/// position is on the page, otherwise at the nearest edge of the body. The
/// footer is pinned at the bottom. An invalid focus, insufficient space, a
/// grapheme wider than the viewport, or text the console font cannot draw
/// while the presentation refuses it (`MissingGlyphs::Refuse`) are reported
/// before a frame is drawn. Public text is drawn as MUI-057 has it: controls
/// escaped, each field isolated, each line in visual order. A right-to-left
/// document is mirrored (UT-20): each line is a right-to-left paragraph,
/// drawn against the right edge, and so is the title; tiles keep their
/// physical layout.
///
/// A document that must be seen whole ([`Document::requires_full_view`],
/// MUI-072) is never paged, here or through the other paged functions and
/// [`crate::DocumentController`]: it is drawn as [`render_document_complete`]
/// draws it, whatever the offset, or refused with
/// [`RenderError::ContentDoesNotFit`] before anything is drawn when it does
/// not fit, its footer and hints included (FV-07). The page then reports no
/// offset, so that scroll and page keys change nothing.
pub fn render_document_paged(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    requested_offset: usize,
    labels: &Labels<'_>,
) -> Result<PageInfo, RenderError> {
    let presentation = Presentation::new(*labels);
    render_document_paged_with(
        frame,
        area,
        document,
        focused_choice,
        requested_offset,
        &presentation,
    )
}

/// `render_document_paged` with an explicit presentation.
pub fn render_document_paged_with(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    render(
        frame,
        area,
        document,
        None,
        focused_choice.map(Focus::Choice),
        requested_offset,
        presentation,
        Mode::Paged,
        None,
    )
}

/// `render_document_paged_with` where focus may be on a tree or table row
/// as well as on a choice (MUI-024 to MUI-026): the focused row is marked
/// `>` and kept visible like a focused choice.
///
/// Focus may also be on an enabled text entry (MUI-048): its row is drawn
/// as when unfocused, except that the cell at the caret, or a space after
/// the value when the caret is at its end, is in reverse video, and the
/// terminal's cursor is placed on that cell, since speakup and braille
/// follow the cursor. The page scrolls to keep the caret's line in view.
/// When wrapping leaves the caret cell out of a line, nothing is reversed
/// and the cursor is not placed. Without a focused entry, the cursor is not
/// placed, so the terminal hides it.
pub fn render_document_paged_focus(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focus: Option<Focus<'_>>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    render(
        frame,
        area,
        document,
        None,
        focus,
        requested_offset,
        presentation,
        Mode::Paged,
        None,
    )
}

/// Render a document whose content must all be visible at once, wrapped.
///
/// Use this for screens where hiding any line behind a scroll position would
/// be unsafe, such as a confirmation listing what will be erased. Returns
/// `ContentDoesNotFit` before anything is drawn when scrolling would be needed,
/// for the body as for the footer. Such a screen is better marked
/// ([`Document::with_requires_full_view`], MUI-072), so that every entry
/// point and every renderer draws it whole.
pub fn render_document_complete(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    labels: &Labels<'_>,
) -> Result<PageInfo, RenderError> {
    let presentation = Presentation::new(*labels);
    render_document_complete_with(frame, area, document, focused_choice, &presentation)
}

/// `render_document_complete` with an explicit presentation.
pub fn render_document_complete_with(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    render(
        frame,
        area,
        document,
        None,
        focused_choice.map(Focus::Choice),
        0,
        presentation,
        Mode::Complete { qr: true },
        None,
    )
}

/// Render a document with content shown on screen only (MUI-018 amendment).
///
/// Always complete: the view is refused rather than paged. A QR matrix is
/// drawn in half blocks with a two-module quiet zone, light modules as blocks
/// for a light-on-dark console, centred; when the view does not fit with it,
/// its public fallback is drawn dimmed instead. On-screen text is bold and is
/// never transliterated: text the console font cannot draw exactly is
/// refused. The caller must clear the terminal once this screen is gone; see
/// [`crate::PrivateTerminal`].
///
/// Copies made by ManyUI are zeroized: the row holding on-screen text is built
/// at its exact capacity and zeroized on drop, the console check reads the
/// text without copying it, wrapped lines borrow from that row, and QR rows
/// are built at their exact capacity in `Zeroizing`. Ratatui's buffers and
/// the terminal's cells receive copies that are overwritten, not zeroized.
///
/// From the moment it is called, even when the view is refused, until a
/// public frame is drawn without error through any other entry point,
/// [`crate::TerminalClipboard`] sends nothing (MUI-068 TC-06).
pub fn render_private_view(
    frame: &mut Frame<'_>,
    area: Rect,
    view: &PrivateView,
    focused_choice: Option<&str>,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    let document = view.document();
    match render(
        frame,
        area,
        document,
        Some(view),
        focused_choice.map(Focus::Choice),
        0,
        presentation,
        Mode::Complete { qr: true },
        None,
    ) {
        Err(RenderError::ContentDoesNotFit) => render(
            frame,
            area,
            document,
            Some(view),
            focused_choice.map(Focus::Choice),
            0,
            presentation,
            Mode::Complete { qr: false },
            None,
        ),
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Paged,
    /// Everything visible at once; `qr` draws matrices instead of fallbacks.
    Complete {
        qr: bool,
    },
}

/// A QR matrix as half-block rows ([`manyui_core::qr_half_block`]), centred
/// in `area_width` columns as Ratatui centres (an odd spare column goes to the
/// left, like the Installer TUI); `None` when it is wider. Every buffer has
/// its exact capacity, so nothing is left behind unzeroized.
fn qr_lines(width: usize, modules: &[bool], area_width: usize) -> Option<Zeroizing<Vec<String>>> {
    let (columns, rows) = manyui_core::qr_half_block_size(width);
    if columns > area_width {
        return None;
    }
    let pad = area_width / 2 - columns / 2;
    let mut lines = Zeroizing::new(Vec::with_capacity(rows));
    for row in 0..rows {
        // Each half block is three bytes in UTF-8.
        let mut line = String::with_capacity(pad + 3 * columns);
        line.extend(std::iter::repeat_n(' ', pad));
        line.extend((0..columns).map(|x| manyui_core::qr_half_block(width, modules, x, row)));
        lines.push(line);
    }
    Some(lines)
}

/// Where a frame drew what a row menu is placed by (MUI-068 CM-15, CM-17),
/// and how it arranged the regions (MUI-070): no document text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drawn {
    /// The page of the body, or, with regions drawn apart, of the region
    /// scrolled: the one that holds the focus, else `Main`.
    pub page: PageInfo,
    /// The line of the frame's inner area that holds the focused row or
    /// choice, when one is drawn on a line of its own.
    pub focus_line: Option<usize>,
    /// The lines the footer takes at the bottom of the inner area, with the
    /// focused row's whole text pinned with it, and the region bar.
    pub footer_lines: usize,
    /// The arrangement drawn; `None` on a screen without regions.
    pub arrangement: Option<Arrangement>,
    /// With regions drawn apart, the region whose page `page` is, as an
    /// index of [`regions::ordered`].
    pub scrolled: Option<usize>,
    /// With regions drawn apart, each region's offset as drawn, clamped,
    /// for the regions of [`regions::ordered`]; `None` when unchanged.
    pub offsets: Option<Vec<usize>>,
    /// The document's first choice was drawn whole in view, on lines of
    /// its own: what Enter in a text entry may take (MUI-052).
    pub first_choice_shown: bool,
    /// The text areas drawn (MUI-059): their heights, scroll positions and
    /// the focused one's caret moves.
    pub areas: Vec<AreaDrawn>,
}

/// What a controller keeps of the regions between frames (MUI-070): the
/// arrangement it drew last on the same revision and size, which the next
/// frame keeps while it shows the focus (LR-16), and each region's offset
/// (its scroll position), by index of [`regions::ordered`]. The free entry
/// points keep nothing.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RegionState<'a> {
    pub previous: Option<&'a Arrangement>,
    pub offsets: Option<&'a [usize]>,
    /// The region shown read-only, with no focus (LR-18): drawn as the
    /// focus's region is, its title marked (LR-25).
    pub shown: Option<usize>,
    /// Scroll the document's first choice whole into view, rather than a
    /// focused text entry's caret: Enter there would take that choice, and
    /// shows it first (MUI-052, KG-08a).
    pub reveal_first_choice: bool,
    /// Each text area's scroll position, by widget ID, as the last frame
    /// drew it (MUI-059 TA-62), and the column Up and Down keep (TA-21).
    pub area_scrolls: &'a [(String, usize)],
    pub goal: Option<usize>,
}

/// The ID of the document's first choice, if it has one.
fn first_choice_id(document: &Document) -> Option<String> {
    document
        .entries()
        .into_iter()
        .find_map(|entry| match entry.widget {
            manyui_core::Widget::Choice(choice) => Some(choice.id.clone()),
            _ => None,
        })
}

/// Whether `body`'s first choice is `first`, drawn on its lines whole in
/// the page from `offset`, `height` lines high.
fn shows_first(
    body_first: &Option<(String, usize, usize)>,
    first: Option<&str>,
    offset: usize,
    height: usize,
) -> bool {
    match (body_first, first) {
        (Some((id, start, lines)), Some(first)) => {
            id == first && *start >= offset && start + lines <= offset + height
        }
        _ => false,
    }
}

/// The offset that shows `body_first`'s lines whole from `requested` in a
/// page `height` lines high, or `requested` when they are shown.
fn reveal_offset(
    body_first: &Option<(String, usize, usize)>,
    requested: usize,
    height: usize,
) -> usize {
    match body_first {
        Some((_, start, _)) if *start < requested => *start,
        Some((_, start, lines)) if start + lines > requested + height => {
            (start + lines).saturating_sub(height).min(*start)
        }
        _ => requested,
    }
}

/// [`render_document_paged_focus`] with the hints of the shortcuts `input`
/// receives beside their actions (MUI-068 MK-19), as
/// [`crate::DocumentController`] draws, since it decodes them, and where
/// the focus and the footer were drawn, for its row menu. The public entry
/// points draw no hint: they decode no shortcut.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_document_paged_hints(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focus: Option<Focus<'_>>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
    input: KeyInput,
    state: RegionState<'_>,
) -> Result<Drawn, RenderError> {
    render_layout(
        frame,
        area,
        document,
        None,
        focus,
        requested_offset,
        presentation,
        Mode::Paged,
        Some(input),
        state,
    )
}

/// `hints` is the input whose receivable shortcuts are shown beside their
/// actions, `None` for none.
#[allow(clippy::too_many_arguments)]
fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    view: Option<&PrivateView>,
    focus: Option<Focus<'_>>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
    mode: Mode,
    hints: Option<KeyInput>,
) -> Result<PageInfo, RenderError> {
    let drawn = render_layout(
        frame,
        area,
        document,
        view,
        focus,
        requested_offset,
        presentation,
        mode,
        hints,
        RegionState::default(),
    )?;
    Ok(drawn.page)
}

/// [`render`], and where the focus and the footer were drawn.
///
/// Every paged, complete and private draw comes here, so that the
/// terminal's clipboard knows whether the last frame was private (MUI-068
/// TC-06): a private view marks it before anything is drawn, whether or not
/// it fits, and only a public frame drawn without error clears it.
#[allow(clippy::too_many_arguments)]
fn render_layout(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    view: Option<&PrivateView>,
    focus: Option<Focus<'_>>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
    mode: Mode,
    hints: Option<KeyInput>,
    state: RegionState<'_>,
) -> Result<Drawn, RenderError> {
    if view.is_some() {
        crate::copy::private_frame_drawn();
    }
    let drawn = draw_layout(
        frame,
        area,
        document,
        view,
        focus,
        requested_offset,
        presentation,
        mode,
        hints,
        state,
    );
    if view.is_none() && drawn.is_ok() {
        crate::copy::public_frame_drawn();
    }
    drawn
}

/// [`render_layout`], without the clipboard's mark.
///
/// A screen with regions (MUI-070) is arranged by width in a page
/// ([`regions::arrange`], [`draw_arranged`]); otherwise, and when the
/// arrangement cannot be drawn, its regions are drawn stacked, as groups
/// are (LR-14), the title of the region that holds the focus marked
/// (LR-25). A screen without regions draws as before.
#[allow(clippy::too_many_arguments)]
fn draw_layout(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    view: Option<&PrivateView>,
    focus: Option<Focus<'_>>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
    mode: Mode,
    hints: Option<KeyInput>,
    state: RegionState<'_>,
) -> Result<Drawn, RenderError> {
    // A full-view document is drawn whole or refused from every entry
    // point, exactly as `render_document_complete` draws it (MUI-072,
    // FV-07): no offset, and scroll and page keys change nothing.
    let (mode, requested_offset) = match mode {
        Mode::Paged if document.requires_full_view() => (Mode::Complete { qr: true }, 0),
        _ => (mode, requested_offset),
    };
    let complete = mode != Mode::Paged;
    let draw_qr = mode == Mode::Complete { qr: true };
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let width = usize::from(area.width - 2);
    let height = usize::from(area.height - 2);
    // Public text as MUI-057 has it; a private view's as before (UT-15),
    // refused when it holds a control or a bidirectional formatting
    // character. Escaped already in public text: what remains is a bug.
    let shown = Shown::new(document, view, presentation, true).with_hints(hints);
    let refused =
        |ch: char| ch.is_control() || (!shown.public() && manyui_core::is_bidi_control(ch));
    let title = shown.title(document.title(), presentation.pad_title);
    if title.chars().any(refused) {
        return Err(RenderError::UnsupportedControl);
    }
    shown.check(&title)?;
    let title = shown.drawn(&title, 0..title.len()).into_owned();
    if drawn_width(&title) > width {
        return Err(RenderError::ContentDoesNotFit);
    }
    let ordered = regions::ordered(document);
    let place = match state.shown {
        Some(index) if index < ordered.len() => Place::Region(index),
        _ => regions::focus_place(document, &ordered, focus),
    };
    // In a page, the regions are arranged by width (MUI-070 §4): kept as
    // the last frame had them while it shows the focus (LR-16). A frame
    // that cannot draw the arrangement draws them stacked (LR-14).
    if !ordered.is_empty() && view.is_none() && !complete {
        let arrangement = match state.previous {
            Some(previous) if previous.shows(place) => previous.clone(),
            _ => regions::arrange(document, &ordered, area.width, place),
        };
        if let Arrangement::Arranged(plan) = arrangement {
            let areas = AreaState {
                heights: &[],
                scrolls: state.area_scrolls,
                goal: state.goal,
                whole: false,
            };
            let arranged = draw_arranged(
                frame,
                area,
                document,
                &ordered,
                plan,
                place,
                focus,
                requested_offset,
                state.offsets,
                state.reveal_first_choice,
                presentation,
                &shown,
                &title,
                &areas,
            );
            if let Ok(drawn) = arranged {
                return Ok(drawn);
            }
        }
    }
    let entries = document.display_entries();
    let footer_entries = document.footer_entries();
    let untrusted = document.untrusted_columns();
    let first_id = first_choice_id(document);
    // Tree and table rows formatted once a page shows them (MUI-026).
    let mut deferred = Vec::new();
    let rows = if ordered.is_empty() {
        present::shown_rows_in(
            &entries,
            presentation,
            focus,
            view,
            width,
            untrusted,
            &shown,
            Some(&mut deferred),
        )?
    } else {
        regions::stacked_rows(
            &entries,
            &ordered,
            place,
            presentation,
            focus,
            width,
            untrusted,
            &shown,
            &mut deferred,
        )?
    };
    let footer_rows = present::shown_rows(
        &footer_entries,
        presentation,
        focus,
        view,
        width,
        untrusted,
        &shown,
    )?;
    if rows
        .iter()
        .chain(&footer_rows)
        .any(|row| row.text.chars().any(|ch| ch != '\n' && refused(ch)))
    {
        return Err(RenderError::UnsupportedControl);
    }
    for row in rows.iter().chain(&footer_rows) {
        if !matches!(row.kind, RowKind::OnScreen) {
            shown.check(&row.text)?;
        }
    }
    let focus_index = present::focus_index(&rows, focus)?;
    // A focused text entry must be drawn, in the body or the footer.
    if matches!(focus, Some(Focus::Entry(_)))
        && !rows.iter().chain(&footer_rows).any(|row| {
            matches!(
                row.kind,
                RowKind::Entry { .. } | RowKind::Area { focused: true, .. }
            )
        })
    {
        return Err(RenderError::InvalidFocus);
    }
    // Built before the lines that borrow from them.
    let qr: Vec<Option<Zeroizing<Vec<String>>>> = rows
        .iter()
        .map(|row| match row.kind {
            RowKind::Matrix {
                width: side,
                modules,
            } if draw_qr => qr_lines(side, modules, width),
            _ => None,
        })
        .collect();
    let block = tiles_size(area).map_or(height, |(_, rows)| usize::from(rows));
    // Text areas take their minimum height first, then share the rows the
    // body leaves (MUI-059 TA-61); a frame that must be seen whole shows
    // every row of each value (TA-64).
    let mut area_state = AreaState {
        heights: &[],
        scrolls: state.area_scrolls,
        goal: state.goal,
        whole: complete,
    };
    let lay_out = |area_state: &AreaState<'_>| {
        body_lines(
            &rows,
            &qr,
            &shown,
            presentation,
            focus,
            focus_index,
            width,
            height,
            block,
            first_id.as_deref(),
            area_state,
        )
    };
    let mut built = lay_out(&area_state)?;
    // The line and column of the focused text entry's caret cell in the
    // footer.
    let mut footer_caret = None;
    let mut footer = std::mem::take(&mut built.detail);
    for row in &footer_rows {
        if let RowKind::Entry { caret } = row.kind {
            let (lines, cell) = entry_lines(&shown, &row.text, caret, width)?;
            footer_caret = cell.map(|(line, column)| (footer.len() + line, column));
            footer.extend(lines);
            continue;
        }
        let style = row.style(presentation, false);
        footer.extend(
            drawn_lines(&shown, &row.text, width)?
                .into_iter()
                .map(|line| aligned(&shown, Line::styled(line, style))),
        );
    }
    let room = height.saturating_sub(footer.len() + usize::from(built.focused_line.is_some()));
    let heights;
    if !built.areas.is_empty() && room > built.lines.len() {
        heights = area::share(&built.areas, room - built.lines.len());
        area_state.heights = &heights;
        built = lay_out(&area_state)?;
    }
    let Body {
        lines: body,
        detail: _,
        focused_line,
        focus_position,
        tiles_focus,
        entry_line,
        caret: body_caret,
        deferred: deferred_lines,
        first_choice,
        areas,
    } = built;
    let pinned = footer.len() + usize::from(focused_line.is_some());
    if pinned > height {
        return Err(if complete {
            RenderError::ContentDoesNotFit
        } else {
            RenderError::AreaTooSmall
        });
    }
    let body_height = height - pinned;
    if body_height == 0 && !body.is_empty() {
        return Err(if complete {
            RenderError::ContentDoesNotFit
        } else {
            RenderError::AreaTooSmall
        });
    }
    let max_offset = body.len().saturating_sub(body_height);
    if complete && max_offset > 0 {
        return Err(RenderError::ContentDoesNotFit);
    }
    // A focused row scrolls the page to itself, in reading order; a focused
    // choice stays where it is and is pinned at the nearest edge (MUI-021).
    let requested_offset = match focus {
        Some(Focus::Item { .. }) if focused_line.is_some() => {
            if focus_position < requested_offset {
                focus_position
            } else if focus_position > requested_offset + body_height {
                focus_position - body_height
            } else {
                requested_offset
            }
        }
        // Focused tiles are scrolled whole into view when they fit.
        Some(Focus::Item { .. }) => match tiles_focus {
            Some((start, block))
                if start < requested_offset || start + block > requested_offset + body_height =>
            {
                start
            }
            _ => requested_offset,
        },
        // Enter there would take the first choice: shown whole first.
        Some(Focus::Entry(_))
            if state.reveal_first_choice
                && matches!((&first_choice, first_id.as_deref()), (Some((id, _, _)), Some(first)) if id == first) =>
        {
            reveal_offset(&first_choice, requested_offset, body_height)
        }
        // A focused text entry scrolls the page to its caret's line.
        Some(Focus::Entry(_)) => match entry_line {
            Some(line) if line < requested_offset => line,
            Some(line) if line >= requested_offset + body_height => line + 1 - body_height,
            _ => requested_offset,
        },
        _ => requested_offset,
    };
    let offset = requested_offset.min(max_offset);
    let first_choice_shown = shows_first(&first_choice, first_id.as_deref(), offset, body_height);
    // The caret cell in the frame's inner area: its row and column. The
    // footer ends the frame; no choice line is inserted with an entry's
    // focus, so body lines keep their place.
    let cursor = match (body_caret, footer_caret) {
        (Some((line, column)), _) if (offset..offset + body_height).contains(&line) => {
            Some((line - offset, column))
        }
        (_, Some((line, column))) => Some((height - footer.len() + line, column)),
        _ => None,
    };
    let visible_content_rows = body.len().saturating_sub(offset).min(body_height);
    let mut lines: Vec<Line<'_>> = body
        .iter()
        .skip(offset)
        .take(body_height)
        .cloned()
        .collect();
    fill(
        &mut lines,
        offset,
        &deferred_lines,
        &deferred,
        &shown,
        width,
    )?;
    let mut focus_line = None;
    if let Some(focus) = focused_line {
        // In reading order when its position is on this page, otherwise
        // pinned at the nearest edge so that it stays visible.
        let at = if focus_position < offset {
            0
        } else if focus_position <= offset + lines.len() {
            focus_position - offset
        } else {
            lines.len().max(body_height)
        };
        if at > lines.len() {
            lines.resize(at, Line::default());
        }
        lines.insert(at, focus);
        focus_line = Some(at);
    }
    let footer_lines = footer.len();
    if !footer.is_empty() {
        lines.resize(body_height + pinned - footer.len(), Line::default());
    }
    lines.extend(footer);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(presentation.border_set())
        .border_style(presentation.theme.border);
    frame.render_widget(
        Paragraph::new(lines).block(titled(&shown, block, title)),
        area,
    );
    let cursor = cursor
        .and_then(|(row, column)| Some((u16::try_from(column).ok()?, u16::try_from(row).ok()?)));
    if let Some((x, y)) = cursor {
        frame.set_cursor_position((area.x + 1 + x, area.y + 1 + y));
    }
    let page = PageInfo {
        offset,
        max_offset,
        content_rows: body.len(),
        visible_content_rows,
    };
    Ok(Drawn {
        page,
        focus_line,
        footer_lines,
        arrangement: (!ordered.is_empty()).then_some(Arrangement::Stacked),
        scrolled: None,
        offsets: None,
        first_choice_shown,
        areas,
    })
}

/// Draw `plan`, the regions of `document` side by side or one at a time
/// (MUI-070 §4), in `area` with the frame and `title` of every page: the
/// root group's heading and `Toolbar` on top in full width, the regions of
/// the row beside each other one column apart, mirrored in a right-to-left
/// document (LR-09), then the focused row's whole text, the region bar
/// naming each collapsed region and the key that reaches it (LR-12), and
/// the footer, pinned.
///
/// Each region of the row is paged on its own, from its offset in
/// `offsets`, or, without them, the region that holds the focus from
/// `requested_offset` and the others from the top: the focus is kept in
/// view as a page keeps it. `Toolbar` is drawn whole; it is collapsed into
/// the region bar when it would take more than a third of the height,
/// unless it holds the focus or what LR-13 keeps (LR-11).
///
/// Nothing is drawn on an error, such as a focused choice wider than its
/// region or a bar wider than the frame, so that the caller draws the
/// regions stacked instead (LR-14): a frame never hides what does not fit.
#[allow(clippy::too_many_arguments)]
fn draw_arranged(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    ordered: &[Region<'_>],
    mut plan: Plan,
    place: Place,
    focus: Option<Focus<'_>>,
    requested_offset: usize,
    offsets: Option<&[usize]>,
    reveal_first_choice: bool,
    presentation: &Presentation<'_>,
    shown: &Shown<'_>,
    title: &str,
    area_state: &AreaState<'_>,
) -> Result<Drawn, RenderError> {
    let first_id = first_choice_id(document);
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width - 2,
        height: area.height - 2,
    };
    let width = usize::from(inner.width);
    let height = usize::from(inner.height);
    let block = tiles_size(area).map_or(height, |(_, rows)| usize::from(rows));
    let entries = document.display_entries();
    let footer_entries = document.footer_entries();
    let untrusted = document.untrusted_columns();
    let focus_in = |index: usize| focus.filter(|_| place == Place::Region(index));
    // The rows of each part, built before the lines that borrow from them.
    // Before the first region: the root group's heading, when it has one.
    let first = entries
        .iter()
        .position(|entry| ordered.iter().any(|region| region.id == entry.widget.id()))
        .unwrap_or(entries.len());
    let top_rows = present::shown_rows(
        &entries[..first],
        presentation,
        None,
        None,
        width,
        untrusted,
        shown,
    )?;
    // `Toolbar`, drawn whole: its title, then what it holds.
    let mut toolbar_rows = Vec::new();
    if let Some(index) = plan.toolbar {
        let focused = place == Place::Region(index);
        toolbar_rows.push(regions::title_row(shown, &ordered[index], 0, focused));
        toolbar_rows.extend(regions::region_rows(
            &entries,
            &ordered[index],
            focused,
            presentation,
            focus,
            width,
            untrusted,
            shown,
            None,
        )?);
    }
    // The regions of the row: each one's title, pinned above what it holds.
    let titles: Vec<Row<'_>> = plan
        .row
        .iter()
        .map(|&(index, _)| {
            let focused = place == Place::Region(index);
            regions::title_row(shown, &ordered[index], 0, focused)
        })
        .collect();
    let mut pane_rows = Vec::with_capacity(plan.row.len());
    // Tree and table rows formatted once a pane shows them (MUI-026).
    let mut deferred = Vec::new();
    for &(index, cells) in &plan.row {
        pane_rows.push(regions::region_rows(
            &entries,
            &ordered[index],
            place == Place::Region(index),
            presentation,
            focus,
            usize::from(cells),
            untrusted,
            shown,
            Some(&mut deferred),
        )?);
    }
    let footer_rows = present::shown_rows(
        &footer_entries,
        presentation,
        focus.filter(|_| place == Place::Footer),
        None,
        width,
        untrusted,
        shown,
    )?;
    // Public text only: escaped already, so what remains is a bug, and
    // every row is checked for the console font as a page checks it.
    let all = || {
        top_rows
            .iter()
            .chain(&toolbar_rows)
            .chain(&titles)
            .chain(pane_rows.iter().flatten())
            .chain(&footer_rows)
    };
    if all().any(|row| row.text.chars().any(|ch| ch != '\n' && ch.is_control())) {
        return Err(RenderError::UnsupportedControl);
    }
    for row in all() {
        shown.check(&row.text)?;
    }
    // A focused text entry must be drawn, in a region drawn or the footer.
    if matches!(focus, Some(Focus::Entry(_)))
        && !all().any(|row| {
            matches!(
                row.kind,
                RowKind::Entry { .. } | RowKind::Area { focused: true, .. }
            )
        })
    {
        return Err(RenderError::InvalidFocus);
    }
    // No QR code on a screen with regions: a private view has none (LR-35).
    let longest = all().count();
    let no_qr: Vec<Option<Zeroizing<Vec<String>>>> = (0..longest).map(|_| None).collect();
    let top = body_lines(
        &top_rows,
        &no_qr,
        shown,
        presentation,
        None,
        None,
        width,
        height,
        block,
        first_id.as_deref(),
        area_state,
    )?;
    let toolbar_focus = plan.toolbar.and_then(focus_in);
    let toolbar_index = present::focus_index(&toolbar_rows, toolbar_focus)?;
    let mut toolbar = body_lines(
        &toolbar_rows,
        &no_qr,
        shown,
        presentation,
        toolbar_focus,
        toolbar_index,
        width,
        height,
        block,
        first_id.as_deref(),
        area_state,
    )?;
    // `Toolbar` collapses only when it would take more than a third of the
    // height, and never while it holds the focus or what LR-13 keeps.
    let toolbar_height = toolbar.lines.len() + usize::from(toolbar.focused_line.is_some());
    if let Some(index) = plan.toolbar {
        let kept = place == Place::Region(index) || regions::pinned(document, ordered[index].group);
        if 3 * toolbar_height > height && !kept {
            plan.toolbar = None;
            plan.collapsed.push(index);
            plan.collapsed.sort_unstable();
            toolbar = Body::default();
        }
    }
    let toolbar_height = toolbar.lines.len() + usize::from(toolbar.focused_line.is_some());
    let mut heads = Vec::with_capacity(plan.row.len());
    for (title, &(_, cells)) in titles.iter().zip(&plan.row) {
        let style = title.style(presentation, false);
        let lines: Vec<Line<'_>> = drawn_lines(shown, &title.text, usize::from(cells))?
            .into_iter()
            .map(|line| aligned(shown, Line::styled(line, style)))
            .collect();
        heads.push(lines);
    }
    let mut bodies = Vec::with_capacity(plan.row.len());
    for (rows, &(index, cells)) in pane_rows.iter().zip(&plan.row) {
        let pane_focus = focus_in(index);
        let focus_index = present::focus_index(rows, pane_focus)?;
        bodies.push(body_lines(
            rows,
            &no_qr,
            shown,
            presentation,
            pane_focus,
            focus_index,
            usize::from(cells),
            height,
            block,
            first_id.as_deref(),
            area_state,
        )?);
    }
    // The focused row's whole text, pinned with the footer, wherever it is.
    let mut detail = std::mem::take(&mut toolbar.detail);
    for body in &mut bodies {
        detail.append(&mut body.detail);
    }
    let bar = if plan.collapsed.is_empty() {
        None
    } else {
        let text = regions::bar_text(shown, &presentation.labels, ordered, &plan.collapsed);
        if text.chars().any(char::is_control) {
            return Err(RenderError::UnsupportedControl);
        }
        shown.check(&text)?;
        let line = shown.drawn(&text, 0..text.len()).into_owned();
        // One line, never cut: a collapsed region stays named (LR-12).
        if drawn_width(&line) > width {
            return Err(RenderError::ContentDoesNotFit);
        }
        Some(aligned(shown, Line::raw(line)))
    };
    let mut footer = Vec::new();
    let mut footer_caret = None;
    for row in &footer_rows {
        if let RowKind::Entry { caret } = row.kind {
            let (lines, cell) = entry_lines(shown, &row.text, caret, width)?;
            footer_caret = cell.map(|(line, column)| (footer.len() + line, column));
            footer.extend(lines);
            continue;
        }
        let style = row.style(presentation, false);
        footer.extend(
            drawn_lines(shown, &row.text, width)?
                .into_iter()
                .map(|line| aligned(shown, Line::styled(line, style))),
        );
    }
    let top_height = top.lines.len();
    let above = top_height + toolbar_height;
    let below = detail.len() + usize::from(bar.is_some()) + footer.len();
    let row_height = height
        .checked_sub(above + below)
        .filter(|&rows| rows > 0)
        .ok_or(RenderError::AreaTooSmall)?;
    // The text areas of each region share the rows it leaves, below its
    // title (MUI-059 TA-61).
    for (position, (rows, &(index, cells))) in pane_rows.iter().zip(&plan.row).enumerate() {
        let body = &bodies[position];
        let room = row_height
            .saturating_sub(heads[position].len() + usize::from(body.focused_line.is_some()));
        if body.areas.is_empty() || room <= body.lines.len() {
            continue;
        }
        let heights = area::share(&body.areas, room - body.lines.len());
        let grown = AreaState {
            heights: &heights,
            ..*area_state
        };
        let pane_focus = focus_in(index);
        let focus_index = present::focus_index(rows, pane_focus)?;
        let mut grown = body_lines(
            rows,
            &no_qr,
            shown,
            presentation,
            pane_focus,
            focus_index,
            usize::from(cells),
            height,
            block,
            first_id.as_deref(),
            &grown,
        )?;
        // Pinned with the footer already.
        grown.detail.clear();
        bodies[position] = grown;
    }
    let mut areas: Vec<AreaDrawn> = std::mem::take(&mut toolbar.areas);
    for body in &mut bodies {
        areas.append(&mut body.areas);
    }
    // The heading is drawn whole.
    let mut first_choice_shown = shows_first(&top.first_choice, first_id.as_deref(), 0, top_height);
    let toolbar = window(
        toolbar,
        toolbar_height,
        0,
        toolbar_focus,
        (false, first_id.as_deref()),
        |_, _, _| Ok(()),
    )?;
    first_choice_shown |= toolbar.first_choice_shown;
    // The region scrolled: the one that holds the focus, else `Main`.
    let scroll = plan
        .row
        .iter()
        .position(|&(index, _)| place == Place::Region(index))
        .or_else(|| {
            plan.row
                .iter()
                .position(|&(index, _)| ordered[index].role == RegionRole::Main)
        })
        .unwrap_or(0);
    let mut drawn_offsets = offsets.map_or_else(|| vec![0; ordered.len()], <[usize]>::to_vec);
    let mut panes = Vec::with_capacity(bodies.len());
    for (position, (body, &(index, cells))) in bodies.into_iter().zip(&plan.row).enumerate() {
        let requested = match offsets {
            Some(offsets) => offsets.get(index).copied().unwrap_or(0),
            None if position == scroll => requested_offset,
            None => 0,
        };
        // Below its title.
        let room = row_height
            .checked_sub(heads[position].len())
            .ok_or(RenderError::AreaTooSmall)?;
        let pane = window(
            body,
            room,
            requested,
            focus_in(index),
            (reveal_first_choice, first_id.as_deref()),
            |lines, offset, deferred_lines| {
                fill(
                    lines,
                    offset,
                    deferred_lines,
                    &deferred,
                    shown,
                    usize::from(cells),
                )
            },
        )?;
        if let Some(offset) = drawn_offsets.get_mut(index) {
            *offset = pane.page.offset;
        }
        first_choice_shown |= pane.first_choice_shown;
        panes.push(pane);
    }
    // Everything fits: draw. The frame and title first, as a page has them.
    let frame_block = Block::default()
        .borders(Borders::ALL)
        .border_set(presentation.border_set())
        .border_style(presentation.theme.border);
    frame.render_widget(
        Paragraph::new(Vec::<Line<'_>>::new()).block(titled(shown, frame_block, title.to_owned())),
        area,
    );
    let mut cursor = None;
    let mut focus_line = None;
    let row_y = inner.y + above as u16;
    let mut lines = top.lines;
    lines.extend(toolbar.lines);
    frame.render_widget(
        Paragraph::new(lines),
        Rect {
            height: above as u16,
            ..inner
        },
    );
    if let Some((line, column)) = toolbar.cursor {
        cursor = Some((
            inner.x + column as u16,
            inner.y + (top_height + line) as u16,
        ));
    }
    if let Some(line) = toolbar.focus_line {
        focus_line = Some(top_height + line);
    }
    // From the start side, mirrored in a right-to-left document (LR-09).
    let mut order: Vec<usize> = (0..panes.len()).collect();
    if shown.rtl() {
        order.reverse();
    }
    let separator = vec![Line::raw(presentation.border_set().vertical_left); row_height];
    let mut x = inner.x;
    for (drawn, &position) in order.iter().enumerate() {
        if drawn > 0 {
            frame.render_widget(
                Paragraph::new(separator.clone()).style(presentation.theme.border),
                Rect {
                    x,
                    y: row_y,
                    width: 1,
                    height: row_height as u16,
                },
            );
            x += 1;
        }
        let cells = plan.row[position].1;
        let pane = &mut panes[position];
        let head = heads[position].len();
        if let Some((line, column)) = pane.cursor {
            cursor = Some((x + column as u16, row_y + (head + line) as u16));
        }
        if let Some(line) = pane.focus_line {
            focus_line = Some(above + head + line);
        }
        let mut lines = std::mem::take(&mut heads[position]);
        lines.append(&mut pane.lines);
        frame.render_widget(
            Paragraph::new(lines),
            Rect {
                x,
                y: row_y,
                width: cells,
                height: row_height as u16,
            },
        );
        x += cells;
    }
    let bottom_y = row_y + row_height as u16;
    if let Some((line, column)) = footer_caret {
        let before = detail.len() + usize::from(bar.is_some());
        cursor = Some((inner.x + column as u16, bottom_y + (before + line) as u16));
    }
    let mut lines = detail;
    lines.extend(bar);
    lines.extend(footer);
    frame.render_widget(
        Paragraph::new(lines),
        Rect {
            y: bottom_y,
            height: below as u16,
            ..inner
        },
    );
    if let Some(position) = cursor {
        frame.set_cursor_position(position);
    }
    let scrolled = plan.row.get(scroll).map(|&(index, _)| index);
    Ok(Drawn {
        page: panes[scroll].page,
        focus_line,
        footer_lines: below,
        arrangement: Some(Arrangement::Arranged(plan)),
        scrolled,
        offsets: Some(drawn_offsets),
        first_choice_shown,
        areas,
    })
}

/// One part of a frame with regions drawn apart: its lines, and the line of
/// its focused row or choice and its caret cell, if it holds them.
struct Pane<'t> {
    lines: Vec<Line<'t>>,
    focus_line: Option<usize>,
    cursor: Option<(usize, usize)>,
    page: PageInfo,
    /// The document's first choice is drawn whole in this pane.
    first_choice_shown: bool,
}

/// `body` paged in `height` lines from `requested_offset`, as
/// [`draw_layout`] pages a body (MUI-070 LR-20): a focused row and a
/// caret scrolled into view, focused tiles scrolled whole into view when
/// they fit, a focused choice in reading order or pinned at the nearest
/// edge. `fill` formats the deferred rows the page shows ([`fill`]),
/// given its lines, its offset and the body's deferred rows.
fn window<'t>(
    body: Body<'t>,
    height: usize,
    requested_offset: usize,
    focus: Option<Focus<'_>>,
    (reveal_first_choice, first_id): (bool, Option<&str>),
    fill: impl FnOnce(&mut [Line<'t>], usize, &[(usize, usize, usize)]) -> Result<(), RenderError>,
) -> Result<Pane<'t>, RenderError> {
    let Body {
        lines: body,
        focused_line,
        focus_position,
        tiles_focus,
        entry_line,
        caret,
        deferred,
        first_choice,
        ..
    } = body;
    // Revealed only where it is: the document's first choice.
    let reveal = reveal_first_choice
        && matches!((&first_choice, first_id), (Some((id, _, _)), Some(first)) if id == first);
    let body_height = height
        .checked_sub(usize::from(focused_line.is_some()))
        .ok_or(RenderError::AreaTooSmall)?;
    if body_height == 0 && !body.is_empty() {
        return Err(RenderError::AreaTooSmall);
    }
    let max_offset = body.len().saturating_sub(body_height);
    let requested_offset = match focus {
        Some(Focus::Item { .. }) if focused_line.is_some() => {
            if focus_position < requested_offset {
                focus_position
            } else if focus_position > requested_offset + body_height {
                focus_position - body_height
            } else {
                requested_offset
            }
        }
        Some(Focus::Item { .. }) => match tiles_focus {
            Some((start, block))
                if start < requested_offset || start + block > requested_offset + body_height =>
            {
                start
            }
            _ => requested_offset,
        },
        // Enter in an entry would take the first choice: shown whole first.
        _ if reveal => reveal_offset(&first_choice, requested_offset, body_height),
        Some(Focus::Entry(_)) => match entry_line {
            Some(line) if line < requested_offset => line,
            Some(line) if line >= requested_offset + body_height => line + 1 - body_height,
            _ => requested_offset,
        },
        _ => requested_offset,
    };
    let offset = requested_offset.min(max_offset);
    let first_choice_shown = shows_first(&first_choice, first_id, offset, body_height);
    let cursor = caret
        .filter(|(line, _)| (offset..offset + body_height).contains(line))
        .map(|(line, column)| (line - offset, column));
    let content_rows = body.len();
    let visible_content_rows = content_rows.saturating_sub(offset).min(body_height);
    let mut lines: Vec<Line<'t>> = body.into_iter().skip(offset).take(body_height).collect();
    fill(&mut lines, offset, &deferred)?;
    let mut focus_line = None;
    if let Some(focus) = focused_line {
        let at = if focus_position < offset {
            0
        } else if focus_position <= offset + lines.len() {
            focus_position - offset
        } else {
            lines.len().max(body_height)
        };
        if at > lines.len() {
            lines.resize(at, Line::default());
        }
        lines.insert(at, focus);
        focus_line = Some(at);
    }
    Ok(Pane {
        lines,
        focus_line,
        cursor,
        page: PageInfo {
            offset,
            max_offset,
            content_rows,
            visible_content_rows,
        },
        first_choice_shown,
    })
}

/// A body's lines before it is paged ([`body_lines`]).
#[derive(Default)]
struct Body<'t> {
    lines: Vec<Line<'t>>,
    /// The focused row's full text when it was cut: pinned with the footer.
    detail: Vec<Line<'t>>,
    /// The focused row or choice, on a line of its own, and the wrapped
    /// lines before it: its natural position.
    focused_line: Option<Line<'t>>,
    focus_position: usize,
    /// The focused tiles block: where it starts in the body and its height.
    tiles_focus: Option<(usize, usize)>,
    /// The focused text entry: the body line of its caret, or of its first
    /// line, and the line and column of its caret cell.
    entry_line: Option<usize>,
    caret: Option<(usize, usize)>,
    /// The deferred rows (MUI-026), each one blank line until a page shows
    /// it: its line, then its collection and row in the [`Deferred`] list,
    /// in line order.
    deferred: Vec<(usize, usize, usize)>,
    /// The document's first choice, when these rows hold it unfocused: its
    /// ID, its first body line and its lines.
    first_choice: Option<(String, usize, usize)>,
    /// The text areas these rows hold, as drawn (MUI-059).
    areas: Vec<AreaDrawn>,
}

/// Format the deferred rows that `lines`, the body's lines from `offset`,
/// show, in place of their blank lines (MUI-026): each exactly as the row
/// would have been formatted with the others, and checked as every row of
/// a page is. `deferred` is a [`Body`]'s, in line order; `store` the list
/// its rows were deferred into.
fn fill(
    lines: &mut [Line<'_>],
    offset: usize,
    deferred: &[(usize, usize, usize)],
    store: &[Deferred],
    shown: &Shown<'_>,
    width: usize,
) -> Result<(), RenderError> {
    let first = deferred.partition_point(|&(line, _, _)| line < offset);
    for &(line, at, row) in &deferred[first..] {
        let Some(slot) = lines.get_mut(line - offset) else {
            break;
        };
        let Some(text) = store.get(at).and_then(|rows| rows.text(row, shown)) else {
            continue;
        };
        if text.chars().any(|ch| ch != '\n' && ch.is_control()) {
            return Err(RenderError::UnsupportedControl);
        }
        shown.check(&text)?;
        // One line, by construction (`present::shown_rows_in`): any other
        // count would move every line after it, so the frame is refused
        // rather than drawn otherwise than the whole would be.
        let wrapped = drawn_lines(shown, &text, width)?;
        let [drawn] = <[_; 1]>::try_from(wrapped).map_err(|_| RenderError::ContentDoesNotFit)?;
        *slot = aligned(shown, Line::styled(drawn.into_owned(), Style::default()));
    }
    Ok(())
}

/// The lines of a body's rows before it is paged, and where its focus is
/// (see [`Body`]): built once for the whole body, and once for each region
/// drawn apart (MUI-070). `tile_block` is the height of a tiles block.
#[allow(clippy::too_many_arguments)]
fn body_lines<'t>(
    rows: &'t [Row<'_>],
    qr: &'t [Option<Zeroizing<Vec<String>>>],
    shown: &Shown<'_>,
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    focus_index: Option<usize>,
    width: usize,
    height: usize,
    tile_block: usize,
    first_id: Option<&str>,
    area_state: &AreaState<'_>,
) -> Result<Body<'t>, RenderError> {
    let mut body = Vec::new();
    let mut areas = Vec::new();
    // The focused row's full text when it was cut: pinned with the footer.
    let mut detail = Vec::new();
    let mut focused_line = None;
    // Wrapped rows before the focused choice: its natural position.
    let mut focus_position = 0;
    // The focused tiles block: where it starts in the body and its height.
    let mut tiles_focus = None;
    // The focused text entry: the body line of its caret, or of its first
    // line, and the line and column of its caret cell in the body.
    let mut entry_line = None;
    let mut body_caret = None;
    let mut deferred = Vec::new();
    let mut first_choice = None;
    for (index, row) in rows.iter().enumerate() {
        // One blank line, until a page shows it.
        if let RowKind::Deferred { at, row } = row.kind {
            deferred.push((body.len(), at, row));
            body.push(Line::default());
            continue;
        }
        if let RowKind::Tiles {
            widget,
            tiles,
            selected,
        } = row.kind
        {
            let block = tile_block;
            let focused = matches!(focus, Some(Focus::Item { widget: w, .. }) if w == widget);
            if focused {
                tiles_focus = Some((body.len(), block));
            }
            // Labels as drawn: each a field, in visual order.
            let literal = shown.literal(widget);
            let field = |text: &str| shown.console(&shown.field(text, literal));
            let label = |text: &str| {
                let text = field(text);
                shown.drawn(&text, 0..text.len()).into_owned()
            };
            let mut labelled = Vec::with_capacity(tiles.len());
            for tile in tiles {
                let tile = manyui_core::Tile {
                    label: tile.label.as_deref().map(label),
                    detail: tile.detail.as_deref().map(label),
                    ..tile.clone()
                };
                for text in [&tile.label, &tile.detail].into_iter().flatten() {
                    shown.check(text)?;
                }
                labelled.push(tile);
            }
            let drawn = crate::tiles::tile_lines(&labelled, selected, width, block, presentation);
            body.extend(drawn.lines);
            // The focused selection's label when it is not drawn whole in
            // the tile: pinned with the footer, as a cut focused row is.
            let chosen = selected.and_then(|id| tiles.iter().find(|tile| tile.id == id));
            if let (true, false, Some(tile)) = (focused, drawn.selected_label_drawn, chosen) {
                let text = [&tile.label, &tile.detail]
                    .into_iter()
                    .flatten()
                    .map(|text| field(text))
                    .collect::<Vec<_>>()
                    .join("  ");
                if !text.is_empty() {
                    let style = row.style(presentation, false);
                    let cap = 3.min(height / 3).max(1);
                    let wrapped = drawn_lines(shown, &text, width)?;
                    if wrapped.len() > cap {
                        for line in tail_from(shown, "", &text, width, cap) {
                            let line = shown.drawn(&line, 0..line.len()).into_owned();
                            detail.push(aligned(shown, Line::styled(line, style)));
                        }
                    } else {
                        for line in wrapped {
                            detail.push(aligned(shown, Line::styled(line.into_owned(), style)));
                        }
                    }
                }
            }
            continue;
        }
        if let RowKind::Entry { caret } = row.kind {
            let (lines, cell) = entry_lines(shown, &row.text, caret, width)?;
            entry_line = Some(body.len() + cell.map_or(0, |(line, _)| line));
            body_caret = cell.map(|(line, column)| (body.len() + line, column));
            body.extend(lines);
            continue;
        }
        // A text area (MUI-059): its rows in its height, scrolled to its
        // caret; the page scrolls to the caret's row as to an entry's.
        if let RowKind::Area {
            widget,
            value,
            caret,
            max_lines,
            literal,
            focused,
            depth,
        } = row.kind
        {
            let indent = "  ".repeat(depth + 1);
            let parts = AreaParts {
                widget,
                value,
                caret,
                max_lines,
                literal,
                focused,
                indent: &indent,
            };
            let drawn = area::area_lines(shown, parts, width, area_state)?;
            if let Some(line) = drawn.caret_line {
                entry_line = Some(body.len() + line);
            }
            if let Some((line, column)) = drawn.caret {
                body_caret = Some((body.len() + line, column));
            }
            body.extend(drawn.lines);
            areas.push(drawn.drawn);
            continue;
        }
        let wrapped = drawn_lines(shown, &row.text, width)?;
        if matches!(row.kind, RowKind::Detail) {
            let style = row.style(presentation, false);
            // At most three lines, or a third of the height: beyond, the
            // row number and the end of the text. Rows may still differ
            // only in the middle: a destructive activation is confirmed by
            // the host with the item's whole identity (MUI-031).
            let cap = 3.min(height / 3).max(1);
            if wrapped.len() > cap {
                for line in tail_lines(shown, &row.text, width, cap) {
                    let line = shown.drawn(&line, 0..line.len()).into_owned();
                    detail.push(aligned(shown, Line::styled(line, style)));
                }
            } else {
                detail.extend(
                    wrapped
                        .into_iter()
                        .map(|line| aligned(shown, Line::styled(line, style))),
                );
            }
            continue;
        }
        let focused = Some(index) == focus_index;
        if let Some(id) = row.choice.filter(|&id| first_id == Some(id) && !focused) {
            first_choice.get_or_insert_with(|| (id.to_owned(), body.len(), wrapped.len()));
        }
        if focused {
            if wrapped.len() != 1 {
                return Err(RenderError::FocusedChoiceTooWide);
            }
            focus_position = body.len();
            focused_line = wrapped
                .into_iter()
                .next()
                .map(|line| aligned(shown, Line::styled(line, row.style(presentation, true))));
        } else if let Some(lines) = &qr[index] {
            body.extend(lines.iter().map(|line| Line::from(line.as_str())));
        } else if matches!(row.kind, RowKind::Matrix { .. }) {
            let dim = Style::default().add_modifier(Modifier::DIM);
            body.extend(wrapped.into_iter().map(|line| Line::styled(line, dim)));
        } else {
            let style = row.style(presentation, false);
            body.extend(
                wrapped
                    .into_iter()
                    .map(|line| aligned(shown, Line::styled(line, style))),
            );
        }
    }
    Ok(Body {
        lines: body,
        detail,
        focused_line,
        focus_position,
        tiles_focus,
        entry_line,
        caret: body_caret,
        deferred,
        first_choice,
        areas,
    })
}

/// `line`, a line of a row's text, against the edge where the document's
/// lines start: the right edge in a right-to-left document (UT-20), the
/// left one otherwise, where it is left as it is. Tiles and QR codes are
/// never aligned so: they keep their physical layout, as instruments do.
pub(crate) fn aligned<'a>(shown: &Shown<'_>, line: Line<'a>) -> Line<'a> {
    if shown.rtl() {
        line.alignment(Alignment::Right)
    } else {
        line
    }
}

/// `block` with `title`, a document's title as drawn, in its top border: on
/// the right in a right-to-left document (UT-20). There, the title is one
/// span per grapheme cluster, so that Ratatui places it by the cells it is
/// drawn in: as a string, `unicode-width` counts a lam-alef pair as one
/// column, and a title measured one column short loses its last cell.
pub(crate) fn titled<'a>(shown: &Shown<'_>, block: Block<'a>, title: String) -> Block<'a> {
    if !shown.rtl() {
        return block.title(title);
    }
    let spans: Vec<Span<'a>> = title
        .graphemes(true)
        .map(|cluster| Span::raw(cluster.to_owned()))
        .collect();
    block
        .title(Line::from(spans))
        .title_alignment(Alignment::Right)
}

/// `text`, a row's text, wrapped as [`wrap`] wraps it, each line as drawn
/// ([`Shown::drawn`]): in visual order for public text, in the isolates
/// and embeddings left open before it on its line of `text`.
pub(crate) fn drawn_lines<'t>(
    shown: &Shown<'_>,
    text: &'t str,
    width: usize,
) -> Result<Vec<Cow<'t, str>>, RenderError> {
    Ok(wrap(text, width)?
        .into_iter()
        .map(|line| {
            let start = line.as_ptr() as usize - text.as_ptr() as usize;
            shown.drawn(text, start..start + line.len())
        })
        .collect())
}

/// `text` in at most `cap` lines of `width` columns: its start up to the
/// row number (`12) `), then `~` and as much of its end as fits, cut
/// between grapheme clusters, and in public text between escapes and
/// placeholders. Lines are in logical order, each closing the isolates it
/// leaves open, to be drawn one by one.
fn tail_lines(shown: &Shown<'_>, text: &str, width: usize, cap: usize) -> Vec<String> {
    let lead = text.find(") ").map_or("", |end| &text[..end + 2]);
    tail_from(shown, lead, &text[lead.len()..], width, cap)
}

/// `lead`, then `~` and as much of the end of `rest` as fits in `cap`
/// lines of `width` columns.
fn tail_from(shown: &Shown<'_>, lead: &str, rest: &str, width: usize, cap: usize) -> Vec<String> {
    fn pieces(public: bool, text: &str) -> Vec<&str> {
        if public {
            bidi::units(text)
        } else {
            text.graphemes(true).collect()
        }
    }
    let room = (width * cap).saturating_sub(drawn_width(lead) + 1);
    let all = pieces(shown.public(), rest);
    let mut kept = 0;
    let mut used = 0;
    for piece in all.iter().rev() {
        let size = drawn_width(piece);
        if used + size > room {
            break;
        }
        used += size;
        kept += 1;
    }
    let first = all.len() - kept;
    // What the tail is inside: opened again after the `~`.
    let skipped: usize = all[..first].iter().map(|piece| piece.len()).sum();
    let open = bidi::reopen(&rest[..skipped]);
    let mut lines = vec![String::new()];
    let mut column = 0;
    let head = [pieces(shown.public(), lead), vec!["~", open.as_str()]];
    for piece in head
        .iter()
        .flatten()
        .copied()
        .chain(all[first..].iter().copied())
    {
        let size = drawn_width(piece);
        if column + size > width {
            lines.push(String::new());
            column = 0;
        }
        column += size;
        lines.last_mut().expect("one line").push_str(piece);
    }
    lines.truncate(cap);
    present::balance(lines)
}

/// The lines of a focused text entry's row (MUI-048), wrapped as any row,
/// with the cell at the caret in reverse video: the grapheme cluster that
/// starts at byte `caret` of `text`, or a space after the text when the
/// caret is at its end and the last line has room for it. Also the line
/// and column of that cell, as drawn; `None` when wrapping dropped it, so
/// that the cursor is never placed on another cell. In a right-to-left
/// document, lines are drawn against the right edge, and the space after
/// the text at the line's logical end, on its left (UT-20).
pub(crate) fn entry_lines<'t>(
    shown: &Shown<'_>,
    text: &'t str,
    caret: usize,
    width: usize,
) -> Result<EntryLines<'t>, RenderError> {
    let wrapped = wrap(text, width)?;
    let last = wrapped.len().saturating_sub(1);
    let mut cell = None;
    let mut lines = Vec::with_capacity(wrapped.len());
    for (index, line) in wrapped.into_iter().enumerate() {
        // Each line borrows from `text`: its byte range there.
        let start = line.as_ptr() as usize - text.as_ptr() as usize;
        let end = start + line.len();
        let after =
            caret == text.len() && end == caret && index == last && drawn_width(line) < width;
        let holds = (start..end).contains(&caret) || after;
        if cell.is_some() || !holds {
            lines.push(aligned(shown, Line::raw(shown.drawn(text, start..end))));
            continue;
        }
        let (drawn, at) = shown.drawn_at(text, start..end, caret);
        let range = match at {
            Some(at) => {
                let size = drawn[at..].graphemes(true).next().map_or(0, str::len);
                at..at + size
            }
            None if after => drawn.len()..drawn.len(),
            // The caret's cluster is not drawn (a formatting character).
            None => {
                lines.push(aligned(shown, Line::raw(drawn)));
                continue;
            }
        };
        let column = if shown.rtl() {
            // Against the right edge, the space after the text included.
            let lead = width.saturating_sub(drawn_width(&drawn) + usize::from(range.is_empty()));
            if range.is_empty() {
                lead
            } else {
                lead + drawn_width(&drawn[..range.start])
            }
        } else {
            drawn_width(&drawn[..range.start])
        };
        cell = Some((index, column));
        lines.push(aligned(shown, caret_line(drawn, range, shown.rtl())));
    }
    Ok((lines, cell))
}

/// `line` with the cell `range` in reverse video, or a space after it when
/// `range` is empty: on its left when `rtl`, where a right-to-left line
/// ends.
fn caret_line(line: Cow<'_, str>, range: std::ops::Range<usize>, rtl: bool) -> Line<'_> {
    let reversed = Style::default().add_modifier(Modifier::REVERSED);
    let (before, at, after) = match line {
        Cow::Borrowed(line) => (
            Cow::Borrowed(&line[..range.start]),
            Cow::Borrowed(&line[range.clone()]),
            Cow::Borrowed(&line[range.end..]),
        ),
        Cow::Owned(line) => (
            Cow::Owned(line[..range.start].to_owned()),
            Cow::Owned(line[range.clone()].to_owned()),
            Cow::Owned(line[range.end..].to_owned()),
        ),
    };
    if at.is_empty() && rtl {
        return Line::from(vec![
            Span::styled(" ", reversed),
            Span::raw(before),
            Span::raw(after),
        ]);
    }
    let at = if at.is_empty() {
        Cow::Borrowed(" ")
    } else {
        at
    };
    Line::from(vec![
        Span::raw(before),
        Span::styled(at, reversed),
        Span::raw(after),
    ])
}

/// The wrapped lines of a focused entry's row, and the line and column of
/// its caret cell when it is certain.
pub(crate) type EntryLines<'a> = (Vec<Line<'a>>, Option<(usize, usize)>);

/// Wrap at word boundaries, breaking a word only when it is wider than the
/// line, and never inside a grapheme cluster. Whitespace at a break is
/// dropped; every other character is kept in order. Each line borrows from
/// `text`, so wrapping copies nothing. Widths are as drawn
/// ([`drawn_width`]).
fn wrap(text: &str, width: usize) -> Result<Vec<&str>, RenderError> {
    // Byte offset of a part borrowed from `text`.
    let at = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    let mut result = Vec::new();
    for logical in text.split('\n') {
        // The current line is `text[start..end]`; empty when they are equal.
        let (mut start, mut end) = (at(logical), at(logical));
        let mut cells = 0;
        let append = |part: &str, start: &mut usize, end: &mut usize| {
            if start == end {
                *start = at(part);
            }
            *end = at(part) + part.len();
        };
        for token in tokens(logical) {
            let size = drawn_width(token);
            let blank = token.chars().all(char::is_whitespace);
            if cells + size <= width {
                append(token, &mut start, &mut end);
                cells += size;
            } else if blank {
                result.push(&text[start..end]);
                start = at(token) + token.len();
                end = start;
                cells = 0;
            } else if size <= width {
                result.push(text[start..end].trim_end());
                start = at(token);
                end = start + token.len();
                cells = size;
            } else {
                for grapheme in token.graphemes(true) {
                    let size = grapheme.width();
                    if size > width {
                        return Err(RenderError::GraphemeTooWide);
                    }
                    if cells + size > width {
                        result.push(&text[start..end]);
                        start = at(grapheme);
                        end = start;
                        cells = 0;
                    }
                    append(grapheme, &mut start, &mut end);
                    cells += size;
                }
            }
        }
        result.push(&text[start..end]);
    }
    Ok(result)
}

/// Alternating runs of whitespace and non-whitespace graphemes.
fn tokens(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut blank = None;
    for (index, grapheme) in text.grapheme_indices(true) {
        let is_blank = grapheme.chars().all(char::is_whitespace);
        if blank.is_some_and(|b| b != is_blank) {
            result.push(&text[start..index]);
            start = index;
        }
        blank = Some(is_blank);
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn document() -> Document {
        Document::new(
            "instance".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: "Details".into(),
                children: vec![
                    Widget::Text {
                        id: "digest".into(),
                        text: "0123456789abcdef0123456789abcdef".into(),
                    },
                    Widget::Text {
                        id: "serial".into(),
                        text: "Serial: DISK-SERIAL-EXAMPLE".into(),
                    },
                    Widget::Choice(Choice {
                        id: "back".into(),
                        label: "Back".into(),
                        enabled: true,
                    }),
                    Widget::Choice(Choice {
                        id: "go".into(),
                        label: "Continue".into(),
                        enabled: true,
                    }),
                    Widget::Choice(Choice {
                        id: "disabled".into(),
                        label: "Unavailable".into(),
                        enabled: false,
                    }),
                ],
            },
        )
        .unwrap()
    }

    #[test]
    fn wraps_graphemes_without_losing_text() {
        let original = "A👩‍💻é界Z";
        let wrapped = wrap(original, 3).unwrap();
        assert_eq!(wrapped.concat(), original);
        assert!(wrapped.iter().all(|line| line.width() <= 3));
        assert_eq!(wrap("界", 1), Err(RenderError::GraphemeTooWide));
        assert_eq!(wrap("a\n\nb", 4).unwrap(), ["a", "", "b"]);
        assert_eq!(
            wrap("could not be applied. Check what", 20).unwrap(),
            ["could not be", "applied. Check what"]
        );
        assert_eq!(wrap("abcdefgh ij", 4).unwrap(), ["abcd", "efgh", "ij"]);
        // Every line borrows from the text: wrapping copies nothing.
        let text = "  EXAMPLE RECOVERY-KEY-EXAMPLE\nnext  line";
        let range = text.as_bytes().as_ptr_range();
        for line in wrap(text, 7).unwrap() {
            assert!(
                range.contains(&line.as_ptr()) || line.is_empty(),
                "{line:?}"
            );
        }
        let text = "Keyboard layout fr: the console uses another layout. Check it.";
        let wrapped = wrap(text, 17).unwrap();
        assert!(wrapped.iter().all(|line| line.width() <= 17), "{wrapped:?}");
        assert_eq!(
            wrapped.concat().replace(' ', ""),
            text.replace(' ', ""),
            "only spaces at breaks are dropped"
        );
    }

    #[test]
    fn long_content_is_reachable_while_focus_stays_visible() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        let mut previous = 0;
        let mut first = true;
        let mut all_rows = Vec::new();
        let mut offset = 0;
        loop {
            let mut info = None;
            terminal
                .draw(|frame| {
                    info = Some(
                        render_document_paged(
                            frame,
                            frame.area(),
                            &doc,
                            Some("back"),
                            offset,
                            &Labels::english(),
                        )
                        .unwrap(),
                    );
                })
                .unwrap();
            let page = info.unwrap();
            let buffer = terminal.backend().buffer();
            let inner: Vec<String> = (1..5)
                .map(|y| (1..23).map(|x| buffer[(x, y)].symbol()).collect())
                .collect();
            assert_eq!(
                inner
                    .iter()
                    .filter(|row| row.contains("Back (back)"))
                    .count(),
                1,
                "focus visible exactly once: {inner:?}"
            );
            assert_eq!(page.visible_content_rows, 3);
            all_rows.extend(inner);
            if !first {
                assert!(page.offset > previous);
            }
            first = false;
            previous = page.offset;
            if page.offset == page.max_offset {
                break;
            }
            offset = page.offset + 1;
        }
        assert!(all_rows.iter().any(|row| row.contains("0123456789abcdef")));
        assert!(all_rows.iter().any(|row| row.contains("DISK-SERIAL")));
        assert!(all_rows.iter().any(|row| row.contains("Continue (go)")));
        let compact = all_rows.join("").replace(' ', "");
        assert!(compact.contains("0123456789abcdef0123456789abcdef"));
        assert!(compact.contains("DISK-SERIAL-EXAMPLE"));
    }

    #[test]
    fn eighty_by_twenty_four_keeps_focus_and_reaches_last_line() {
        let mut children = Vec::new();
        for index in 0..35 {
            children.push(Widget::Text {
                id: format!("line-{index}"),
                text: format!("Information {index}"),
            });
        }
        children.push(Widget::Text {
            id: "last".into(),
            text: "Last item SERIAL-EXAMPLE-0123456789".into(),
        });
        children.push(Widget::Choice(Choice {
            id: "back".into(),
            label: "Back".into(),
            enabled: true,
        }));
        let doc = Document::new(
            "screen".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: "Details".into(),
                children,
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut info = None;
        terminal
            .draw(|frame| {
                info = Some(
                    render_document_paged(
                        frame,
                        frame.area(),
                        &doc,
                        Some("back"),
                        0,
                        &Labels::english(),
                    )
                    .unwrap(),
                );
            })
            .unwrap();
        let max_offset = info.unwrap().max_offset;
        assert!(max_offset > 0);
        terminal
            .draw(|frame| {
                render_document_paged(
                    frame,
                    frame.area(),
                    &doc,
                    Some("back"),
                    max_offset,
                    &Labels::english(),
                )
                .unwrap();
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (1..23)
            .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        assert!(rows
            .iter()
            .any(|row| row.contains("Last item SERIAL-EXAMPLE-0123456789")));
        assert!(rows.last().unwrap().contains("Back (back)"));
    }

    #[test]
    fn reports_invalid_focus_and_small_area_and_escapes_controls() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document_paged(
                        frame,
                        frame.area(),
                        &doc,
                        Some("disabled"),
                        0,
                        &Labels::english()
                    ),
                    Err(RenderError::InvalidFocus)
                );
                assert_eq!(
                    render_document_paged(
                        frame,
                        Rect::new(0, 0, 24, 3),
                        &doc,
                        Some("back"),
                        0,
                        &Labels::english()
                    ),
                    Err(RenderError::AreaTooSmall)
                );
            })
            .unwrap();
        let unsafe_doc = Document::new(
            "unsafe".into(),
            "Title".into(),
            Widget::Text {
                id: "t".into(),
                text: "bad\u{1b}text".into(),
            },
        )
        .unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document_paged(
                        frame,
                        frame.area(),
                        &unsafe_doc,
                        None,
                        0,
                        &Labels::english()
                    )
                    .map(|page| page.content_rows),
                    Ok(1)
                )
            })
            .unwrap();
        // Shown escaped, never sent raw (MUI-057).
        let row: String = (1..23)
            .map(|x| terminal.backend().buffer()[(x, 1)].symbol())
            .collect();
        assert_eq!(row.trim_end(), "bad<ESC>text");
    }

    #[test]
    fn complete_rendering_refuses_hidden_content_before_drawing() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document_complete(
                        frame,
                        frame.area(),
                        &doc,
                        Some("back"),
                        &Labels::english()
                    ),
                    Err(RenderError::ContentDoesNotFit)
                );
            })
            .unwrap();
        let blank: String = (0..24)
            .map(|x| terminal.backend().buffer()[(x, 0)].symbol())
            .collect();
        assert_eq!(blank.trim(), "", "nothing drawn on refusal");
        let mut terminal = Terminal::new(TestBackend::new(24, 12)).unwrap();
        terminal
            .draw(|frame| {
                let page = render_document_complete(
                    frame,
                    frame.area(),
                    &doc,
                    Some("back"),
                    &Labels::english(),
                )
                .unwrap();
                assert_eq!(page.max_offset, 0);
            })
            .unwrap();
    }

    #[test]
    fn scroll_is_clamped_and_no_focus_can_page() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        terminal
            .draw(|frame| {
                let page = render_document_paged(
                    frame,
                    frame.area(),
                    &doc,
                    None,
                    usize::MAX,
                    &Labels::english(),
                )
                .unwrap();
                assert_eq!(page.offset, page.max_offset);
                assert!(page.content_rows > page.visible_content_rows);
            })
            .unwrap();
    }

    #[test]
    fn a_focused_row_is_reversed_and_stays_visible_while_scrolling() {
        let rows = (0..20)
            .map(|n| manyui_core::TableRow {
                id: format!("r{n}"),
                cells: vec![format!("row {n}")],
            })
            .collect();
        let doc = Document::new(
            "s".into(),
            "Files".into(),
            Widget::Table {
                id: "t".into(),
                columns: vec![manyui_core::Column {
                    header: "Name".into(),
                    align: manyui_core::Align::Start,
                }],
                sort: None,
                rows,
                window: None,
                focused: None,
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), crate::Theme::plain());
        let focus = Some(Focus::Item {
            widget: "t",
            item: "r15",
        });
        let mut terminal = Terminal::new(TestBackend::new(30, 8)).unwrap();
        for offset in [0, 5, 100] {
            terminal
                .draw(|frame| {
                    render_document_paged_focus(
                        frame,
                        frame.area(),
                        &doc,
                        focus,
                        offset,
                        &presentation,
                    )
                    .unwrap();
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let line = (0..8)
                .find(|&y| {
                    (0..30)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .contains("> 16) row 15")
                })
                .expect("the focused row is drawn at every offset");
            assert!(buffer[(1, line)]
                .modifier
                .contains(ratatui::style::Modifier::REVERSED));
        }
        // A focus on an item the document does not hold is an error.
        let missing = Some(Focus::Item {
            widget: "t",
            item: "r99",
        });
        terminal
            .draw(|frame| {
                assert!(matches!(
                    render_document_paged_focus(
                        frame,
                        frame.area(),
                        &doc,
                        missing,
                        0,
                        &presentation
                    ),
                    Err(RenderError::InvalidFocus)
                ));
            })
            .unwrap();
    }

    #[test]
    fn a_cut_focused_row_is_shown_whole_on_the_same_screen() {
        let names: Vec<String> = (0..30)
            .map(|n| format!("very-long-backup-name-{n:02}.tar.gz~"))
            .collect();
        let rows = names
            .iter()
            .map(|name| manyui_core::TableRow {
                id: name.clone(),
                cells: vec![name.clone(), "1 KiB".into()],
            })
            .collect();
        let doc = Document::new(
            "s".into(),
            "Files".into(),
            Widget::Table {
                id: "t".into(),
                columns: vec![
                    manyui_core::Column {
                        header: "Name".into(),
                        align: manyui_core::Align::Start,
                    },
                    manyui_core::Column {
                        header: "Size".into(),
                        align: manyui_core::Align::End,
                    },
                ],
                sort: None,
                rows,
                window: None,
                focused: None,
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), crate::Theme::plain());
        let mut terminal = Terminal::new(TestBackend::new(30, 10)).unwrap();
        for (offset, focused) in [(0, 25), (20, 3)] {
            let focus = Some(Focus::Item {
                widget: "t",
                item: &names[focused],
            });
            terminal
                .draw(|frame| {
                    render_document_paged_focus(
                        frame,
                        frame.area(),
                        &doc,
                        focus,
                        offset,
                        &presentation,
                    )
                    .unwrap();
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let screen: String = (0..10)
                .map(|y| (1..29).map(|x| buffer[(x, y)].symbol()).collect::<String>())
                .collect();
            // Rows cut alike, but the focused one's whole name is on screen.
            assert!(
                screen.contains(&format!("{:02}.tar.gz~", focused)),
                "{screen}"
            );
        }
    }

    #[test]
    fn a_focused_row_scrolls_the_page_to_itself() {
        let rows = (0..104)
            .map(|n| manyui_core::TableRow {
                id: format!("r{n}"),
                cells: vec![format!("row {n}")],
            })
            .collect();
        let doc = Document::new(
            "s".into(),
            "T".into(),
            Widget::Table {
                id: "t".into(),
                columns: vec![manyui_core::Column {
                    header: "Name".into(),
                    align: manyui_core::Align::Start,
                }],
                sort: None,
                rows,
                window: None,
                focused: None,
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), crate::Theme::plain());
        let mut terminal = Terminal::new(TestBackend::new(60, 14)).unwrap();
        let mut offset = 0;
        for focused in (0..40).chain([103, 50, 0]) {
            let item = format!("r{focused}");
            let focus = Some(Focus::Item {
                widget: "t",
                item: &item,
            });
            terminal
                .draw(|frame| {
                    offset = render_document_paged_focus(
                        frame,
                        frame.area(),
                        &doc,
                        focus,
                        offset,
                        &presentation,
                    )
                    .unwrap()
                    .offset;
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let numbers: Vec<usize> = (1..13)
                .filter_map(|y| {
                    let line: String = (1..59).map(|x| buffer[(x, y)].symbol()).collect();
                    let line = line.trim_start().trim_start_matches("> ");
                    line.split(')').next()?.trim().parse().ok()
                })
                .collect();
            // Consecutive rows, the focused one among them: none vanish.
            assert!(numbers.windows(2).all(|w| w[1] == w[0] + 1), "{numbers:?}");
            assert!(numbers.contains(&(focused + 1)), "{focused}: {numbers:?}");
        }
    }

    #[test]
    fn a_long_whole_row_keeps_its_end_in_a_few_lines() {
        let shown = Shown::private(&Presentation::new(Labels::english()), true);
        let text = format!("12) {}.tar.gz  1 KiB", "x".repeat(300));
        let lines = tail_lines(&shown, &text, 20, 3);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("12) ~"));
        assert!(lines[2].ends_with(".tar.gz  1 KiB"));
        assert!(lines.iter().all(|line| line.width() <= 20));
    }

    #[test]
    fn a_selected_tile_is_named_on_the_same_screen() {
        let tile = |id: &str, (x, w): (u16, u16)| manyui_core::Tile {
            id: id.into(),
            x,
            y: 0,
            w,
            h: 10_000,
            tone: manyui_core::Tone::Category(0),
            depth: 0,
            frame: false,
            label: Some(format!("{id}.bin")),
            detail: Some("4 KiB".into()),
        };
        let doc = Document::new(
            "s".into(),
            "Space".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "m".into(),
                        equivalent: "t".into(),
                        tiles: vec![tile("large", (0, 9_990)), tile("tiny", (9_990, 10))],
                        selected: None,
                        shading: manyui_core::Shading::Flat,
                        fallback: String::new(),
                    },
                    Widget::Table {
                        id: "t".into(),
                        columns: vec![manyui_core::Column {
                            header: "Name".into(),
                            align: manyui_core::Align::Start,
                        }],
                        sort: None,
                        rows: ["large", "tiny"]
                            .map(|id| manyui_core::TableRow {
                                id: id.into(),
                                cells: vec![format!("{id}.bin")],
                            })
                            .into(),
                        window: None,
                        focused: None,
                    },
                ],
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), crate::Theme::plain());
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
        let mut screen = |item: &str| {
            terminal
                .draw(|frame| {
                    render_document_paged_focus(
                        frame,
                        frame.area(),
                        &doc,
                        Some(Focus::Item { widget: "m", item }),
                        0,
                        &presentation,
                    )
                    .unwrap();
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            (0..12)
                .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect::<String>())
                .collect::<Vec<_>>()
        };
        // Too small for its label: named with the footer.
        let tiny = screen("tiny");
        assert!(
            tiny.iter().any(|line| line.contains("tiny.bin  4 KiB")),
            "{tiny:#?}"
        );
        // Its label drawn in it: no extra line.
        let large = screen("large");
        // In the tile and in the table, not pinned again.
        assert_eq!(
            large
                .iter()
                .filter(|line| line.contains("large.bin"))
                .count(),
            2,
            "{large:#?}"
        );
        assert!(!large.iter().any(|line| line.contains("large.bin  4 KiB")));
    }

    #[test]
    fn tiles_size_follows_the_terminal() {
        assert_eq!(tiles_size(Rect::new(0, 0, 80, 24)), Some((78, 11)));
        assert_eq!(tiles_size(Rect::new(0, 0, 120, 40)), Some((118, 25)));
        assert_eq!(tiles_size(Rect::new(0, 0, 10, 5)), Some((8, 3)));
        assert_eq!(tiles_size(Rect::new(0, 0, 2, 24)), None);
    }
}

/// Public text in both directions (MUI-057), on an 80 × 24 terminal.
#[cfg(test)]
mod bidi_tests {
    use super::*;
    use crate::{MissingGlyphs, Theme};
    use manyui_core::{Align, Choice, Column, Direction, FieldValue, TableRow, TreeRow, Widget};
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    const HEBREW: &str = "\u{5E9}\u{5DC}\u{5D5}\u{5DD}";
    const ARABIC: &str = "\u{645}\u{631}\u{62D}\u{628}\u{627}";

    fn reversed(text: &str) -> String {
        text.chars().rev().collect()
    }

    fn column(header: &str, align: Align) -> Column {
        Column {
            header: header.into(),
            align,
        }
    }

    /// A tree of files named in both directions, one with an override and
    /// one with a control.
    fn files() -> Document {
        let row = |id: &str, name: &str, size: &str| TreeRow {
            id: id.into(),
            depth: 0,
            expandable: false,
            expanded: false,
            cells: vec![name.into(), size.into()],
        };
        Document::new(
            "files".into(),
            "Files".into(),
            Widget::Tree {
                id: "t".into(),
                columns: vec![column("Name", Align::Start), column("Size", Align::End)],
                rows: vec![
                    row("a", HEBREW, "4 KiB"),
                    row("b", ARABIC, "1 KiB"),
                    row("c", &format!("report-{HEBREW}-2.pdf"), "2 KiB"),
                    row("d", "a\u{202E}bc", "3 KiB"),
                    row("e", "bell\u{7}", "5 KiB"),
                ],
                window: None,
                ancestors: Vec::new(),
                focused: None,
            },
        )
        .unwrap()
    }

    fn text(text: &str) -> Document {
        Document::new(
            "text".into(),
            "T".into(),
            Widget::Text {
                id: "t".into(),
                text: text.into(),
            },
        )
        .unwrap()
    }

    /// The inner rows of an 80 × 24 frame, without trailing blanks.
    fn drawn(
        document: &Document,
        presentation: &Presentation<'_>,
    ) -> Result<Vec<String>, RenderError> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut result = Ok(());
        terminal
            .draw(|frame| {
                result = render_document_paged_focus(
                    frame,
                    frame.area(),
                    document,
                    None,
                    0,
                    presentation,
                )
                .map(|_| ());
            })
            .unwrap();
        result?;
        let buffer = terminal.backend().buffer();
        Ok((1..23)
            .map(|y| {
                let line: String = (1..79).map(|x| buffer[(x, y)].symbol()).collect();
                line.trim_end().to_owned()
            })
            .collect())
    }

    #[test]
    fn a_tree_in_both_directions_is_drawn_in_visual_order() {
        let presentation = Presentation::new(Labels::english());
        let expected = [
            format!("   Name{}Size", " ".repeat(20)),
            format!("1)     {}{}4 KiB", reversed(HEBREW), " ".repeat(15)),
            format!("2)     {}{}1 KiB", reversed(ARABIC), " ".repeat(14)),
            // The Hebrew run and the number after it are reversed.
            format!("3)     report-2-{}.pdf  2 KiB", reversed(HEBREW)),
            // The override ends with its cell, before the next column.
            format!("4)     acb{}3 KiB", " ".repeat(16)),
            // A control is shown, never sent.
            format!("5)     bell<U+0007>{}5 KiB", " ".repeat(7)),
        ];
        let ltr = drawn(&files(), &presentation).unwrap();
        assert_eq!(ltr[..6], expected);
        assert!(ltr[6..].iter().all(String::is_empty), "{ltr:#?}");
        // On a right-to-left screen, each field still takes the direction
        // of its first strong character, and the layout is mirrored
        // (UT-20): the row number on the right, the tree's indentation
        // growing leftwards, the names, aligned at the start, on the right
        // and the sizes, aligned at the end, on the left; each row against
        // the right edge, 31 columns wide.
        let pad = " ".repeat(78 - 31);
        let expected = [
            format!("{pad}Size{}Name", " ".repeat(20)),
            format!("{pad}4 KiB{}{}     (1", " ".repeat(15), reversed(HEBREW)),
            format!("{pad}1 KiB{}{}     (2", " ".repeat(14), reversed(ARABIC)),
            format!("{pad}2 KiB  report-2-{}.pdf     (3", reversed(HEBREW)),
            format!("{pad}3 KiB{}acb     (4", " ".repeat(16)),
            format!("{pad}5 KiB{}bell<U+0007>     (5", " ".repeat(7)),
        ];
        let rtl = drawn(&files().with_dir(Direction::Rtl), &presentation).unwrap();
        assert_eq!(rtl[..6], expected);
        assert!(rtl[6..].iter().all(String::is_empty), "{rtl:#?}");
    }

    #[test]
    fn a_field_without_a_strong_character_takes_the_screen_direction() {
        let presentation = Presentation::new(Labels::english());
        let ltr = drawn(&text("12 - 34"), &presentation).unwrap();
        assert_eq!(ltr[0], "12 - 34");
        let rtl = drawn(&text("12 - 34").with_dir(Direction::Rtl), &presentation).unwrap();
        assert_eq!(rtl[0], format!("{:>78}", "34 - 12"));
    }

    #[test]
    fn a_literal_column_shows_its_formatting_characters() {
        let document = files().with_literal_column("t", 0).unwrap();
        let rows = drawn(&document, &Presentation::new(Labels::english())).unwrap();
        assert_eq!(
            rows[1],
            format!("1)     {}{}4 KiB", reversed(HEBREW), " ".repeat(15))
        );
        assert_eq!(rows[4], format!("4)     a<U+202E>bc{}3 KiB", " ".repeat(8)));
        assert_eq!(
            rows[5],
            format!("5)     bell<U+0007>{}5 KiB", " ".repeat(7))
        );
    }

    #[test]
    fn a_cut_right_to_left_name_has_its_marker_at_its_logical_end() {
        let name = format!("{HEBREW} {HEBREW} {HEBREW}");
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Table {
                id: "t".into(),
                columns: vec![column("Name", Align::Start), column("Size", Align::End)],
                sort: None,
                rows: vec![TableRow {
                    id: "a".into(),
                    cells: vec![name, "1 KiB".into()],
                }],
                window: None,
                focused: None,
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(22, 6)).unwrap();
        terminal
            .draw(|frame| {
                render_document_paged(frame, frame.area(), &document, None, 0, &Labels::english())
                    .unwrap();
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (1..21).map(|x| buffer[(x, 2)].symbol()).collect();
        // Cut between grapheme clusters, the marker on the left.
        let kept = reversed(HEBREW);
        assert_eq!(row, format!("1) ~{kept} {kept}  1 KiB"));
    }

    #[test]
    fn the_console_shows_a_placeholder_for_each_right_to_left_run() {
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let rows = drawn(&files(), &presentation).unwrap();
        let expected = [
            format!("     Name{}Size", " ".repeat(27)),
            format!("  1)     [Hebrew, 4]{}4 KiB", " ".repeat(15)),
            format!("  2)     [Arabic, 5]{}1 KiB", " ".repeat(15)),
            "  3)     report-[Hebrew, 4]-2.pdf  2 KiB".to_owned(),
            format!("  4)     acb{}3 KiB", " ".repeat(23)),
            format!("  5)     bell<U+0007>{}5 KiB", " ".repeat(14)),
        ];
        assert_eq!(rows[..6], expected);
    }

    #[test]
    fn the_console_can_refuse_what_its_font_cannot_draw() {
        let replace = Presentation::console(Labels::english(), Theme::plain());
        let refuse = Presentation {
            missing_glyphs: MissingGlyphs::Refuse,
            ..replace
        };
        assert_eq!(drawn(&files(), &refuse), Err(RenderError::MissingGlyph));
        assert_eq!(
            drawn(&text("\u{1F600} smile"), &refuse),
            Err(RenderError::MissingGlyph)
        );
        // What the font draws is drawn as when replacing.
        let plain = text("caf\u{E9} \u{2013} \u{2018}1\u{2019}");
        assert_eq!(drawn(&plain, &refuse), drawn(&plain, &replace));
        assert_eq!(drawn(&plain, &refuse).unwrap()[0], "caf\u{E9} - '1'");
    }

    /// Whether every `<` and `>` of `row` belongs to a whole escape
    /// `<U+XXXX>`.
    fn whole_escapes_only(row: &str) -> bool {
        let mut rest = row;
        while let Some(start) = rest.find('<') {
            if rest[..start].contains('>') {
                return false;
            }
            let tail = &rest[start + 1..];
            let Some(end) = tail.find('>') else {
                return false;
            };
            let name = &tail[..end];
            let hex = name.strip_prefix("U+").unwrap_or_default();
            if hex.len() < 4 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return false;
            }
            rest = &tail[end + 1..];
        }
        !rest.contains('>')
    }

    #[test]
    fn the_console_can_escape_what_its_font_cannot_draw() {
        let replace = Presentation::console(Labels::english(), Theme::plain());
        let escape = Presentation {
            missing_glyphs: MissingGlyphs::Escape,
            ..replace
        };
        // Two names that differ only in CJK characters stay apart.
        let photos = drawn(&text("\u{7167}\u{7247}"), &escape).unwrap();
        let documents = drawn(&text("\u{6587}\u{6863}"), &escape).unwrap();
        assert_eq!(photos[0], "<U+7167><U+7247>");
        assert_eq!(documents[0], "<U+6587><U+6863>");
        // Right-to-left names: escapes in logical order, no placeholder.
        let hebrew = "<U+05E9><U+05DC><U+05D5><U+05DD>";
        let arabic = "<U+0645><U+0631><U+062D><U+0628><U+0627>";
        let rows = drawn(&files(), &escape).unwrap();
        assert!(
            rows[1].starts_with(&format!("  1)     {hebrew} ")),
            "{rows:#?}"
        );
        assert!(
            rows[2].starts_with(&format!("  2)     {arabic} ")),
            "{rows:#?}"
        );
        assert!(
            rows[3].starts_with(&format!("  3)     report-{hebrew}-2.pdf ")),
            "{rows:#?}"
        );
        assert!(rows[5].starts_with("  5)     bell<U+0007> "), "{rows:#?}");
        assert!(rows.iter().all(|row| !row.contains('[')), "{rows:#?}");
        // On a right-to-left screen too.
        let rtl = drawn(&text(ARABIC).with_dir(Direction::Rtl), &escape).unwrap();
        assert_eq!(rtl[0], format!("{arabic:>78}"));
        // A base and its mark are escaped one by one.
        assert_eq!(drawn(&text("e\u{301}"), &escape).unwrap()[0], "e<U+0301>");
        // What the font draws, or transliterates, is drawn as when
        // replacing.
        let plain = text("caf\u{E9} \u{2013} \u{2018}1\u{2019}");
        assert_eq!(drawn(&plain, &escape), drawn(&plain, &replace));
    }

    #[test]
    fn a_cut_never_falls_inside_an_escape() {
        let escape = Presentation {
            missing_glyphs: MissingGlyphs::Escape,
            ..Presentation::console(Labels::english(), Theme::plain())
        };
        let name = "\u{7167}\u{7247}\u{6587}\u{6863}\u{7167}\u{7247}";
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Table {
                id: "t".into(),
                columns: vec![column("Name", Align::Start), column("Size", Align::End)],
                sort: None,
                rows: vec![TableRow {
                    id: "a".into(),
                    cells: vec![name.into(), "1 KiB".into()],
                }],
                window: None,
                focused: None,
            },
        )
        .unwrap();
        for columns in 24..40 {
            let mut terminal = Terminal::new(TestBackend::new(columns, 6)).unwrap();
            terminal
                .draw(|frame| {
                    render_document_paged_focus(frame, frame.area(), &document, None, 0, &escape)
                        .unwrap();
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let row: String = (1..columns - 1).map(|x| buffer[(x, 2)].symbol()).collect();
            assert!(row.contains("<U+7167>"), "{columns}: {row}");
            assert!(row.contains('~'), "{columns}: {row}");
            assert!(whole_escapes_only(&row), "{columns}: {row}");
        }
    }

    #[test]
    fn a_terminal_that_reorders_gets_logical_order() {
        let presentation = Presentation {
            terminal_bidi: true,
            ..Presentation::new(Labels::english())
        };
        let rows = drawn(&files(), &presentation).unwrap();
        assert_eq!(rows[1], format!("1)     {HEBREW}{}4 KiB", " ".repeat(15)));
        assert_eq!(rows[3], format!("3)     report-{HEBREW}-2.pdf  2 KiB"));
        // The override is never sent, and its field ends before the next.
        assert_eq!(rows[4], format!("4)     abc{}3 KiB", " ".repeat(16)));
    }

    /// The playground's right-to-left example (MUI-067): a settings screen
    /// in Arabic.
    const TITLE: &str = "\u{627}\u{644}\u{625}\u{639}\u{62F}\u{627}\u{62F}\u{627}\u{62A}";
    const INTRO: &str = "\u{627}\u{62E}\u{62A}\u{631} \u{644}\u{63A}\u{629} \
                         \u{627}\u{644}\u{648}\u{627}\u{62C}\u{647}\u{629}.";
    const LANGUAGE: &str = "\u{627}\u{644}\u{639}\u{631}\u{628}\u{64A}\u{629}";
    const VERSION: &str = "\u{627}\u{644}\u{625}\u{635}\u{62F}\u{627}\u{631}";
    const DEVICE: &str = "\u{627}\u{633}\u{645} \u{627}\u{644}\u{62C}\u{647}\u{627}\u{632}";

    fn settings() -> Document {
        let choice = |id: &str, label: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: label.into(),
                enabled: true,
            })
        };
        let field = |id: &str, label: &str, value: &str| Widget::Field {
            id: id.into(),
            label: label.into(),
            value: FieldValue::Known(value.into()),
        };
        Document::new(
            "language".into(),
            TITLE.into(),
            Widget::Group {
                id: "main".into(),
                label: String::new(),
                children: vec![
                    Widget::Text {
                        id: "intro".into(),
                        text: INTRO.into(),
                    },
                    choice("arabic", LANGUAGE),
                    choice("english", "English"),
                    field("version", VERSION, "1.2.0"),
                    field("device", DEVICE, "node-a"),
                ],
            },
        )
        .unwrap()
        .with_dir(Direction::Rtl)
        .with_ok()
        .with_back()
    }

    /// `document` drawn in a 76 × 24 frame, the choice `arabic` focused.
    fn grid(document: &Document, presentation: &Presentation<'_>) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(76, 24)).unwrap();
        terminal
            .draw(|frame| {
                let focus = Some(Focus::Choice("arabic"));
                render_document_paged_focus(frame, frame.area(), document, focus, 0, presentation)
                    .unwrap();
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    /// Every row of `buffer`, its borders included.
    fn grid_rows(buffer: &Buffer) -> Vec<String> {
        let area = buffer.area;
        (0..area.height)
            .map(|y| (0..area.width).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    /// A 76 × 24 frame titled `title`, its inner rows `rows` against the
    /// right edge.
    fn mirrored_frame(title: &str, rows: &[String]) -> Vec<String> {
        let inner = |text: &str| format!("\u{2502}{text:>74}\u{2502}");
        let rule = "\u{2500}".repeat(74 - title.chars().count());
        let mut expected = vec![format!("\u{250C}{rule}{title}\u{2510}")];
        for row in rows {
            expected.push(inner(row));
        }
        expected.resize(23, inner(""));
        expected.push(format!("\u{2514}{}\u{2518}", "\u{2500}".repeat(74)));
        expected
    }

    #[test]
    fn the_right_to_left_example_is_mirrored() {
        // Each row against the right edge (UT-20): a label right of its
        // value, a choice's ID left of its label, the title on the right.
        let presentation = Presentation::new(Labels::english());
        let buffer = grid(&settings(), &presentation);
        let rows = [
            reversed(INTRO),
            format!("(arabic) {}", reversed(LANGUAGE)),
            "(english) English".to_owned(),
            format!("1.2.0 :{}", reversed(VERSION)),
            format!("node-a :{}", reversed(DEVICE)),
        ];
        assert_eq!(grid_rows(&buffer), mirrored_frame(&reversed(TITLE), &rows));
        // The focused choice is reversed over its text only.
        let reversed_at = |x: u16| buffer[(x, 2)].modifier.contains(Modifier::REVERSED);
        assert!((75 - 16..75).all(reversed_at));
        assert!(!reversed_at(75 - 17));
    }

    #[test]
    fn the_right_to_left_example_on_the_console_keeps_its_placeholders_whole() {
        // Placeholders are left to right and stay whole; the focus marker
        // is on the right, mirrored to point at its label.
        let console = Presentation::console(Labels::english(), Theme::plain());
        let rows = [
            ".[Arabic, 16]",
            "[Arabic, 7] <",
            "English  ",
            "1.2.0 :[Arabic, 7]",
            "node-a :[Arabic, 10]",
        ]
        .map(str::to_owned);
        assert_eq!(
            grid_rows(&grid(&settings(), &console)),
            mirrored_frame(" [Arabic, 9] ", &rows)
        );
        // Escaped instead, in logical order: the escapes read left to
        // right, the label still on the right of its value.
        let escape = Presentation {
            missing_glyphs: MissingGlyphs::Escape,
            ..console
        };
        let rows = grid_rows(&grid(&settings(), &escape));
        let version = "1.2.0 :<U+0627><U+0644><U+0625><U+0635><U+062F><U+0627><U+0631>";
        let line = format!("\u{2502}{version:>74}\u{2502}");
        assert!(rows.contains(&line), "{rows:#?}");
    }

    #[test]
    fn key_hints_in_the_footer_are_on_the_right() {
        let document = settings()
            .with_footer(vec![Widget::Text {
                id: "keys".into(),
                text: "Enter: OK  Esc: back".into(),
            }])
            .unwrap();
        let rows = grid_rows(&grid(&document, &Presentation::new(Labels::english())));
        let keys = "Enter: OK  Esc: back";
        assert_eq!(rows[22], format!("\u{2502}{keys:>74}\u{2502}"));
    }

    #[test]
    fn a_caret_at_the_end_of_a_right_to_left_entry_is_on_its_left() {
        let entry = Widget::TextEntry {
            id: "host".into(),
            label: VERSION.into(),
            value: HEBREW.into(),
            caret: 4,
            max_length: 63,
            enabled: true,
            error: None,
        };
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![entry],
        };
        let document = Document::new("s".into(), "T".into(), root)
            .unwrap()
            .with_dir(Direction::Rtl);
        let presentation = Presentation::new(Labels::english());
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| {
                let focus = Some(Focus::Entry("host"));
                render_document_paged_focus(
                    frame,
                    frame.area(),
                    &document,
                    focus,
                    0,
                    &presentation,
                )
                .unwrap();
            })
            .unwrap();
        let cursor = terminal.get_cursor_position().unwrap();
        let buffer = terminal.backend().buffer();
        // The row, 13 columns, against the right edge, and the cell after
        // its logical end on its left, where the cursor is placed.
        let row: String = (1..39).map(|x| buffer[(x, 1)].symbol()).collect();
        let text = format!("{} :{}", reversed(HEBREW), reversed(VERSION));
        assert_eq!(row, format!("{text:>38}"));
        assert_eq!((cursor.x, cursor.y), (25, 1));
        assert!(buffer[(25, 1)].modifier.contains(Modifier::REVERSED));
        assert!(!buffer[(26, 1)].modifier.contains(Modifier::REVERSED));
    }
}

/// MUI-072: a full-view document is drawn whole or refused from every entry
/// point (FV-07), its footer included (FV-13).
#[cfg(test)]
mod full_view_tests {
    use super::*;
    use crate::{DocumentController, DocumentKey};
    use manyui_core::{Choice, Widget};
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    const WIDTH: u16 = 40;

    /// The drawing entry points of FV-07, and `render_document_complete`.
    #[derive(Clone, Copy, Debug)]
    enum Via {
        Paged,
        PagedWith,
        PagedFocus,
        Controller,
        ControllerWith,
        Complete,
    }

    const PAGED: [Via; 5] = [
        Via::Paged,
        Via::PagedWith,
        Via::PagedFocus,
        Via::Controller,
        Via::ControllerWith,
    ];

    /// An erase confirmation: `disks` warnings and a choice in the body,
    /// `hints` lines in the footer.
    fn erase(disks: usize, hints: usize) -> Document {
        let mut children: Vec<Widget> = (0..disks)
            .map(|index| Widget::Warning {
                id: format!("disk-{index}"),
                text: format!("Disk {index} is erased"),
            })
            .collect();
        children.push(Widget::Choice(Choice {
            id: "erase".into(),
            label: "Erase".into(),
            enabled: true,
        }));
        let footer = (0..hints)
            .map(|index| Widget::Muted {
                id: format!("hint-{index}"),
                text: format!("Escape: back {index}"),
            })
            .collect();
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children,
        };
        Document::new("erase".into(), "Erase".into(), root)
            .unwrap()
            .with_footer(footer)
            .unwrap()
    }

    fn marked(disks: usize, hints: usize) -> Document {
        erase(disks, hints).with_requires_full_view().unwrap()
    }

    /// `doc` drawn through `via` in `height` rows, asking for offset `at`
    /// where the entry point takes one, focus on the choice: what it gives
    /// and what the terminal shows.
    fn draw(
        via: Via,
        doc: &Document,
        height: u16,
        at: usize,
    ) -> (Result<PageInfo, RenderError>, Buffer) {
        let labels = Labels::english();
        let shown = Presentation::new(labels);
        let focus = Some("erase");
        let choice = focus.map(Focus::Choice);
        let mut controller = DocumentController::new(doc);
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, height)).unwrap();
        let mut result = Err(RenderError::AreaTooSmall);
        terminal
            .draw(|frame| {
                let area = frame.area();
                result = match via {
                    Via::Paged => render_document_paged(frame, area, doc, focus, at, &labels),
                    Via::PagedWith => {
                        render_document_paged_with(frame, area, doc, focus, at, &shown)
                    }
                    Via::PagedFocus => {
                        render_document_paged_focus(frame, area, doc, choice, at, &shown)
                    }
                    Via::Controller => controller.render(frame, area, doc, &labels),
                    Via::ControllerWith => controller.render_with(frame, area, doc, &shown),
                    Via::Complete => render_document_complete(frame, area, doc, focus, &labels),
                };
            })
            .unwrap();
        (result, terminal.backend().buffer().clone())
    }

    /// The fewest rows that draw `doc` whole with `render_document_complete`.
    fn exact_height(doc: &Document) -> u16 {
        let height = (3..60)
            .find(|&height| draw(Via::Complete, doc, height, 0).0.is_ok())
            .unwrap();
        assert_eq!(
            draw(Via::Complete, doc, height - 1, 0).0,
            Err(RenderError::ContentDoesNotFit)
        );
        height
    }

    fn blank(height: u16) -> Buffer {
        Buffer::empty(Rect::new(0, 0, WIDTH, height))
    }

    fn text(buffer: &Buffer) -> String {
        buffer.content.iter().map(|cell| cell.symbol()).collect()
    }

    #[test]
    fn a_full_view_document_that_fits_exactly_is_drawn_whole_from_every_entry_point() {
        let height = exact_height(&erase(4, 1));
        let (complete, whole) = draw(Via::Complete, &erase(4, 1), height, 0);
        let page = complete.unwrap();
        assert_eq!((page.offset, page.max_offset), (0, 0));
        let shown = text(&whole);
        for line in [
            "Disk 0 is erased",
            "Disk 3 is erased",
            "Erase",
            "Escape: back 0",
        ] {
            assert!(shown.contains(line), "{line}: {shown}");
        }
        for via in PAGED {
            for at in [0, 1, usize::MAX] {
                let (result, buffer) = draw(via, &marked(4, 1), height, at);
                assert_eq!(result, Ok(page), "{via:?} at {at}");
                assert_eq!(buffer, whole, "{via:?} at {at}");
            }
        }
        // `render_document_complete` draws it as before.
        let (result, buffer) = draw(Via::Complete, &marked(4, 1), height, 0);
        assert_eq!((result, buffer), (Ok(page), whole));
    }

    #[test]
    fn one_line_longer_is_refused_with_nothing_drawn() {
        let height = exact_height(&erase(4, 1));
        for via in PAGED.into_iter().chain([Via::Complete]) {
            for at in [0, 1, usize::MAX] {
                let (result, buffer) = draw(via, &marked(5, 1), height, at);
                assert_eq!(result, Err(RenderError::ContentDoesNotFit), "{via:?}");
                assert_eq!(buffer, blank(height), "{via:?} at {at}");
            }
        }
        // Without the mark, paged exactly as today.
        for via in PAGED {
            let page = draw(via, &erase(5, 1), height, 0).0.unwrap();
            assert_eq!((page.offset, page.max_offset), (0, 1), "{via:?}");
            let page = draw(via, &erase(5, 1), height, 1).0.unwrap();
            if !matches!(via, Via::Controller | Via::ControllerWith) {
                assert_eq!(page.offset, 1, "{via:?}");
            }
        }
    }

    #[test]
    fn a_body_that_fits_with_a_footer_that_does_not_is_refused() {
        let height = exact_height(&erase(4, 1));
        // One hint more, where the body alone still fits, or a footer taller
        // than the area.
        let tall = usize::from(height);
        for via in PAGED.into_iter().chain([Via::Complete]) {
            for hints in [2, tall] {
                let (result, buffer) = draw(via, &marked(4, hints), height, 0);
                assert_eq!(result, Err(RenderError::ContentDoesNotFit), "{via:?}");
                assert_eq!(buffer, blank(height), "{via:?} with {hints} hints");
            }
        }
        // Without the mark, as today: the body scrolls under the pinned
        // footer, and a footer taller than the area is refused.
        for via in PAGED {
            let page = draw(via, &erase(4, 2), height, 0).0.unwrap();
            assert_eq!(page.max_offset, 1, "{via:?}");
            assert_eq!(
                draw(via, &erase(4, tall), height, 0).0,
                Err(RenderError::AreaTooSmall),
                "{via:?}"
            );
        }
    }

    #[test]
    fn scroll_and_page_keys_change_nothing() {
        let doc = marked(4, 1);
        let height = exact_height(&erase(4, 1));
        let mut controller = DocumentController::new(&doc);
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, height)).unwrap();
        let mut frames = Vec::new();
        let keys = [
            None,
            Some(DocumentKey::LineDown),
            Some(DocumentKey::PageDown),
            Some(DocumentKey::Bottom),
        ];
        for key in keys {
            if let Some(key) = key {
                controller.handle(&doc, key).unwrap();
            }
            terminal
                .draw(|frame| {
                    controller
                        .render(frame, frame.area(), &doc, &Labels::english())
                        .unwrap();
                })
                .unwrap();
            assert_eq!(controller.offset(), 0);
            assert_eq!(controller.page().map(|page| page.max_offset), Some(0));
            frames.push(terminal.backend().buffer().clone());
        }
        assert!(frames.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn a_document_without_the_mark_draws_as_before() {
        // The same document marked or not, where it fits: the same frame.
        let height = exact_height(&erase(4, 1));
        for via in PAGED {
            assert_eq!(
                draw(via, &erase(4, 1), height, 0),
                draw(via, &marked(4, 1), height, 0),
                "{via:?}"
            );
        }
    }
}
