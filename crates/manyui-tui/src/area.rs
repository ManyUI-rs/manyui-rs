//! Text areas in a paged view (MUI-059, stage 1).
//!
//! A text area is laid out here, from the document only: its value wrapped
//! at grapheme clusters (TA-51), each logical line on rows of its own, in
//! a height of whole rows that the paged view chooses (TA-61), scrolled to
//! keep the caret's row in view (TA-62). The scroll position is renderer
//! state, kept by [`crate::DocumentController`] by widget ID; nothing of
//! it reaches the host. The caret moves this renderer computes from its
//! own layout, Up, Down, Page Up, Page Down and the visual line's ends
//! (TA-21), are computed here when the frame is drawn, so that they are
//! those of the frame on screen, and sent as `Caret(To(n))`, bound to the
//! revision drawn.
//!
//! A row of the area leaves its last column free, so that the caret at the
//! end of a full row has a cell of its own.
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use crate::paging::{aligned, drawn_lines, entry_lines};
use crate::present::{drawn_width, Shown};
use crate::RenderError;
use manyui_core::Direction;

/// The fewest rows an area gets, or `max_lines` when that is fewer
/// (TA-61).
pub(crate) const MIN_ROWS: usize = 3;

/// One row of a text area as this renderer wraps it: the value's scalar
/// values `start..end` and bytes `from..to`. `hard` when it ends a logical
/// line, at an LF or at the value's end, so that the caret may stand at
/// its end; a row that wraps does not end at its end, which is the next
/// row's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Visual {
    pub start: u32,
    pub end: u32,
    pub from: usize,
    pub to: usize,
    pub hard: bool,
}

/// The caret moves of the focused area as the frame drawn lays it out
/// (TA-21): each the offset `Caret(To(n))` sends, `None` when the move
/// would not move the caret.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Moves {
    pub up: Option<u32>,
    pub down: Option<u32>,
    pub page_up: Option<u32>,
    pub page_down: Option<u32>,
    /// The start and end of the caret's visual line.
    pub home: Option<u32>,
    pub end: Option<u32>,
    /// The column Up and Down keep: the one given, else the caret's.
    pub goal: usize,
}

/// What a frame drew of a text area: its height in rows, the rows of its
/// value, its scroll position, and, for the focused one, its caret moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AreaDrawn {
    pub widget: String,
    /// The fewest rows it takes in this frame, and the most it may take.
    pub min: usize,
    pub cap: usize,
    pub height: usize,
    pub scroll: usize,
    pub moves: Option<Moves>,
}

/// What a paged view knows of its areas before it lays them out: the
/// height each was given, by widget ID (none: its minimum), each one's
/// scroll position as the controller keeps it, the column Up and Down
/// keep, and whether the frame must show each value whole (MUI-072 FV-06,
/// TA-64), as a complete or full-view frame does.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AreaState<'a> {
    pub heights: &'a [(String, usize)],
    pub scrolls: &'a [(String, usize)],
    pub goal: Option<usize>,
    pub whole: bool,
}

/// The columns `cluster` takes as drawn, a control as its escape
/// (MUI-057), through the console font when the presentation has it.
fn cluster_width(shown: &Shown<'_>, literal: bool, cluster: &str) -> usize {
    let bytes = cluster.as_bytes();
    if bytes.len() == 1 && (0x20..0x7f).contains(&bytes[0]) && !(literal && bytes[0] == b'<') {
        return 1;
    }
    drawn_width(&shown.console(&shown.field(cluster, literal)))
}

/// `value` wrapped at grapheme clusters in rows of at most `room` columns
/// (TA-51): every logical line one row at least; a cluster wider than
/// `room` alone on its row, refused when wider than `widest`.
pub(crate) fn layout(
    shown: &Shown<'_>,
    literal: bool,
    value: &str,
    room: usize,
    widest: usize,
) -> Result<Vec<Visual>, RenderError> {
    let mut rows = Vec::new();
    let (mut scalar, mut line_from) = (0u32, 0usize);
    for line in value.split('\n') {
        let (mut start, mut from, mut used) = (scalar, line_from, 0usize);
        for (offset, cluster) in line.grapheme_indices(true) {
            let size = cluster_width(shown, literal, cluster);
            if size > widest {
                return Err(RenderError::GraphemeTooWide);
            }
            if used > 0 && used + size > room {
                let to = line_from + offset;
                rows.push(Visual {
                    start,
                    end: scalar,
                    from,
                    to,
                    hard: false,
                });
                (start, from, used) = (scalar, to, 0);
            }
            used += size;
            scalar += cluster.chars().count() as u32;
        }
        let to = line_from + line.len();
        rows.push(Visual {
            start,
            end: scalar,
            from,
            to,
            hard: true,
        });
        // The LF.
        scalar += 1;
        line_from = to + 1;
    }
    Ok(rows)
}

