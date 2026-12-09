//! Explicit paging of public documents; the active choice remains visible.
use crate::{document_rows, RenderError};
use manyui_core::{Document, Labels};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Scroll position and dimensions, containing no document text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageInfo {
    /// Effective first content row after clamping the requested offset.
    pub offset: usize,
    /// Largest useful offset. The caller can request a larger offset safely.
    pub max_offset: usize,
    /// Number of wrapped rows outside the pinned choice.
    pub content_rows: usize,
    /// Number of content rows in this viewport.
    pub visible_content_rows: usize,
}

/// Render a page of a public document without executing any action.
///
/// Offset counts wrapped display rows. The caller owns scroll keys and can
/// render offsets from zero through `PageInfo::max_offset`. An enabled focused
/// choice is pinned at the bottom of the content area, independent of offset.
/// Unsupported control characters, an invalid focus, insufficient space, or a
/// grapheme wider than the viewport are reported before a frame is drawn.
pub fn render_document_paged(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    requested_offset: usize,
    labels: &Labels<'_>,
) -> Result<PageInfo, RenderError> {
    render(
        frame,
        area,
        document,
        focused_choice,
        requested_offset,
        labels,
        false,
    )
}

/// Render a document whose content must all be visible at once, wrapped.
///
/// Use this for screens where hiding any line behind a scroll position would
/// be unsafe, such as a confirmation listing what will be erased. Returns
/// `ContentDoesNotFit` before anything is drawn when scrolling would be needed.
pub fn render_document_complete(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    labels: &Labels<'_>,
) -> Result<PageInfo, RenderError> {
    render(frame, area, document, focused_choice, 0, labels, true)
}

fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    requested_offset: usize,
    labels: &Labels<'_>,
    complete: bool,
) -> Result<PageInfo, RenderError> {
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let width = usize::from(area.width - 2);
    let height = usize::from(area.height - 2);
    if document.title().chars().any(char::is_control) {
        return Err(RenderError::UnsupportedControl);
    }
    if Line::from(document.title()).width() > width {
        return Err(RenderError::ContentDoesNotFit);
    }
    let rows = document_rows(document, labels);
    if rows
        .iter()
        .any(|(text, _, _)| text.chars().any(|ch| ch.is_control() && ch != '\n'))
    {
        return Err(RenderError::UnsupportedControl);
    }
    let focus_index = match focused_choice {
        Some(id) => Some(
            rows.iter()
                .position(|(_, choice_id, enabled)| *choice_id == Some(id) && *enabled)
                .ok_or(RenderError::InvalidFocus)?,
        ),
        None => None,
    };
    let mut body = Vec::new();
    let mut focused_line = None;
    for (index, (text, _, enabled)) in rows.iter().enumerate() {
        let wrapped = wrap(text, width)?;
        if Some(index) == focus_index {
            if wrapped.len() != 1 {
                return Err(RenderError::FocusedChoiceTooWide);
            }
            focused_line = wrapped.into_iter().next();
        } else {
            let style = if *enabled {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::DIM)
            };
            body.extend(wrapped.into_iter().map(|line| Line::styled(line, style)));
        }
    }
    let body_height = height - usize::from(focused_line.is_some());
    if body_height == 0 && !body.is_empty() {
        return Err(RenderError::AreaTooSmall);
    }
    let max_offset = body.len().saturating_sub(body_height);
    if complete && max_offset > 0 {
        return Err(RenderError::ContentDoesNotFit);
    }
    let offset = requested_offset.min(max_offset);
    let visible_content_rows = body.len().saturating_sub(offset).min(body_height);
    let mut lines: Vec<Line<'_>> = body
        .iter()
        .skip(offset)
        .take(body_height)
        .cloned()
        .collect();
    if let Some(focus) = focused_line {
        lines.resize(body_height, Line::default());
        lines.push(Line::styled(
            focus,
            Style::default().add_modifier(Modifier::REVERSED),
        ));
    }
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(document.title()),
        ),
        area,
    );
    Ok(PageInfo {
        offset,
        max_offset,
        content_rows: body.len(),
        visible_content_rows,
    })
}

