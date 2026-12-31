//! A public multiline text field and its edits (MUI-059, stage 1).
//!
//! A text area is a text entry (MUI-048) with line breaks: the host owns
//! the value, a renderer draws it from the document only and never echoes a
//! key, and what the person types reaches the host as the relative edits of
//! [`crate::EntryIntent`], naming the area, which the host applies to its
//! own value, for example with [`TextEdit::apply_area`]. LF is the value's
//! only line break (TA-10). A text area is never a secret (TA-03), and
//! appears only in the body (TA-04).
//!
//! Stage 1 fixes the type and its JSON for stage 2 (TA-59): the anchor of
//! a selection is in the widget, equal to the caret and refused otherwise
//! ([`AreaProblem::Selection`]); marks are checked as TA-40 says, and
//! refused by every renderer while not empty; the edits of stage 2
//! ([`TextEdit::Undo`], [`TextEdit::Redo`] and the extending caret moves)
//! exist and are refused by [`crate::Document::check_entry_intent`].

use alloc::{string::String, sync::Arc};

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::entry::{byte_at, entry_boundaries, length, valid_text};
use crate::{CaretMove, TextEdit};

/// The most scalar values a [`crate::Widget::TextArea`] value holds, and
/// the largest `max_length` (TA-12).
pub const MAX_AREA_LENGTH: u32 = 262_144;

/// The most bytes a text area value holds: 1 MiB (TA-12).
pub const MAX_AREA_BYTES: usize = 1 << 20;

/// The most logical lines a text area value holds, and the largest
/// `max_lines` (TA-12).
pub const MAX_AREA_LINES: u32 = 65_536;

/// The most bytes one [`TextEdit::Insert`] into a text area holds (TA-13):
/// a longer paste is split by the renderer at grapheme-cluster boundaries
/// into consecutive inserts.
pub const MAX_AREA_INSERT_BYTES: usize = 65_536;

/// The most marks a text area holds (TA-40).
pub const MAX_MARKS: usize = 4096;

/// The most bytes of a mark's note (TA-40).
pub const MAX_MARK_NOTE_BYTES: usize = 1024;

/// What a host-supplied mark says about a range of a text area's value,
/// such as a word misspelt (MUI-059 TA-40).
///
/// More kinds may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Spelling,
    Grammar,
    Other,
}

/// A host-supplied mark on a range of a text area's value (TA-40): from
/// `start` to `end`, in scalar values, on grapheme-cluster boundaries.
///
/// Checked by the core from stage 1; no renderer draws marks before stage
/// 2, and each refuses a text area that holds one (TA-59).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMark {
    pub start: u32,
    pub end: u32,
    pub kind: MarkKind,
    /// Public text about the mark, such as "Unknown word": when present,
    /// not empty and at most [`MAX_MARK_NOTE_BYTES`].
    pub note: Option<String>,
}

/// What is wrong with a [`crate::Widget::TextArea`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaProblem {
    /// The label is empty or longer than [`crate::MAX_ENTRY_TEXT_BYTES`].
    Label,
    /// The value holds a line break other than LF: CR, VT, FF, NEL, U+2028
    /// or U+2029 (TA-10). Any other character is accepted, other controls
    /// included, which renderers draw escaped.
    Value,
    /// The value holds more than `max_length` scalar values or more than
    /// [`MAX_AREA_BYTES`] bytes (TA-12).
    TooLong,
    /// The value holds more than `max_lines` logical lines, the count of
    /// LF plus one (TA-12).
    TooManyLines,
    /// `max_length` is 0 or more than [`MAX_AREA_LENGTH`].
    MaxLength,
    /// `max_lines` is 0 or more than [`MAX_AREA_LINES`].
    MaxLines,
    /// The caret is beyond the value or inside a grapheme cluster.
    Caret,
    /// The anchor differs from the caret: a selection, which stage 1 does
    /// not have (TA-59).
    Selection,
    /// The error is empty or longer than [`crate::MAX_ENTRY_TEXT_BYTES`].
    Error,
    /// A mark is out of order, overlaps the one before it, is empty, ends
    /// beyond the value, falls inside a grapheme cluster, or has an empty
    /// or too long note; or there are more than [`MAX_MARKS`] (TA-40).
    Mark,
}