/// The row that holds `caret`: the last that starts at or before it, so
/// that a caret where a row wraps is on the next row's start.
pub(crate) fn caret_row(rows: &[Visual], caret: u32) -> usize {
    rows.partition_point(|row| row.start <= caret)
        .saturating_sub(1)
}

/// The caret stops of `row`, each with its column: each cluster's start,
/// and its end when the row ends a logical line.
fn stops(shown: &Shown<'_>, literal: bool, value: &str, row: Visual) -> Vec<(u32, usize)> {
    let mut stops = Vec::new();
    let (mut at, mut column) = (row.start, 0);
    for cluster in value[row.from..row.to].graphemes(true) {
        stops.push((at, column));
        column += cluster_width(shown, literal, cluster);
        at += cluster.chars().count() as u32;
    }
    if row.hard || stops.is_empty() {
        stops.push((at, column));
    }
    stops
}

/// The stop of `row` nearest `goal` without passing it: the last whose
/// column is at most `goal`.
fn at_column(shown: &Shown<'_>, literal: bool, value: &str, row: Visual, goal: usize) -> u32 {
    let stops = stops(shown, literal, value, row);
    stops
        .iter()
        .rev()
        .find(|(_, column)| *column <= goal)
        .or(stops.first())
        .map_or(row.start, |(at, _)| *at)
}

/// The caret moves of the area from its layout (TA-21): Up and Down to the
/// rows beside the caret's, at the goal column; Page Up and Page Down by
/// `height` rows; Home and End to the ends of its row, End before the last
/// cluster of a row that wraps, whose end is the next row's start. Up on
/// the first row goes to the value's start, Down on the last to its end.
pub(crate) fn moves(
    shown: &Shown<'_>,
    literal: bool,
    value: &str,
    rows: &[Visual],
    caret: u32,
    height: usize,
    goal: Option<usize>,
) -> Moves {
    let index = caret_row(rows, caret);
    let row = rows[index];
    let own = stops(shown, literal, value, row);
    let column = own
        .iter()
        .rev()
        .find(|(at, _)| *at <= caret)
        .map_or(0, |(_, column)| *column);
    let goal = goal.unwrap_or(column);
    let last = rows.len() - 1;
    let end_of_value = rows[last].end;
    let to = |target: usize| at_column(shown, literal, value, rows[target], goal);
    let vertical = |target: Option<usize>, edge: u32| match target {
        Some(target) => to(target),
        None => edge,
    };
    let up = vertical(index.checked_sub(1), 0);
    let down = vertical((index < last).then_some(index + 1), end_of_value);
    let page = height.max(1);
    let page_up = vertical((index > 0).then(|| index.saturating_sub(page)), 0);
    let page_down = vertical(
        (index < last).then(|| (index + page).min(last)),
        end_of_value,
    );
    let home = row.start;
    let end = own.last().map_or(row.end, |(at, _)| *at);
    let moved = |target: u32| (target != caret).then_some(target);
    Moves {
        up: moved(up),
        down: moved(down),
        page_up: moved(page_up),
        page_down: moved(page_down),
        home: moved(home),
        end: moved(end),
        goal,
    }
}

/// The scroll position that keeps the caret's row in view (TA-62): the
/// one given, unless the caret's row would leave the view, with one row of
/// margin where the area is more than three rows high; never past the
/// last row.
pub(crate) fn scroll(previous: usize, rows: usize, height: usize, caret_row: usize) -> usize {
    let height = height.max(1);
    let margin = usize::from(height > MIN_ROWS);
    let mut scroll = previous;
    if caret_row < scroll + margin {
        scroll = caret_row.saturating_sub(margin);
    }
    if caret_row + margin >= scroll + height {
        scroll = caret_row + margin + 1 - height;
    }
    scroll.min(rows.saturating_sub(height))
}

