//! Ratatui presentation of the core's read-only screen.
use manyui_core::Screen;
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame,
};

/// Draw the screen in the provided frame; input handling is deliberately separate.
pub fn render(frame: &mut Frame<'_>, area: Rect, screen: &Screen) {
    let lines: Vec<Line<'_>> = screen
        .choices
        .iter()
        .map(|choice| {
            let suffix = if choice.enabled { "" } else { " [unavailable]" };
            let style = if choice.enabled {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::DIM)
            };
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::Choice;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn renders_read_only_choices() {
        let screen = Screen {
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
        };
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| render(frame, frame.area(), &screen))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..40).map(|x| buffer[(x, 2)].symbol()).collect();
        assert!(row.contains("Second (b) [unavailable]"), "{row}");
    }
}
