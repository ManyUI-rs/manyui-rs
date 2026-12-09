//! Ratatui projection and toolkit-independent keyboard navigation.
mod input;
mod paging;

#[cfg(feature = "crossterm")]
pub use input::decode_key;
pub use input::{DocumentController, DocumentKey, Outcome};
pub use paging::{render_document_complete, render_document_paged, PageInfo};

use manyui_core::{Document, Labels, Screen, Select, Widget};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame,
};

/// The navigation operations understood by the prototype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Previous,
    Next,
    Activate,
}

/// A navigation event was presented for a different screen instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaleScreen;

/// Focus for one screen. Terminal acquisition and key decoding stay outside it.
#[derive(Debug)]
pub struct Navigation {
    screen_id: String,
    focused: Option<usize>,
}

impl Navigation {
    pub fn new(screen: &Screen) -> Self {
        Self {
            screen_id: screen.id.clone(),
            focused: screen.choices.iter().position(|choice| choice.enabled),
        }
    }

    pub fn focused(&self) -> Option<usize> {
        self.focused
    }

    /// Move focus or return a selection event; this does not execute the intent.
    pub fn handle(&mut self, screen: &Screen, key: Key) -> Result<Option<Select>, StaleScreen> {
        if self.screen_id != screen.id {
            return Err(StaleScreen);
        }
        let Some(current) = self.focused else {
            return Ok(None);
        };
        match key {
            Key::Previous => {
                if let Some(index) = (0..current).rev().find(|&index| {
                    screen
                        .choices
                        .get(index)
                        .is_some_and(|choice| choice.enabled)
                }) {
                    self.focused = Some(index);
                }
            }
            Key::Next => {
                if let Some(index) =
                    (current.saturating_add(1)..screen.choices.len()).find(|&index| {
                        screen
                            .choices
                            .get(index)
                            .is_some_and(|choice| choice.enabled)
                    })
                {
                    self.focused = Some(index);
                }
            }
            Key::Activate => {
                if let Some(choice) = screen.choices.get(current).filter(|choice| choice.enabled) {
                    return Ok(Some(Select {
                        screen_id: screen.id.clone(),
                        choice_id: choice.id.clone(),
                    }));
                }
            }
        }
        Ok(None)
    }
}

/// A terminal area cannot display the requested view without hiding focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderError {
    AreaTooSmall,
    InvalidFocus,
    FocusedChoiceTooWide,
    /// Full public document does not fit; scrolling and wrapping are not yet implemented.
    ContentDoesNotFit,
    /// Control characters require a safe representation that is not implemented.
    UnsupportedControl,
    /// A grapheme is wider than the available content area.
    GraphemeTooWide,
    /// The document is a different screen instance from the controller's.
    StaleScreen,
}

/// Draw without focus. The caller owns terminal lifetime and input handling.
pub fn render(frame: &mut Frame<'_>, area: Rect, screen: &Screen) -> Result<(), RenderError> {
    render_focused(frame, area, screen, None)
}

/// Draw a viewport containing the focused choice or report that it cannot fit.
pub fn render_focused(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: &Screen,
    focused: Option<usize>,
) -> Result<(), RenderError> {
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    if let Some(index) = focused {
        let choice = screen.choices.get(index).ok_or(RenderError::InvalidFocus)?;
        let suffix = if choice.enabled { "" } else { " [unavailable]" };
        let line = Line::from(format!("{} ({}){}", choice.label, choice.id, suffix));
        if line.width() > usize::from(area.width - 2) {
            return Err(RenderError::FocusedChoiceTooWide);
        }
    }
    let rows = usize::from(area.height.saturating_sub(2));
    let start = focused
        .filter(|&index| index < screen.choices.len())
        .map_or(0, |index| index.saturating_add(1).saturating_sub(rows));
    let lines: Vec<Line<'_>> = screen
        .choices
        .iter()
        .enumerate()
        .skip(start)
        .take(rows)
        .map(|(index, choice)| {
            let suffix = if choice.enabled { "" } else { " [unavailable]" };
            let mut style = if choice.enabled {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::DIM)
            };
            if Some(index) == focused {
                style = style.add_modifier(Modifier::REVERSED);
            }
            Line::styled(format!("{} ({}){}", choice.label, choice.id, suffix), style)
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(screen.title.as_str()),
        ),
        area,
    );
    Ok(())
}

