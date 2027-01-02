//! Presentation choices shared by the document renderers (MUI-023).
//!
//! Public text in both directions (MUI-057): each text field is prepared
//! by [`manyui_cli::bidi`], its controls escaped and the field isolated,
//! rows are laid out and wrapped in logical order, then each drawn line is
//! reordered to visual order, its bidirectional formatting characters left
//! out once applied. In a right-to-left document, each line is reordered
//! as a right-to-left paragraph and drawn against the right edge, so that
//! the layout is mirrored (UT-20). A private view keeps its text as before
//! and refuses controls and bidirectional formatting characters (UT-15).
use std::borrow::Cow;
use std::fmt::Write;
use std::ops::Range;

use crate::{keys, KeyInput, RenderError};
use manyui_cli::bidi;
use manyui_core::{
    Direction, Document, Entry, Exposed, FieldValue, Labels, LinkTarget, PrivateView, Widget,
};
use ratatui::style::{Color, Modifier, Style};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Text the Linux console font can draw: typographic quotes, dashes,
/// ellipsis and no-break or thin spaces become ASCII; any other character
/// from U+0100 upward becomes `?`.
pub fn console_safe(text: &str) -> String {
    console_map(text, false, Missing::Char('?'))
}

/// What [`MissingGlyphs::Refuse`] puts in place of a character the console
/// font cannot draw, before the frame is refused.
const MISSING: char = '\u{FFFD}';

/// What becomes of a character the console font cannot draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Missing {
    /// This character instead.
    Char(char),
    /// Its escape, `<U+XXXX>` ([`MissingGlyphs::Escape`]).
    Escape,
}

/// [`console_safe`], except that each bidirectional formatting character is
/// kept when `keep_bidi`, to be applied and never drawn (MUI-057), and that
/// a character the font cannot draw becomes `missing`.
fn console_map(text: &str, keep_bidi: bool, missing: Missing) -> String {
    let mut safe = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => safe.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => safe.push('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => safe.push('-'),
            '\u{2026}' => safe.push_str("..."),
            '\u{00A0}' | '\u{202F}' | '\u{2009}' => safe.push(' '),
            c if u32::from(c) < 0x100 => safe.push(c),
            c if keep_bidi && manyui_core::is_bidi_control(c) => safe.push(c),
            c => match missing {
                Missing::Char(missing) => safe.push(missing),
                Missing::Escape => {
                    let _ = write!(safe, "<U+{:04X}>", u32::from(c));
                }
            },
        }
    }
    safe
}

/// The terminal columns `text` takes as Ratatui draws it, one grapheme
/// cluster after another: a bidirectional formatting character takes none.
/// The same as its width for text without a right-to-left ligature.
pub(crate) fn drawn_width(text: &str) -> usize {
    // Printable ASCII: one column per character, each its own cluster.
    if text.bytes().all(|byte| (0x20..0x7f).contains(&byte)) {
        return text.len();
    }
    clusters_width(text)
}

/// [`drawn_width`], cluster by cluster.
fn clusters_width(text: &str) -> usize {
    text.graphemes(true).map(UnicodeWidthStr::width).sum()
}

/// Whether [`console_safe`] keeps the character unchanged. Lets on-screen-only
/// text be checked without building a copy of it.
fn console_unchanged(c: char) -> bool {
    u32::from(c) < 0x100 && c != '\u{00A0}'
}

/// The 16 colours of a Linux virtual console, with their VGA values.
const CONSOLE: [(Color, [u8; 3]); 16] = [
    (Color::Black, [0x00, 0x00, 0x00]),
    (Color::Red, [0xaa, 0x00, 0x00]),
    (Color::Green, [0x00, 0xaa, 0x00]),
    (Color::Yellow, [0xaa, 0x55, 0x00]),
    (Color::Blue, [0x00, 0x00, 0xaa]),
    (Color::Magenta, [0xaa, 0x00, 0xaa]),
    (Color::Cyan, [0x00, 0xaa, 0xaa]),
    (Color::Gray, [0xaa, 0xaa, 0xaa]),
    (Color::DarkGray, [0x55, 0x55, 0x55]),
    (Color::LightRed, [0xff, 0x55, 0x55]),
    (Color::LightGreen, [0x55, 0xff, 0x55]),
    (Color::LightYellow, [0xff, 0xff, 0x55]),
    (Color::LightBlue, [0x55, 0x55, 0xff]),
    (Color::LightMagenta, [0xff, 0x55, 0xff]),
    (Color::LightCyan, [0x55, 0xff, 0xff]),
    (Color::White, [0xff, 0xff, 0xff]),
];

/// The console colour nearest to `#rrggbb`; `None` for anything else.
pub fn nearest(hex: &str) -> Option<Color> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
    let channel = |i: usize| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok();
    let rgb = [channel(0)?, channel(2)?, channel(4)?];
    CONSOLE
        .iter()
        .min_by_key(|(_, c)| {
            c.iter()
                .zip(rgb)
                .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
                .sum::<i32>()
        })
        .map(|(color, _)| *color)
}

/// Styles for the focused choice, warnings and the frame. Every style keeps
/// a non-colour cue: bold, reverse video or the focus marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub selected: Style,
    pub warning: Style,
    pub border: Style,
}

impl Theme {
    /// Attributes only, for monochrome terminals.
    pub fn plain() -> Self {
        let bold = Style::default().add_modifier(Modifier::BOLD);
        Self {
            selected: bold.add_modifier(Modifier::REVERSED),
            warning: bold,
            border: Style::default(),
        }
    }

    /// Application colour tokens (`#rrggbb`) mapped to the console colours.
    /// An unusable token falls back to the plain attributes.
    pub fn from_tokens(accent: &str, on_accent: &str, warning: &str) -> Self {
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let selected = match (nearest(accent), nearest(on_accent)) {
            (Some(bg), Some(fg)) => bold.bg(bg).fg(fg),
            _ => bold.add_modifier(Modifier::REVERSED),
        };
        Self {
            selected,
            warning: nearest(warning).map_or(bold, |c| bold.fg(c)),
            border: nearest(accent).map_or(Style::default(), |c| Style::default().fg(c)),
        }
    }
}

/// What the console profile does with text its font cannot draw (UT-14,
/// UT-14a).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MissingGlyphs {
    /// Draw a visible replacement: `?` for a character, as
    /// [`console_safe`] does, and one placeholder naming the script and the
    /// grapheme clusters for each run of Hebrew, Arabic or another
    /// right-to-left script, such as `[Arabic, 12]` (UT-32).
    #[default]
    Replace,
    /// Refuse the frame with [`RenderError::MissingGlyph`] before anything
    /// is drawn, so that two different names never look alike: for a
    /// destructive confirmation, which a host then shows otherwise.
    Refuse,
    /// Write each scalar value the font cannot draw as its visible escape,
    /// in the notation of `escape_controls`: `<U+7167>`, ASCII and always
    /// drawable (UT-14b). Scalar values are escaped one by one, never by
    /// cluster, and a right-to-left run in logical order, instead of a
    /// placeholder, so that two different names never look alike and the
    /// screen is still shown: for a destructive confirmation where no
    /// other interface remains. Widths and cuts count the escapes, and a
    /// cut never falls inside one. The transliterations of
    /// [`console_safe`] are kept; they are many to one (typographic quotes
    /// to `'` or `"`, dashes to `-`, no-break and thin spaces to a space),
    /// so texts that differ only by those still look alike. A private view
    /// still refuses (UT-15).
    Escape,
}

/// How a document is drawn. `Presentation::new` keeps choice IDs visible for
/// development; `Presentation::console` follows MUI-023.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presentation<'a> {
    pub labels: Labels<'a>,
    pub theme: Theme,
    /// Transliterate everything drawn for the Linux console font.
    pub console_font: bool,
    /// Show `(id)` after each choice label.
    pub choice_ids: bool,
    /// Prefix the focused choice with `> ` and the others with two spaces.
    pub focus_marker: bool,
    /// Surround the frame title with one space on each side.
    pub pad_title: bool,
    /// Draw the frame with `+`, `-` and `|` for terminals without UTF-8
    /// line drawing, such as many serial consoles.
    pub ascii_borders: bool,
    /// The terminal applies the bidirectional algorithm itself (UT-31):
    /// public text is drawn in logical order, its fields still prepared
    /// (controls escaped, overrides ended with their field), without
    /// reordering. Ratatui's cells cannot carry the isolates, so they are
    /// left out. Off by default: most terminals draw in logical order, and
    /// text is then drawn in visual order.
    pub terminal_bidi: bool,
    /// Text the console font cannot draw, with `console_font` (UT-14a).
    pub missing_glyphs: MissingGlyphs,
}

impl<'a> Presentation<'a> {
    pub fn new(labels: Labels<'a>) -> Self {
        Self {
            labels,
            theme: Theme {
                selected: Style::default().add_modifier(Modifier::REVERSED),
                ..Theme::plain()
            },
            console_font: false,
            choice_ids: true,
            focus_marker: false,
            pad_title: false,
            ascii_borders: false,
            terminal_bidi: false,
            missing_glyphs: MissingGlyphs::Replace,
        }
    }

    pub fn console(labels: Labels<'a>, theme: Theme) -> Self {
        Self {
            labels,
            theme,
            console_font: true,
            choice_ids: false,
            focus_marker: true,
            pad_title: true,
            ascii_borders: false,
            terminal_bidi: false,
            missing_glyphs: MissingGlyphs::Replace,
        }
    }

