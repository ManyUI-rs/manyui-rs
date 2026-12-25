//! Plain-text and command-line projection of a read-only screen.
use std::io::Write;

use manyui_core::{
    Document, Exposed, Labels, LinkTarget, OnScreen, PrivateView, Screen, Select, Widget,
};

/// The result of parsing command-line arguments; no operation has executed.
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Help,
    Select(Select),
}

/// An argument form the CLI projection cannot interpret.
#[derive(Debug, PartialEq, Eq)]
pub enum ArgumentError {
    MissingChoice,
    ExtraArguments,
    UnsupportedOption,
}

/// Parse one explicit choice ID or `--help`. The core validates the event.
pub fn parse(screen: &Screen, args: &[String]) -> Result<Input, ArgumentError> {
    match args {
        [] => Err(ArgumentError::MissingChoice),
        [arg] if arg == "--help" || arg == "-h" => Ok(Input::Help),
        [arg] if arg.starts_with('-') => Err(ArgumentError::UnsupportedOption),
        [separator, choice] if separator == "--" => Ok(Input::Select(Select {
            screen_id: screen.id.clone(),
            choice_id: choice.clone(),
        })),
        [choice] => Ok(Input::Select(Select {
            screen_id: screen.id.clone(),
            choice_id: choice.clone(),
        })),
        _ => Err(ArgumentError::ExtraArguments),
    }
}

/// Render a screen as text. IDs are visible so a caller can use them explicitly.
pub fn render(screen: &Screen) -> String {
    let mut result = format!("{}\n", screen.title);
    for choice in &screen.choices {
        let availability = if choice.enabled { "" } else { " [unavailable]" };
        result.push_str(&format!(
            "- {} ({}){}\n",
            choice.label, choice.id, availability
        ));
    }
    result
}

/// A document cannot be rendered as text.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentRenderError {
    /// It has a slot for content shown on screen only; a string could end up
    /// in a log, a pipe or a history, so it is refused (MUI-018). Use
    /// [`write_private_view`] where the caller has decided it may be shown.
    OnScreenOnly,
    /// Text holds a control or bidirectional formatting character, which
    /// could drive or reorder the terminal, or a line break outside
    /// paragraph text; nothing is written.
    UnsupportedControl,
    /// With numbered choices, a line that is not a choice reads like one
    /// (`2) …`), so a typed number could seem to mean something else, or a
    /// document holds choices with a tree or table, or several trees or
    /// tables, so a number could name two things (MUI-031); nothing is
    /// written.
    AmbiguousChoice,
    /// A widget this renderer does not draw; nothing is written, never a
    /// partial view (MUI-010). Line mode draws every widget today: tiles are
    /// replaced by their fallback line, and their equivalent lists the
    /// items.
    UnsupportedWidget,
}

/// How a document is laid out as lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineOptions<'a> {
    /// Number choices `1)`, `2)`… in document order, disabled ones included so
    /// that a number always names the same choice; hide choice IDs.
    pub numbered: bool,
    /// The choice, or the tree or table row (by item ID), marked `>`
    /// (numbered layout only).
    pub focused_choice: Option<&'a str>,
    /// Terminal width for a QR code in a private view; `None` or too narrow
    /// writes its public fallback instead.
    pub columns: Option<usize>,
    /// When set, a line of paragraph text (text, muted text, warnings) in the
    /// body that cannot be printed, or that reads like a numbered choice, is
    /// replaced by this public placeholder instead of refusing the document.
    /// Footer content, always shown (such as an action the person must take),
    /// is never hidden. Only for documents that ask for no decision: a hidden
    /// line must never be part of what a person confirms.
    pub hidden_line: Option<&'a str>,
}

/// Why a private view was not written.
#[derive(Debug)]
pub enum PrivateWriteError {
    Render(DocumentRenderError),
    /// On-screen text holds a control character; nothing was written.
    UnsupportedOnScreenText,
    Io(std::io::Error),
}

impl From<std::io::Error> for PrivateWriteError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Render the document in preorder; group and text nodes are not choices.
pub fn render_document(document: &Document) -> Result<String, DocumentRenderError> {
    render_document_with_labels(document, &Labels::english())
}

/// Render public information using labels supplied by the application.
pub fn render_document_with_labels(
    document: &Document,
    labels: &Labels<'_>,
) -> Result<String, DocumentRenderError> {
    render_document_lines(document, labels, &LineOptions::default())
}

/// Render public information with the given line layout.
pub fn render_document_lines(
    document: &Document,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<String, DocumentRenderError> {
    let lines = lay_out(document, None, labels, options).map_err(|error| match error {
        LayoutError::Render(error) => error,
        LayoutError::OnScreenText => DocumentRenderError::OnScreenOnly,
    })?;
    let mut out = Vec::new();
    write_lines(&mut out, &lines, options).expect("writing to memory");
    Ok(String::from_utf8(out).expect("UTF-8 text"))
}

/// Write a view with content shown on screen only, straight to `out`, without
/// building a copy of that content. The caller decides beforehand that it may
/// be shown there (for example only when standard output is a terminal, after
/// the product's warning that it stays in the terminal's history). Everything
/// is laid out and checked before the first byte is written. The writer's own
/// buffers (a `LineWriter`, the terminal) keep copies that are not zeroized.
pub fn write_private_view(
    out: &mut impl Write,
    view: &PrivateView,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<(), PrivateWriteError> {
    let lines =
        lay_out(view.document(), Some(view), labels, options).map_err(|error| match error {
            LayoutError::Render(error) => PrivateWriteError::Render(error),
            LayoutError::OnScreenText => PrivateWriteError::UnsupportedOnScreenText,
        })?;
    write_lines(out, &lines, options)?;
    Ok(())
}

/// Whether `text` can be printed as one line: no control character (a line
/// break included), no bidirectional formatting character and no zero-width
/// character (U+200B to U+200D, U+2060, U+FEFF), which could hide what a line
/// starts with. A frontend checks the prompts it prints itself with it.
pub fn is_printable_line(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || manyui_core::is_bidi_control(c)
            || matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
    })
}

/// The shape of a numbered choice after any leading whitespace: `2) …` or
/// `> 2) …`, also with full-width `＞`, digits or `）`, or with any Unicode
/// space, as a person would read it.
fn looks_like_choice(line: &str) -> bool {
    let rest = line.trim_start();
    let rest = rest
        .strip_prefix(['>', '\u{FF1E}'])
        .unwrap_or(rest)
        .trim_start();
    let digits: usize = rest
        .chars()
        .take_while(|c| c.is_numeric())
        .map(char::len_utf8)
        .sum();
    digits > 0 && rest[digits..].trim_start().starts_with([')', '\u{FF09}'])
}

enum LayoutError {
    Render(DocumentRenderError),
    OnScreenText,
}