/// Render a document in preorder, keeping the focused choice visible.
/// Input navigation can use `Navigation` with `document.choice_screen()`.
pub fn render_document(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
) -> Result<(), RenderError> {
    render_document_with_labels(frame, area, document, focused_choice, &Labels::english())
}

/// Render public information using labels supplied by the application.
pub fn render_document_with_labels(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    labels: &Labels<'_>,
) -> Result<(), RenderError> {
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let rows = document_rows(document, labels);
    let focus_index = match focused_choice {
        Some(id) => Some(
            rows.iter()
                .position(|(_, choice_id, enabled)| *choice_id == Some(id) && *enabled)
                .ok_or(RenderError::InvalidFocus)?,
        ),
        None => None,
    };
    if let Some(index) = focus_index {
        if Line::from(rows[index].0.as_str()).width() > usize::from(area.width - 2) {
            return Err(RenderError::FocusedChoiceTooWide);
        }
    }
    let height = usize::from(area.height - 2);
    let width = usize::from(area.width - 2);
    if document.title().chars().any(char::is_control)
        || rows
            .iter()
            .any(|(text, _, _)| text.chars().any(char::is_control))
    {
        return Err(RenderError::UnsupportedControl);
    }
    if rows.len() > height
        || Line::from(document.title()).width() > width
        || rows
            .iter()
            .any(|(text, _, _)| Line::from(text.as_str()).width() > width)
    {
        return Err(RenderError::ContentDoesNotFit);
    }
    let start = focus_index.map_or(0, |index| index.saturating_add(1).saturating_sub(height));
    let lines: Vec<Line<'_>> = rows
        .iter()
        .enumerate()
        .skip(start)
        .take(height)
        .map(|(index, (text, _, enabled))| {
            let mut style = if *enabled {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::DIM)
            };
            if Some(index) == focus_index {
                style = style.add_modifier(Modifier::REVERSED);
            }
            Line::styled(text.clone(), style)
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(document.title()),
        ),
        area,
    );
    Ok(())
}

type DocumentRow<'a> = (String, Option<&'a str>, bool);