    /// The frame's line-drawing characters.
    pub(crate) fn border_set(&self) -> ratatui::symbols::border::Set {
        if self.ascii_borders {
            ratatui::symbols::border::Set {
                top_left: "+",
                top_right: "+",
                bottom_left: "+",
                bottom_right: "+",
                vertical_left: "|",
                vertical_right: "|",
                horizontal_top: "-",
                horizontal_bottom: "-",
            }
        } else {
            ratatui::symbols::border::PLAIN
        }
    }

    /// Public text as the console font draws it: as [`console_safe`] gives
    /// it, bidirectional formatting characters kept to be applied.
    pub(crate) fn text(&self, text: &str) -> String {
        if self.console_font {
            console_map(text, true, self.missing())
        } else {
            text.to_owned()
        }
    }

    /// What replaces a character the console font cannot draw.
    fn missing(&self) -> Missing {
        match self.missing_glyphs {
            MissingGlyphs::Replace => Missing::Char('?'),
            MissingGlyphs::Refuse => Missing::Char(MISSING),
            MissingGlyphs::Escape => Missing::Escape,
        }
    }
}

/// How the text of one document is drawn: public text as MUI-057 has it, or
/// a private view's text as before it (UT-15), refused by the renderer when
/// it holds a control or a bidirectional formatting character.
#[derive(Clone, Copy)]
pub(crate) struct Shown<'d> {
    /// The document, for its base direction and literal marks (UT-05,
    /// UT-13); `None` for a private view.
    document: Option<&'d Document>,
    /// A line feed breaks the row (paged views); otherwise it is escaped.
    breaks: bool,
    console: bool,
    missing: Missing,
    missing_glyphs: MissingGlyphs,
    terminal_bidi: bool,
    /// The input whose receivable shortcuts are shown beside their actions
    /// (MUI-068 MK-19); `None` shows none, as for a renderer that decodes
    /// no shortcut.
    hints: Option<KeyInput>,
}

impl<'d> Shown<'d> {
    /// `document`'s text, private when `view` is given.
    pub(crate) fn new(
        document: &'d Document,
        view: Option<&PrivateView>,
        presentation: &Presentation<'_>,
        breaks: bool,
    ) -> Self {
        match view {
            Some(_) => Self::private(presentation, breaks),
            None => Self {
                document: Some(document),
                ..Self::as_presented(presentation, breaks)
            },
        }
    }

    /// A private view's text, drawn as before MUI-057; a character the
    /// console font cannot draw refuses the frame whatever the presentation
    /// asks, and is never replaced or shown as a placeholder (UT-15,
    /// Installer's review): a recovery key with one character replaced is a
    /// wrong key that looks right.
    pub(crate) fn private(presentation: &Presentation<'_>, breaks: bool) -> Self {
        Self {
            missing: Missing::Char(MISSING),
            missing_glyphs: MissingGlyphs::Refuse,
            ..Self::as_presented(presentation, breaks)
        }
    }

    /// Text drawn as before MUI-057, a missing glyph as the presentation
    /// asks.
    fn as_presented(presentation: &Presentation<'_>, breaks: bool) -> Self {
        Self {
            document: None,
            breaks,
            console: presentation.console_font,
            missing: presentation.missing(),
            missing_glyphs: presentation.missing_glyphs,
            terminal_bidi: presentation.terminal_bidi,
            hints: None,
        }
    }

    /// The same text, with the hints of the shortcuts `hints` receives.
    pub(crate) fn with_hints(self, hints: Option<KeyInput>) -> Self {
        Self { hints, ..self }
    }

    /// The hint of the shortcut of the action `choice`, with the key names
    /// of `labels`, when the input receives it and it acts on this document
    /// (MUI-061 IA-16, IA-17, MUI-068 MK-12, MK-19): never in a private
    /// view, and never for a key that would not act.
    pub(crate) fn hint(&self, choice: &str, labels: &Labels<'_>) -> Option<String> {
        let (document, input) = (self.document?, self.hints?);
        let shortcut = document.shortcut(choice)?;
        if !keys::acts(input, document, &shortcut) {
            return None;
        }
        keys::shortcut_hint(&shortcut, labels)
    }

    /// The hint of the focus shortcut of `widget`, a text entry, text
    /// area, tree, table or tiles, with the key names of `labels`, when the
    /// input receives it and the screen binds it (MUI-061 IA-18f, IA-18g,
    /// MUI-068 MK-12, MK-19): never in a private view, and never where no
    /// command acts (MK-06).
    pub(crate) fn focus_hint(&self, widget: &str, labels: &Labels<'_>) -> Option<String> {
        let (document, input) = (self.document?, self.hints?);
        let shortcut = document.focus_shortcut(widget)?;
        if !keys::acts(input, document, &shortcut) {
            return None;
        }
        keys::shortcut_hint(&shortcut, labels)
    }

    /// Public text, prepared and reordered.
    pub(crate) fn public(&self) -> bool {
        self.document.is_some()
    }

    /// The direction each drawn line takes as a paragraph: the document's
    /// base direction for public text, left to right in a private view.
    fn base(&self) -> Direction {
        self.document
            .map_or(Direction::Ltr, |document| document.base_direction())
    }

    /// Public text of a right-to-left document: each line is reordered as
    /// a right-to-left paragraph and drawn against the right edge, so that
    /// the layout is mirrored (UT-20).
    pub(crate) fn rtl(&self) -> bool {
        self.base() == Direction::Rtl
    }

    /// Whether the host marks widget `id` literal (UT-13).
    pub(crate) fn literal(&self, id: &str) -> bool {
        self.document
            .is_some_and(|document| document.is_literal(id))
    }

    fn field_of(&self, literal: bool) -> Option<bidi::Field> {
        self.document.map(|document| bidi::Field {
            base: document.base_direction(),
            literal,
            breaks: self.breaks,
            placeholders: self.console && self.missing_glyphs == MissingGlyphs::Replace,
            escapes: self.console && self.missing_glyphs == MissingGlyphs::Escape,
        })
    }

    /// One text field as drawn, in logical order (`bidi::prepare`); as
    /// given in a private view.
    pub(crate) fn field<'t>(&self, text: &'t str, literal: bool) -> Cow<'t, str> {
        match self.field_of(literal) {
            Some(field) => bidi::prepare(text, field),
            None => Cow::Borrowed(text),
        }
    }

    /// [`Shown::field`], and where byte `mark` of `text` is drawn in it.
    pub(crate) fn field_marked<'t>(
        &self,
        text: &'t str,
        literal: bool,
        mark: usize,
    ) -> (Cow<'t, str>, usize) {
        match self.field_of(literal) {
            Some(field) => bidi::prepare_marked(text, field, mark),
            None => (Cow::Borrowed(text), mark),
        }
    }

    /// The direction of `line`, one logical line of a field, as
    /// [`Shown::field`] would draw it whole: by its first strong character,
    /// else the screen's (UAX #9 P2, P3); `None` in a private view, which
    /// is drawn as given.
    pub(crate) fn line_direction(&self, line: &str, literal: bool) -> Option<Direction> {
        self.field_of(literal)
            .map(|field| bidi::field_direction(line, field))
    }

    /// [`Shown::field_marked`] for a part of a logical line, one row of a
    /// wrapped text area, drawn in that line's `direction`
    /// ([`Shown::line_direction`]) rather than by its own first strong
    /// character.
    pub(crate) fn field_marked_in<'t>(
        &self,
        text: &'t str,
        literal: bool,
        direction: Option<Direction>,
        mark: usize,
    ) -> (Cow<'t, str>, usize) {
        match (self.field_of(literal), direction) {
            (Some(field), Some(direction)) => bidi::prepare_marked_in(text, field, direction, mark),
            _ => self.field_marked(text, literal, mark),
        }
    }

    /// The text of a row through the console font, when the presentation
    /// has it; a private view's as [`console_safe`] gives it, except that a
    /// character the font cannot draw is left for [`Shown::check`] to
    /// refuse.
    pub(crate) fn console(&self, text: &str) -> String {
        if self.console {
            console_map(text, self.public(), self.missing)
        } else {
            text.to_owned()
        }
    }

    /// `title`, a document's title, as drawn, in logical order: one line,
    /// a line feed escaped.
    pub(crate) fn title(&self, title: &str, pad: bool) -> String {
        let one_line = Self {
            breaks: false,
            ..*self
        };
        let title = self.console(&one_line.field(title, false));
        if pad {
            format!(" {title} ")
        } else {
            title
        }
    }

    /// The line `range` of `text`, a row's text, as drawn: in visual order,
    /// a paragraph of the document's direction, or in logical order for a
    /// terminal that reorders (UT-31), without bidirectional formatting
    /// characters; borrowed in a private view.
    pub(crate) fn drawn<'t>(&self, text: &'t str, range: Range<usize>) -> Cow<'t, str> {
        if !self.public() {
            Cow::Borrowed(&text[range])
        } else if self.terminal_bidi {
            bidi::logical(&text[range])
        } else {
            bidi::visual_slice_in(text, range, self.base())
        }
    }

    /// [`Shown::drawn`], and the offset in the line drawn of the grapheme
    /// cluster that starts at byte `at` of `text`, if it is drawn there.
    pub(crate) fn drawn_at<'t>(
        &self,
        text: &'t str,
        range: Range<usize>,
        at: usize,
    ) -> (Cow<'t, str>, Option<usize>) {
        let inside = (range.start..range.end).contains(&at);
        if !self.public() {
            return (
                Cow::Borrowed(&text[range.clone()]),
                inside.then(|| at - range.start),
            );
        }
        if self.terminal_bidi {
            let mut drawn = String::with_capacity(range.len());
            let mut found = None;
            for (offset, c) in text[range.clone()].char_indices() {
                if range.start + offset == at {
                    found = Some(drawn.len());
                }
                if !manyui_core::is_bidi_control(c) {
                    drawn.push(c);
                }
            }
            return (Cow::Owned(drawn), found.filter(|_| inside));
        }
        let (drawn, map) = bidi::visual_map_in(text, range, self.base());
        let found = map
            .iter()
            .find(|(logical, _)| *logical == at)
            .map(|(_, offset)| *offset);
        (Cow::Owned(drawn), found)
    }

    /// Refuse text holding a character the console font cannot draw, when
    /// the presentation asks so (`MissingGlyphs::Refuse`).
    pub(crate) fn check(&self, text: &str) -> Result<(), RenderError> {
        if self.console && self.missing_glyphs == MissingGlyphs::Refuse && text.contains(MISSING) {
            Err(RenderError::MissingGlyph)
        } else {
            Ok(())
        }
    }
}