impl From<DocumentRenderError> for LayoutError {
    fn from(error: DocumentRenderError) -> Self {
        Self::Render(error)
    }
}

/// One printed line: public text, or content shown on screen only.
enum Out<'v> {
    Line {
        text: String,
        choice: bool,
    },
    OnScreen {
        indent: String,
        content: &'v OnScreen,
    },
}

/// Lay the document out as lines and check every one before anything is
/// written: control and bidirectional characters are refused, a line break is
/// allowed only in paragraph text (text, muted text, warnings), which is split
/// into lines; with numbered choices, no other line may read like a choice.
fn lay_out<'v>(
    document: &Document,
    view: Option<&'v PrivateView>,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<Vec<Out<'v>>, LayoutError> {
    fn single(text: &str) -> Result<&str, DocumentRenderError> {
        if is_printable_line(text) {
            Ok(text)
        } else {
            Err(DocumentRenderError::UnsupportedControl)
        }
    }
    // The separator joins every label to its value, through the shared
    // text functions too (MUI-049).
    single(labels.separator)?;
    let mut lines = Vec::new();
    let push = |text: String, choice: bool, lines: &mut Vec<Out<'v>>| {
        lines.push(Out::Line { text, choice });
    };
    // Paragraph text: one line per line break, continuation lines aligned.
    let paragraph = |indent: &str,
                     prefix: &str,
                     text: &str,
                     footer: bool,
                     lines: &mut Vec<Out<'v>>|
     -> Result<(), DocumentRenderError> {
        let continuation = " ".repeat(prefix.chars().count());
        for (index, part) in text.split('\n').enumerate() {
            let lead = if index == 0 { prefix } else { &continuation };
            let mut line = format!("{indent}{lead}{part}");
            if let Some(hidden) = options.hidden_line.filter(|_| !footer) {
                if !is_printable_line(part) || (options.numbered && looks_like_choice(&line)) {
                    line = format!("{indent}{lead}{hidden}");
                }
            } else {
                single(part)?;
            }
            lines.push(Out::Line {
                text: line,
                choice: false,
            });
        }
        Ok(())
    };
    if let Some(hidden) = options.hidden_line {
        if looks_like_choice(single(hidden)?) {
            return Err(DocumentRenderError::AmbiguousChoice.into());
        }
    }
    push(single(document.title())?.to_owned(), false, &mut lines);
    let mut number = 0;
    let mut collections = 0;
    for (entry, footer) in document
        .display_entries()
        .into_iter()
        .map(|entry| (entry, false))
        .chain(
            document
                .footer_entries()
                .into_iter()
                .map(|entry| (entry, true)),
        )
    {
        let indent = "  ".repeat(entry.depth);
        match entry.widget {
            Widget::Group { label, .. } => {
                push(format!("{indent}{}", single(label)?), false, &mut lines)
            }
            Widget::Text { text, .. } | Widget::Muted { text, .. } => {
                paragraph(&indent, "", text, footer, &mut lines)?
            }
            // Exactly as a text holding the same characters (MUI-047).
            Widget::SecretEntry {
                label,
                repeat,
                length,
                cursor,
                ..
            } => {
                let text =
                    manyui_core::secret_entry_text_with(labels, label, *repeat, *length, *cursor);
                paragraph(&indent, "", &text, footer, &mut lines)?
            }
            Widget::Warning { text, .. } => {
                let prefix = if labels.warning.is_empty() {
                    String::new()
                } else {
                    format!("{}{}", single(labels.warning)?, single(labels.separator)?)
                };
                paragraph(&indent, &prefix, text, footer, &mut lines)?
            }
            // Exactly as a text holding `{label}{separator}{value}`, then
            // the error as a warning on the next line (MUI-048). Line mode
            // cannot edit.
            Widget::TextEntry {
                label,
                value,
                error,
                ..
            } => {
                let text = manyui_core::text_entry_text(labels.separator, label, value);
                paragraph(&indent, "", &text, footer, &mut lines)?;
                if let Some(error) = error {
                    let prefix = if labels.warning.is_empty() {
                        String::new()
                    } else {
                        format!("{}{}", single(labels.warning)?, single(labels.separator)?)
                    };
                    paragraph(&indent, &prefix, error, footer, &mut lines)?
                }
            }
            Widget::Field { label, value, .. } => push(
                format!(
                    "{indent}{}{}{}",
                    single(label)?,
                    single(labels.separator)?,
                    single(value.display(labels))?
                ),
                false,
                &mut lines,
            ),
            Widget::Check { label, state, .. } => push(
                format!(
                    "{indent}{}{}{}",
                    single(label)?,
                    single(labels.separator)?,
                    state.display(labels)
                ),
                false,
                &mut lines,
            ),
            // The host's text equivalent, never the strokes (MUI-055).
            Widget::Drawing { name, text, .. } => push(
                format!(
                    "{indent}{}",
                    manyui_core::drawing_text(labels, single(name)?, single(text)?)
                ),
                false,
                &mut lines,
            ),
            // The host's text equivalent, never the traits (MUI-056).
            Widget::Instrument { name, text, .. } => push(
                format!(
                    "{indent}{}",
                    manyui_core::instrument_text(labels, single(name)?, single(text)?)
                ),
                false,
                &mut lines,
            ),
            Widget::Progress {
                label,
                done,
                total,
                unit,
                ..
            } => {
                if let Some(unit) = unit {
                    single(unit)?;
                }
                let amount = manyui_core::progress_amount(*done, *total, unit.as_deref());
                let text = if label.is_empty() {
                    format!("{indent}{amount}")
                } else {
                    format!(
                        "{indent}{}{}{amount}",
                        single(label)?,
                        single(labels.separator)?
                    )
                };
                push(text, false, &mut lines)
            }
            Widget::Step { label, state, .. } => push(
                format!("{indent}{} {}", state.mark(), single(label)?),
                false,
                &mut lines,
            ),
            Widget::Elapsed {
                label,
                seconds,
                running,
                frame,
                ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::elapsed_text_with(
                        labels,
                        single(label)?,
                        *seconds,
                        *running,
                        *frame,
                    )
                ),
                false,
                &mut lines,
            ),
            Widget::Tree { id, .. } | Widget::Table { id, .. } => {
                collections += 1;
                // Untrusted cells are escaped, their headers marked (MUI-046).
                let untrusted: Vec<usize> = document
                    .untrusted_columns()
                    .iter()
                    .filter(|(widget, _)| widget == id)
                    .map(|(_, column)| *column)
                    .collect();
                let layout = manyui_core::CollectionLayout {
                    marker: options.numbered,
                    focused: options.focused_choice,
                    width: |text| text.chars().count(),
                    fit: None,
                    untrusted: &untrusted,
                    untrusted_mark: single(labels.untrusted)?,
                };
                // Every line is checked: it holds the headers, cells and
                // ancestors as given.
                for line in
                    manyui_core::collection_lines(entry.widget, &layout).expect("a tree or table")
                {
                    let text = format!("{indent}{}", single(&line.text)?);
                    push(text, line.item.is_some(), &mut lines);
                }
            }
            // The equivalent, which validation requires in the same
            // document, lists the items; only the fallback line takes the
            // treemap's place, unnumbered (MUI-031).
            Widget::Tiles { fallback, .. } => {
                if !fallback.is_empty() {
                    push(format!("{indent}{}", single(fallback)?), false, &mut lines)
                }
            }
            // Console widgets (MUI-046). Shown, not numbered: line mode
            // acts on choices and rows only, so no number names two things.
            // Each piece is checked, then the shared text is built.
            Widget::Link { label, target, .. } => {
                let (LinkTarget::Route(to) | LinkTarget::External(to)) = target;
                single(label)?;
                single(to)?;
                push(
                    format!("{indent}{}", manyui_core::link_text(label, target)),
                    false,
                    &mut lines,
                )
            }
            Widget::Status {
                label, value, tone, ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::status_text(single(label)?, single(value)?, *tone, labels)
                ),
                false,
                &mut lines,
            ),
            Widget::Filter {
                label,
                options,
                selected,
                ..
            } => {
                single(label)?;
                for option in options {
                    single(&option.label)?;
                }
                push(
                    format!(
                        "{indent}{}",
                        manyui_core::filter_text_with(labels, label, options, selected.as_deref())
                    ),
                    false,
                    &mut lines,
                )
            }
            Widget::Pager {
                label,
                previous,
                next,
                ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::pager_text(single(label)?, *previous, *next)
                ),
                false,
                &mut lines,
            ),
            // Apart and labelled: a heading with the untrusted mark, then
            // each line escaped totally after `| `, so that no escaped line
            // can imitate a numbered choice or the product's text.
            Widget::Untrusted {
                label, lines: text, ..
            } => {
                push(
                    format!(
                        "{indent}{} ({}){}",
                        single(label)?,
                        single(labels.untrusted)?,
                        single(labels.separator)?.trim_end()
                    ),
                    false,
                    &mut lines,
                );
                for line in text {
                    let escaped = manyui_core::escape_untrusted(line);
                    push(
                        format!("{indent}  | {}", single(&escaped)?),
                        false,
                        &mut lines,
                    );
                }
            }
            Widget::Slot { id } => {
                let content = view
                    .and_then(|view| view.slot(id))
                    .ok_or(DocumentRenderError::OnScreenOnly)?;
                match content.expose_for_display() {
                    Exposed::Text(text) => {
                        if !is_printable_line(text) {
                            return Err(LayoutError::OnScreenText);
                        }
                    }
                    Exposed::Matrix { fallback, .. } => {
                        single(fallback)?;
                    }
                }
                lines.push(Out::OnScreen { indent, content });
            }
            Widget::Choice(choice) => {
                number += 1;
                let suffix = if choice.enabled {
                    String::new()
                } else {
                    format!(" [{}]", single(labels.unavailable)?)
                };
                let label = single(&choice.label)?;
                let text = if options.numbered {
                    let marker = if options.focused_choice == Some(choice.id.as_str()) {
                        "> "
                    } else {
                        "  "
                    };
                    format!("{indent}{marker}{number}) {label}{suffix}")
                } else {
                    format!("{indent}- {label} ({}){suffix}", single(&choice.id)?)
                };
                push(text, true, &mut lines)
            }
        }
    }
    if options.numbered {
        // A number must never name two things (MUI-031).
        if collections > 1 || (collections == 1 && number > 0) {
            return Err(DocumentRenderError::AmbiguousChoice.into());
        }
        let ambiguous = lines.iter().any(|line| match line {
            Out::Line { text, choice } => !choice && looks_like_choice(text),
            Out::OnScreen { content, .. } => match content.expose_for_display() {
                Exposed::Text(text) => looks_like_choice(text),
                Exposed::Matrix { fallback, .. } => looks_like_choice(fallback),
            },
        });
        if ambiguous {
            return Err(DocumentRenderError::AmbiguousChoice.into());
        }
    }
    Ok(lines)
}