/// The heights of `areas` once the `extra` rows left are shared (TA-61):
/// equal shares in whole rows, an area capped keeping its cap and leaving
/// what it does not take to the others, the odd rows one each to the
/// areas in document order, the first first.
pub(crate) fn share(areas: &[AreaDrawn], mut extra: usize) -> Vec<(String, usize)> {
    let mut heights: Vec<usize> = areas.iter().map(|area| area.min).collect();
    loop {
        let open: Vec<usize> = (0..areas.len())
            .filter(|&index| heights[index] < areas[index].cap)
            .collect();
        if extra == 0 || open.is_empty() {
            break;
        }
        let each = extra / open.len();
        if each == 0 {
            for &index in open.iter().take(extra) {
                heights[index] += 1;
            }
            break;
        }
        for &index in &open {
            let add = each.min(areas[index].cap - heights[index]);
            heights[index] += add;
            extra -= add;
        }
    }
    areas
        .iter()
        .zip(heights)
        .map(|(area, height)| (area.widget.clone(), height))
        .collect()
}

/// A line borrowed from a row's text, owned.
fn owned(line: Line<'_>) -> Line<'static> {
    let mut out = Line::from(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.content.into_owned(), span.style))
            .collect::<Vec<_>>(),
    )
    .style(line.style);
    out.alignment = line.alignment;
    out
}

/// A text area's part of a page, as [`area_lines`] draws it.
pub(crate) struct AreaLines {
    pub lines: Vec<Line<'static>>,
    /// The line and column of the caret cell, when focused and drawn.
    pub caret: Option<(usize, usize)>,
    /// The line of the caret's row in the area, when focused.
    pub caret_line: Option<usize>,
    pub drawn: AreaDrawn,
}

/// The parts of a text area that [`area_lines`] draws.
#[derive(Clone, Copy)]
pub(crate) struct AreaParts<'a> {
    pub widget: &'a str,
    pub value: &'a str,
    pub caret: u32,
    pub max_lines: u32,
    pub literal: bool,
    pub focused: bool,
    /// The indentation before each of its rows.
    pub indent: &'a str,
}

/// The rows of a text area in a page `width` columns wide: its height as
/// `state` gives it, else its minimum, scrolled to keep the caret's row in
/// view, each row indented under the label, the caret cell in reverse
/// video when focused, as a text entry's (MUI-048). A frame that must show
/// each value whole (`state.whole`) takes every row of it, never scrolled
/// (TA-64).
pub(crate) fn area_lines(
    shown: &Shown<'_>,
    parts: AreaParts<'_>,
    width: usize,
    state: &AreaState<'_>,
) -> Result<AreaLines, RenderError> {
    let lead = drawn_width(parts.indent);
    let widest = width
        .checked_sub(lead)
        .filter(|&room| room > 0)
        .ok_or(RenderError::AreaTooSmall)?;
    // The last column stays free for the caret after a full row.
    let room = widest.saturating_sub(1).max(1);
    let rows = layout(shown, parts.literal, parts.value, room, widest)?;
    let base = MIN_ROWS.min(parts.max_lines.max(1) as usize);
    let (min, cap) = if state.whole {
        (rows.len().max(base), usize::MAX)
    } else {
        (base, (parts.max_lines.max(1) as usize).max(base))
    };
    let height = state
        .heights
        .iter()
        .find(|(widget, _)| widget == parts.widget)
        .map_or(min, |(_, height)| (*height).clamp(min, cap));
    let at_caret = caret_row(&rows, parts.caret);
    let previous = state
        .scrolls
        .iter()
        .find(|(widget, _)| widget == parts.widget)
        .map_or(0, |(_, scroll)| *scroll);
    let scroll = if state.whole {
        0
    } else {
        scroll(previous, rows.len(), height, at_caret)
    };
    let mut lines = Vec::with_capacity(height);
    let mut caret = None;
    // The direction of the logical line a row belongs to, and where that
    // line ends: every row of it reads in its order (UAX #9 P2, P3), not
    // by the row's own first strong character.
    let mut paragraph: Option<(usize, Option<Direction>)> = None;
    for (index, row) in rows.iter().enumerate().skip(scroll).take(height) {
        let slice = &parts.value[row.from..row.to];
        let direction = match paragraph {
            Some((end, direction)) if row.from <= end => direction,
            _ => {
                let start = parts.value[..row.from].rfind('\n').map_or(0, |at| at + 1);
                let end = parts.value[row.from..]
                    .find('\n')
                    .map_or(parts.value.len(), |at| row.from + at);
                let direction = shown.line_direction(&parts.value[start..end], parts.literal);
                paragraph = Some((end, direction));
                direction
            }
        };
        let holds = parts.focused && index == at_caret;
        let at = if holds {
            parts
                .value
                .char_indices()
                .nth(parts.caret as usize)
                .map_or(parts.value.len(), |(at, _)| at)
                .clamp(row.from, row.to)
                - row.from
        } else {
            slice.len()
        };
        let (prepared, mark) = shown.field_marked_in(slice, parts.literal, direction, at);
        let text = shown.console(&format!("{}{prepared}", parts.indent));
        let mark = holds.then(|| {
            shown
                .console(&format!("{}{}", parts.indent, &prepared[..mark]))
                .len()
        });
        // Escaped already: what remains is a bug, refused.
        if text.chars().any(char::is_control) {
            return Err(RenderError::UnsupportedControl);
        }
        shown.check(&text)?;
        let line = match mark {
            Some(mark) => {
                let (mut drawn, cell) = entry_lines(shown, &text, mark, width)?;
                caret = cell
                    .filter(|(line, _)| *line == 0)
                    .map(|(_, column)| (lines.len(), column));
                drawn.truncate(1);
                drawn.pop().map(owned).unwrap_or_default()
            }
            None => {
                let mut drawn = drawn_lines(shown, &text, width)?;
                drawn.truncate(1);
                let text = drawn
                    .pop()
                    .map(|line| line.into_owned())
                    .unwrap_or_default();
                aligned(shown, Line::raw(text))
            }
        };
        lines.push(line);
    }
    // The rows below the value, empty, up to the area's height.
    lines.resize(height, Line::default());
    let moves = parts.focused.then(|| {
        moves(
            shown,
            parts.literal,
            parts.value,
            &rows,
            parts.caret,
            height,
            state.goal,
        )
    });
    Ok(AreaLines {
        caret,
        caret_line: parts.focused.then(|| at_caret - scroll),
        lines,
        drawn: AreaDrawn {
            widget: parts.widget.to_owned(),
            min,
            cap,
            height,
            scroll,
            moves,
        },
    })
}

