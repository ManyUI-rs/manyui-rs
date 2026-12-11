//! Plain-text and command-line projection of a read-only screen.
use std::io::Write;

use manyui_core::{Document, Exposed, Labels, OnScreen, PrivateView, Screen, Select, Widget};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentRenderError {
    /// It has a slot for content shown on screen only; a string could end up
    /// in a log, a pipe or a history, so it is refused (MUI-018). Use
    /// [`write_private_view`] where the caller has decided it may be shown.
    OnScreenOnly,
    /// Text holds a control character (other than a line break), which could
    /// drive the terminal; nothing is written.
    UnsupportedControl,
}

/// How a document is laid out as lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineOptions<'a> {
    /// Number choices `1)`, `2)`… in document order, disabled ones included so
    /// that a number always names the same choice; hide choice IDs.
    pub numbered: bool,
    /// The choice marked `>` (numbered layout only).
    pub focused_choice: Option<&'a str>,
    /// Terminal width for a QR code in a private view; `None` or too narrow
    /// writes its public fallback instead.
    pub columns: Option<usize>,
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
    check(document, None)?;
    let mut out = Vec::new();
    write_entries(&mut out, document, None, labels, options).expect("writing to memory");
    Ok(String::from_utf8(out).expect("UTF-8 text"))
}

/// Write a view with content shown on screen only, straight to `out`, without
/// building a copy of that content. The caller decides beforehand that it may
/// be shown there (for example only when standard output is a terminal, after
/// the product's warning that it stays in the terminal's history). Everything
/// is checked before the first byte is written. The writer's own buffers (a
/// `LineWriter`, the terminal) keep copies that are not zeroized.
pub fn write_private_view(
    out: &mut impl Write,
    view: &PrivateView,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<(), PrivateWriteError> {
    check(view.document(), Some(view)).map_err(PrivateWriteError::Render)?;
    for entry in view.document().display_entries() {
        if let Widget::Slot { id } = entry.widget {
            if let Some(Exposed::Text(text)) = view.slot(id).map(OnScreen::expose_for_display) {
                if text.chars().any(char::is_control) {
                    return Err(PrivateWriteError::UnsupportedOnScreenText);
                }
            }
        }
    }
    write_entries(out, view.document(), Some(view), labels, options)?;
    Ok(())
}

/// Refuse slots without a view and control characters in public text.
fn check(document: &Document, view: Option<&PrivateView>) -> Result<(), DocumentRenderError> {
    let controls = |text: &str| text.chars().any(|c| c.is_control() && c != '\n');
    if controls(document.title()) {
        return Err(DocumentRenderError::UnsupportedControl);
    }
    for entry in document
        .display_entries()
        .into_iter()
        .chain(document.footer_entries())
    {
        let public = match entry.widget {
            Widget::Slot { id } => match view.and_then(|view| view.slot(id)) {
                Some(content) => match content.expose_for_display() {
                    Exposed::Text(_) => "",
                    Exposed::Matrix { fallback, .. } => fallback,
                },
                None => return Err(DocumentRenderError::OnScreenOnly),
            },
            Widget::Group { label, .. } => label,
            Widget::Text { text, .. }
            | Widget::Muted { text, .. }
            | Widget::Warning { text, .. } => text,
            Widget::Field { label, value, .. } => {
                if let manyui_core::FieldValue::Known(value) = value {
                    if controls(value) {
                        return Err(DocumentRenderError::UnsupportedControl);
                    }
                }
                label
            }
            Widget::Check { label, .. } | Widget::Progress { label, .. } => label,
            Widget::Choice(choice) => &choice.label,
        };
        if controls(public) {
            return Err(DocumentRenderError::UnsupportedControl);
        }
    }
    Ok(())
}

fn write_entries(
    out: &mut impl Write,
    document: &Document,
    view: Option<&PrivateView>,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> std::io::Result<()> {
    writeln!(out, "{}", document.title())?;
    let mut number = 0;
    for entry in document
        .display_entries()
        .into_iter()
        .chain(document.footer_entries())
    {
        let indent = "  ".repeat(entry.depth);
        match entry.widget {
            Widget::Group { label, .. } => writeln!(out, "{indent}{label}")?,
            Widget::Text { text, .. } | Widget::Muted { text, .. } => {
                writeln!(out, "{indent}{text}")?
            }
            Widget::Warning { text, .. } if labels.warning.is_empty() => {
                writeln!(out, "{indent}{text}")?
            }
            Widget::Warning { text, .. } => writeln!(out, "{indent}{}: {text}", labels.warning)?,
            Widget::Field { label, value, .. } => {
                writeln!(out, "{indent}{label}: {}", value.display(labels))?
            }
            Widget::Check { label, state, .. } => {
                writeln!(out, "{indent}{label}: {}", state.display(labels))?
            }
            Widget::Progress {
                label,
                done,
                total,
                unit,
                ..
            } => {
                let amount = manyui_core::progress_amount(*done, *total, unit.as_deref());
                if label.is_empty() {
                    writeln!(out, "{indent}{amount}")?
                } else {
                    writeln!(out, "{indent}{label}: {amount}")?
                }
            }
            Widget::Slot { id } => {
                // Checked before writing: a view holds every slot.
                let Some(content) = view.and_then(|view| view.slot(id)) else {
                    continue;
                };
                write_on_screen(out, &indent, content, options)?;
            }
            Widget::Choice(choice) => {
                number += 1;
                let suffix = if choice.enabled {
                    String::new()
                } else {
                    format!(" [{}]", labels.unavailable)
                };
                if options.numbered {
                    let marker = if options.focused_choice == Some(choice.id.as_str()) {
                        "> "
                    } else {
                        "  "
                    };
                    writeln!(out, "{indent}{marker}{number}) {}{suffix}", choice.label)?
                } else {
                    writeln!(out, "{indent}- {} ({}){suffix}", choice.label, choice.id)?
                }
            }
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
    use manyui_core::{OnScreen, PrivateView};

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
}