/// Tree levels indented in line mode; deeper rows show their depth.
pub use manyui_core::TREE_INDENT_LEVELS;

fn write_lines(
    out: &mut impl Write,
    lines: &[Out<'_>],
    options: &LineOptions<'_>,
) -> std::io::Result<()> {
    for line in lines {
        match line {
            Out::Line { text, .. } => writeln!(out, "{text}")?,
            Out::OnScreen { indent, content } => write_on_screen(out, indent, content, options)?,
        }
    }
    Ok(())
}

/// On-screen text byte for byte, or the QR code cell by cell: no copy of the
/// content is built here.
fn write_on_screen(
    out: &mut impl Write,
    indent: &str,
    content: &OnScreen,
    options: &LineOptions<'_>,
) -> std::io::Result<()> {
    match content.expose_for_display() {
        Exposed::Text(text) => {
            out.write_all(indent.as_bytes())?;
            out.write_all(text.as_bytes())?;
            out.write_all(b"\n")
        }
        Exposed::Matrix {
            width,
            modules,
            fallback,
        } => {
            let (columns, rows) = manyui_core::qr_half_block_size(width);
            if options
                .columns
                .is_some_and(|available| columns <= available)
            {
                let mut cell = [0; 4];
                for row in 0..rows {
                    for x in 0..columns {
                        let block = manyui_core::qr_half_block(width, modules, x, row);
                        out.write_all(block.encode_utf8(&mut cell).as_bytes())?;
                    }
                    out.write_all(b"\n")?;
                }
                Ok(())
            } else {
                writeln!(out, "{indent}{fallback}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use manyui_core::{OnScreen, PrivateView, StepState};

    fn notice(key: &str) -> PrivateView {
        let document = Document::new(
            "n".into(),
            "Recovery key".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![
                    Widget::Warning {
                        id: "w".into(),
                        text: "It stays in this terminal's history.".into(),
                    },
                    Widget::Slot { id: "key".into() },
                    Widget::Slot { id: "qr".into() },
                    Widget::Group {
                        id: "list".into(),
                        label: String::new(),
                        children: vec![Widget::Choice(Choice {
                            id: "ack".into(),
                            label: "I have written it down".into(),
                            enabled: true,
                        })],
                    },
                ],
            },
        )
        .unwrap();
        PrivateView::new(
            document,
            vec![
                ("key".into(), OnScreen::text(key.into())),
                (
                    "qr".into(),
                    OnScreen::matrix(1, vec![true], "QR code too wide".into()).unwrap(),
                ),
            ],
        )
        .unwrap()
    }

    #[test]
    fn private_view_is_written_directly_with_qr_or_fallback() {
        let options = |columns| LineOptions {
            numbered: true,
            focused_choice: Some("ack"),
            columns,
            hidden_line: None,
        };
        let mut out = Vec::new();
        write_private_view(
            &mut out,
            &notice("KEY-1"),
            &Labels::english(),
            &options(Some(80)),
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        // One module plus the quiet zone: 5 columns, 3 half-block rows.
        assert_eq!(
            text,
            "Recovery key\nWarning: It stays in this terminal's history.\nKEY-1\n\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\n\u{2588}\u{2588}\u{2584}\u{2588}\u{2588}\n\u{2580}\u{2580}\u{2580}\u{2580}\u{2580}\n> 1) I have written it down\n"
        );
        let mut out = Vec::new();
        write_private_view(
            &mut out,
            &notice("KEY-1"),
            &Labels::english(),
            &options(Some(4)),
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\nQR code too wide\n") && !text.contains('\u{2588}'));

        let mut out = Vec::new();
        assert!(matches!(
            write_private_view(
                &mut out,
                &notice("KEY\u{1b}[2J"),
                &Labels::english(),
                &options(None)
            ),
            Err(PrivateWriteError::UnsupportedOnScreenText)
        ));
        assert!(out.is_empty(), "nothing written before refusing");
    }

    fn one(widget: Widget) -> Document {
        Document::new("s".into(), "T".into(), widget).unwrap()
    }

    fn numbered() -> LineOptions<'static> {
        LineOptions {
            numbered: true,
            ..LineOptions::default()
        }
    }

    #[test]
    fn every_printed_field_is_checked_before_writing() {
        let labels = Labels::english();
        let refused = |widget: Widget, options: &LineOptions<'_>| {
            render_document_lines(&one(widget), &labels, options)
        };
        let choice = |id: &str, label: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: label.into(),
                enabled: true,
            })
        };
        // Escapes in a progress unit, a choice ID, a bidi override, a line
        // break in a label (a hardware-supplied disk model faking a line).
        for (widget, options) in [
            (
                Widget::Progress {
                    id: "p".into(),
                    label: "Copy".into(),
                    done: 1,
                    total: Some(2),
                    unit: Some("paths\u{1b}]0;x\u{7}".into()),
                },
                LineOptions::default(),
            ),
            (choice("a\u{1b}[2J", "A"), LineOptions::default()),
            (choice("a", "EXAMPLE \u{202E}DSS"), numbered()),
            (choice("a", "X\n> 2) EXAMPLE SSD"), numbered()),
            (
                Widget::Text {
                    id: "t".into(),
                    text: "left \u{2067}right".into(),
                },
                LineOptions::default(),
            ),
            (
                Widget::Step {
                    id: "s".into(),
                    label: "Copy\n[x] Verify".into(),
                    state: StepState::Started,
                },
                LineOptions::default(),
            ),
            (
                Widget::Elapsed {
                    id: "e".into(),
                    label: "Elapsed\u{1b}[2J".into(),
                    seconds: 1,
                    running: true,
                    frame: 0,
                },
                LineOptions::default(),
            ),
        ] {
            assert_eq!(
                refused(widget, &options),
                Err(DocumentRenderError::UnsupportedControl)
            );
        }
        assert!(!is_printable_line("Type S1\u{1b}[8m: "));
        assert!(!is_printable_line("\u{200B}2) Proceed"));
        assert!(!is_printable_line("Proceed\u{FEFF}"));
        assert!(is_printable_line("Type S1: "));
    }

    #[test]
    fn steps_and_elapsed_time_are_plain_lines() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Step {
                        id: "a".into(),
                        label: "Copy".into(),
                        state: StepState::Done,
                    },
                    Widget::Step {
                        id: "b".into(),
                        label: "Verify".into(),
                        state: StepState::Failed,
                    },
                    Widget::Elapsed {
                        id: "e".into(),
                        label: "Elapsed".into(),
                        seconds: 125,
                        running: true,
                        frame: 6,
                    },
                    Widget::Elapsed {
                        id: "f".into(),
                        label: "Total".into(),
                        seconds: 9,
                        running: false,
                        frame: 0,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(
            render_document_with_labels(&document, &Labels::english()).unwrap(),
            "T\n[x] Copy\n[!] Verify\n- Elapsed: 2:05\nTotal: 0:09\n"
        );
    }

    #[test]
    fn a_hidden_line_replaces_only_unprintable_paragraph_lines() {
        let labels = Labels::english();
        let options = LineOptions {
            numbered: true,
            hidden_line: Some("[line not shown]"),
            ..LineOptions::default()
        };
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Muted {
                        id: "a".into(),
                        text: "1) error: no such device\nkept\n\u{1b}[31mred".into(),
                    },
                    Widget::Warning {
                        id: "b".into(),
                        text: "Touch the security key".into(),
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(
            render_document_lines(&document, &labels, &options).unwrap(),
            "T\n[line not shown]\nkept\n[line not shown]\nWarning: Touch the security key\n"
        );
        // Footer content is never hidden: the document is refused.
        let footed = one(Widget::Text {
            id: "t".into(),
            text: "x".into(),
        })
        .with_footer(vec![Widget::Warning {
            id: "w".into(),
            text: "Touch\u{1b}[8m the key".into(),
        }])
        .unwrap();
        assert_eq!(
            render_document_lines(&footed, &labels, &options),
            Err(DocumentRenderError::UnsupportedControl)
        );
        let footed = one(Widget::Text {
            id: "t".into(),
            text: "x".into(),
        })
        .with_footer(vec![Widget::Text {
            id: "w".into(),
            text: "2) Touch the key".into(),
        }])
        .unwrap();
        assert_eq!(
            render_document_lines(&footed, &labels, &options),
            Err(DocumentRenderError::AmbiguousChoice)
        );
        // Anything but paragraph text is still refused.
        let step = one(Widget::Step {
            id: "s".into(),
            label: "Copy\u{1b}[2J".into(),
            state: StepState::Started,
        });
        assert_eq!(
            render_document_lines(&step, &labels, &options),
            Err(DocumentRenderError::UnsupportedControl)
        );
        // A placeholder must itself be printable and not read like a choice.
        let text = one(Widget::Text {
            id: "t".into(),
            text: "x".into(),
        });
        for hidden in ["2) hidden", "\u{1b}[2J"] {
            let options = LineOptions {
                hidden_line: Some(hidden),
                ..options
            };
            assert!(render_document_lines(&text, &labels, &options).is_err());
        }
    }

    fn columns() -> Vec<manyui_core::Column> {
        vec![
            manyui_core::Column {
                header: "Name".into(),
                align: manyui_core::Align::Start,
            },
            manyui_core::Column {
                header: "Size".into(),
                align: manyui_core::Align::End,
            },
        ]
    }

    fn table_row(id: &str, name: &str, size: &str) -> manyui_core::TableRow {
        manyui_core::TableRow {
            id: id.into(),
            cells: vec![name.into(), size.into()],
        }
    }

    fn table(rows: Vec<manyui_core::TableRow>, window: Option<manyui_core::Window>) -> Widget {
        Widget::Table {
            id: "t".into(),
            columns: columns(),
            sort: Some(manyui_core::Sort {
                column: 1,
                direction: manyui_core::SortDirection::Descending,
            }),
            rows,
            window,
            focused: None,
        }
    }

    #[test]
    fn table_rows_are_numbered_by_absolute_position_with_aligned_columns() {
        let document = one(table(
            vec![
                table_row("a", "alpha", "1 KiB"),
                table_row("b", "beta", "12 MiB"),
            ],
            Some(manyui_core::Window {
                offset: 9,
                total: 120,
            }),
        ));
        let options = LineOptions {
            focused_choice: Some("b"),
            ..numbered()
        };
        assert_eq!(
            render_document_lines(&document, &Labels::english(), &options).unwrap(),
            "T\n      Name   Size v\n  10) alpha   1 KiB\n> 11) beta   12 MiB\n[10-11/120]\n"
        );
        assert_eq!(
            render_document(&document).unwrap(),
            "T\n    Name   Size v\n10) alpha   1 KiB\n11) beta   12 MiB\n[10-11/120]\n"
        );
        let empty = one(table(
            Vec::new(),
            Some(manyui_core::Window {
                offset: 0,
                total: 0,
            }),
        ));
        assert_eq!(
            render_document_lines(&empty, &Labels::english(), &numbered()).unwrap(),
            "T\n     Name  Size v\n[0/0]\n"
        );
    }

    #[test]
    fn tree_rows_show_depth_expansion_and_the_path_of_a_window() {
        let row = |id: &str, depth, expandable, expanded, size: &str| manyui_core::TreeRow {
            id: id.into(),
            depth,
            expandable,
            expanded,
            cells: vec![id.into(), size.into()],
        };
        let document = one(Widget::Tree {
            id: "t".into(),
            columns: columns(),
            rows: vec![
                row("docs", 2, true, true, "3 MiB"),
                row("a.txt", 3, false, false, "1 MiB"),
                row("pics", 2, true, false, "2 MiB"),
            ],
            window: Some(manyui_core::Window {
                offset: 4,
                total: 50,
            }),
            ancestors: vec!["home".into(), "alice".into()],
            focused: None,
        });
        assert_eq!(
            render_document_lines(&document, &Labels::english(), &numbered()).unwrap(),
            concat!(
                "T\n",
                "home > alice\n",
                "     Name              Size\n",
                "  5)     [-] docs     3 MiB\n",
                "  6)           a.txt  1 MiB\n",
                "  7)     [+] pics     2 MiB\n",
                "[5-7/50]\n",
            )
        );
        let deep = one(Widget::Tree {
            id: "t".into(),
            columns: columns(),
            rows: vec![row("deep", usize::MAX, false, false, "1 B")],
            window: Some(manyui_core::Window {
                offset: 0,
                total: 1,
            }),
            ancestors: Vec::new(),
            focused: None,
        });
        let text = render_document(&deep).unwrap();
        let line = text.lines().nth(2).unwrap();
        let lead = format!(
            "{}(depth {})     ",
            "  ".repeat(TREE_INDENT_LEVELS),
            usize::MAX
        );
        assert_eq!(line, format!("1) {lead}deep   1 B"));
    }

    #[test]
    fn a_number_never_names_two_things() {
        let choice = Widget::Choice(Choice {
            id: "back".into(),
            label: "Back".into(),
            enabled: true,
        });
        let rows = || vec![table_row("a", "alpha", "1 KiB")];
        let group = |children| {
            one(Widget::Group {
                id: "g".into(),
                label: String::new(),
                children,
            })
        };
        let with_choice = group(vec![table(rows(), None), choice]);
        let two = group(vec![
            table(rows(), None),
            Widget::Table {
                id: "u".into(),
                columns: columns(),
                sort: None,
                rows: rows(),
                window: None,
                focused: None,
            },
        ]);
        for document in [&with_choice, &two] {
            assert_eq!(
                render_document_lines(document, &Labels::english(), &numbered()),
                Err(DocumentRenderError::AmbiguousChoice)
            );
            // Choices named by ID and rows by position do not collide.
            assert!(render_document(document).is_ok());
        }
        // A header that reads like a row number is refused too.
        let mut fake = columns();
        fake[0].header = "2) alpha".into();
        let fake = one(Widget::Table {
            id: "t".into(),
            columns: fake,
            sort: None,
            rows: rows(),
            window: None,
            focused: None,
        });
        assert_eq!(
            render_document_lines(&fake, &Labels::english(), &numbered()),
            Err(DocumentRenderError::AmbiguousChoice)
        );
    }

    #[test]
    fn every_cell_header_and_ancestor_is_checked() {
        let bad = "a\u{202E}b";
        let mut header = columns();
        header[1].header = bad.into();
        let documents = [
            one(table(vec![table_row("a", bad, "1")], None)),
            one(Widget::Table {
                id: "t".into(),
                columns: header,
                sort: None,
                rows: Vec::new(),
                window: None,
                focused: None,
            }),
            one(Widget::Tree {
                id: "t".into(),
                columns: columns(),
                rows: vec![manyui_core::TreeRow {
                    id: "x".into(),
                    depth: 1,
                    expandable: false,
                    expanded: false,
                    cells: vec!["x".into(), "1".into()],
                }],
                window: Some(manyui_core::Window {
                    offset: 3,
                    total: 9,
                }),
                ancestors: vec![bad.into()],
                focused: None,
            }),
        ];
        for document in &documents {
            for options in [LineOptions::default(), numbered()] {
                assert_eq!(
                    render_document_lines(document, &Labels::english(), &options),
                    Err(DocumentRenderError::UnsupportedControl)
                );
            }
        }
    }

    #[test]
    fn tiles_print_their_fallback_and_leave_the_items_to_the_equivalent() {
        let tiles = |fallback: &str| {
            one(Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "map".into(),
                        equivalent: "t".into(),
                        tiles: Vec::new(),
                        selected: None,
                        shading: manyui_core::Shading::Flat,
                        fallback: fallback.into(),
                    },
                    table(vec![table_row("a", "alpha", "1 KiB")], None),
                ],
            })
        };
        assert_eq!(
            render_document_lines(
                &tiles("(treemap not shown)"),
                &Labels::english(),
                &numbered()
            )
            .unwrap(),
            "T\n(treemap not shown)\n     Name   Size v\n  1) alpha   1 KiB\n"
        );
        assert_eq!(
            render_document_lines(&tiles(""), &Labels::english(), &numbered()).unwrap(),
            "T\n     Name   Size v\n  1) alpha   1 KiB\n"
        );
        // The fallback is checked, and can never read like a row.
        for (fallback, error) in [
            ("a\u{202E}b", DocumentRenderError::UnsupportedControl),
            ("1) alpha", DocumentRenderError::AmbiguousChoice),
        ] {
            assert_eq!(
                render_document_lines(&tiles(fallback), &Labels::english(), &numbered()),
                Err(error)
            );
        }
    }

    #[test]
    fn paragraphs_are_split_and_cannot_fake_a_numbered_choice() {
        let labels = Labels::english();
        let warning = one(Widget::Warning {
            id: "w".into(),
            text: "First line\nsecond line".into(),
        });
        assert_eq!(
            render_document_lines(&warning, &labels, &numbered()).unwrap(),
            "T\nWarning: First line\n         second line\n"
        );
        for text in [
            "2) EXAMPLE SSD",
            "Model\n> 2) EXAMPLE SSD",
            "  12) x",
            "\u{00A0}2) Proceed",
            "\u{3000}2) Proceed",
            "2\u{FF09} Proceed",
            "\u{FF12}) Proceed",
            "\u{FF1E} 2 ) Proceed",
        ] {
            let doc = one(Widget::Text {
                id: "t".into(),
                text: text.into(),
            });
            assert_eq!(
                render_document_lines(&doc, &labels, &numbered()),
                Err(DocumentRenderError::AmbiguousChoice),
                "{text:?}"
            );
            // Without numbers, nothing can be mistaken for one.
            assert!(render_document_lines(&doc, &labels, &LineOptions::default()).is_ok());
        }
    }

    #[test]
    fn numbered_choices_keep_disabled_numbers_and_controls_are_refused() {
        let doc = |label: &str| {
            Document::new(
                "s".into(),
                "Network".into(),
                Widget::Group {
                    id: "g".into(),
                    label: String::new(),
                    children: vec![
                        Widget::Choice(Choice {
                            id: "a".into(),
                            label: "No proxy".into(),
                            enabled: true,
                        }),
                        Widget::Choice(Choice {
                            id: "b".into(),
                            label: label.into(),
                            enabled: false,
                        }),
                        Widget::Choice(Choice {
                            id: "c".into(),
                            label: "Other".into(),
                            enabled: true,
                        }),
                    ],
                },
            )
            .unwrap()
        };
        let options = LineOptions {
            numbered: true,
            focused_choice: Some("c"),
            columns: None,
            hidden_line: None,
        };
        assert_eq!(
            render_document_lines(&doc("Blocked"), &Labels::english(), &options).unwrap(),
            "Network\n  1) No proxy\n  2) Blocked [unavailable]\n> 3) Other\n"
        );
        assert_eq!(
            render_document_lines(&doc("Bad\u{1b}]0;x\u{7}"), &Labels::english(), &options),
            Err(DocumentRenderError::UnsupportedControl)
        );
    }
    #[test]
    fn documents_with_on_screen_slots_are_refused() {
        let doc = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![Widget::Slot { id: "key".into() }],
            },
        )
        .unwrap();
        assert_eq!(
            render_document(&doc),
            Err(DocumentRenderError::OnScreenOnly)
        );
    }

    use super::*;
    use manyui_core::{CheckState, Choice, Error, FieldValue, Interaction};

    fn screen() -> Screen {
        Screen {
            id: "sample".into(),
            title: "Choose".into(),
            choices: vec![
                Choice {
                    id: "a".into(),
                    label: "First".into(),
                    enabled: true,
                },
                Choice {
                    id: "b".into(),
                    label: "Second".into(),
                    enabled: false,
                },
            ],
        }
    }

    #[test]
    fn displays_ids_and_disabled_choices() {
        assert_eq!(
            render(&screen()),
            "Choose\n- First (a)\n- Second (b) [unavailable]\n"
        );
    }

    #[test]
    fn parse_and_core_validate_explicit_choice_without_executing() {
        let mut interaction = Interaction::new(screen()).unwrap();
        let Input::Select(disabled) = parse(interaction.screen(), &["b".into()]).unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(interaction.select(&disabled), Err(Error::DisabledChoice));
        let Input::Select(unknown) = parse(interaction.screen(), &["missing".into()]).unwrap()
        else {
            panic!("expected selection")
        };
        assert_eq!(interaction.select(&unknown), Err(Error::UnknownChoice));
        let Input::Select(enabled) = parse(interaction.screen(), &["a".into()]).unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(interaction.select(&enabled).unwrap().choice_id, "a");
    }

    #[test]
    fn help_and_invalid_arguments_do_not_select() {
        let s = screen();
        assert_eq!(parse(&s, &["--help".into()]), Ok(Input::Help));
        assert_eq!(parse(&s, &[]), Err(ArgumentError::MissingChoice));
        assert_eq!(
            parse(&s, &["--unknown".into()]),
            Err(ArgumentError::UnsupportedOption)
        );
        assert!(matches!(
            parse(&s, &["--".into(), "-id".into()]),
            Ok(Input::Select(_))
        ));
        assert_eq!(
            parse(&s, &["a".into(), "b".into()]),
            Err(ArgumentError::ExtraArguments)
        );
    }

    #[test]
    fn document_projection_preserves_groups_text_and_order() {
        let document = Document::new(
            "screen".into(),
            "Title".into(),
            Widget::Group {
                id: "root".into(),
                label: "Group".into(),
                children: vec![
                    Widget::Text {
                        id: "help".into(),
                        text: "Details".into(),
                    },
                    Widget::Choice(Choice {
                        id: "a".into(),
                        label: "First".into(),
                        enabled: true,
                    }),
                    Widget::Choice(Choice {
                        id: "b".into(),
                        label: "Second".into(),
                        enabled: false,
                    }),
                ],
            },
        )
        .unwrap();
        assert_eq!(
            render_document(&document).unwrap(),
            "Title\nGroup\n  Details\n  - First (a)\n  - Second (b) [unavailable]\n"
        );
        assert_eq!(
            parse(&document.choice_screen(), &["a".into()]),
            Ok(Input::Select(Select {
                screen_id: "screen".into(),
                choice_id: "a".into()
            }))
        );
    }

    /// MUI-047: a secret entry prints exactly as the text field Installer
    /// builds today, in the body and the footer, wrapped like it.
    #[test]
    fn a_secret_entry_prints_exactly_as_its_text() {
        use manyui_core::{secret_entry_text, SecretRepeat};
        let cases = [
            ("Passphrase", Some(SecretRepeat::First), 4, true),
            ("Passphrase", Some(SecretRepeat::Second), 0, false),
            ("PIN", None, 6, false),
            ("", Some(SecretRepeat::First), 3, true),
            ("Passphrase", None, 300, true),
        ];
        for (label, repeat, length, cursor) in cases {
            let screen = |field: Widget, in_footer: bool| {
                let intro = Widget::Text {
                    id: "intro".into(),
                    text: "Choose a passphrase.".into(),
                };
                if in_footer {
                    Document::new("s".into(), "Encryption".into(), intro)
                        .unwrap()
                        .with_footer(vec![field])
                        .unwrap()
                } else {
                    Document::new(
                        "s".into(),
                        "Encryption".into(),
                        Widget::Group {
                            id: "root".into(),
                            label: String::new(),
                            children: vec![intro, field],
                        },
                    )
                    .unwrap()
                }
            };
            for in_footer in [false, true] {
                let as_text = screen(
                    Widget::Text {
                        id: "field".into(),
                        text: secret_entry_text(label, repeat, length, cursor),
                    },
                    in_footer,
                );
                let as_entry = screen(
                    Widget::SecretEntry {
                        id: "field".into(),
                        label: label.into(),
                        repeat,
                        length,
                        cursor,
                    },
                    in_footer,
                );
                assert_eq!(
                    render_document_with_labels(&as_entry, &Labels::english()).unwrap(),
                    render_document_with_labels(&as_text, &Labels::english()).unwrap(),
                    "{label:?} {repeat:?} {length} {cursor} footer={in_footer}"
                );
            }
        }
    }

    #[test]
    fn the_separator_joins_every_label_to_its_value() {
        // A marker separator (MUI-049): it appears wherever a label meets
        // its value, and no `": "` is left.
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let doc = Document::new(
            "s".into(),
            "Title".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Field {
                        id: "f".into(),
                        label: "Disk".into(),
                        value: FieldValue::Known("sda".into()),
                    },
                    Widget::Check {
                        id: "c".into(),
                        label: "Network".into(),
                        state: CheckState::Passed,
                    },
                    Widget::Warning {
                        id: "w".into(),
                        text: "Erases".into(),
                    },
                    Widget::Progress {
                        id: "g".into(),
                        label: "Copy".into(),
                        done: 1,
                        total: Some(2),
                        unit: None,
                    },
                    Widget::Status {
                        id: "s".into(),
                        label: "Phase".into(),
                        value: "Ready".into(),
                        tone: manyui_core::StatusTone::Neutral,
                    },
                    Widget::Elapsed {
                        id: "e".into(),
                        label: "Time".into(),
                        seconds: 65,
                        running: false,
                        frame: 0,
                    },
                    Widget::SecretEntry {
                        id: "p".into(),
                        label: "Passphrase".into(),
                        repeat: None,
                        length: 3,
                        cursor: false,
                    },
                    Widget::Untrusted {
                        id: "u".into(),
                        label: "Log".into(),
                        lines: vec!["x".into()],
                    },
                ],
            },
        )
        .unwrap();
        let text = render_document_with_labels(&doc, &labels).unwrap();
        for joined in [
            "Disk => sda",
            "Network => passed",
            "Warning => Erases",
            "Copy => ",
            "Phase => Ready",
            "Time => 1:05",
            "Passphrase => ***",
            "Log (unverified) =>\n",
        ] {
            assert!(text.contains(joined), "{joined}\n{text}");
        }
        assert!(!text.contains(": "), "{text}");
        // A separator is one line of printable text.
        let broken = Labels {
            separator: ":\n",
            ..Labels::english()
        };
        assert_eq!(
            render_document_with_labels(&doc, &broken),
            Err(DocumentRenderError::UnsupportedControl)
        );
    }

    #[test]
    fn information_states_are_distinct_and_localizable() {
        let labels = Labels {
            unknown: "inconnu",
            not_provided: "absent",
            passed: "réussi",
            failed: "échoué",
            skipped: "ignoré",
            pending: "en attente",
            unavailable: "indisponible",
            warning: "Attention",
            caution: "à surveiller",
            critical: "critique",
            untrusted: "non vérifié",
            masked_field: "champ masqué",
            first_of_two: "1 sur 2",
            confirmation: "confirmation",
            empty: "vide",
            character: "caractère",
            characters: "caractères",
            cleared: "tout effacé",
            // A plain colon keeps this output unchanged (MUI-049).
            separator: ": ",
            ok: "OK",
            back: "Retour",
        };
        let doc = Document::new(
            "s".into(),
            "Informations".into(),
            Widget::Group {
                id: "root".into(),
                label: "Résultats".into(),
                children: vec![
                    Widget::Field {
                        id: "known".into(),
                        label: "Nom".into(),
                        value: FieldValue::Known("Produit".into()),
                    },
                    Widget::Field {
                        id: "unknown".into(),
                        label: "Révision".into(),
                        value: FieldValue::Unknown,
                    },
                    Widget::Field {
                        id: "missing".into(),
                        label: "Profil".into(),
                        value: FieldValue::NotProvided,
                    },
                    Widget::Check {
                        id: "ok".into(),
                        label: "A".into(),
                        state: CheckState::Passed,
                    },
                    Widget::Check {
                        id: "fail".into(),
                        label: "B".into(),
                        state: CheckState::Failed,
                    },
                    Widget::Check {
                        id: "skip".into(),
                        label: "C".into(),
                        state: CheckState::Skipped,
                    },
                    Widget::Check {
                        id: "wait".into(),
                        label: "D".into(),
                        state: CheckState::Pending,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(render_document_with_labels(&doc, &labels).unwrap(), "Informations\nRésultats\n  Nom: Produit\n  Révision: inconnu\n  Profil: absent\n  A: réussi\n  B: échoué\n  C: ignoré\n  D: en attente\n");
    }

    #[test]
    fn console_widgets_are_drawn_apart_and_never_numbered() {
        use manyui_core::{Align, Column, FilterOption, LinkTarget, StatusTone, TableRow};
        let table = Widget::Table {
            id: "t".into(),
            columns: vec![
                Column {
                    header: "Kind".into(),
                    align: Align::Start,
                },
                Column {
                    header: "Message".into(),
                    align: Align::Start,
                },
            ],
            sort: None,
            rows: vec![TableRow {
                id: "r".into(),
                cells: vec!["Drain".into(), "a\u{1B}[2J<ESC>\u{200B}".into()],
            }],
            window: None,
            focused: None,
        };
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                Widget::Link {
                    id: "back".into(),
                    label: "Nodes".into(),
                    target: LinkTarget::Route("nodes".into()),
                },
                Widget::Link {
                    id: "docs".into(),
                    label: "Docs".into(),
                    target: LinkTarget::External("https://example.org/d".into()),
                },
                Widget::Status {
                    id: "phase".into(),
                    label: "Phase".into(),
                    value: "NotReady".into(),
                    tone: StatusTone::Critical,
                },
                Widget::Status {
                    id: "conn".into(),
                    label: "Stream".into(),
                    value: "live".into(),
                    tone: StatusTone::Positive,
                },
                Widget::Filter {
                    id: "kind".into(),
                    applies_to: "t".into(),
                    label: "Kind".into(),
                    options: vec![
                        FilterOption {
                            id: "all".into(),
                            label: "All".into(),
                        },
                        FilterOption {
                            id: "drain".into(),
                            label: "Drain".into(),
                        },
                    ],
                    selected: Some("drain".into()),
                },
                table,
                Widget::Pager {
                    id: "p".into(),
                    applies_to: "t".into(),
                    label: "Events 51 to 100".into(),
                    previous: true,
                    next: false,
                },
                Widget::Untrusted {
                    id: "log".into(),
                    label: "Run log".into(),
                    lines: vec!["  2) Show it".into(), "\u{1B}]0;x\u{7}".into()],
                },
            ],
        };
        let document = Document::new("s".into(), "Node n1".into(), root)
            .unwrap()
            .with_untrusted_column("t", 1)
            .unwrap();
        assert_eq!(
            render_document(&document).unwrap(),
            "Node n1\n\
             Nodes <nodes>\n\
             Docs <https://example.org/d>\n\
             Phase: NotReady (critical)\n\
             Stream: live\n\
             Kind: [ ] All  [x] Drain\n   \
             Kind   Message (unverified)\n\
             1) Drain  a<ESC>[2J<<ESC><U+200B>\n\
             < Events 51 to 100\n\
             Run log (unverified):\n  \
             |   2) Show it\n  \
             | <ESC>]0;x<U+0007>\n"
        );
    }

    #[test]
    fn untrusted_text_never_reads_as_a_numbered_choice() {
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                Widget::Choice(Choice {
                    id: "ok".into(),
                    label: "Continue".into(),
                    enabled: true,
                }),
                Widget::Untrusted {
                    id: "u".into(),
                    label: "Note".into(),
                    lines: vec!["1) Continue".into(), "2) Erase the disk".into()],
                },
            ],
        };
        let document = Document::new("s".into(), "T".into(), root).unwrap();
        let options = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        let text = render_document_lines(&document, &Labels::english(), &options).unwrap();
        assert_eq!(
            text,
            "T\n  1) Continue\nNote (unverified):\n  | 1) Continue\n  | 2) Erase the disk\n"
        );
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::*;
    use manyui_core::{drawing_text, Choice, Labels, Stroke, StrokePoint};

    fn screen(widget: Widget) -> Document {
        Document::new(
            "pen".into(),
            "Tablet".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    widget,
                    Widget::Choice(Choice {
                        id: "done".into(),
                        label: "Done".into(),
                        enabled: true,
                    }),
                ],
            },
        )
        .unwrap()
    }

    /// MUI-055: line mode prints the text equivalent, exactly as a text
    /// holding it, and nothing of the strokes.
    #[test]
    fn a_drawing_prints_its_text_equivalent_only() {
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let stroke = Stroke {
            points: vec![StrokePoint {
                x: 0.5,
                y: 0.5,
                width: 1.0,
            }],
        };
        let as_drawing = |strokes: Vec<Stroke>| {
            screen(Widget::Drawing {
                id: "pad".into(),
                name: "Test area".into(),
                text: "1 stroke".into(),
                strokes,
            })
        };
        let as_text = screen(Widget::Text {
            id: "pad".into(),
            text: drawing_text(&labels, "Test area", "1 stroke"),
        });
        let expected = render_document_with_labels(&as_text, &labels).unwrap();
        assert!(expected.contains("Test area => 1 stroke"), "{expected}");
        for strokes in [Vec::new(), vec![stroke; 3]] {
            assert_eq!(
                render_document_with_labels(&as_drawing(strokes), &labels).unwrap(),
                expected
            );
        }
    }
}