/// Whether a text area's value cannot hold `c`: a line break other than
/// LF (TA-10).
fn refused_in_area(c: char) -> bool {
    matches!(
        c,
        '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Whether an insert into a text area cannot hold `c`: a control or a line
/// or paragraph separator, LF excepted (TA-11).
pub(crate) fn refused_in_area_insert(c: char) -> bool {
    c != '\n' && crate::is_escaped_control(c)
}

/// The logical lines of `value`: the count of LF plus one (TA-12).
pub fn area_lines(value: &str) -> usize {
    value.bytes().filter(|&byte| byte == b'\n').count() + 1
}

/// Whether scalar position `position` is a grapheme-cluster boundary of
/// `value`, its two ends included.
pub(crate) fn is_cluster_boundary(value: &str, position: u32) -> bool {
    let Some(at) = scalar_byte(value, position) else {
        return false;
    };
    GraphemeCursor::new(at, value.len(), true)
        .is_boundary(value, 0)
        .unwrap_or(false)
}

/// The byte offset of scalar position `position` in `value`, `None` when
/// it is beyond the value.
fn scalar_byte(value: &str, position: u32) -> Option<usize> {
    let mut count = 0u32;
    for (index, _) in value.char_indices() {
        if count == position {
            return Some(index);
        }
        count += 1;
    }
    (count == position).then_some(value.len())
}

/// Check one text area (TA-10 to TA-12, TA-40, TA-59).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_area(
    label: &str,
    value: &str,
    caret: u32,
    anchor: u32,
    max_length: u32,
    max_lines: u32,
    error: Option<&str>,
    marks: &[TextMark],
) -> Result<(), AreaProblem> {
    if !valid_text(label) {
        return Err(AreaProblem::Label);
    }
    if max_length == 0 || max_length > MAX_AREA_LENGTH {
        return Err(AreaProblem::MaxLength);
    }
    if max_lines == 0 || max_lines > MAX_AREA_LINES {
        return Err(AreaProblem::MaxLines);
    }
    if value.len() > MAX_AREA_BYTES || length(value) > max_length {
        return Err(AreaProblem::TooLong);
    }
    if value.chars().any(refused_in_area) {
        return Err(AreaProblem::Value);
    }
    if area_lines(value) > max_lines as usize {
        return Err(AreaProblem::TooManyLines);
    }
    if !is_cluster_boundary(value, caret) {
        return Err(AreaProblem::Caret);
    }
    if anchor != caret {
        return Err(AreaProblem::Selection);
    }
    if error.is_some_and(|error| !valid_text(error)) {
        return Err(AreaProblem::Error);
    }
    check_marks(value, marks)
}

/// The marks' checks (TA-40).
fn check_marks(value: &str, marks: &[TextMark]) -> Result<(), AreaProblem> {
    if marks.is_empty() {
        return Ok(());
    }
    if marks.len() > MAX_MARKS {
        return Err(AreaProblem::Mark);
    }
    let boundaries = entry_boundaries(value);
    let on_boundary = |position: u32| boundaries.binary_search(&position).is_ok();
    let mut previous_end = 0;
    for mark in marks {
        let ordered = mark.start >= previous_end && mark.start < mark.end;
        let note = mark
            .note
            .as_deref()
            .is_none_or(|note| !note.is_empty() && note.len() <= MAX_MARK_NOTE_BYTES);
        if !ordered || !on_boundary(mark.start) || !on_boundary(mark.end) || !note {
            return Err(AreaProblem::Mark);
        }
        previous_end = mark.end;
    }
    Ok(())
}

/// An edit applied to a text area's value by [`TextEdit::apply_area`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaApplied {
    /// The new value: the one given, shared, when the edit changed nothing.
    pub value: Arc<str>,
    pub caret: u32,
    /// The anchor of the selection. In stage 1 the selection is always
    /// empty, so every edit returns the new caret, but for
    /// [`TextEdit::Undo`], [`TextEdit::Redo`] and the extending caret
    /// moves, which return the anchor given (TA-59).
    pub anchor: u32,
    /// Whether an insert was cut to fit `max_length`, `max_lines` or
    /// [`MAX_AREA_BYTES`], or refused whole; the host then words why in the
    /// area's `error`.
    pub clipped: bool,
}