/// Hard-wrap without breaking grapheme clusters, preserving all characters.
fn wrap(text: &str, width: usize) -> Result<Vec<String>, RenderError> {
    let mut result = Vec::new();
    for logical in text.split('\n') {
        let mut line = String::new();
        let mut cells = 0;
        for grapheme in logical.graphemes(true) {
            let size = grapheme.width();
            if size > width {
                return Err(RenderError::GraphemeTooWide);
            }
            if cells + size > width {
                result.push(std::mem::take(&mut line));
                cells = 0;
            }
            line.push_str(grapheme);
            cells += size;
        }
        result.push(line);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn document() -> Document {
        Document::new(
            "instance".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: "Details".into(),
                children: vec![
                    Widget::Text {
                        id: "digest".into(),
                        text: "0123456789abcdef0123456789abcdef".into(),
                    },
                    Widget::Text {
                        id: "serial".into(),
                        text: "Serial: DISK-SERIAL-EXAMPLE".into(),
                    },
                    Widget::Choice(Choice {
                        id: "back".into(),
                        label: "Back".into(),
                        enabled: true,
                    }),
                    Widget::Choice(Choice {
                        id: "go".into(),
                        label: "Continue".into(),
                        enabled: true,
                    }),
                    Widget::Choice(Choice {
                        id: "disabled".into(),
                        label: "Unavailable".into(),
                        enabled: false,
                    }),
                ],
            },
        )
        .unwrap()
    }

    #[test]
    fn wraps_graphemes_without_losing_text() {
        let original = "A👩‍💻é界Z";
        let wrapped = wrap(original, 3).unwrap();
        assert_eq!(wrapped.concat(), original);
        assert!(wrapped.iter().all(|line| line.width() <= 3));
        assert_eq!(wrap("界", 1), Err(RenderError::GraphemeTooWide));
        assert_eq!(wrap("a\n\nb", 4).unwrap(), ["a", "", "b"]);
    }

    #[test]
    fn long_content_is_reachable_while_focus_stays_visible() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        let mut previous = 0;
        let mut first = true;
        let mut all_rows = Vec::new();
        let mut offset = 0;
        loop {
            let mut info = None;
            terminal
                .draw(|frame| {
                    info = Some(
                        render_document_paged(
                            frame,
                            frame.area(),
                            &doc,
                            Some("back"),
                            offset,
                            &Labels::english(),
                        )
                        .unwrap(),
                    );
                })
                .unwrap();
            let page = info.unwrap();
            let buffer = terminal.backend().buffer();
            let focused: String = (0..24).map(|x| buffer[(x, 4)].symbol()).collect();
            assert!(focused.contains("Back (back)"), "{focused}");
            for y in 1..=page.visible_content_rows as u16 {
                let row: String = (1..23).map(|x| buffer[(x, y)].symbol()).collect();
                all_rows.push(row);
            }
            if !first {
                assert!(page.offset > previous);
            }
            first = false;
            previous = page.offset;
            if page.offset == page.max_offset {
                break;
            }
            offset = page.offset + 1;
        }
        assert!(all_rows.iter().any(|row| row.contains("0123456789abcdef")));
        assert!(all_rows.iter().any(|row| row.contains("DISK-SERIAL")));
        assert!(all_rows.iter().any(|row| row.contains("Continue (go)")));
        let compact = all_rows.join("").replace(' ', "");
        assert!(compact.contains("0123456789abcdef0123456789abcdef"));
        assert!(compact.contains("DISK-SERIAL-EXAMPLE"));
    }

    #[test]
    fn eighty_by_twenty_four_keeps_focus_and_reaches_last_line() {
        let mut children = Vec::new();
        for index in 0..35 {
            children.push(Widget::Text {
                id: format!("line-{index}"),
                text: format!("Information {index}"),
            });
        }
        children.push(Widget::Text {
            id: "last".into(),
            text: "Last item SERIAL-EXAMPLE-0123456789".into(),
        });
        children.push(Widget::Choice(Choice {
            id: "back".into(),
            label: "Back".into(),
            enabled: true,
        }));
        let doc = Document::new(
            "screen".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: "Details".into(),
                children,
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut info = None;
        terminal
            .draw(|frame| {
                info = Some(
                    render_document_paged(
                        frame,
                        frame.area(),
                        &doc,
                        Some("back"),
                        0,
                        &Labels::english(),
                    )
                    .unwrap(),
                );
            })
            .unwrap();
        let max_offset = info.unwrap().max_offset;
        assert!(max_offset > 0);
        terminal
            .draw(|frame| {
                render_document_paged(
                    frame,
                    frame.area(),
                    &doc,
                    Some("back"),
                    max_offset,
                    &Labels::english(),
                )
                .unwrap();
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (1..23)
            .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        assert!(rows
            .iter()
            .any(|row| row.contains("Last item SERIAL-EXAMPLE-0123456789")));
        assert!(rows.last().unwrap().contains("Back (back)"));
    }

    #[test]
    fn reports_invalid_focus_controls_and_small_area() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document_paged(
                        frame,
                        frame.area(),
                        &doc,
                        Some("disabled"),
                        0,
                        &Labels::english()
                    ),
                    Err(RenderError::InvalidFocus)
                );
                assert_eq!(
                    render_document_paged(
                        frame,
                        Rect::new(0, 0, 24, 3),
                        &doc,
                        Some("back"),
                        0,
                        &Labels::english()
                    ),
                    Err(RenderError::AreaTooSmall)
                );
            })
            .unwrap();
        let unsafe_doc = Document::new(
            "unsafe".into(),
            "Title".into(),
            Widget::Text {
                id: "t".into(),
                text: "bad\u{1b}text".into(),
            },
        )
        .unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document_paged(
                        frame,
                        frame.area(),
                        &unsafe_doc,
                        None,
                        0,
                        &Labels::english()
                    ),
                    Err(RenderError::UnsupportedControl)
                )
            })
            .unwrap();
    }

    #[test]
    fn complete_rendering_refuses_hidden_content_before_drawing() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document_complete(
                        frame,
                        frame.area(),
                        &doc,
                        Some("back"),
                        &Labels::english()
                    ),
                    Err(RenderError::ContentDoesNotFit)
                );
            })
            .unwrap();
        let blank: String = (0..24)
            .map(|x| terminal.backend().buffer()[(x, 0)].symbol())
            .collect();
        assert_eq!(blank.trim(), "", "nothing drawn on refusal");
        let mut terminal = Terminal::new(TestBackend::new(24, 12)).unwrap();
        terminal
            .draw(|frame| {
                let page = render_document_complete(
                    frame,
                    frame.area(),
                    &doc,
                    Some("back"),
                    &Labels::english(),
                )
                .unwrap();
                assert_eq!(page.max_offset, 0);
            })
            .unwrap();
    }

    #[test]
    fn scroll_is_clamped_and_no_focus_can_page() {
        let doc = document();
        let mut terminal = Terminal::new(TestBackend::new(24, 6)).unwrap();
        terminal
            .draw(|frame| {
                let page = render_document_paged(
                    frame,
                    frame.area(),
                    &doc,
                    None,
                    usize::MAX,
                    &Labels::english(),
                )
                .unwrap();
                assert_eq!(page.offset, page.max_offset);
                assert!(page.content_rows > page.visible_content_rows);
            })
            .unwrap();
    }
}
