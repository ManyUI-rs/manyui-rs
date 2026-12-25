//! Presentation choices shared by the document renderers (MUI-023).
use crate::RenderError;
use manyui_core::{Document, Entry, Exposed, Labels, PrivateView, Widget};
use ratatui::style::{Color, Modifier, Style};
use unicode_width::UnicodeWidthStr;

/// Text the Linux console font can draw: typographic quotes, dashes,
/// ellipsis and no-break or thin spaces become ASCII; any other character
/// from U+0100 upward becomes `?`.
pub fn console_safe(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => safe.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => safe.push('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => safe.push('-'),
            '\u{2026}' => safe.push_str("..."),
            '\u{00A0}' | '\u{202F}' | '\u{2009}' => safe.push(' '),
            c if u32::from(c) < 0x100 => safe.push(c),
            _ => safe.push('?'),
        }
    }
    safe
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

    pub(crate) fn text(&self, text: &str) -> String {
        if self.console_font {
            console_safe(text)
        } else {
            text.to_owned()
        }
    }

    pub(crate) fn title(&self, document: &Document) -> String {
        let title = self.text(document.title());
        if self.pad_title {
            format!(" {title} ")
        } else {
            title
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
    /// An enabled text entry, by widget ID (MUI-048): its caret is drawn in
    /// reverse video, and a paged view places the terminal's cursor there.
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
            | RowKind::Detail
            | RowKind::Tiles { .. }
            | RowKind::Choice { enabled: true }
            | RowKind::Matrix { .. }
            | RowKind::Entry { .. } => Style::default(),
            RowKind::Warning => presentation.theme.warning,
            RowKind::OnScreen => Style::default().add_modifier(Modifier::BOLD),
            RowKind::Muted | RowKind::Choice { enabled: false } => {
                Style::default().add_modifier(Modifier::DIM)
            }
        }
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

/// Rows for displayed entries; `focus` only changes the marker.
///
/// A slot takes its content from `view`; without one the document is refused
/// (`OnScreenOnly`). On-screen text that the console font cannot draw exactly
/// is refused rather than altered (`UnsupportedOnScreenText`): a recovery key
/// with a `?` in place of a character would be silently wrong.
/// `untrusted` is the document's untrusted columns
/// (`Document::untrusted_columns`, MUI-046).
pub(crate) fn rows<'a>(
    entries: &[Entry<'a>],
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    view: Option<&'a PrivateView>,
    columns: usize,
    untrusted: &[(String, usize)],
) -> Result<Vec<Row<'a>>, RenderError> {
    let focused_choice = match focus {
        Some(Focus::Choice(id)) => Some(id),
        _ => None,
    };
    let labels = &presentation.labels;
    let mut result = Vec::with_capacity(entries.len());
    for entry in entries {
        let indent = "  ".repeat(entry.depth);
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
                    text: presentation.text(&format!("{indent}{fallback}")),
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
            result.push(Row {
                text: presentation.text(&format!("{indent}{fallback}")),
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
        let width: fn(&str) -> usize = if presentation.console_font {
            |text| UnicodeWidthStr::width(console_safe(text).as_str())
        } else {
            UnicodeWidthStr::width
        };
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
            let text = manyui_core::text_entry_text(labels.separator, label, value);
            let kind = match focus {
                Some(Focus::Entry(widget)) if widget == id && *enabled => {
                    // The text is transliterated character by character, so
                    // the drawn text before the caret is a prefix of the row.
                    let before: String = value.chars().take(*caret as usize).collect();
                    let lead = format!("{indent}{label}{}{before}", labels.separator);
                    RowKind::Entry {
                        caret: presentation.text(&lead).len(),
                    }
                }
                _ => RowKind::Normal,
            };
            result.push(Row {
                text: presentation.text(&format!("{indent}{text}")),
                choice: None,
                item: None,
                kind,
            });
            if let Some(error) = error {
                let text = if labels.warning.is_empty() {
                    format!("{indent}{error}")
                } else {
                    format!("{indent}{}{}{error}", labels.warning, labels.separator)
                };
                result.push(Row {
                    text: presentation.text(&text),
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
                text: presentation.text(&format!(
                    "{indent}{label} ({}){}",
                    labels.untrusted,
                    labels.separator.trim_end()
                )),
                choice: None,
                item: None,
                kind: RowKind::Normal,
            });
            let lead = format!("{indent}  | ");
            let room = columns.saturating_sub(width(&lead));
            for line in lines {
                let escaped = manyui_core::escape_untrusted(line);
                let pieces = pack(&tokens(&escaped, true), room, width)
                    .ok_or(RenderError::ContentDoesNotFit)?;
                for piece in pieces {
                    result.push(Row {
                        text: presentation.text(&format!("{lead}{piece}")),
                        choice: None,
                        item: None,
                        kind: RowKind::Muted,
                    });
                }
            }
            continue;
        }
        // A tree or table: the rows of line mode (MUI-031), aligned by
        // terminal columns as drawn, the focused row marked `>`.
        let marked: Vec<usize> = untrusted
            .iter()
            .filter(|(widget, _)| widget == entry.widget.id())
            .map(|(_, column)| *column)
            .collect();
        let focused = match focus {
            Some(Focus::Item { widget, item }) if widget == entry.widget.id() => Some(item),
            _ => None,
        };
        // Rows fit the width: a long name is cut, never refused.
        let cut: fn(&str, usize) -> String = if presentation.console_font {
            |text, room| cut(&console_safe(text), room)
        } else {
            cut
        };
        let layout = manyui_core::CollectionLayout {
            marker: presentation.focus_marker,
            focused,
            width,
            fit: Some(manyui_core::Fit {
                columns: columns.saturating_sub(indent.len()),
                cut,
            }),
            untrusted: &marked,
            untrusted_mark: labels.untrusted,
        };
        if let Some(lines) = manyui_core::collection_lines(entry.widget, &layout) {
            let widget = entry.widget.id();
            for line in lines {
                result.push(Row {
                    text: presentation.text(&format!("{indent}{}", line.text)),
                    choice: None,
                    item: line.item.map(|item| (widget, item)),
                    kind: if line.item.is_some() {
                        RowKind::Item
                    } else {
                        RowKind::Normal
                    },
                });
                // Rows cut alike must not be acted on unseen: the focused
                // one is also shown whole.
                if let (true, Some(item), Some(position)) = (line.cut, line.item, line.position) {
                    if focused == Some(item) {
                        let cells = row_cells(entry.widget, item).unwrap_or_default();
                        if marked.is_empty() {
                            result.push(Row {
                                text: presentation
                                    .text(&format!("{position}) {}", cells.join("  "))),
                                choice: None,
                                item: None,
                                kind: RowKind::Detail,
                            });
                        } else {
                            // Untrusted cells escaped, and wrapped here so
                            // that no escape is split across rows.
                            let lead = format!("{position}) ");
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
                            let room = columns.saturating_sub(width(&lead));
                            let lines =
                                pack(&pieces, room, width).ok_or(RenderError::ContentDoesNotFit)?;
                            let blank = " ".repeat(width(&lead));
                            for (index, line) in lines.iter().enumerate() {
                                let start = if index == 0 { &lead } else { &blank };
                                result.push(Row {
                                    text: presentation.text(&format!("{start}{line}")),
                                    choice: None,
                                    item: None,
                                    kind: RowKind::Detail,
                                });
                            }
                        }
                    }
                }
            }
            continue;
        }
        result.push({
            let (text, choice, kind) = match entry.widget {
                Widget::Slot { .. } => unreachable!("handled above"),
                Widget::Tree { .. } | Widget::Table { .. } => unreachable!("handled above"),
                Widget::Tiles { .. } => unreachable!("handled above"),
                Widget::Untrusted { .. } => unreachable!("handled above"),
                Widget::TextEntry { .. } => unreachable!("handled above"),
                // Console widgets (MUI-046), as in line mode. A critical
                // status is drawn like a warning; its tone is in the text.
                Widget::Link { label, target, .. } => (
                    format!("{indent}{}", manyui_core::link_text(label, target)),
                    None,
                    RowKind::Normal,
                ),
                Widget::Status {
                    label, value, tone, ..
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::status_text(label, value, *tone, labels)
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
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::filter_text_with(labels, label, options, selected.as_deref())
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Pager {
                    label,
                    previous,
                    next,
                    ..
                } => (
                    format!(
                        "{indent}{}",
                        manyui_core::pager_text(label, *previous, *next)
                    ),
                    None,
                    RowKind::Normal,
                ),
                // The host's text equivalent, never the strokes (MUI-055).
                Widget::Drawing { name, text, .. } => (
                    format!("{indent}{}", manyui_core::drawing_text(labels, name, text)),
                    None,
                    RowKind::Normal,
                ),
                // The host's text equivalent, never the traits (MUI-056).
                Widget::Instrument { name, text, .. } => (
                    format!(
                        "{indent}{}",
                        manyui_core::instrument_text(labels, name, text)
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Group { label, .. } => (format!("{indent}{label}"), None, RowKind::Normal),
                Widget::Text { text, .. } => (format!("{indent}{text}"), None, RowKind::Normal),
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
                            labels, label, *repeat, *length, *cursor
                        )
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Muted { text, .. } => (format!("{indent}{text}"), None, RowKind::Muted),
                Widget::Warning { text, .. } => {
                    let text = if labels.warning.is_empty() {
                        format!("{indent}{text}")
                    } else {
                        format!("{indent}{}{}{text}", labels.warning, labels.separator)
                    };
                    (text, None, RowKind::Warning)
                }
                Widget::Field { label, value, .. } => (
                    format!(
                        "{indent}{label}{}{}",
                        labels.separator,
                        value.display(labels)
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Check { label, state, .. } => (
                    format!(
                        "{indent}{label}{}{}",
                        labels.separator,
                        state.display(labels)
                    ),
                    None,
                    RowKind::Normal,
                ),
                Widget::Step { label, state, .. } => (
                    format!("{indent}{} {label}", state.mark()),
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
                        manyui_core::elapsed_text_with(labels, label, *seconds, *running, *frame)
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
                        format!("{label} ")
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
                    let id = if presentation.choice_ids {
                        format!(" ({})", choice.id)
                    } else {
                        String::new()
                    };
                    let suffix = if choice.enabled {
                        String::new()
                    } else {
                        format!(" [{}]", labels.unavailable)
                    };
                    (
                        format!("{indent}{marker}{}{id}{suffix}", choice.label),
                        Some(choice.id.as_str()),
                        RowKind::Choice {
                            enabled: choice.enabled,
                        },
                    )
                }
            };
            Row {
                text: presentation.text(&text),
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
