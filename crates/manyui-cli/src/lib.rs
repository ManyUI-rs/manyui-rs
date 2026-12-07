//! Plain-text and command-line projection of a read-only screen.
use manyui_core::{Document, Screen, Select, Widget};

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

/// Render the document in preorder; group and text nodes are not choices.
pub fn render_document(document: &Document) -> String {
    let mut result = format!("{}\n", document.title());
    for entry in document.entries() {
        let indent = "  ".repeat(entry.depth);
        match entry.widget {
            Widget::Group { label, .. } => result.push_str(&format!("{indent}{label}\n")),
            Widget::Text { text, .. } => result.push_str(&format!("{indent}{text}\n")),
            Widget::Choice(choice) => {
                let suffix = if choice.enabled { "" } else { " [unavailable]" };
                result.push_str(&format!(
                    "{indent}- {} ({}){suffix}\n",
                    choice.label, choice.id
                ));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Error, Interaction};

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
            render_document(&document),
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
}