/// What a paste gives a text area (TA-11, TA-13): CR LF, CR, NEL, U+2028
/// and U+2029 turned into LF, each TAB turned into one space (the owner,
/// 2026-12-31), every other control removed, then cut at
/// grapheme-cluster boundaries into inserts of at most `limit` bytes, in
/// order. A cluster longer than `limit` alone is cut between its scalar
/// values.
pub(crate) fn paste_inserts(text: &str, limit: usize) -> Vec<String> {
    let mut normal = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                normal.push('\n');
            }
            '\n' | '\u{85}' | '\u{2028}' | '\u{2029}' => normal.push('\n'),
            '\t' => normal.push(' '),
            c if manyui_core::is_escaped_control(c) => {}
            c => normal.push(c),
        }
    }
    let mut inserts = Vec::new();
    let mut current = String::new();
    for cluster in normal.graphemes(true) {
        if current.len() + cluster.len() > limit && !current.is_empty() {
            inserts.push(std::mem::take(&mut current));
        }
        if cluster.len() > limit {
            for c in cluster.chars() {
                if current.len() + c.len_utf8() > limit {
                    inserts.push(std::mem::take(&mut current));
                }
                current.push(c);
            }
            continue;
        }
        current.push_str(cluster);
    }
    if !current.is_empty() {
        inserts.push(current);
    }
    inserts
}

