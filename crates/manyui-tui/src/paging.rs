//! Explicit paging of public documents; the active choice remains visible.
use crate::{
    present::{self, Presentation, RowKind},
    RenderError,
};
use manyui_core::{Document, Labels, PrivateView};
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
/// choice stays visible independent of offset: in reading order when its
/// position is on the page, otherwise at the nearest edge of the body. The
/// footer is pinned at the bottom. Unsupported control characters,
/// an invalid focus, insufficient space, or a grapheme wider than the
/// viewport are reported before a frame is drawn.
pub fn render_document_paged(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    requested_offset: usize,
    labels: &Labels<'_>,
) -> Result<PageInfo, RenderError> {
    let presentation = Presentation::new(*labels);
    render_document_paged_with(
        frame,
        area,
        document,
        focused_choice,
        requested_offset,
        &presentation,
    )
}

/// `render_document_paged` with an explicit presentation.
pub fn render_document_paged_with(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    render(
        frame,
        area,
        document,
        None,
        focused_choice,
        requested_offset,
        presentation,
        Mode::Paged,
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
    let presentation = Presentation::new(*labels);
    render_document_complete_with(frame, area, document, focused_choice, &presentation)
}

/// `render_document_complete` with an explicit presentation.
pub fn render_document_complete_with(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    render(
        frame,
        area,
        document,
        None,
        focused_choice,
        0,
        presentation,
        Mode::Complete { qr: true },
    )
}

/// Render a document with content shown on screen only (MUI-018 amendment).
///
/// Always complete: the view is refused rather than paged. A QR matrix is
/// drawn in half blocks with a two-module quiet zone, light modules as blocks
/// for a light-on-dark console, centred; when the view does not fit with it,
/// its public fallback is drawn dimmed instead. On-screen text is bold and is
/// never transliterated: text the console font cannot draw exactly is
/// refused. The caller must clear the terminal once this screen is gone; see
/// [`crate::PrivateTerminal`]. Only ManyUI's own rows are zeroized: the
/// wrapped lines and QR rows built while drawing, Ratatui's buffers and the
/// terminal's cells hold copies that are not.
pub fn render_private_view(
    frame: &mut Frame<'_>,
    area: Rect,
    view: &PrivateView,
    focused_choice: Option<&str>,
    presentation: &Presentation<'_>,
) -> Result<PageInfo, RenderError> {
    let document = view.document();
    match render(
        frame,
        area,
        document,
        Some(view),
        focused_choice,
        0,
        presentation,
        Mode::Complete { qr: true },
    ) {
        Err(RenderError::ContentDoesNotFit) => render(
            frame,
            area,
            document,
            Some(view),
            focused_choice,
            0,
            presentation,
            Mode::Complete { qr: false },
        ),
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Paged,
    /// Everything visible at once; `qr` draws matrices instead of fallbacks.
    Complete {
        qr: bool,
    },
}

/// A QR matrix as half-block rows, two modules per cell vertically, with a
/// quiet zone of two modules. Light modules are drawn as blocks, since the
/// console draws light on dark; scanners then see dark modules on light.
fn qr_lines(width: usize, modules: &[bool]) -> Vec<String> {
    const QUIET: usize = 2;
    let side = width + 2 * QUIET;
    let dark = |x: usize, y: usize| {
        (QUIET..QUIET + width).contains(&x)
            && (QUIET..QUIET + width).contains(&y)
            && modules
                .get((y - QUIET) * width + (x - QUIET))
                .copied()
                .unwrap_or(false)
    };
    let light = |x: usize, y: usize| !dark(x, y);
    (0..side.div_ceil(2))
        .map(|row| {
            (0..side)
                .map(|x| {
                    match (
                        light(x, 2 * row),
                        2 * row + 1 < side && light(x, 2 * row + 1),
                    ) {
                        (true, true) => '\u{2588}',
                        (true, false) => '\u{2580}',
                        (false, true) => '\u{2584}',
                        (false, false) => ' ',
                    }
                })
                .collect()
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    view: Option<&PrivateView>,
    focused_choice: Option<&str>,
    requested_offset: usize,
    presentation: &Presentation<'_>,
    mode: Mode,
) -> Result<PageInfo, RenderError> {
    let complete = mode != Mode::Paged;
    let draw_qr = mode == Mode::Complete { qr: true };
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let width = usize::from(area.width - 2);
    let height = usize::from(area.height - 2);
    let title = presentation.title(document);
    if title.chars().any(char::is_control) {
        return Err(RenderError::UnsupportedControl);
    }
    if Line::from(title.as_str()).width() > width {
        return Err(RenderError::ContentDoesNotFit);
    }
    let entries = document.display_entries();
    let footer_entries = document.footer_entries();
    let rows = present::rows(&entries, presentation, focused_choice, view)?;
    let footer_rows = present::rows(&footer_entries, presentation, focused_choice, view)?;
    if rows
        .iter()
        .chain(&footer_rows)
        .any(|row| row.text.chars().any(|ch| ch.is_control() && ch != '\n'))
    {
        return Err(RenderError::UnsupportedControl);
    }
    let focus_index = match focused_choice {
        Some(id) => Some(
            rows.iter()
                .position(|row| row.choice == Some(id) && row.selectable())
                .ok_or(RenderError::InvalidFocus)?,
        ),
        None => None,
    };
    let mut body = Vec::new();
    let mut focused_line = None;
    // Wrapped rows before the focused choice: its natural position.
    let mut focus_position = 0;
    for (index, row) in rows.iter().enumerate() {
        let wrapped = wrap(&row.text, width)?;
        let focused = Some(index) == focus_index;
        if focused {
            if wrapped.len() != 1 {
                return Err(RenderError::FocusedChoiceTooWide);
            }
            focus_position = body.len();
            focused_line = wrapped
                .into_iter()
                .next()
                .map(|line| Line::styled(line, row.style(presentation, true)));
        } else if let RowKind::Matrix {
            width: side,
            modules,
        } = row.kind
        {
            let lines = qr_lines(side, modules);
            let qr_width = lines.first().map_or(0, |line| line.chars().count());
            if draw_qr && qr_width <= width {
                // Centred as ratatui centres (and the Installer TUI draws):
                // an odd spare column goes to the left.
                let pad = " ".repeat(width / 2 - qr_width / 2);
                body.extend(
                    lines
                        .into_iter()
                        .map(|line| Line::from(format!("{pad}{line}"))),
                );
            } else {
                let dim = Style::default().add_modifier(Modifier::DIM);
                body.extend(wrapped.into_iter().map(|line| Line::styled(line, dim)));
            }
        } else {
            let style = row.style(presentation, false);
            body.extend(wrapped.into_iter().map(|line| Line::styled(line, style)));
        }
    }
    let mut footer = Vec::new();
    for row in &footer_rows {
        let style = row.style(presentation, false);
        footer.extend(
            wrap(&row.text, width)?
                .into_iter()
                .map(|line| Line::styled(line, style)),
        );
    }
    let pinned = footer.len() + usize::from(focused_line.is_some());
    if pinned > height {
        return Err(if complete {
            RenderError::ContentDoesNotFit
        } else {
            RenderError::AreaTooSmall
        });
    }
    let body_height = height - pinned;
    if body_height == 0 && !body.is_empty() {
        return Err(if complete {
            RenderError::ContentDoesNotFit
        } else {
            RenderError::AreaTooSmall
        });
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
        // In reading order when its position is on this page, otherwise
        // pinned at the nearest edge so that it stays visible.
        let at = if focus_position < offset {
            0
        } else if focus_position <= offset + lines.len() {
            focus_position - offset
        } else {
            lines.len().max(body_height)
        };
        if at > lines.len() {
            lines.resize(at, Line::default());
        }
        lines.insert(at, focus);
    }
    if !footer.is_empty() {
        lines.resize(body_height + pinned - footer.len(), Line::default());
    }
    lines.extend(footer);
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_set(presentation.border_set())
                .border_style(presentation.theme.border)
                .title(title),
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

/// Wrap at word boundaries, breaking a word only when it is wider than the
/// line, and never inside a grapheme cluster. Whitespace at a break is
/// dropped; every other character is kept in order.
fn wrap(text: &str, width: usize) -> Result<Vec<String>, RenderError> {
    let mut result = Vec::new();
    for logical in text.split('\n') {
        let mut line = String::new();
        let mut cells = 0;
        for token in tokens(logical) {
            let size = token.width();
            let blank = token.chars().all(char::is_whitespace);
            if cells + size <= width {
                line.push_str(token);
                cells += size;
            } else if blank {
                result.push(std::mem::take(&mut line));
                cells = 0;
            } else if size <= width {
                result.push(std::mem::take(&mut line).trim_end().to_owned());
                line.push_str(token);
                cells = size;
            } else {
                for grapheme in token.graphemes(true) {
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
            }
        }
        result.push(line);
    }
    Ok(result)
}

/// Alternating runs of whitespace and non-whitespace graphemes.
fn tokens(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut blank = None;
    for (index, grapheme) in text.grapheme_indices(true) {
        let is_blank = grapheme.chars().all(char::is_whitespace);
        if blank.is_some_and(|b| b != is_blank) {
            result.push(&text[start..index]);
            start = index;
        }
        blank = Some(is_blank);
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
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
        assert_eq!(
            wrap("could not be applied. Check what", 20).unwrap(),
            ["could not be", "applied. Check what"]
        );
        assert_eq!(wrap("abcdefgh ij", 4).unwrap(), ["abcd", "efgh", "ij"]);
        let text = "Keyboard layout fr: the console uses another layout. Check it.";
        let wrapped = wrap(text, 17).unwrap();
        assert!(wrapped.iter().all(|line| line.width() <= 17), "{wrapped:?}");
        assert_eq!(
            wrapped.concat().replace(' ', ""),
            text.replace(' ', ""),
            "only spaces at breaks are dropped"
        );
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
            let inner: Vec<String> = (1..5)
                .map(|y| (1..23).map(|x| buffer[(x, y)].symbol()).collect())
                .collect();
            assert_eq!(
                inner
                    .iter()
                    .filter(|row| row.contains("Back (back)"))
                    .count(),
                1,
                "focus visible exactly once: {inner:?}"
            );
            assert_eq!(page.visible_content_rows, 3);
            all_rows.extend(inner);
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