#[cfg(test)]
mod instrument_tests {
    use super::*;
    use manyui_core::{
        instrument_text, Choice, InstrumentKind, Labels, NonFinite, Range, RangeRole, TraitValue,
    };

    fn screen(widget: Widget) -> Document {
        Document::new(
            "plant".into(),
            "Plant".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    widget,
                    Widget::Choice(Choice {
                        id: "done".into(),
                        label: "Done".into(),
                        enabled: true,
                    }),
                ],
            },
        )
        .unwrap()
    }

    /// MUI-056: line mode prints the text equivalent, exactly as a text
    /// holding it, and nothing of the traits.
    #[test]
    fn an_instrument_prints_its_text_equivalent_only() {
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let as_instrument = |traits: Vec<(String, TraitValue)>, display: Option<String>| {
            screen(Widget::Instrument {
                id: "p".into(),
                kind: InstrumentKind::Gauge,
                name: "Inlet pressure".into(),
                text: "Sensor fault".into(),
                display,
                ranges: vec![Range {
                    from: 8.0,
                    to: 10.0,
                    role: RangeRole::Alarm,
                }],
                traits,
            })
        };
        let as_text = screen(Widget::Text {
            id: "p".into(),
            text: instrument_text(&labels, "Inlet pressure", "Sensor fault"),
        });
        let expected = render_document_with_labels(&as_text, &labels).unwrap();
        assert!(
            expected.contains("Inlet pressure => Sensor fault"),
            "{expected}"
        );
        let nan = vec![
            ("value".to_owned(), TraitValue::NonFinite(NonFinite::Nan)),
            ("unit".to_owned(), TraitValue::Text("bar".into())),
        ];
        for doc in [
            as_instrument(Vec::new(), None),
            as_instrument(nan, Some("Fault".into())),
        ] {
            assert_eq!(
                render_document_with_labels(&doc, &labels).unwrap(),
                expected
            );
        }
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;
    use manyui_core::{text_entry_text, Labels};

    fn screen(fields: Vec<Widget>) -> Document {
        Document::new(
            "name".into(),
            "Name".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: fields,
            },
        )
        .unwrap()
    }

    /// MUI-048: line mode prints a text entry exactly as a text holding
    /// `{label}{separator}{value}`, then its error exactly as a warning.
    #[test]
    fn a_text_entry_prints_as_text_then_its_error_as_a_warning() {
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let entry = |error: Option<&str>| Widget::TextEntry {
            id: "host".into(),
            label: "Host name".into(),
            value: "node_1".into(),
            caret: 6,
            max_length: 63,
            enabled: true,
            error: error.map(str::to_owned),
        };
        let text = Widget::Text {
            id: "host".into(),
            text: text_entry_text(labels.separator, "Host name", "node_1"),
        };
        let warning = Widget::Warning {
            id: "error".into(),
            text: "Letters, digits and hyphens only".into(),
        };
        assert_eq!(
            render_document_with_labels(&screen(vec![entry(None)]), &labels).unwrap(),
            render_document_with_labels(&screen(vec![text.clone()]), &labels).unwrap()
        );
        let with_error = screen(vec![entry(Some("Letters, digits and hyphens only"))]);
        let expected = render_document_with_labels(&screen(vec![text, warning]), &labels).unwrap();
        assert!(expected.contains("Host name => node_1\n"), "{expected}");
        assert_eq!(
            render_document_with_labels(&with_error, &labels).unwrap(),
            expected
        );
    }
}