/// What a paste gives a text entry (MUI-048): one insert, its line breaks
/// and each TAB turned into one space (the owner, 2026-12-31), its other
/// controls removed, or nothing when it is
/// empty or longer than an insert holds, since a paste is never cut.
pub(crate) fn paste_into_entry(text: &str) -> Option<String> {
    let mut one = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                one.push(' ');
            }
            '\t' | '\n' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                one.push(' ');
            }
            c if manyui_core::is_escaped_control(c) => {}
            c => one.push(c),
        }
    }
    (!one.is_empty() && one.len() <= manyui_core::MAX_INSERT_BYTES).then_some(one)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Presentation;
    use manyui_core::{Document, Labels, Widget};

    fn document() -> Document {
        Document::new(
            "s".into(),
            "S".into(),
            Widget::Text {
                id: "t".into(),
                text: "x".into(),
            },
        )
        .unwrap()
    }

    fn rows(value: &str, room: usize) -> Vec<(u32, u32, bool)> {
        let document = document();
        let presentation = Presentation::new(Labels::english());
        let shown = Shown::new(&document, None, &presentation, true);
        layout(&shown, false, value, room, room + 1)
            .unwrap()
            .into_iter()
            .map(|row| (row.start, row.end, row.hard))
            .collect()
    }

    #[test]
    fn values_wrap_at_grapheme_clusters_and_lines_at_lf() {
        assert_eq!(rows("", 5), vec![(0, 0, true)]);
        assert_eq!(
            rows("abcdefg", 3),
            vec![(0, 3, false), (3, 6, false), (6, 7, true)]
        );
        assert_eq!(
            rows("ab\n\ncd", 3),
            vec![(0, 2, true), (3, 3, true), (4, 6, true)]
        );
        // A combining sequence is never split: "e" and its accent.
        assert_eq!(rows("abe\u{301}d", 3), vec![(0, 4, false), (4, 5, true)]);
        // A wide character takes two columns.
        assert_eq!(
            rows("a\u{4E2D}b", 2),
            vec![(0, 1, false), (1, 2, false), (2, 3, true)]
        );
        // A control is as wide as its escape, and never split.
        assert_eq!(
            rows("a\tb", 4),
            vec![(0, 1, false), (1, 2, false), (2, 3, true)]
        );
    }

    #[test]
    fn a_caret_where_a_row_wraps_is_on_the_next_row() {
        let document = document();
        let presentation = Presentation::new(Labels::english());
        let shown = Shown::new(&document, None, &presentation, true);
        let rows = layout(&shown, false, "abcdef\nxy", 3, 4).unwrap();
        assert_eq!(caret_row(&rows, 3), 1);
        assert_eq!(caret_row(&rows, 6), 1);
        assert_eq!(caret_row(&rows, 7), 2);
        assert_eq!(caret_row(&rows, 0), 0);
    }

    #[test]
    fn up_down_and_the_line_ends_follow_the_rows_drawn() {
        let document = document();
        let presentation = Presentation::new(Labels::english());
        let shown = Shown::new(&document, None, &presentation, true);
        // Rows: "abc" (soft), "def" (soft), "g" (hard), "xy" (hard).
        let value = "abcdefg\nxy";
        let rows = layout(&shown, false, value, 3, 4).unwrap();
        let at = |caret, goal| moves(&shown, false, value, &rows, caret, 3, goal);
        let from_e = at(4, None);
        assert_eq!((from_e.up, from_e.down, from_e.goal), (Some(1), Some(7), 1));
        // To a shorter row: its end, which is a stop on a hard row.
        let from_f = at(5, None);
        assert_eq!(from_f.down, Some(7));
        // The goal column is kept from an earlier move.
        assert_eq!(at(7, Some(2)).up, Some(5));
        // Home and End of a row that wraps: End before its last cluster.
        assert_eq!((from_e.home, from_e.end), (Some(3), Some(5)));
        let on_x = at(8, None);
        assert_eq!((on_x.home, on_x.end, on_x.down), (None, Some(10), Some(10)));
        // Up from the first row goes to the start, and pages are rows.
        assert_eq!(at(1, None).up, Some(0));
        assert_eq!(at(1, None).page_down, Some(9));
        assert_eq!(at(9, None).page_up, Some(1));
        assert_eq!(at(0, None).up, None);
    }

    #[test]
    fn the_scroll_keeps_the_caret_row_in_view_with_a_margin() {
        // Three rows high: no margin.
        assert_eq!(scroll(0, 10, 3, 2), 0);
        assert_eq!(scroll(0, 10, 3, 3), 1);
        assert_eq!(scroll(5, 10, 3, 5), 5);
        assert_eq!(scroll(5, 10, 3, 4), 4);
        // Five rows: one row of margin on the side the caret moves to.
        assert_eq!(scroll(0, 10, 5, 3), 0);
        assert_eq!(scroll(0, 10, 5, 4), 1);
        assert_eq!(scroll(4, 10, 5, 4), 3);
        // Never past the last row, and kept while the caret is in view.
        assert_eq!(scroll(0, 10, 5, 9), 5);
        assert_eq!(scroll(8, 4, 5, 0), 0);
        assert_eq!(scroll(2, 10, 5, 4), 2);
    }

    fn drawn(widget: &str, min: usize, cap: usize) -> AreaDrawn {
        AreaDrawn {
            widget: widget.into(),
            min,
            cap,
            height: min,
            scroll: 0,
            moves: None,
        }
    }

    #[test]
    fn the_rows_left_are_shared_equally_the_odd_ones_first() {
        let two = [drawn("a", 3, 100), drawn("b", 3, 100)];
        assert_eq!(share(&two, 5), vec![("a".into(), 6), ("b".into(), 5)]);
        assert_eq!(share(&two, 4), vec![("a".into(), 5), ("b".into(), 5)]);
        // A capped area keeps its cap; the other takes what it leaves.
        let capped = [drawn("a", 3, 4), drawn("b", 3, 100)];
        assert_eq!(share(&capped, 9), vec![("a".into(), 4), ("b".into(), 11)]);
        // Full view: the minimums are the whole values; only what is left
        // is shared (TA-64: 20 rows, areas of 15 and 3 rows).
        let whole = [drawn("a", 15, usize::MAX), drawn("b", 3, usize::MAX)];
        assert_eq!(share(&whole, 2), vec![("a".into(), 16), ("b".into(), 4)]);
    }

    #[test]
    fn a_paste_is_normalised_to_lf_and_split_at_clusters() {
        assert_eq!(
            paste_inserts("a\r\nb\rc\u{85}d\u{2028}e\u{2029}f\tg\u{7}", 100),
            vec!["a\nb\nc\nd\ne\nf g".to_owned()]
        );
        assert_eq!(paste_inserts("", 10), Vec::<String>::new());
        assert_eq!(paste_inserts("\u{7}", 10), Vec::<String>::new());
        // Split between clusters: "e" and its accent stay together.
        assert_eq!(
            paste_inserts("abe\u{301}cd", 4),
            vec!["ab".to_owned(), "e\u{301}c".to_owned(), "d".to_owned()]
        );
        let long = "x".repeat(65_536 * 2 + 1);
        let inserts = paste_inserts(&long, 65_536);
        assert_eq!(
            inserts.iter().map(String::len).collect::<Vec<_>>(),
            vec![65_536, 65_536, 1]
        );
        assert_eq!(paste_into_entry("a\r\nb\tc"), Some("a b c".to_owned()));
        assert_eq!(paste_into_entry(&"x".repeat(1025)), None);
    }

    #[test]
    fn a_pasted_tab_becomes_one_space() {
        // TA-11 and MUI-048, the owner's decision of 2026-12-31: a TAB
        // keeps the words apart instead of joining them.
        let area = |text| paste_inserts(text, 100);
        assert_eq!(area("name\tsize"), vec!["name size".to_owned()]);
        assert_eq!(paste_into_entry("name\tsize"), Some("name size".to_owned()));
        // Each TAB is one space, never collapsed.
        assert_eq!(area("a\t\tb"), vec!["a  b".to_owned()]);
        assert_eq!(paste_into_entry("a\t\tb"), Some("a  b".to_owned()));
        // At the end, and alone: kept as a space, so a paste of a TAB is
        // not empty.
        assert_eq!(area("name\t"), vec!["name ".to_owned()]);
        assert_eq!(paste_into_entry("name\t"), Some("name ".to_owned()));
        assert_eq!(area("\t"), vec![" ".to_owned()]);
        assert_eq!(paste_into_entry("\t"), Some(" ".to_owned()));
        // Beside a line break: the area keeps both, a space then LF or LF
        // then a space; the entry turns both into spaces.
        assert_eq!(area("a\t\r\nb\n\tc"), vec!["a \nb\n c".to_owned()]);
        assert_eq!(
            paste_into_entry("a\t\r\nb\n\tc"),
            Some("a  b  c".to_owned())
        );
        // Other controls are still removed, and the result is an insert
        // the core accepts.
        assert_eq!(area("a\u{7}\tb\u{1B}"), vec!["a b".to_owned()]);
        assert_eq!(paste_into_entry("a\u{7}\tb\u{1B}"), Some("a b".to_owned()));
        for text in area("x\ty\u{0}\t\r\n").iter().map(String::as_str) {
            assert!(!text
                .chars()
                .any(|c| c != '\n' && manyui_core::is_escaped_control(c)));
        }
    }
}