fn document_rows<'a>(document: &'a Document, labels: &Labels<'_>) -> Vec<DocumentRow<'a>> {
    document
        .entries()
        .into_iter()
        .map(|entry| {
            let indent = "  ".repeat(entry.depth);
            match entry.widget {
                Widget::Group { label, .. } => (format!("{indent}{label}"), None, true),
                Widget::Text { text, .. } => (format!("{indent}{text}"), None, true),
                Widget::Warning { text, .. } => {
                    (format!("{indent}{}: {text}", labels.warning), None, true)
                }
                Widget::Field { label, value, .. } => (
                    format!("{indent}{label}: {}", value.display(labels)),
                    None,
                    true,
                ),
                Widget::Check { label, state, .. } => (
                    format!("{indent}{label}: {}", state.display(labels)),
                    None,
                    true,
                ),
                Widget::Choice(choice) => {
                    let suffix = if choice.enabled {
                        String::new()
                    } else {
                        format!(" [{}]", labels.unavailable)
                    };
                    (
                        format!("{indent}{} ({}){suffix}", choice.label, choice.id),
                        Some(choice.id.as_str()),
                        choice.enabled,
                    )
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{CheckState, Choice, FieldValue, Interaction};
    use ratatui::{backend::TestBackend, Terminal};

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
                Choice {
                    id: "c".into(),
                    label: "Third".into(),
                    enabled: true,
                },
            ],
        }
    }

    #[test]
    fn navigation_skips_disabled_and_core_accepts_selection() {
        let screen = screen();
        let mut nav = Navigation::new(&screen);
        assert_eq!(nav.focused(), Some(0));
        assert_eq!(nav.handle(&screen, Key::Next), Ok(None));
        assert_eq!(nav.focused(), Some(2));
        let event = nav.handle(&screen, Key::Activate).unwrap().unwrap();
        assert_eq!(
            Interaction::new(screen.clone())
                .unwrap()
                .select(&event)
                .unwrap()
                .choice_id,
            "c"
        );
        assert_eq!(nav.handle(&screen, Key::Previous), Ok(None));
        assert_eq!(nav.focused(), Some(0));
        let mut other = screen.clone();
        other.id = "another-instance".into();
        assert_eq!(nav.handle(&other, Key::Activate), Err(StaleScreen));
    }

    #[test]
    fn all_disabled_choices_produce_no_event() {
        let mut screen = screen();
        screen.choices.iter_mut().for_each(|c| c.enabled = false);
        let mut nav = Navigation::new(&screen);
        assert_eq!(nav.focused(), None);
        assert_eq!(nav.handle(&screen, Key::Activate), Ok(None));
    }

    #[test]
    fn cli_and_tui_produce_the_same_event() {
        let screen = screen();
        let mut nav = Navigation::new(&screen);
        nav.handle(&screen, Key::Next).unwrap();
        let tui_event = nav.handle(&screen, Key::Activate).unwrap().unwrap();
        let cli = manyui_cli::parse(&screen, &["c".into()]).unwrap();
        assert_eq!(cli, manyui_cli::Input::Select(tui_event));
    }

    #[test]
    fn document_projection_preserves_order_and_same_choice_event() {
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
        let screen = document.choice_screen();
        let mut nav = Navigation::new(&screen);
        let event = nav.handle(&screen, Key::Activate).unwrap().unwrap();
        assert_eq!(
            manyui_cli::parse(&screen, &["a".into()]),
            Ok(manyui_cli::Input::Select(event))
        );
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| render_document(frame, frame.area(), &document, Some("a")).unwrap())
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..40).map(|x| buffer[(x, 3)].symbol()).collect();
        assert!(row.contains("First (a)"), "{row}");
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document(frame, frame.area(), &document, Some("b")),
                    Err(RenderError::InvalidFocus)
                )
            })
            .unwrap();
    }

    #[test]
    fn public_information_and_skipped_checks_have_localized_output() {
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
            "screen".into(),
            "Informations".into(),
            Widget::Group {
                id: "root".into(),
                label: "Contrôles".into(),
                children: vec![
                    Widget::Field {
                        id: "revision".into(),
                        label: "Révision".into(),
                        value: FieldValue::Unknown,
                    },
                    Widget::Check {
                        id: "verify".into(),
                        label: "Vérification".into(),
                        state: CheckState::Skipped,
                    },
                ],
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| {
                render_document_with_labels(frame, frame.area(), &doc, None, &labels).unwrap()
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let revision: String = (0..40).map(|x| buffer[(x, 2)].symbol()).collect();
        let check: String = (0..40).map(|x| buffer[(x, 3)].symbol()).collect();
        assert!(revision.contains("Révision: inconnu"), "{revision}");
        assert!(check.contains("Vérification: ignoré"), "{check}");
    }

    #[test]
    fn document_overflow_and_control_characters_are_reported() {
        let doc = Document::new(
            "screen".into(),
            "Title".into(),
            Widget::Group {
                id: "root".into(),
                label: "Group".into(),
                children: vec![
                    Widget::Text {
                        id: "one".into(),
                        text: "Line one".into(),
                    },
                    Widget::Text {
                        id: "two".into(),
                        text: "Line two".into(),
                    },
                ],
            },
        )
        .unwrap();
        let unsafe_doc = Document::new(
            "other".into(),
            "Title".into(),
            Widget::Text {
                id: "bad".into(),
                text: "line\nother".into(),
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document(frame, Rect::new(0, 0, 30, 4), &doc, None),
                    Err(RenderError::ContentDoesNotFit)
                );
                assert_eq!(
                    render_document(frame, Rect::new(0, 0, 6, 6), &doc, None),
                    Err(RenderError::ContentDoesNotFit)
                );
                assert_eq!(
                    render_document(frame, frame.area(), &unsafe_doc, None),
                    Err(RenderError::UnsupportedControl)
                );
            })
            .unwrap();
    }

    #[test]
    fn viewport_shows_focus_on_a_small_terminal() {
        let screen = screen();
        let mut terminal = Terminal::new(TestBackend::new(30, 4)).unwrap();
        terminal
            .draw(|frame| render_focused(frame, frame.area(), &screen, Some(2)).unwrap())
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..30).map(|x| buffer[(x, 2)].symbol()).collect();
        assert!(row.contains("Third (c)"), "{row}");
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_focused(frame, Rect::new(0, 0, 0, 0), &screen, Some(2)),
                    Err(RenderError::AreaTooSmall)
                );
                assert_eq!(
                    render_focused(frame, Rect::new(0, 0, 6, 4), &screen, Some(2)),
                    Err(RenderError::FocusedChoiceTooWide)
                );
            })
            .unwrap();
    }
}
