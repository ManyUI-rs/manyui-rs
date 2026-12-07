//! Ratatui projection and toolkit-independent keyboard navigation.
use manyui_core::{Screen, Select};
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

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Interaction};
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