/// Width of a progress bar: ASCII `#` done and `.` remaining, readable
/// without colour.
const PROGRESS_CELLS: usize = 20;

#[derive(Clone, Copy)]
pub(crate) enum RowKind<'a> {
    Normal,
    /// Secondary text, drawn dim.
    Muted,
    Warning,
    Choice {
        enabled: bool,
    },
    /// A tree or table row, focusable through its item ID.
    Item,
    /// The full text of the focused row when it was cut to fit, which a
    /// paged view pins on screen (MUI-031).
    Detail,
    /// A treemap, drawn as a block of cells by a paged view; `selected` is
    /// the tile drawn selected.
    Tiles {
        widget: &'a str,
        tiles: &'a [manyui_core::Tile],
        selected: Option<&'a str>,
    },
    /// Text shown on screen only: bold, never transliterated or altered.
    OnScreen,
    /// A QR module matrix shown on screen only; the row's text is the public
    /// fallback drawn when the matrix does not fit.
    Matrix {
        width: usize,
        modules: &'a [bool],
    },
    /// The focused text entry (MUI-048), drawn as `Normal` except for the
    /// cell at its caret, in reverse video: `caret` is its byte offset in
    /// the row's text, at the end of it when the caret is after the value.
    Entry {
        caret: usize,
    },
    /// A text area's rows (MUI-059): laid out, given a height and scrolled
    /// by a paged view ([`crate::area::area_lines`]). Its text is empty:
    /// its label and error are rows of their own (TA-61). `focused` when
    /// it has the focus, enabled.
    Area {
        widget: &'a str,
        value: &'a str,
        caret: u32,
        max_lines: u32,
        literal: bool,
        focused: bool,
        depth: usize,
    },
    /// The title of a layout region (MUI-070): its group's label, drawn as
    /// a group's heading; the region that holds the focus is marked by its
    /// title between brackets, in reverse video, never by colour alone and
    /// never with the choice marker `> ` (LR-25).
    Region {
        focused: bool,
    },
    /// A tree or table row not formatted yet (MUI-026): row `row` of the
    /// collection `at` of a [`Deferred`] list, drawn as an `Item` once a
    /// page shows it ([`Deferred::text`]). Its text is empty, and it is
    /// exactly one line: see [`shown_rows_in`].
    Deferred {
        at: usize,
        row: usize,
    },
}

/// What has focus on a screen: a choice, a row of a tree or table, or a
/// text entry. Choice IDs and item IDs never mix: a row is never selected
/// as a choice.
///
/// More variants may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus<'a> {
    Choice(&'a str),
    Item {
        widget: &'a str,
        item: &'a str,
    },
    /// An enabled text entry, by widget ID (MUI-048), or an enabled text
    /// area (MUI-059): its caret is drawn in reverse video, and a paged view
    /// places the terminal's cursor there.
    Entry(&'a str),
}

/// One logical row before wrapping. Not `Clone` or `Debug`, since it may hold
/// on-screen-only text; that text is zeroized when the row is dropped.
pub(crate) struct Row<'a> {
    pub text: String,
    pub choice: Option<&'a str>,
    /// A tree or table row: its widget and item IDs.
    pub item: Option<(&'a str, &'a str)>,
    pub kind: RowKind<'a>,
}

impl Drop for Row<'_> {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.text);
    }
}

impl Row<'_> {
    pub fn selectable(&self) -> bool {
        matches!(self.kind, RowKind::Choice { enabled: true })
    }

    pub fn style(&self, presentation: &Presentation<'_>, focused: bool) -> Style {
        if focused {
            return presentation.theme.selected;
        }
        match self.kind {
            RowKind::Normal
            | RowKind::Item
            | RowKind::Deferred { .. }
            | RowKind::Detail
            | RowKind::Tiles { .. }
            | RowKind::Choice { enabled: true }
            | RowKind::Matrix { .. }
            | RowKind::Entry { .. }
            | RowKind::Area { .. }
            | RowKind::Region { focused: false } => Style::default(),
            RowKind::Region { focused: true } => Style::default().add_modifier(Modifier::REVERSED),
            RowKind::Warning => presentation.theme.warning,
            RowKind::OnScreen => Style::default().add_modifier(Modifier::BOLD),
            RowKind::Muted | RowKind::Choice { enabled: false } => {
                Style::default().add_modifier(Modifier::DIM)
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// The rows of trees and tables formatted on this thread (tests only).
    pub(crate) static LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Whether rows may be deferred, so that tests compare frames drawn
    /// with and without deferring (tests only).
    pub(crate) static DEFER: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The rows of a tree or table whose formatting waits until a page shows
/// them (MUI-026): measured once, then only the rows drawn are laid out,
/// so that the cost of a frame does not grow with the rows held.
pub(crate) struct Deferred {
    /// The widget as laid out: public text, prepared.
    copy: Widget,
    plan: manyui_core::CollectionPlan,
    indent: String,
}

impl Deferred {
    /// The text of row `row`, exactly as [`shown_rows`] gives it.
    pub(crate) fn text(&self, row: usize, shown: &Shown<'_>) -> Option<String> {
        let line = self.plan.row_line(&self.copy, row)?;
        #[cfg(test)]
        LAID_OUT.with(|count| count.set(count.get() + 1));
        let text = bidi::marker_inside(&line.text, '~');
        Some(shown.console(&format!("{}{text}", self.indent)))
    }
}

/// Whether `cell`, a cell as laid out, is measured alone exactly as it is
/// drawn among the others: no control (a line feed would break its row), no
/// character refused as missing, and a grapheme cluster boundary before it
/// and after each of its clusters, so that no part joins the space, the
/// padding or the cut marker beside it. Then a row of such cells is as wide
/// as the sum of its parts.
fn joins_nothing(cell: &str) -> bool {
    if cell.bytes().all(|byte| (0x20..0x7f).contains(&byte)) {
        return true;
    }
    if cell.chars().any(|c| c.is_control() || c == MISSING) {
        return false;
    }
    let after_space = format!(" {cell}");
    if after_space.graphemes(true).next() != Some(" ") {
        return false;
    }
    // A cluster ending in a prepended character would join what follows.
    cell.graphemes(true)
        .all(|cluster| match cluster.chars().next_back() {
            Some(last) if !last.is_ascii() => {
                let mut pair = String::with_capacity(last.len_utf8() + 1);
                pair.push(last);
                pair.push('~');
                pair.graphemes(true).count() == 2
            }
            _ => true,
        })
}

/// The cells of row `index` of a tree or table.
fn cells_at(widget: &Widget, index: usize) -> Option<&[String]> {
    match widget {
        Widget::Tree { rows, .. } => rows.get(index).map(|row| row.cells.as_slice()),
        Widget::Table { rows, .. } => rows.get(index).map(|row| row.cells.as_slice()),
        _ => None,
    }
}

/// The cells of a tree or table row.
fn row_cells<'a>(widget: &'a Widget, item: &str) -> Option<&'a [String]> {
    match widget {
        Widget::Tree { rows, .. } => rows
            .iter()
            .find(|row| row.id == item)
            .map(|row| row.cells.as_slice()),
        Widget::Table { rows, .. } => rows
            .iter()
            .find(|row| row.id == item)
            .map(|row| row.cells.as_slice()),
        _ => None,
    }
}

/// The pieces of a text, for wrapping: an escape of untrusted text whole
/// (`<…>` or `<<`, MUI-046) when `escaped`, else one grapheme cluster.
fn tokens(text: &str, escaped: bool) -> Vec<&str> {
    let mut result = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let size = if escaped && rest.starts_with("<<") {
            2
        } else if escaped && rest.starts_with('<') {
            rest.find('>').map_or(rest.len(), |close| close + 1)
        } else {
            unicode_segmentation::UnicodeSegmentation::graphemes(rest, true)
                .next()
                .map_or(rest.len(), str::len)
        };
        result.push(&rest[..size]);
        rest = &rest[size..];
    }
    result
}

/// `tokens` packed into lines at most `room` wide, never splitting one, or
/// `None` if one is wider than `room`. At least one line, maybe empty.
fn pack(tokens: &[&str], room: usize, width: fn(&str) -> usize) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for token in tokens {
        let size = width(token);
        if size > room {
            return None;
        }
        if used + size > room {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        line.push_str(token);
        used += size;
    }
    lines.push(line);
    Some(lines)
}

