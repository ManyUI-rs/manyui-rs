//! A public text entry and its edits (MUI-048).
//!
//! The host owns the value: a renderer draws it from the document only and
//! never echoes a key. What the person types goes to the host as relative
//! edits ([`EntryIntent`]), which the host applies to its own value, for
//! example with [`TextEdit::apply`], before it sends a new document with
//! the new value and caret. A text entry is never a secret: secrets use
//! [`crate::Widget::SecretEntry`] (MUI-047).
//!
//! The caret counts Unicode scalar values and falls on an extended
//! grapheme-cluster boundary, so that no renderer draws it inside a
//! combining sequence or an emoji. It is a logical position, also in
//! right-to-left text, which an entry holds since MUI-057 (UT-06). There
//! is no selection in this stage.

use alloc::{borrow::ToOwned, format, string::String, vec, vec::Vec};

use unicode_segmentation::UnicodeSegmentation;

use crate::{Document, IntentError, Widget};

/// The most scalar values a [`crate::Widget::TextEntry`] value holds, and
/// the largest `max_length`.
pub const MAX_ENTRY_LENGTH: u32 = 1024;

/// The most bytes a text entry value holds: four per scalar value, so a
/// value within [`MAX_ENTRY_LENGTH`] always fits.
pub const MAX_ENTRY_BYTES: usize = 4096;

/// The most bytes of an entry's label or error.
pub const MAX_ENTRY_TEXT_BYTES: usize = 1024;

/// The most bytes one [`TextEdit::Insert`] holds: a paste longer than this
/// is refused, never cut.
pub const MAX_INSERT_BYTES: usize = 1024;

/// What is wrong with a [`crate::Widget::TextEntry`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryProblem {
    /// The label is empty or longer than [`MAX_ENTRY_TEXT_BYTES`].
    Label,
    /// The value holds a line break: LF, VT, FF, CR, NEL, U+2028 or
    /// U+2029. A text entry is one line (MUI-048). Since MUI-057 any other
    /// character is accepted, other controls included, which renderers
    /// draw escaped ([`crate::escape_controls`]).
    Value,
    /// No longer produced since MUI-057: a value may hold right-to-left
    /// text (UT-06). Kept so that matches on it still build.
    Direction,
    /// The value holds more than `max_length` scalar values or more than
    /// [`MAX_ENTRY_BYTES`] bytes.
    TooLong,
    /// `max_length` is 0 or more than [`MAX_ENTRY_LENGTH`].
    MaxLength,
    /// The caret is beyond the value or inside a grapheme cluster.
    Caret,
    /// The error is empty or longer than [`MAX_ENTRY_TEXT_BYTES`].
    Error,
}

/// Whether `c` is right-to-left: a character of a block of right-to-left
/// scripts (Hebrew, Arabic, Syriac, Thaana, N'Ko, Samaritan, Mandaic, their
/// presentation forms, and the right-to-left blocks of the supplementary
/// planes). Wider than the bidirectional classes R, AL and AN.
///
/// No entry refuses these characters since MUI-057 (UT-06); renderers that
/// cannot draw right-to-left text yet may still use it.
pub fn is_right_to_left(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x1_0800..=0x1_0FFF | 0x1_E800..=0x1_EFFF
    )
}

/// Whether an insert cannot hold `c`: a control character (C0, C1,
/// including every line break) or a line or paragraph separator, which no
/// key types into a one-line field. Bidirectional formatting characters,
/// such as the marks of a right-to-left keyboard, are typed.
fn refused_in_insert(c: char) -> bool {
    crate::is_escaped_control(c)
}

/// Whether `c` breaks a line: LF, VT, FF, CR, NEL, U+2028 or U+2029. A text
/// entry's value never holds one (MUI-048, Installer's review of MUI-057).
fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// A label or error: any characters (MUI-057), not empty, at most
/// [`MAX_ENTRY_TEXT_BYTES`].
pub(crate) fn valid_text(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_ENTRY_TEXT_BYTES
}

/// The caret positions of `value`, in scalar values: 0, every grapheme
/// cluster boundary, and the value's count, in order.
pub fn entry_boundaries(value: &str) -> Vec<u32> {
    let mut boundaries = vec![0];
    let mut count = 0u32;
    for cluster in value.graphemes(true) {
        count = count.saturating_add(cluster.chars().count() as u32);
        boundaries.push(count);
    }
    boundaries
}