impl TextEdit {
    /// Whether this edit is one of stage 2 (TA-59): undo, redo or a caret
    /// move that extends a selection. [`crate::Document::check_entry_intent`]
    /// refuses them until stage 2, and no stage 1 renderer sends one.
    pub fn is_stage_two(&self) -> bool {
        matches!(
            self,
            Self::Undo
                | Self::Redo
                | Self::Caret(
                    CaretMove::ExtendLeft
                        | CaretMove::ExtendRight
                        | CaretMove::ExtendHome
                        | CaretMove::ExtendEnd
                        | CaretMove::ExtendTo(_)
                        | CaretMove::SelectAll
                )
        )
    }

    /// Apply this edit to a text area's `value` with its caret and anchor,
    /// as a host may, by grapheme cluster, as [`TextEdit::apply`] does for a
    /// text entry: an insert goes in at the caret and is cut at a cluster
    /// boundary so that the result holds at most `max_length` scalar
    /// values, `max_lines` logical lines and [`MAX_AREA_BYTES`] bytes.
    /// `Home` and `End` go to the start and end of the value. A caret not
    /// on a boundary is first moved back to the one before it. The caret
    /// returned is always on a cluster boundary of the result, after the
    /// cluster an insert or a deletion joined. The text of an insert is
    /// taken as given: check the intent first.
    ///
    /// On [`TextEdit::Undo`], [`TextEdit::Redo`] and the extending caret
    /// moves it changes nothing and returns the value, caret and anchor
    /// given, since the history and the selection are the host's (TA-59).
    /// Every other edit returns the anchor at the new caret: stage 1 has
    /// no selection.
    pub fn apply_area(
        &self,
        value: &Arc<str>,
        caret: u32,
        anchor: u32,
        max_length: u32,
        max_lines: u32,
    ) -> AreaApplied {
        if self.is_stage_two() {
            return AreaApplied {
                value: Arc::clone(value),
                caret,
                anchor,
                clipped: false,
            };
        }
        let unchanged = |caret: u32| AreaApplied {
            value: Arc::clone(value),
            caret,
            anchor: caret,
            clipped: false,
        };
        if let Some((changed, caret)) = self.move_or_delete(value, caret) {
            return match changed {
                Some(changed) => AreaApplied {
                    value: Arc::from(changed),
                    caret,
                    anchor: caret,
                    clipped: false,
                },
                None => unchanged(caret),
            };
        }
        let Self::Insert(text) = self else {
            unreachable!("every edit but an insert moves or deletes");
        };
        let boundaries = entry_boundaries(value);
        let caret = boundaries
            .iter()
            .copied()
            .take_while(|&boundary| boundary <= caret)
            .last()
            .unwrap_or(0);
        let at = byte_at(value, caret);
        let room_chars = max_length.saturating_sub(length(value));
        let room_bytes = MAX_AREA_BYTES.saturating_sub(value.len());
        let room_lines = (max_lines as usize).saturating_sub(area_lines(value));
        // Cut the insert between its grapheme clusters, so that a cluster
        // is kept whole or not at all.
        let (mut kept, mut kept_chars, mut kept_lines, mut fits) = (0usize, 0u32, 0usize, true);
        for cluster in text.graphemes(true) {
            let chars = cluster.chars().count() as u32;
            let lines = cluster.bytes().filter(|&byte| byte == b'\n').count();
            if kept_chars + chars > room_chars
                || kept + cluster.len() > room_bytes
                || kept_lines + lines > room_lines
            {
                fits = false;
                break;
            }
            kept += cluster.len();
            kept_chars += chars;
            kept_lines += lines;
        }
        if kept == 0 {
            return AreaApplied {
                clipped: !text.is_empty(),
                ..unchanged(caret)
            };
        }
        let mut result = String::with_capacity(value.len() + kept);
        result.push_str(&value[..at]);
        result.push_str(&text[..kept]);
        result.push_str(&value[at..]);
        let mut new_caret = caret + kept_chars;
        // The insert may join the cluster after the caret: keep the caret
        // on a boundary of the result.
        if !is_cluster_boundary(&result, new_caret) {
            new_caret = entry_boundaries(&result)
                .into_iter()
                .find(|&boundary| boundary > new_caret)
                .unwrap_or_else(|| length(&result));
        }
        AreaApplied {
            value: Arc::from(result),
            caret: new_caret,
            anchor: new_caret,
            clipped: !fits,
        }
    }
}

#[cfg(test)]
mod tests;
