//! Presentation choices shared by the document renderers (MUI-023).
use crate::RenderError;
use manyui_core::{Document, Entry, Exposed, Labels, PrivateView, Widget};
use ratatui::style::{Color, Modifier, Style};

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
    /// Text shown on screen only: bold, never transliterated or altered.
    OnScreen,
    /// A QR module matrix shown on screen only; the row's text is the public
    /// fallback drawn when the matrix does not fit.
    Matrix {
        width: usize,
        modules: &'a [bool],
    },
}

/// One logical row before wrapping. Not `Clone` or `Debug`, since it may hold
/// on-screen-only text; that text is zeroized when the row is dropped.
pub(crate) struct Row<'a> {
    pub text: String,
    pub choice: Option<&'a str>,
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
            RowKind::Normal | RowKind::Choice { enabled: true } | RowKind::Matrix { .. } => {
                Style::default()
            }
            RowKind::Warning => presentation.theme.warning,
            RowKind::OnScreen => Style::default().add_modifier(Modifier::BOLD),
            RowKind::Muted | RowKind::Choice { enabled: false } => {
                Style::default().add_modifier(Modifier::DIM)
            }
        }
    }
}

/// Rows for displayed entries; `focused_choice` only changes the marker.
///
/// A slot takes its content from `view`; without one the document is refused
/// (`OnScreenOnly`). On-screen text that the console font cannot draw exactly
/// is refused rather than altered (`UnsupportedOnScreenText`): a recovery key
/// with a `?` in place of a character would be silently wrong.
pub(crate) fn rows<'a>(
    entries: &[Entry<'a>],
    presentation: &Presentation<'_>,
    focused_choice: Option<&str>,
    view: Option<&'a PrivateView>,
) -> Result<Vec<Row<'a>>, RenderError> {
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
                    kind: RowKind::Matrix { width, modules },
                },
            });
            continue;
        }
        result.push({
            let (text, choice, kind) = match entry.widget {
                Widget::Slot { .. } => unreachable!("handled above"),
                Widget::Tree { .. } | Widget::Table { .. } | Widget::Tiles { .. } => {
                    return Err(RenderError::UnsupportedWidget)
                }
                Widget::Group { label, .. } => (format!("{indent}{label}"), None, RowKind::Normal),
                Widget::Text { text, .. } => (format!("{indent}{text}"), None, RowKind::Normal),
                Widget::Muted { text, .. } => (format!("{indent}{text}"), None, RowKind::Muted),
                Widget::Warning { text, .. } => {
                    let text = if labels.warning.is_empty() {
                        format!("{indent}{text}")
                    } else {
                        format!("{indent}{}: {text}", labels.warning)
                    };
                    (text, None, RowKind::Warning)
                }
                Widget::Field { label, value, .. } => (
                    format!("{indent}{label}: {}", value.display(labels)),
                    None,
                    RowKind::Normal,
                ),
                Widget::Check { label, state, .. } => (
                    format!("{indent}{label}: {}", state.display(labels)),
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
                        manyui_core::elapsed_text(label, *seconds, *running, *frame)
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
            let rows = rows(&document.display_entries(), &presentation, None, None).unwrap();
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

    #[test]
    fn trees_tables_and_tiles_are_refused_until_drawn() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Tree {
                id: "t".into(),
                columns: Vec::new(),
                rows: Vec::new(),
                window: None,
                ancestors: Vec::new(),
                focused: None,
            },
        )
        .unwrap();
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        assert!(matches!(
            rows(&document.display_entries(), &presentation, None, None),
            Err(RenderError::UnsupportedWidget)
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
        let rows = rows(&document.display_entries(), &presentation, None, None).unwrap();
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
        let texts: Vec<_> = rows(&doc.display_entries(), &presentation, None, None)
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
}
