//! Toolkit-independent key handling for paged documents (MUI-022).
use crate::{render_document_paged, Key, Navigation, PageInfo, RenderError, StaleScreen};
use manyui_core::{Document, Labels, Screen, Select};
use ratatui::{layout::Rect, Frame};

/// Abstract keys for a paged document. Decoding terminal input is separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentKey {
    /// Focus the previous enabled choice, or scroll one row without choices.
    Previous,
    /// Focus the next enabled choice, or scroll one row without choices.
    Next,
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// Return a selection event for the focused enabled choice.
    Activate,
    /// The user asked to leave this screen without choosing.
    Cancel,
    /// The user interrupted the program, for example with Ctrl+C.
    Interrupt,
}

/// Result of one key. No outcome executes an intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Focus or offset may have changed; redraw.
    Continue,
    Select(Select),
    Cancel,
    Interrupt,
}

/// Focus and scroll state for one document instance.
///
/// Scroll keys are clamped to the bounds reported by the last successful
/// [`DocumentController::render`]; before that, they are ignored.
#[derive(Debug)]
pub struct DocumentController {
    screen: Screen,
    navigation: Navigation,
    offset: usize,
    page: Option<PageInfo>,
}

impl DocumentController {
    pub fn new(document: &Document) -> Self {
        let screen = document.choice_screen();
        let navigation = Navigation::new(&screen);
        Self {
            screen,
            navigation,
            offset: 0,
            page: None,
        }
    }

    /// ID of the focused enabled choice, if any.
    pub fn focused_choice(&self) -> Option<&str> {
        self.navigation
            .focused()
            .and_then(|index| self.screen.choices.get(index))
            .map(|choice| choice.id.as_str())
    }

    /// Requested scroll offset in wrapped display rows.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Bounds from the last successful render.
    pub fn page(&self) -> Option<PageInfo> {
        self.page
    }

    /// Render the current page and record its clamped bounds.
    ///
    /// On error, the previous bounds are discarded so that scrolling cannot use
    /// a geometry that is no longer displayed.
    pub fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        document: &Document,
        labels: &Labels<'_>,
    ) -> Result<PageInfo, RenderError> {
        if document.screen_id() != self.screen.id {
            self.page = None;
            return Err(RenderError::StaleScreen);
        }
        let focused = self.focused_choice().map(str::to_owned);
        match render_document_paged(
            frame,
            area,
            document,
            focused.as_deref(),
            self.offset,
            labels,
        ) {
            Ok(page) => {
                self.offset = page.offset;
                self.page = Some(page);
                Ok(page)
            }
            Err(error) => {
                self.page = None;
                Err(error)
            }
        }
    }

    /// Apply one key to the document that is currently displayed.
    pub fn handle(
        &mut self,
        document: &Document,
        key: DocumentKey,
    ) -> Result<Outcome, StaleScreen> {
        if document.screen_id() != self.screen.id {
            return Err(StaleScreen);
        }
        let has_focus = self.navigation.focused().is_some();
        match key {
            DocumentKey::Previous if has_focus => {
                self.navigation.handle(&self.screen, Key::Previous)?;
            }
            DocumentKey::Next if has_focus => {
                self.navigation.handle(&self.screen, Key::Next)?;
            }
            DocumentKey::Previous | DocumentKey::LineUp => {
                self.scroll_to(|o, _| o.saturating_sub(1))
            }
            DocumentKey::Next | DocumentKey::LineDown => self.scroll_to(|o, _| o.saturating_add(1)),
            DocumentKey::PageUp => {
                self.scroll_to(|o, page| o.saturating_sub(page.visible_content_rows.max(1)))
            }
            DocumentKey::PageDown => {
                self.scroll_to(|o, page| o.saturating_add(page.visible_content_rows.max(1)))
            }
            DocumentKey::Top => self.scroll_to(|_, _| 0),
            DocumentKey::Bottom => self.scroll_to(|_, page| page.max_offset),
            DocumentKey::Activate => {
                if let Some(event) = self.navigation.handle(&self.screen, Key::Activate)? {
                    return Ok(Outcome::Select(event));
                }
            }
            DocumentKey::Cancel => return Ok(Outcome::Cancel),
            DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
        }
        Ok(Outcome::Continue)
    }

    fn scroll_to(&mut self, next: impl FnOnce(usize, PageInfo) -> usize) {
        if let Some(page) = self.page {
            self.offset = next(self.offset, page).min(page.max_offset);
        }
    }
}