/// The value's length in scalar values, saturating.
pub(crate) fn length(value: &str) -> u32 {
    u32::try_from(value.chars().count()).unwrap_or(u32::MAX)
}

/// Check one text entry.
pub(crate) fn check_entry(
    label: &str,
    value: &str,
    caret: u32,
    max_length: u32,
    error: Option<&str>,
) -> Result<(), EntryProblem> {
    if !valid_text(label) {
        return Err(EntryProblem::Label);
    }
    if max_length == 0 || max_length > MAX_ENTRY_LENGTH {
        return Err(EntryProblem::MaxLength);
    }
    if value.len() > MAX_ENTRY_BYTES || length(value) > max_length {
        return Err(EntryProblem::TooLong);
    }
    if value.chars().any(is_line_break) {
        return Err(EntryProblem::Value);
    }
    if !entry_boundaries(value).contains(&caret) {
        return Err(EntryProblem::Caret);
    }
    if error.is_some_and(|error| !valid_text(error)) {
        return Err(EntryProblem::Error);
    }
    Ok(())
}

/// The text a text renderer draws for an unfocused entry:
/// `{label}{separator}{value}`, exactly as a [`crate::Widget::Text`]
/// holding it.
pub fn text_entry_text(separator: &str, label: &str, value: &str) -> String {
    format!("{label}{separator}{value}")
}

/// An edit of a text entry, made against one screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryIntent {
    pub screen_id: String,
    /// The revision shown when the edit was made, `None` for a document
    /// without revisions. Only [`CaretMove::To`] must match it: other edits
    /// are relative and compose on the host's echo of earlier ones.
    pub revision: Option<u64>,
    /// The widget ID of the text entry.
    pub widget: String,
    pub edit: TextEdit,
}

/// What an [`EntryIntent`] asks. Exhaustive: a host decides on each edit.
///
/// [`Self::Undo`], [`Self::Redo`] and the extending caret moves are those
/// of MUI-059's stage 2 (TA-24, TA-25), in the type from stage 1 so that
/// stage 2 breaks no host's `match` (TA-59): until then
/// [`Document::check_entry_intent`] refuses them
/// ([`IntentError::NotYetSupported`]), and no renderer sends them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEdit {
    /// Text typed, committed by an input method, or pasted: not empty, at
    /// most [`MAX_INSERT_BYTES`], no control, line or paragraph separator.
    /// Right-to-left text and bidirectional formatting characters are
    /// accepted (MUI-057). Into a text area (MUI-059), at most
    /// [`crate::MAX_AREA_INSERT_BYTES`], and LF is accepted (TA-11, TA-13).
    Insert(String),
    /// Remove the grapheme cluster before the caret.
    Backspace,
    /// Remove the grapheme cluster after the caret.
    Delete,
    /// Move the caret.
    Caret(CaretMove),
    /// Undo the last edit, from the host's history (TA-25). Stage 2:
    /// refused until then.
    Undo,
    /// Redo the edit last undone (TA-25). Stage 2: refused until then.
    Redo,
}

/// A caret move, by grapheme cluster.
///
/// The `Extend` moves and [`Self::SelectAll`] are those of MUI-059's stage
/// 2 (TA-24): they move the caret and keep the selection's anchor, and are
/// refused until then (TA-59).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretMove {
    Left,
    Right,
    /// The start of the value.
    Home,
    /// The end of the value.
    End,
    /// To this position, in scalar values, on a cluster boundary: a pointer
    /// press, or, in a text area, Up, Down, Page Up, Page Down and the
    /// visual line's ends, computed by the renderer from the frame shown
    /// (TA-21). Absolute, so bound to the revision shown.
    To(u32),
    /// Shift+Left: one cluster left, extending the selection. Stage 2.
    ExtendLeft,
    /// Shift+Right: one cluster right, extending the selection. Stage 2.
    ExtendRight,
    /// Primary+Shift+Home: to the start of the value, extending the
    /// selection. Stage 2.
    ExtendHome,
    /// Primary+Shift+End: to the end of the value, extending the
    /// selection. Stage 2.
    ExtendEnd,
    /// To this position, extending the selection: a pointer drag, or Shift
    /// with Up, Down or a visual line's end. Absolute and revision-bound,
    /// like [`Self::To`]. Stage 2.
    ExtendTo(u32),
    /// Select the whole value (Primary+A). Stage 2.
    SelectAll,
}