/// Rows of prepared text cut from one text (MUI-057), each closing the
/// isolates and embeddings it leaves open and the next opening them again,
/// so that each row is drawn in visual order on its own.
pub(crate) fn balance(lines: Vec<String>) -> Vec<String> {
    let mut open = String::new();
    lines
        .into_iter()
        .map(|line| {
            let whole = format!("{open}{line}");
            open = bidi::reopen(&whole);
            bidi::balanced(&whole)
        })
        .collect()
}

/// A line of a tree or table, or a row deferred (see [`shown_rows_in`]).
enum Laid<'w> {
    Line(manyui_core::CollectionLine<'w>),
    Deferred { at: usize, row: usize },
}

/// The row above a tree, table or tiles `widget` that shows its focus
/// shortcut's hint, `(Ctrl+L)`, since the widget has no label to show it
/// beside (MUI-061 IA-18g); `None` without a hint to show.
fn focus_hint_row<'a>(
    shown: &Shown<'_>,
    widget: &str,
    labels: &Labels<'_>,
    indent: &str,
) -> Option<Row<'a>> {
    let hint = shown.focus_hint(widget, labels)?;
    Some(Row {
        text: shown.console(&format!("{indent}({})", shown.field(&hint, false))),
        choice: None,
        item: None,
        kind: RowKind::Normal,
    })
}