/// Map a crossterm key event; returns `None` for releases and unmapped keys.
///
/// Up/Shift+Tab and Down/Tab move focus, Page Up/Down, Home and End scroll,
/// Enter activates, Escape cancels and Ctrl+C interrupts. Serial consoles may
/// not send navigation keys, so a few printable keys only scroll: Space/`b`
/// page down/up, `j`/`k` one row down/up, `g`/`G` top/bottom. Printable
/// characters never activate, cancel or move focus.
#[cfg(feature = "crossterm")]
pub fn decode_key(event: &ratatui::crossterm::event::KeyEvent) -> Option<DocumentKey> {
    use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let modifiers = event.modifiers;
    if modifiers == KeyModifiers::CONTROL && event.code == KeyCode::Char('c') {
        return Some(DocumentKey::Interrupt);
    }
    if event.code == KeyCode::BackTab && (modifiers - KeyModifiers::SHIFT).is_empty() {
        return Some(DocumentKey::Previous);
    }
    if let KeyCode::Char(ch) = event.code {
        // Some terminals report Shift with an upper-case character.
        if !(modifiers - KeyModifiers::SHIFT).is_empty() {
            return None;
        }
        return match ch {
            ' ' => Some(DocumentKey::PageDown),
            'b' => Some(DocumentKey::PageUp),
            'j' => Some(DocumentKey::LineDown),
            'k' => Some(DocumentKey::LineUp),
            'g' => Some(DocumentKey::Top),
            'G' => Some(DocumentKey::Bottom),
            _ => None,
        };
    }
    if !modifiers.is_empty() {
        return None;
    }
    Some(match event.code {
        KeyCode::Up => DocumentKey::Previous,
        KeyCode::Down | KeyCode::Tab => DocumentKey::Next,
        KeyCode::PageUp => DocumentKey::PageUp,
        KeyCode::PageDown => DocumentKey::PageDown,
        KeyCode::Home => DocumentKey::Top,
        KeyCode::End => DocumentKey::Bottom,
        KeyCode::Enter => DocumentKey::Activate,
        KeyCode::Esc => DocumentKey::Cancel,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Interaction, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn choice(id: &str, enabled: bool) -> Widget {
        Widget::Choice(Choice {
            id: id.into(),
            label: id.to_uppercase(),
            enabled,
        })
    }

    fn document(id: &str, lines: usize, choices: Vec<Widget>) -> Document {
        let mut children: Vec<Widget> = (0..lines)
            .map(|index| Widget::Text {
                id: format!("line-{index}"),
                text: format!("Information {index}"),
            })
            .collect();
        children.extend(choices);
        Document::new(
            id.into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: "Details".into(),
                children,
            },
        )
        .unwrap()
    }

    fn draw(
        terminal: &mut Terminal<TestBackend>,
        c: &mut DocumentController,
        doc: &Document,
    ) -> PageInfo {
        let mut page = None;
        terminal
            .draw(|frame| {
                page = Some(
                    c.render(frame, frame.area(), doc, &Labels::english())
                        .unwrap(),
                )
            })
            .unwrap();
        page.unwrap()
    }

    #[test]
    fn scroll_keys_are_clamped_and_never_select() {
        let doc = document("s", 60, vec![choice("back", true), choice("go", true)]);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.handle(&doc, DocumentKey::PageDown), Ok(Outcome::Continue));
        assert_eq!(c.offset(), 0, "no bounds before the first render");
        let page = draw(&mut terminal, &mut c, &doc);
        assert!(page.max_offset > 0);
        for key in [
            DocumentKey::LineDown,
            DocumentKey::PageDown,
            DocumentKey::PageDown,
            DocumentKey::PageDown,
            DocumentKey::Bottom,
            DocumentKey::LineDown,
        ] {
            assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
            assert!(c.offset() <= page.max_offset);
        }
        assert_eq!(c.offset(), page.max_offset);
        let page = draw(&mut terminal, &mut c, &doc);
        assert_eq!(page.offset, page.max_offset);
        let screen: String = (0..24)
            .flat_map(|y| (0..80).map(move |x| (x, y)))
            .map(|(x, y)| terminal.backend().buffer()[(x, y)].symbol().to_owned())
            .collect();
        assert!(
            screen.contains("BACK (back)"),
            "focus visible at the last page"
        );
        c.handle(&doc, DocumentKey::PageUp).unwrap();
        assert_eq!(c.offset(), page.max_offset - page.visible_content_rows);
        c.handle(&doc, DocumentKey::Top).unwrap();
        assert_eq!(c.offset(), 0);
        c.handle(&doc, DocumentKey::LineUp).unwrap();
        assert_eq!(c.offset(), 0);
        assert_eq!(c.focused_choice(), Some("back"));
    }

    #[test]
    fn focus_skips_disabled_and_activation_matches_cli() {
        let doc = document(
            "s",
            2,
            vec![
                choice("back", true),
                choice("off", false),
                choice("go", true),
            ],
        );
        let mut c = DocumentController::new(&doc);
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("go"));
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("go"));
        let Ok(Outcome::Select(event)) = c.handle(&doc, DocumentKey::Activate) else {
            panic!("expected selection");
        };
        let screen = doc.choice_screen();
        assert_eq!(
            manyui_cli::parse(&screen, &["go".into()]),
            Ok(manyui_cli::Input::Select(event.clone()))
        );
        assert_eq!(
            Interaction::new(screen)
                .unwrap()
                .select(&event)
                .unwrap()
                .choice_id,
            "go"
        );
        c.handle(&doc, DocumentKey::Previous).unwrap();
        assert_eq!(c.focused_choice(), Some("back"));
    }

    #[test]
    fn cancel_interrupt_and_stale_documents() {
        let doc = document("s", 1, vec![choice("back", true)]);
        let other = document("s2", 1, vec![choice("back", true)]);
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.handle(&doc, DocumentKey::Cancel), Ok(Outcome::Cancel));
        assert_eq!(
            c.handle(&doc, DocumentKey::Interrupt),
            Ok(Outcome::Interrupt)
        );
        assert_eq!(c.handle(&other, DocumentKey::Activate), Err(StaleScreen));
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    c.render(frame, frame.area(), &other, &Labels::english()),
                    Err(RenderError::StaleScreen)
                )
            })
            .unwrap();
    }

    #[test]
    fn without_choices_arrows_scroll_and_activation_is_inert() {
        let doc = document("s", 30, vec![choice("off", false)]);
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_choice(), None);
        draw(&mut terminal, &mut c, &doc);
        c.handle(&doc, DocumentKey::Next).unwrap();
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.offset(), 2);
        c.handle(&doc, DocumentKey::Previous).unwrap();
        assert_eq!(c.offset(), 1);
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    }

    #[test]
    fn failed_render_discards_bounds() {
        let doc = document("s", 30, vec![choice("back", true)]);
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        let mut c = DocumentController::new(&doc);
        draw(&mut terminal, &mut c, &doc);
        terminal
            .draw(|frame| {
                assert_eq!(
                    c.render(frame, Rect::new(0, 0, 40, 3), &doc, &Labels::english()),
                    Err(RenderError::AreaTooSmall)
                )
            })
            .unwrap();
        assert_eq!(c.page(), None);
        c.handle(&doc, DocumentKey::Bottom).unwrap();
        assert_eq!(c.offset(), 0);
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn crossterm_decoding_ignores_release_and_text() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        for (ch, modifiers, expected) in [
            (' ', KeyModifiers::NONE, DocumentKey::PageDown),
            ('b', KeyModifiers::NONE, DocumentKey::PageUp),
            ('j', KeyModifiers::NONE, DocumentKey::LineDown),
            ('k', KeyModifiers::NONE, DocumentKey::LineUp),
            ('g', KeyModifiers::NONE, DocumentKey::Top),
            ('G', KeyModifiers::SHIFT, DocumentKey::Bottom),
            ('G', KeyModifiers::NONE, DocumentKey::Bottom),
        ] {
            assert_eq!(
                decode_key(&key(KeyCode::Char(ch), modifiers)),
                Some(expected)
            );
        }
        for ch in ['y', 'n', 'q', '\n', '\r'] {
            assert_eq!(
                decode_key(&key(KeyCode::Char(ch), KeyModifiers::NONE)),
                None
            );
        }
        assert_eq!(
            decode_key(&key(KeyCode::Char('j'), KeyModifiers::ALT)),
            None
        );
        assert_eq!(
            decode_key(&key(KeyCode::Enter, KeyModifiers::NONE)),
            Some(DocumentKey::Activate)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(DocumentKey::Interrupt)
        );
        assert_eq!(
            decode_key(&key(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(DocumentKey::Previous)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Tab, KeyModifiers::NONE)),
            Some(DocumentKey::Next)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Esc, KeyModifiers::NONE)),
            Some(DocumentKey::Cancel)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Char('y'), KeyModifiers::NONE)),
            None
        );
        assert_eq!(decode_key(&key(KeyCode::Enter, KeyModifiers::ALT)), None);
        let mut release = key(KeyCode::Enter, KeyModifiers::NONE);
        release.kind = KeyEventKind::Release;
        assert_eq!(decode_key(&release), None);
    }
}