/// An edit applied to a value by [`TextEdit::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub value: String,
    pub caret: u32,
    /// Whether an insert was cut to fit `max_length` or [`MAX_ENTRY_BYTES`],
    /// or refused whole; the host then words why in the entry's `error`.
    pub clipped: bool,
}

/// The byte offset of scalar position `position` in `value`.
pub(crate) fn byte_at(value: &str, position: u32) -> usize {
    value
        .char_indices()
        .nth(position as usize)
        .map_or(value.len(), |(index, _)| index)
}

impl TextEdit {
    /// Apply this edit to `value` with its caret, as a host may, by grapheme
    /// cluster: an insert goes in at the caret and is cut at a cluster
    /// boundary so that the result holds at most `max_length` scalar values
    /// and [`MAX_ENTRY_BYTES`] bytes. A caret not on a boundary is first
    /// moved back to the one before it. The caret returned is always on a
    /// cluster boundary of the result, after the cluster an insert or a
    /// deletion joined (a combining mark, Hangul jamo, regional
    /// indicators). The text of an insert is taken as given: check the
    /// intent first.
    ///
    /// On [`Self::Undo`], [`Self::Redo`] and the extending caret moves it
    /// changes nothing, since the history and the selection are the
    /// host's (TA-59).
    pub fn apply(&self, value: &str, caret: u32, max_length: u32) -> Applied {
        if let Some((changed, caret)) = self.move_or_delete(value, caret) {
            return Applied {
                value: changed.unwrap_or_else(|| value.to_owned()),
                caret,
                clipped: false,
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
        let room_bytes = MAX_ENTRY_BYTES.saturating_sub(value.len());
        // Cut the insert between its grapheme clusters, so that a cluster
        // is kept whole or not at all.
        let (mut kept, mut kept_chars, mut fits) = (0usize, 0u32, true);
        for cluster in text.graphemes(true) {
            let chars = cluster.chars().count() as u32;
            if kept_chars + chars > room_chars || kept + cluster.len() > room_bytes {
                fits = false;
                break;
            }
            kept += cluster.len();
            kept_chars += chars;
        }
        let result = format!("{}{}{}", &value[..at], &text[..kept], &value[at..]);
        let mut new_caret = caret + kept_chars;
        // The insert may join the cluster after the caret (a
        // combining mark typed before one): keep the caret on a
        // boundary of the result.
        let after = entry_boundaries(&result);
        if !after.contains(&new_caret) {
            new_caret = after
                .iter()
                .copied()
                .find(|&boundary| boundary > new_caret)
                .unwrap_or_else(|| length(&result));
        }
        Applied {
            value: result,
            caret: new_caret,
            clipped: !fits,
        }
    }

    /// Every edit but an insert, by grapheme cluster: the new value when it
    /// changed, and the new caret, always on a cluster boundary of the
    /// result; `None` for an insert. A caret not on a boundary is first
    /// moved back to the one before it. The stage 2 edits change nothing.
    pub(crate) fn move_or_delete(&self, value: &str, caret: u32) -> Option<(Option<String>, u32)> {
        if matches!(self, Self::Insert(_)) {
            return None;
        }
        if self.is_stage_two() {
            return Some((None, caret));
        }
        let boundaries = entry_boundaries(value);
        let caret = boundaries
            .iter()
            .copied()
            .take_while(|&boundary| boundary <= caret)
            .last()
            .unwrap_or(0);
        let index = boundaries.iter().position(|&b| b == caret).unwrap_or(0);
        let end = boundaries.last().copied().unwrap_or(0);
        let moved = |caret| Some((None, caret));
        match self {
            Self::Caret(CaretMove::Left) => moved(boundaries[index.saturating_sub(1)]),
            Self::Caret(CaretMove::Right) => {
                moved(boundaries.get(index + 1).copied().unwrap_or(end))
            }
            Self::Caret(CaretMove::Home) => moved(0),
            Self::Caret(CaretMove::End) => moved(end),
            Self::Caret(CaretMove::To(position)) => {
                let nearest = boundaries
                    .iter()
                    .copied()
                    .min_by_key(|boundary| boundary.abs_diff(*position))
                    .unwrap_or(0);
                moved(nearest)
            }
            Self::Backspace | Self::Delete => {
                let (from, to) = if matches!(self, Self::Backspace) {
                    match index.checked_sub(1) {
                        Some(before) => (boundaries[before], caret),
                        None => return moved(caret),
                    }
                } else {
                    match boundaries.get(index + 1) {
                        Some(&after) => (caret, after),
                        None => return moved(caret),
                    }
                };
                let (start, stop) = (byte_at(value, from), byte_at(value, to));
                let result = format!("{}{}", &value[..start], &value[stop..]);
                // The parts the removed cluster separated may join into one
                // (a combining mark after a line feed, Hangul jamo, a
                // regional indicator): keep the caret on a boundary of the
                // result, after that cluster, as an insert does.
                let after = entry_boundaries(&result);
                let caret = if after.contains(&from) {
                    from
                } else {
                    after
                        .iter()
                        .copied()
                        .find(|&boundary| boundary > from)
                        .unwrap_or_else(|| length(&result))
                };
                Some((Some(result), caret))
            }
            // Handled above.
            Self::Insert(_)
            | Self::Undo
            | Self::Redo
            | Self::Caret(
                CaretMove::ExtendLeft
                | CaretMove::ExtendRight
                | CaretMove::ExtendHome
                | CaretMove::ExtendEnd
                | CaretMove::ExtendTo(_)
                | CaretMove::SelectAll,
            ) => moved(caret),
        }
    }
}

impl Document {
    /// Check an entry intent against this document, the one shown: the same
    /// screen, an enabled [`Widget::TextEntry`] or [`Widget::TextArea`]
    /// with this ID, and an edit it can take. A relative edit made on an
    /// earlier revision of the same screen is accepted, since it composes
    /// on the host's echo of earlier edits; [`CaretMove::To`] must match
    /// the revision shown. It does not check that the result fits
    /// `max_length`, or `max_lines` for an area: the host clips or refuses,
    /// and says why in `error`.
    ///
    /// An insert into a text area may hold LF, and up to
    /// [`crate::MAX_AREA_INSERT_BYTES`] (TA-11, TA-13). The edits of
    /// MUI-059's stage 2 ([`TextEdit::is_stage_two`]: undo, redo and the
    /// extending caret moves) are refused, in a text area as in a text
    /// entry, with [`IntentError::NotYetSupported`] (TA-59).
    pub fn check_entry_intent(&self, intent: &EntryIntent) -> Result<(), IntentError> {
        if intent.screen_id != self.screen_id() {
            return Err(IntentError::StaleScreen);
        }
        let widget = self
            .entries()
            .into_iter()
            .chain(self.footer_entries())
            .map(|entry| entry.widget)
            .find(|widget| {
                matches!(widget, Widget::TextEntry { .. } | Widget::TextArea { .. })
                    && widget.id() == intent.widget
            })
            .ok_or(IntentError::UnknownWidget)?;
        let (value, enabled, area): (&str, bool, bool) = match widget {
            Widget::TextEntry { value, enabled, .. } => (value, *enabled, false),
            Widget::TextArea { value, enabled, .. } => (value, *enabled, true),
            _ => return Err(IntentError::UnknownWidget),
        };
        if !enabled {
            return Err(IntentError::Disabled);
        }
        if intent.edit.is_stage_two() {
            return Err(IntentError::NotYetSupported);
        }
        match &intent.edit {
            TextEdit::Insert(text) => {
                let refused = if area {
                    text.len() > crate::MAX_AREA_INSERT_BYTES
                        || text.chars().any(crate::area::refused_in_area_insert)
                } else {
                    text.len() > MAX_INSERT_BYTES || text.chars().any(refused_in_insert)
                };
                if text.is_empty() || refused {
                    return Err(IntentError::InvalidText);
                }
            }
            TextEdit::Caret(CaretMove::To(position)) => {
                if intent.revision != self.revision() {
                    return Err(IntentError::StaleRevision);
                }
                if !crate::area::is_cluster_boundary(value, *position) {
                    return Err(IntentError::InvalidCaret);
                }
            }
            TextEdit::Backspace | TextEdit::Delete | TextEdit::Caret(_) => {}
            TextEdit::Undo | TextEdit::Redo => return Err(IntentError::NotYetSupported),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