/// The item IDs of a tree's or table's rows, in order.
fn item_ids(widget: &Widget) -> Vec<&str> {
    match widget {
        Widget::Tree { rows, .. } => rows.iter().map(|row| row.id.as_str()).collect(),
        Widget::Table { rows, .. } => rows.iter().map(|row| row.id.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// The longest prefix of `text` at most `room` columns wide, cut between
/// grapheme clusters, so that no wide or combining sequence is split.
pub(crate) fn cut(text: &str, room: usize) -> String {
    let mut used = 0;
    let mut result = String::new();
    for grapheme in unicode_segmentation::UnicodeSegmentation::graphemes(text, true) {
        let size = UnicodeWidthStr::width(grapheme);
        if used + size > room {
            break;
        }
        used += size;
        result.push_str(grapheme);
    }
    result
}

/// The row that has focus; an absent choice or item is an error.
pub(crate) fn focus_index(
    rows: &[Row<'_>],
    focus: Option<Focus<'_>>,
) -> Result<Option<usize>, RenderError> {
    let Some(focus) = focus else {
        return Ok(None);
    };
    // A focused text entry is not a focused row: it may wrap, and it may be
    // in the footer. A paged view checks that it is drawn.
    if let Focus::Entry(_) = focus {
        return Ok(None);
    }
    // A selected tile has no line of its own: the block is drawn whole.
    if let Focus::Item { widget, item } = focus {
        let tile = rows.iter().any(|row| {
            matches!(row.kind, RowKind::Tiles { widget: w, selected: Some(s), .. } if w == widget && s == item)
        });
        if tile {
            return Ok(None);
        }
    }
    rows.iter()
        .position(|row| match focus {
            Focus::Choice(id) => row.choice == Some(id) && row.selectable(),
            Focus::Item { widget, item } => row.item == Some((widget, item)),
            Focus::Entry(_) => false,
        })
        .map(Some)
        .ok_or(RenderError::InvalidFocus)
}

/// Rows for displayed entries, their text as before MUI-057; `focus` only
/// changes the marker.
#[cfg(test)]
pub(crate) fn rows<'a>(
    entries: &[Entry<'a>],
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    view: Option<&'a PrivateView>,
    columns: usize,
    untrusted: &[(String, usize)],
) -> Result<Vec<Row<'a>>, RenderError> {
    let shown = Shown::as_presented(presentation, true);
    shown_rows(
        entries,
        presentation,
        focus,
        view,
        columns,
        untrusted,
        &shown,
    )
}

/// Rows for displayed entries; `focus` only changes the marker.
///
/// A slot takes its content from `view`; without one the document is refused
/// (`OnScreenOnly`). On-screen text that the console font cannot draw exactly
/// is refused rather than altered (`UnsupportedOnScreenText`): a recovery key
/// with a `?` in place of a character would be silently wrong.
/// `untrusted` is the document's untrusted columns
/// (`Document::untrusted_columns`, MUI-046).
///
/// Public text is shown as `shown` has it (MUI-057): each field prepared,
/// its controls escaped and the field isolated, in logical order, so that a
/// row is wrapped, then drawn line by line with [`Shown::drawn`]. The
/// application's labels are fields of their own.
pub(crate) fn shown_rows<'a>(
    entries: &[Entry<'a>],
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    view: Option<&'a PrivateView>,
    columns: usize,
    untrusted: &[(String, usize)],
    shown: &Shown<'_>,
) -> Result<Vec<Row<'a>>, RenderError> {
    shown_rows_in(
        entries,
        presentation,
        focus,
        view,
        columns,
        untrusted,
        shown,
        None,
    )
}

/// [`shown_rows`], the rows of a tree or table of public text deferred
/// into `deferred` when given (MUI-026): each such row is a
/// [`RowKind::Deferred`] without text, formatted only once a page shows it
/// ([`Deferred::text`]), so that what a frame lays out does not grow with
/// the rows held. A row is deferred only when it is exactly one line, as
/// it would be formatted: every row of its widget fits `columns` as the sum
/// of its parts ([`manyui_core::CollectionPlan::max_row_width`]), and none
/// of its cells joins what is beside it ([`joins_nothing`]), which also
/// keeps controls and missing glyphs to the rows checked as before. The
/// focused row, and the full text pinned for it, are formatted as before.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shown_rows_in<'a>(
    entries: &[Entry<'a>],
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    view: Option<&'a PrivateView>,
    columns: usize,
    untrusted: &[(String, usize)],
    shown: &Shown<'_>,
    mut deferred: Option<&mut Vec<Deferred>>,
) -> Result<Vec<Row<'a>>, RenderError> {
    #[cfg(test)]
    if !DEFER.with(std::cell::Cell::get) {
        deferred = None;
    }
    let focused_choice = match focus {
        Some(Focus::Choice(id)) => Some(id),
        _ => None,
    };
    let label_texts = bidi::LabelTexts::new(&presentation.labels, |text| {
        shown.field(text, false).into_owned()
    });
    let labels = &label_texts.labels();
    let mut result = Vec::with_capacity(entries.len());
    for entry in entries {
        let indent = "  ".repeat(entry.depth);
        // The host marks text literal (UT-13): shown, never applied.
        let literal = shown.literal(entry.widget.id());
        let field = |text: &str| -> String { shown.field(text, literal).into_owned() };
        if let Widget::Slot { id } = entry.widget {
            let content = view
                .and_then(|view| view.slot(id))
                .ok_or(RenderError::OnScreenOnly)?;
            result.push(match content.expose_for_display() {
                Exposed::Text(text) => {
                    if text.chars().any(|c| {
                        c.is_control()
                            || manyui_core::is_bidi_control(c)
                            || (presentation.console_font && !console_unchanged(c))
                    }) {
                        return Err(RenderError::UnsupportedOnScreenText);
                    }
                    // Exact capacity: growing would leave unzeroized copies.
                    let mut owned = String::with_capacity(indent.len() + text.len());
                    owned.push_str(&indent);
                    owned.push_str(text);
                    Row {
                        text: owned,
                        choice: None,
                        item: None,
                        kind: RowKind::OnScreen,
                    }
                }
                Exposed::Matrix {
                    width,
                    modules,
                    fallback,
                } => Row {
                    text: shown.console(&format!("{indent}{}", field(fallback))),
                    choice: None,
                    item: None,
                    kind: RowKind::Matrix { width, modules },
                },
            });
            continue;
        }
        // Tiles: one block, drawn by a paged view; focus on this widget
        // selects a tile, else the host's selection is shown.
        if let Widget::Tiles {
            id,
            tiles,
            selected,
            fallback,
            ..
        } = entry.widget
        {
            let chosen = match focus {
                Some(Focus::Item { widget, item }) if widget == id => Some(item),
                _ => selected.as_deref(),
            };
            if let Some(row) = focus_hint_row(shown, id, &presentation.labels, &indent) {
                result.push(row);
            }
            result.push(Row {
                text: shown.console(&format!("{indent}{}", field(fallback))),
                choice: None,
                item: None,
                kind: RowKind::Tiles {
                    widget: id,
                    tiles,
                    selected: chosen
                        .and_then(|item| tiles.iter().find(|tile| tile.id == item))
                        .map(|tile| tile.id.as_str()),
                },
            });
            continue;
        }
        // Public text is measured once through the console font.
        let width: fn(&str) -> usize = match (shown.public(), presentation.console_font) {
            (true, _) => drawn_width,
            (false, true) => |text| UnicodeWidthStr::width(console_safe(text).as_str()),
            (false, false) => UnicodeWidthStr::width,
        };
        // A text area (MUI-059 TA-50): its label, then its rows, laid out
        // by the paged view, indented under it, then its error exactly as
        // a warning. Marks are not drawn before stage 2: an area that holds
        // one refuses the frame, never drawn without them (TA-59).
        if let Widget::TextArea {
            id,
            label,
            value,
            caret,
            max_lines,
            enabled,
            error,
            marks,
            ..
        } = entry.widget
        {
            if !marks.is_empty() {
                return Err(RenderError::UnsupportedWidget);
            }
            let focused = matches!(focus, Some(Focus::Entry(widget)) if widget == id && *enabled);
            // Its focus shortcut beside its label (MUI-061 IA-18g).
            let hint = match shown.focus_hint(id, &presentation.labels) {
                Some(hint) => format!(" ({})", shown.field(&hint, false)),
                None => String::new(),
            };
            result.push(Row {
                text: shown.console(&format!(
                    "{indent}{}{hint}{}",
                    field(label),
                    bidi::trim_end(labels.separator)
                )),
                choice: None,
                item: None,
                kind: RowKind::Normal,
            });
            result.push(Row {
                text: String::new(),
                choice: None,
                item: None,
                kind: RowKind::Area {
                    widget: id,
                    value,
                    caret: *caret,
                    max_lines: *max_lines,
                    literal,
                    focused,
                    depth: entry.depth,
                },
            });
            if let Some(error) = error {
                let error = field(error);
                let text = if labels.warning.is_empty() {
                    format!("{indent}{error}")
                } else {
                    format!("{indent}{}{}{error}", labels.warning, labels.separator)
                };
                result.push(Row {
                    text: shown.console(&text),
                    choice: None,
                    item: None,
                    kind: RowKind::Warning,
                });
            }
            continue;
        }
        // A text entry (MUI-048): exactly as a text holding
        // `{label}{separator}{value}`, then its error exactly as a warning.
        // When focused, the row also knows where its caret is drawn.
        if let Widget::TextEntry {
            id,
            label,
            value,
            caret,
            enabled,
            error,
            ..
        } = entry.widget
        {
            let focused = matches!(focus, Some(Focus::Entry(widget)) if widget == id && *enabled);
            // Its focus shortcut beside its label (MUI-061 IA-18g), as part
            // of the label, so that the caret is placed after both.
            let hinted;
            let label = match shown.focus_hint(id, &presentation.labels) {
                Some(hint) => {
                    hinted = format!("{label} ({hint})");
                    &hinted
                }
                None => label,
            };
            let (text, kind) = if shown.public() {
                // One field on one line, a line feed escaped: the caret is
                // on its character as drawn, or after the field.
                let one_line = Shown {
                    breaks: false,
                    ..*shown
                };
                let separator = presentation.labels.separator;
                let whole = manyui_core::text_entry_text(separator, label, value);
                let at = value
                    .char_indices()
                    .nth(*caret as usize)
                    .map_or(value.len(), |(at, _)| at);
                let mark = label.len() + separator.len() + at;
                let (prepared, mark) = one_line.field_marked(&whole, literal, mark);
                let kind = if focused {
                    let lead = format!("{indent}{}", &prepared[..mark]);
                    RowKind::Entry {
                        caret: shown.console(&lead).len(),
                    }
                } else {
                    RowKind::Normal
                };
                (shown.console(&format!("{indent}{prepared}")), kind)
            } else {
                let text = manyui_core::text_entry_text(labels.separator, label, value);
                let kind = if focused {
                    // The text is transliterated character by character, so
                    // the drawn text before the caret is a prefix of the row.
                    let before: String = value.chars().take(*caret as usize).collect();
                    let lead = format!("{indent}{label}{}{before}", labels.separator);
                    RowKind::Entry {
                        caret: shown.console(&lead).len(),
                    }
                } else {
                    RowKind::Normal
                };
                (shown.console(&format!("{indent}{text}")), kind)
            };
            result.push(Row {
                text,
                choice: None,
                item: None,
                kind,
            });
            if let Some(error) = error {
                let error = field(error);
                let text = if labels.warning.is_empty() {
                    format!("{indent}{error}")
                } else {
                    format!("{indent}{}{}{error}", labels.warning, labels.separator)
                };
                result.push(Row {
                    text: shown.console(&text),
                    choice: None,
                    item: None,
                    kind: RowKind::Warning,
                });
            }
            continue;
        }
        // Untrusted text (MUI-043, MUI-046): apart under a heading with the
        // untrusted mark, each line escaped totally and wrapped here, never
        // inside an escape, every row after `| `, so that no row of it can
        // pass for the product's text.
        if let Widget::Untrusted { label, lines, .. } = entry.widget {
            result.push(Row {
                text: shown.console(&format!(
                    "{indent}{} ({}){}",
                    field(label),
                    labels.untrusted,
                    bidi::trim_end(labels.separator)
                )),
                choice: None,
                item: None,
                kind: RowKind::Normal,
            });
            let lead = format!("{indent}  | ");
            let room = columns.saturating_sub(width(&lead));
            for line in lines {
                let pieces = if shown.public() {
                    // Literal and isolated (UT-12), through the console
                    // font, then wrapped between escapes and placeholders.
                    let escaped = shown.console(&shown.field(line, true));
                    pack(&bidi::units(&escaped), room, width).map(balance)
                } else {
                    let escaped = manyui_core::escape_untrusted(line);
                    pack(&tokens(&escaped, true), room, width)
                };
                for piece in pieces.ok_or(RenderError::ContentDoesNotFit)? {
                    result.push(Row {
                        text: shown.console(&format!("{lead}{piece}")),
                        choice: None,
                        item: None,
                        kind: RowKind::Muted,
                    });
                }
            }
            continue;
        }
        // A tree or table: the rows of line mode (MUI-031), aligned by
        // terminal columns as drawn, the focused row marked `>`. It has no
        // label: its focus shortcut's hint is a row of its own above it
        // (MUI-061 IA-18g).
        if let Some(row) = focus_hint_row(shown, entry.widget.id(), &presentation.labels, &indent) {
            result.push(row);
        }
        let marked: Vec<usize> = untrusted
            .iter()
            .filter(|(widget, _)| widget == entry.widget.id())
            .map(|(_, column)| *column)
            .collect();
        let focused = match focus {
            Some(Focus::Item { widget, item }) if widget == entry.widget.id() => Some(item),
            _ => None,
        };
        // Public text: a copy holding every header, ancestor and cell as
        // drawn, through the console font, untrusted columns escaped as
        // literal ones are and their headers marked (MUI-057).
        let copy = match shown.document {
            Some(document) => bidi::collection(
                entry.widget,
                document,
                &shown.console(labels.untrusted),
                |text, literal| shown.console(&shown.field(text, literal)),
            ),
            None => None,
        };
        let core_untrusted: &[usize] = match copy {
            Some(_) => &[],
            None => &marked,
        };
        // Rows fit the width: a long name is cut, never refused, and a
        // public cut never falls inside an escape or a placeholder.
        let cut: fn(&str, usize) -> String = match (shown.public(), presentation.console_font) {
            (true, _) => |text, room| bidi::cut(text, room, drawn_width),
            (false, true) => |text, room| cut(&console_safe(text), room),
            (false, false) => cut,
        };
        let layout = manyui_core::CollectionLayout {
            marker: presentation.focus_marker,
            focused,
            width,
            fit: Some(manyui_core::Fit {
                columns: columns.saturating_sub(indent.len()),
                cut,
            }),
            untrusted: core_untrusted,
            untrusted_mark: labels.untrusted,
            direction: shown.base(),
            // A private view holds no icons (MUI-071 GV-38).
            icons: shown
                .document
                .map_or(&[], |document| document.icons(entry.widget.id())),
        };
        let laid_out = copy.as_ref().unwrap_or(entry.widget);
        // Public text, deferred when every row fits as its parts measure.
        let plan = match (&deferred, &copy) {
            (Some(_), Some(_)) => manyui_core::CollectionPlan::new(laid_out, &layout)
                .filter(|plan| indent.len() + plan.max_row_width() <= columns),
            _ => None,
        };
        let laid: Option<Vec<Laid<'_>>> = match &plan {
            Some(plan) => {
                let at = deferred.as_ref().map_or(0, |deferred| deferred.len());
                let ids = item_ids(entry.widget);
                let mut laid: Vec<Laid<'_>> = plan.head().into_iter().map(Laid::Line).collect();
                laid.reserve(plan.rows() + 1);
                for row in 0..plan.rows() {
                    let plain = focused != ids.get(row).copied()
                        && cells_at(laid_out, row)
                            .is_some_and(|cells| cells.iter().all(|cell| joins_nothing(cell)));
                    if plain {
                        laid.push(Laid::Deferred { at, row });
                    } else if let Some(line) = plan.row_line(laid_out, row) {
                        laid.push(Laid::Line(line));
                    }
                }
                laid.extend(plan.tail().map(Laid::Line));
                Some(laid)
            }
            None => manyui_core::collection_lines(laid_out, &layout)
                .map(|lines| lines.into_iter().map(Laid::Line).collect()),
        };
        if let Some(laid) = laid {
            let widget = entry.widget.id();
            // Lines hold the rows in order: their item IDs, borrowed from
            // the document.
            let mut items = item_ids(entry.widget).into_iter();
            for line in laid {
                let line = match line {
                    Laid::Line(line) => line,
                    Laid::Deferred { at, row } => {
                        result.push(Row {
                            text: String::new(),
                            choice: None,
                            item: items.next().map(|item| (widget, item)),
                            kind: RowKind::Deferred { at, row },
                        });
                        continue;
                    }
                };
                let item = line.item.and_then(|_| items.next());
                #[cfg(test)]
                if item.is_some() {
                    LAID_OUT.with(|count| count.set(count.get() + 1));
                }
                let text = if shown.public() {
                    // The cut marker at the cut field's logical end (UT-21).
                    bidi::marker_inside(&line.text, '~')
                } else {
                    Cow::Borrowed(line.text.as_str())
                };
                result.push(Row {
                    text: shown.console(&format!("{indent}{text}")),
                    choice: None,
                    item: item.map(|item| (widget, item)),
                    kind: if item.is_some() {
                        RowKind::Item
                    } else {
                        RowKind::Normal
                    },
                });
                // Rows cut alike must not be acted on unseen: the focused
                // one is also shown whole.
                if let (true, Some(item), Some(position)) = (line.cut, item, line.position) {
                    if focused == Some(item) {
                        let cells = row_cells(laid_out, item).unwrap_or_default();
                        if marked.is_empty() {
                            result.push(Row {
                                text: shown.console(&format!("{position}) {}", cells.join("  "))),
                                choice: None,
                                item: None,
                                kind: RowKind::Detail,
                            });
                        } else {
                            // Untrusted cells escaped, and wrapped here so
                            // that no escape is split across rows.
                            let lead = format!("{position}) ");
                            let room = columns.saturating_sub(width(&lead));
                            let lines = if copy.is_some() {
                                // Escaped in the copy already.
                                let mut pieces = Vec::new();
                                for (index, cell) in cells.iter().enumerate() {
                                    if index > 0 {
                                        pieces.extend(tokens("  ", false));
                                    }
                                    pieces.extend(bidi::units(cell));
                                }
                                pack(&pieces, room, width).map(balance)
                            } else {
                                let escaped: Vec<(String, bool)> = cells
                                    .iter()
                                    .enumerate()
                                    .map(|(index, cell)| {
                                        if marked.contains(&index) {
                                            (manyui_core::escape_untrusted(cell), true)
                                        } else {
                                            (cell.clone(), false)
                                        }
                                    })
                                    .collect();
                                let mut pieces = Vec::new();
                                for (index, (text, untrusted)) in escaped.iter().enumerate() {
                                    if index > 0 {
                                        pieces.extend(tokens("  ", false));
                                    }
                                    pieces.extend(tokens(text, *untrusted));
                                }
                                pack(&pieces, room, width)
                            };
                            let lines = lines.ok_or(RenderError::ContentDoesNotFit)?;
                            let blank = " ".repeat(width(&lead));
                            for (index, line) in lines.iter().enumerate() {
                                let start = if index == 0 { &lead } else { &blank };
                                result.push(Row {
                                    text: shown.console(&format!("{start}{line}")),
                                    choice: None,
                                    item: None,
                                    kind: RowKind::Detail,
                                });
                            }
                        }
                    }
                }
            }
            if let (Some(plan), Some(copy), Some(deferred)) = (plan, copy, deferred.as_mut()) {
                deferred.push(Deferred { copy, plan, indent });
            }
            continue;
        }
        result.push({
            let (text, choice, kind) = match entry.widget {
                Widget::Slot { .. } => unreachable!("handled above"),
                Widget::Tree { .. } | Widget::Table { .. } => unreachable!("handled above"),
                Widget::Tiles { .. } => unreachable!("handled above"),
                Widget::Untrusted { .. } => unreachable!("handled above"),
                Widget::TextEntry { .. } | Widget::TextArea { .. } => {
                    unreachable!("handled above")
                }
                // Console widgets (MUI-046), as in line mode. A critical
                // status is drawn like a warning; its tone is in the text.
                // Each piece is shown as a field, then the shared text is
                // built.
                Widget::Link { label, target, .. } => {
                    let target = match target {
                        LinkTarget::Route(to) => LinkTarget::Route(shown.field(to, false).into()),
                        LinkTarget::External(to) => {
                            LinkTarget::External(shown.field(to, false).into())
                        }
                    };
                    (
                        format!("{indent}{}", manyui_core::link_text(&field(label), &target)),
                        None,
                        RowKind::Normal,
                    )
                }
                Widget::Status {
                    label, value, tone, ..
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::status_text(&field(label), &field(value), *tone, labels)
                    ),
                    None,
                    if *tone == manyui_core::StatusTone::Critical {
                        RowKind::Warning
                    } else {
                        RowKind::Normal
                    },
                ),
                Widget::Filter {
                    label,
                    options,
                    selected,
                    ..
                } => {
                    let options: Vec<manyui_core::FilterOption> = options
                        .iter()
                        .map(|option| manyui_core::FilterOption {
                            id: option.id.clone(),
                            label: field(&option.label),
                        })
                        .collect();
                    (
                        format!(
                            "{indent}{}",
                            manyui_core::filter_text_with(
                                labels,
                                &field(label),
                                &options,
                                selected.as_deref()
                            )
                        ),
                        None,
                        RowKind::Normal,
                    )
                }
                Widget::Pager {
                    label,
                    previous,
                    next,
                    ..
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::pager_text(&field(label), *previous, *next)
                    ),
                    None,
                    RowKind::Normal,
                ),
                // The host's text equivalent, never the strokes (MUI-055).
                Widget::Drawing { name, text, .. } => (
                    format!(
                        "{indent}{}",
                        manyui_core::drawing_text(labels, &field(name), &field(text))
                    ),
                    None,
                    RowKind::Normal,
                ),
                // The host's text equivalent, never the traits (MUI-056).
                Widget::Instrument { name, text, .. } => (
                    format!(
                        "{indent}{}",
                        manyui_core::instrument_text(labels, &field(name), &field(text))
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Group { label, .. } => {
                    (format!("{indent}{}", field(label)), None, RowKind::Normal)
                }
                Widget::Text { text, .. } => {
                    (format!("{indent}{}", field(text)), None, RowKind::Normal)
                }
                // Exactly as a text holding the same characters (MUI-047).
                Widget::SecretEntry {
                    label,
                    repeat,
                    length,
                    cursor,
                    ..
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::secret_entry_text_with(
                            labels,
                            &field(label),
                            *repeat,
                            *length,
                            *cursor
                        )
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Muted { text, .. } => {
                    (format!("{indent}{}", field(text)), None, RowKind::Muted)
                }
                Widget::Warning { text, .. } => {
                    let text = if labels.warning.is_empty() {
                        format!("{indent}{}", field(text))
                    } else {
                        format!(
                            "{indent}{}{}{}",
                            labels.warning,
                            labels.separator,
                            field(text)
                        )
                    };
                    (text, None, RowKind::Warning)
                }
                Widget::Field { label, value, .. } => {
                    let value = match value {
                        FieldValue::Known(value) => field(value),
                        _ => value.display(labels).to_owned(),
                    };
                    (
                        format!("{indent}{}{}{value}", field(label), labels.separator),
                        None,
                        RowKind::Normal,
                    )
                }
                Widget::Check { label, state, .. } => (
                    format!(
                        "{indent}{}{}{}",
                        field(label),
                        labels.separator,
                        state.display(labels)
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Step { label, state, .. } => (
                    format!("{indent}{} {}", state.mark(), field(label)),
                    None,
                    // A failed step stays distinguishable without colour.
                    if *state == manyui_core::StepState::Failed {
                        RowKind::Warning
                    } else {
                        RowKind::Normal
                    },
                ),
                Widget::Elapsed {
                    label,
                    seconds,
                    running,
                    frame,
                    ..
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::elapsed_text_with(
                            labels,
                            &field(label),
                            *seconds,
                            *running,
                            *frame
                        )
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Progress {
                    label,
                    done,
                    total,
                    unit,
                    ..
                } => {
                    let unit = unit.as_deref().map(field);
                    let amount = manyui_core::progress_amount(*done, *total, unit.as_deref());
                    let bar = match total {
                        Some(total) if *total > 0 => {
                            let filled = (u128::from((*done).min(*total)) * PROGRESS_CELLS as u128
                                / u128::from(*total))
                                as usize;
                            format!(
                                "[{}{}] ",
                                "#".repeat(filled),
                                ".".repeat(PROGRESS_CELLS - filled)
                            )
                        }
                        _ => String::new(),
                    };
                    let label = if label.is_empty() {
                        String::new()
                    } else {
                        format!("{} ", field(label))
                    };
                    (
                        format!("{indent}{label}{bar}{amount}"),
                        None,
                        RowKind::Normal,
                    )
                }
                Widget::Choice(choice) => {
                    let marker = match (presentation.focus_marker, focused_choice) {
                        (false, _) => "",
                        (true, Some(id)) if id == choice.id => "> ",
                        (true, _) => "  ",
                    };
                    // The ID is what a person types: shown literal.
                    let id = if presentation.choice_ids {
                        format!(" ({})", shown.field(&choice.id, true))
                    } else {
                        String::new()
                    };
                    // A receivable shortcut's hint (MUI-068 MK-19), in the
                    // style of the unavailable mark; none without one, so
                    // that a screen without shortcuts draws as before.
                    let hint = match shown.hint(&choice.id, &presentation.labels) {
                        Some(hint) => format!(" [{}]", shown.field(&hint, false)),
                        None => String::new(),
                    };
                    let suffix = if choice.enabled {
                        String::new()
                    } else {
                        format!(" [{}]", labels.unavailable)
                    };
                    let label = field(&choice.label);
                    (
                        format!("{indent}{marker}{label}{id}{hint}{suffix}"),
                        Some(choice.id.as_str()),
                        RowKind::Choice {
                            enabled: choice.enabled,
                        },
                    )
                }
            };
            Row {
                text: shown.console(&text),
                choice,
                item: None,
                kind,
            }
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_ascii_is_measured_as_it_was() {
        let printable: String = (0x20u8..0x7f).map(char::from).collect();
        for text in [printable.as_str(), "", " ", "a  b", "file-00012.txt"] {
            assert_eq!(drawn_width(text), clusters_width(text));
        }
        // And text that is not printable ASCII still takes the clusters.
        for text in ["e\u{301}", "照片", "a\tb", "\u{7f}"] {
            assert_eq!(drawn_width(text), clusters_width(text));
        }
    }

    #[test]
    fn a_cell_joins_nothing_unless_a_cluster_crosses_its_edges() {
        for cell in [
            "",
            "notes.txt",
            "résumé",
            "照片",
            "ملف",
            "\u{2066}a\u{2069}",
            "e\u{301}",
        ] {
            assert!(joins_nothing(cell), "{cell:?}");
        }
        for cell in [
            "\u{301}x",
            "\u{200d}x",
            "a\u{0600}",
            "two\nlines",
            "a\tb",
            "x\u{fffd}",
        ] {
            assert!(!joins_nothing(cell), "{cell:?}");
        }
    }

    #[test]
    fn failed_step_is_a_warning_and_elapsed_time_is_text() {
        // The first row's text and whether it is drawn as a warning.
        fn first(widget: Widget) -> (String, bool) {
            let document = Document::new("s".into(), "T".into(), widget).unwrap();
            let presentation = Presentation::console(Labels::english(), Theme::plain());
            let rows = rows(
                &document.display_entries(),
                &presentation,
                None,
                None,
                80,
                &[],
            )
            .unwrap();
            (
                rows[0].text.to_string(),
                matches!(rows[0].kind, RowKind::Warning),
            )
        }
        let step = |state| Widget::Step {
            id: "a".into(),
            label: "Copy".into(),
            state,
        };
        assert_eq!(
            first(step(manyui_core::StepState::Failed)),
            ("[!] Copy".to_owned(), true)
        );
        assert_eq!(
            first(step(manyui_core::StepState::Done)),
            ("[x] Copy".to_owned(), false)
        );
        let elapsed = Widget::Elapsed {
            id: "e".into(),
            label: "Elapsed".into(),
            seconds: 61,
            running: true,
            frame: 3,
        };
        assert_eq!(first(elapsed), ("\\ Elapsed: 1:01".to_owned(), false));
    }

    fn table(cells: &[(&str, &str)], window: Option<manyui_core::Window>) -> Widget {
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
            sort: Some(manyui_core::Sort {
                column: 1,
                direction: manyui_core::SortDirection::Descending,
            }),
            rows: cells
                .iter()
                .map(|(name, size)| manyui_core::TableRow {
                    id: (*name).into(),
                    cells: vec![(*name).into(), (*size).into()],
                })
                .collect(),
            window,
            focused: None,
        }
    }

    fn texts(rows: &[Row<'_>]) -> Vec<String> {
        rows.iter().map(|row| row.text.clone()).collect()
    }

    #[test]
    fn table_rows_are_those_of_line_mode_aligned_by_columns() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            table(
                &[("alpha", "1 KiB"), ("\u{5927}\u{304D}", "12 MiB")],
                Some(manyui_core::Window {
                    offset: 9,
                    total: 120,
                }),
            ),
        )
        .unwrap();
        let focus = Some(Focus::Item {
            widget: "t",
            item: "\u{5927}\u{304D}",
        });
        // Wide characters take two columns in a terminal.
        let plain = Presentation {
            focus_marker: true,
            ..Presentation::new(Labels::english())
        };
        let rows = rows(&document.display_entries(), &plain, focus, None, 80, &[]).unwrap();
        assert_eq!(
            texts(&rows),
            [
                "      Name   Size v",
                "  10) alpha   1 KiB",
                "> 11) \u{5927}\u{304D}   12 MiB",
                "[10-11/120]",
            ]
        );
        assert_eq!(focus_index(&rows, focus).unwrap(), Some(2));
        assert!(matches!(rows[1].kind, RowKind::Item));
        assert_eq!(rows[1].item, Some(("t", "alpha")));
        assert!(rows[0].item.is_none() && rows[3].item.is_none());
        // The console font draws them as one `?` each: aligned as drawn.
        let console = Presentation::console(Labels::english(), Theme::plain());
        let rows = rows_of(&document, &console, focus);
        assert_eq!(rows[2], "> 11) ??     12 MiB");
    }

    fn rows_of(
        document: &Document,
        presentation: &Presentation<'_>,
        focus: Option<Focus<'_>>,
    ) -> Vec<String> {
        texts(
            &rows(
                &document.display_entries(),
                presentation,
                focus,
                None,
                80,
                &[],
            )
            .unwrap(),
        )
    }

    #[test]
    fn an_item_is_never_focused_as_a_choice_nor_the_reverse() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    table(&[("same", "1")], None),
                    Widget::Choice(manyui_core::Choice {
                        id: "same".into(),
                        label: "Back".into(),
                        enabled: true,
                    }),
                ],
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let rows = rows(
            &document.display_entries(),
            &presentation,
            None,
            None,
            80,
            &[],
        )
        .unwrap();
        assert_eq!(
            focus_index(&rows, Some(Focus::Choice("same"))).unwrap(),
            Some(2)
        );
        let item = Some(Focus::Item {
            widget: "t",
            item: "same",
        });
        assert_eq!(focus_index(&rows, item).unwrap(), Some(1));
        let other = Some(Focus::Item {
            widget: "g",
            item: "same",
        });
        assert!(matches!(
            focus_index(&rows, other),
            Err(RenderError::InvalidFocus)
        ));
    }

    #[test]
    fn tiles_are_one_block_and_a_tile_focus_draws_no_line() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    table(&[], None),
                    Widget::Tiles {
                        id: "map".into(),
                        equivalent: "t".into(),
                        tiles: Vec::new(),
                        selected: None,
                        shading: manyui_core::Shading::Flat,
                        fallback: String::new(),
                    },
                ],
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let rows = rows(
            &document.display_entries(),
            &presentation,
            None,
            None,
            80,
            &[],
        )
        .unwrap();
        assert!(matches!(
            rows.last().unwrap().kind,
            RowKind::Tiles {
                widget: "map",
                selected: None,
                ..
            }
        ));
        // No tile named "x": a focus on it is invalid.
        let focus = Some(Focus::Item {
            widget: "map",
            item: "x",
        });
        assert!(matches!(
            focus_index(&rows, focus),
            Err(RenderError::InvalidFocus)
        ));
    }

    #[test]
    fn muted_text_is_dim_without_colour() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Muted {
                id: "m".into(),
                text: "e.g. host-1".into(),
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let rows = rows(
            &document.display_entries(),
            &presentation,
            None,
            None,
            80,
            &[],
        )
        .unwrap();
        assert_eq!(rows[0].text, "e.g. host-1");
        let style = rows[0].style(&presentation, false);
        assert!(style.add_modifier.contains(Modifier::DIM));
        assert_eq!((style.fg, style.bg), (None, None));
    }

    #[test]
    fn console_unchanged_agrees_with_console_safe() {
        for c in (0..0x3000).filter_map(char::from_u32) {
            let s = c.to_string();
            assert_eq!(console_unchanged(c), console_safe(&s) == s, "{c:?}");
        }
    }

    #[test]
    fn console_safe_matches_the_installer_table() {
        assert_eq!(
            console_safe("l\u{2019}\u{201C}a\u{201D} \u{2013} b\u{2026}\u{00A0}é€"),
            "l'\"a\" - b... é?"
        );
        assert_eq!(
            console_safe("\u{2032}\u{2033}\u{2212}\u{202F}\u{2009}"),
            "'\"-  "
        );
    }

    #[test]
    fn progress_bar_is_ascii_and_proportional() {
        let doc = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Progress {
                        id: "p".into(),
                        label: "Installing".into(),
                        done: 120,
                        total: Some(2400),
                        unit: Some("paths".into()),
                    },
                    Widget::Progress {
                        id: "q".into(),
                        label: String::new(),
                        done: 7,
                        total: None,
                        unit: None,
                    },
                    Widget::Progress {
                        id: "r".into(),
                        label: String::new(),
                        done: 9,
                        total: Some(4),
                        unit: None,
                    },
                ],
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let texts: Vec<_> = rows(&doc.display_entries(), &presentation, None, None, 80, &[])
            .unwrap()
            .iter()
            .map(|row| row.text.clone())
            .collect();
        assert_eq!(
            texts,
            [
                "Installing [#...................] 120/2400 paths",
                "7",
                "[####################] 9/4"
            ]
        );
    }

    #[test]
    fn nearest_console_colours() {
        assert_eq!(nearest("#000000"), Some(Color::Black));
        assert_eq!(nearest("#ffffff"), Some(Color::White));
        assert_eq!(nearest("#a00000"), Some(Color::Red));
        assert_eq!(nearest("#ff5050"), Some(Color::LightRed));
        assert_eq!(nearest("#a85000"), Some(Color::Yellow));
        assert_eq!(nearest("ffffff"), None);
        assert_eq!(nearest("#fff"), None);
        assert_eq!(nearest("#gggggg"), None);
        let theme = Theme::from_tokens("#0000aa", "#ffffff", "#ff5555");
        assert_eq!(
            theme.selected,
            Style::default()
                .add_modifier(Modifier::BOLD)
                .bg(Color::Blue)
                .fg(Color::White)
        );
        assert!(theme.warning.add_modifier.contains(Modifier::BOLD));
        assert_eq!(Theme::from_tokens("bad", "#ffffff", "bad"), {
            let mut t = Theme::plain();
            t.border = Style::default();
            t
        });
    }

    /// `manyui-cli` decides which characters the console escapes
    /// (UT-14b) by the same rule as the transliteration.
    #[test]
    fn the_console_escapes_exactly_what_it_cannot_draw() {
        for code in (0..0x3000).chain(0xFE00..0xFF00) {
            let Some(c) = char::from_u32(code) else {
                continue;
            };
            if manyui_core::is_bidi_control(c) {
                continue;
            }
            let replaced = console_safe(&c.to_string()) == "?" && c != '?';
            assert_eq!(
                manyui_cli::bidi::console_draws(c),
                !replaced,
                "U+{code:04X}"
            );
        }
        let escaped = console_map("\u{7167}\u{2013}\u{1F600}", true, Missing::Escape);
        assert_eq!(escaped, "<U+7167>-<U+1F600>");
    }

    #[test]
    fn cuts_never_split_a_wide_or_combining_sequence() {
        assert_eq!(cut("\u{5927}\u{304D}", 3), "\u{5927}");
        assert_eq!(cut("e\u{301}x", 1), "e\u{301}");
        assert_eq!(cut("abc", 0), "");
        assert_eq!(cut("abc", 9), "abc");
    }

    #[test]
    fn wide_rows_are_cut_to_fit_never_refused() {
        let name = "x".repeat(255);
        let document = Document::new(
            "s".into(),
            "T".into(),
            table(&[(name.as_str(), "1 KiB")], None),
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let focus = Some(Focus::Item {
            widget: "t",
            item: name.as_str(),
        });
        let rows = rows(
            &document.display_entries(),
            &presentation,
            focus,
            None,
            30,
            &[],
        )
        .unwrap();
        assert_eq!(rows[1].text, format!("> 1) {}~   1 KiB", "x".repeat(16)));
        assert!(rows
            .iter()
            .filter(|row| !matches!(row.kind, RowKind::Detail))
            .all(|row| row.text.chars().count() <= 30));
        // The focused row, cut, is also given whole.
        let detail = rows
            .iter()
            .find(|row| matches!(row.kind, RowKind::Detail))
            .unwrap();
        assert_eq!(detail.text, format!("1) {name}  1 KiB"));
        // Unfocused or uncut rows have none.
        let rows = super::rows(
            &document.display_entries(),
            &presentation,
            None,
            None,
            30,
            &[],
        )
        .unwrap();
        assert!(!rows.iter().any(|row| matches!(row.kind, RowKind::Detail)));
        let rows = super::rows(
            &document.display_entries(),
            &presentation,
            focus,
            None,
            400,
            &[],
        )
        .unwrap();
        assert!(!rows.iter().any(|row| matches!(row.kind, RowKind::Detail)));
    }

    mod console_widgets {
        use super::*;
        use manyui_core::{Align, Column, FilterOption, LinkTarget, StatusTone, TableRow};

        fn plain() -> Presentation<'static> {
            Presentation {
                choice_ids: false,
                ..Presentation::new(Labels::english())
            }
        }

        fn drawn(document: &Document, focus: Option<Focus<'_>>, columns: usize) -> Vec<String> {
            texts(
                &rows(
                    &document.display_entries(),
                    &plain(),
                    focus,
                    None,
                    columns,
                    document.untrusted_columns(),
                )
                .unwrap(),
            )
        }

        fn widgets() -> Document {
            let root = Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Link {
                        id: "back".into(),
                        label: "Nodes".into(),
                        target: LinkTarget::Route("nodes".into()),
                    },
                    Widget::Status {
                        id: "phase".into(),
                        label: "Phase".into(),
                        value: "NotReady".into(),
                        tone: StatusTone::Critical,
                    },
                    Widget::Status {
                        id: "drain".into(),
                        label: "Drain".into(),
                        value: "running".into(),
                        tone: StatusTone::Caution,
                    },
                    Widget::Table {
                        id: "t".into(),
                        columns: vec![Column {
                            header: "Kind".into(),
                            align: Align::Start,
                        }],
                        sort: None,
                        rows: Vec::new(),
                        window: None,
                        focused: None,
                    },
                    Widget::Filter {
                        id: "kind".into(),
                        applies_to: "t".into(),
                        label: "Kind".into(),
                        options: vec![FilterOption {
                            id: "all".into(),
                            label: "All".into(),
                        }],
                        selected: Some("all".into()),
                    },
                    Widget::Pager {
                        id: "p".into(),
                        applies_to: "t".into(),
                        label: "1 to 50".into(),
                        previous: false,
                        next: true,
                    },
                    Widget::Untrusted {
                        id: "log".into(),
                        label: "Run log".into(),
                        lines: vec!["abc\u{202E}defgh<ij".into()],
                    },
                ],
            };
            Document::new("s".into(), "T".into(), root).unwrap()
        }

        #[test]
        fn console_widgets_are_drawn_as_in_line_mode() {
            let document = widgets();
            let presentation = plain();
            let all = rows(
                &document.display_entries(),
                &presentation,
                None,
                None,
                80,
                &[],
            )
            .unwrap();
            assert_eq!(
                texts(&all),
                [
                    "Nodes <nodes>",
                    "Phase: NotReady (critical)",
                    "Drain: running (caution)",
                    "   Kind",
                    "Kind: [x] All",
                    "1 to 50 >",
                    "Run log (unverified):",
                    "  | abc<U+202E>defgh<<ij",
                ]
            );
            // The critical tone is drawn like a warning, besides its word.
            assert!(matches!(all[1].kind, RowKind::Warning));
            assert!(matches!(all[2].kind, RowKind::Normal));
        }

        #[test]
        fn untrusted_lines_wrap_between_escapes_and_keep_their_mark() {
            // 4 columns of `  | `, then 10: "abc<U+202E>" is 11 wide.
            let lines = drawn(&widgets(), None, 14);
            let log = lines
                .iter()
                .skip_while(|line| !line.starts_with("Run log"))
                .collect::<Vec<_>>();
            assert_eq!(
                log,
                [
                    "Run log (unverified):",
                    "  | abc",
                    "  | <U+202E>de",
                    "  | fgh<<ij"
                ]
            );
            // An escape wider than the room (7 of 11) is refused, never
            // split; at 12 it fits exactly.
            assert!(rows(&widgets().display_entries(), &plain(), None, None, 11, &[],).is_err());
        }

        fn objectives(cell: &str) -> Document {
            Document::new(
                "s".into(),
                "T".into(),
                Widget::Table {
                    id: "m".into(),
                    columns: vec![
                        Column {
                            header: "Objective".into(),
                            align: Align::Start,
                        },
                        Column {
                            header: "State".into(),
                            align: Align::End,
                        },
                    ],
                    sort: None,
                    rows: vec![TableRow {
                        id: "m1".into(),
                        cells: vec![cell.into(), "open".into()],
                    }],
                    window: None,
                    focused: None,
                },
            )
            .unwrap()
            .with_untrusted_column("m", 0)
            .unwrap()
        }

        #[test]
        fn an_untrusted_cell_is_escaped_before_it_is_cut_never_inside_an_escape() {
            let document = objectives("fix \u{200B}the build now");
            // Whole: escaped, the header marked.
            assert_eq!(
                drawn(&document, None, 80),
                [
                    "   Objective (unverified)     State",
                    "1) fix <U+200B>the build now   open",
                ]
            );
            // Every width that cuts the cell: never inside `<U+200B>`.
            for columns in 14..=36 {
                let lines = drawn(&document, None, columns);
                let row = &lines[1];
                if let Some(cut) = row.find('~') {
                    let kept = &row[..cut];
                    let opened = kept.matches('<').count();
                    let closed = kept.matches('>').count();
                    assert_eq!(opened, closed, "{columns}: {row}");
                }
            }
        }

        #[test]
        fn with_the_console_font_a_cut_never_splits_an_escape_nor_panics() {
            // Installer's cases: characters the console font replaces,
            // whose byte lengths change, before an escape.
            let console = Presentation::console(Labels::english(), Theme::plain());
            for cell in [
                "日日日\u{1B}abcdefghijklmnopqrstuvwxyz",
                "日日é\u{1B}éééééééééééééé\u{2019}x<y\u{202E}z",
            ] {
                let document = objectives(cell);
                for columns in 6..=60 {
                    let lines = texts(
                        &rows(
                            &document.display_entries(),
                            &console,
                            None,
                            None,
                            columns,
                            document.untrusted_columns(),
                        )
                        .unwrap(),
                    );
                    let row = &lines[1];
                    let kept = row.split('~').next().unwrap_or_default();
                    let mut rest = kept;
                    // Every `<` left opens a whole escape: `<<` or `<…>`.
                    while let Some(open) = rest.find('<') {
                        rest = &rest[open..];
                        if rest.starts_with("<<") {
                            rest = &rest[2..];
                        } else {
                            let close = rest.find('>');
                            assert!(close.is_some(), "{columns}: {row}");
                            rest = &rest[close.unwrap_or_default() + 1..];
                        }
                    }
                }
            }
        }

        #[test]
        fn a_cut_focused_untrusted_row_is_shown_whole_escaped_and_wrapped() {
            let document = objectives("日本\u{1B}語の目標");
            let focus = Some(Focus::Item {
                widget: "m",
                item: "m1",
            });
            let lines = drawn(&document, focus, 20);
            assert!(lines[1].contains('~'), "{lines:?}");
            let detail: Vec<&String> = lines.iter().skip(2).collect();
            assert_eq!(detail, ["1) 日本<ESC>語の目標", "     open"]);
            for line in &lines {
                assert!(!line.contains('\u{1B}'), "{line:?}");
            }
        }
    }
}
