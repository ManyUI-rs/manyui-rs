//! Toolkit-independent key handling for paged documents (MUI-022).
use crate::{
    paging::render_document_paged_focus, Focus, Key, Navigation, PageInfo, Presentation,
    RenderError, StaleScreen,
};
use manyui_core::{
    Document, ItemIntent, Labels, ListFocus, ListKey, Screen, Select, TileFocus, TileKey, Widget,
};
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
    /// Return a selection event for the focused enabled choice, or activate
    /// the focused row once it has been drawn.
    Activate,
    /// Move focus to the next zone: the next tree or table, or the choices.
    /// Without trees or tables, the same as `Next`.
    NextZone,
    /// The previous zone; without trees or tables, the same as `Previous`.
    PreviousZone,
    /// Tree: collapse, or go to the parent.
    Left,
    /// Tree: expand, or go to the first child.
    Right,
    /// Table: sort by the next column.
    SortNext,
    /// Table: reverse the sort.
    SortReverse,
    /// Tiles: leave the current level (zoom out).
    Back,
    /// The user asked to leave this screen without choosing.
    Cancel,
    /// The user interrupted the program, for example with Ctrl+C.
    Interrupt,
}

/// Result of one key. No outcome executes an intent.
///
/// More variants may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Focus or offset may have changed; redraw.
    Continue,
    Select(Select),
    /// An intent on a tree or table row, checked against the document shown
    /// (MUI-027). The application checks it again and decides.
    Intent(ItemIntent),
    Cancel,
    Interrupt,
}

/// Why [`DocumentController::set_focused_choice`] refused a focus.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusError {
    /// The document is not this controller's screen.
    StaleScreen,
    /// The ID is not an enabled choice of the screen.
    UnknownChoice,
}

/// Focus and scroll state for one document instance.
///
/// Scroll keys are clamped to the bounds reported by the last successful
/// [`DocumentController::render`]; before that, they are ignored.
#[derive(Clone, Debug)]
pub struct DocumentController {
    screen: Screen,
    navigation: Navigation,
    offset: usize,
    page: Option<PageInfo>,
    /// One focus per tree, table or tiles, in document order.
    lists: Vec<Zone>,
    /// The tree, table or tiles that has focus; `None` for the choices.
    zone: Option<usize>,
    revision: Option<u64>,
}

/// The focus of one tree, table or tiles.
#[derive(Clone, Debug)]
enum Zone {
    List(ListFocus),
    Tiles(TileFocus),
}

impl Zone {
    fn widget(&self) -> &str {
        match self {
            Self::List(focus) => focus.widget(),
            Self::Tiles(focus) => focus.widget(),
        }
    }

    fn item(&self) -> Option<&str> {
        match self {
            Self::List(focus) => focus.focused_item(),
            Self::Tiles(focus) => focus.selected(),
        }
    }

    fn shown(&mut self) {
        match self {
            Self::List(focus) => focus.shown(),
            Self::Tiles(focus) => focus.shown(),
        }
    }

    fn rebase(&mut self, document: &Document) {
        match self {
            Self::List(focus) => focus.rebase(document),
            Self::Tiles(focus) => focus.rebase(document),
        }
    }
}

impl DocumentController {
    pub fn new(document: &Document) -> Self {
        let screen = document.choice_screen();
        let navigation = Navigation::new(&screen);
        let lists: Vec<Zone> = document
            .entries()
            .into_iter()
            .filter_map(|entry| match entry.widget {
                Widget::Tree { .. } | Widget::Table { .. } => {
                    ListFocus::new(document, entry.widget.id()).map(Zone::List)
                }
                Widget::Tiles { .. } => {
                    TileFocus::new(document, entry.widget.id()).map(Zone::Tiles)
                }
                _ => None,
            })
            .collect();
        // Focus starts in the first tree, table or tiles, the screen's
        // content.
        let zone = (!lists.is_empty()).then_some(0);
        Self {
            screen,
            navigation,
            offset: 0,
            page: None,
            lists,
            zone,
            revision: document.revision(),
        }
    }

    /// The focused tree or table row, or the selected tile: its widget and
    /// item IDs.
    pub fn focused_item(&self) -> Option<(&str, &str)> {
        let zone = &self.lists[self.zone?];
        Some((zone.widget(), zone.item()?))
    }

    /// Follow a new revision of the same screen (MUI-027): focus by ID or
    /// position, or the host's; nothing is activated until drawn.
    fn follow(&mut self, document: &Document) {
        if document.revision() != self.revision {
            self.revision = document.revision();
            for list in &mut self.lists {
                list.rebase(document);
            }
        }
    }

    /// ID of the focused enabled choice, if any; `None` while a tree or
    /// table has focus.
    pub fn focused_choice(&self) -> Option<&str> {
        if self.zone.is_some() {
            return None;
        }
        self.navigation
            .focused()
            .and_then(|index| self.screen.choices.get(index))
            .map(|choice| choice.id.as_str())
    }

    /// Set the focused choice from the host's own selection, as the paged
    /// renderers' `focused_choice` argument does: `Some(id)` focuses that
    /// enabled choice and moves focus to the choices; `None` leaves no
    /// choice focused, so `Activate` on the choices selects nothing.
    ///
    /// An ID that is not an enabled choice of the screen is refused and
    /// nothing changes: focus is never moved to another choice instead.
    /// The next render keeps the focused choice in view.
    pub fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusError> {
        if document.screen_id() != self.screen.id {
            return Err(FocusError::StaleScreen);
        }
        // The choices of this document, not of the one the controller was
        // made for: a new revision may add, remove or disable choices.
        let screen = document.choice_screen();
        let focused = match id {
            None => None,
            Some(id) => Some(
                screen
                    .choices
                    .iter()
                    .position(|choice| choice.id == id && choice.enabled)
                    .ok_or(FocusError::UnknownChoice)?,
            ),
        };
        self.follow(document);
        self.navigation = Navigation {
            screen_id: screen.id.clone(),
            focused,
        };
        self.screen = screen;
        if focused.is_some() {
            self.zone = None;
        }
        Ok(())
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
        self.render_with(frame, area, document, &Presentation::new(*labels))
    }

    /// [`Self::render`] with a presentation, such as the console profile
    /// (MUI-023) that `webterminal` draws with (MUI-035).
    pub fn render_with(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        document: &Document,
        presentation: &Presentation<'_>,
    ) -> Result<PageInfo, RenderError> {
        if document.screen_id() != self.screen.id {
            self.page = None;
            return Err(RenderError::StaleScreen);
        }
        self.follow(document);
        let focus = match self.focused_item() {
            Some((widget, item)) => Some(Focus::Item { widget, item }),
            None => self.focused_choice().map(Focus::Choice),
        };
        match render_document_paged_focus(frame, area, document, focus, self.offset, presentation) {
            Ok(page) => {
                self.offset = page.offset;
                self.page = Some(page);
                // The focused row is now drawn, in view: Enter may act on it.
                if let Some(zone) = self.zone {
                    self.lists[zone].shown();
                }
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
        self.follow(document);
        if matches!(key, DocumentKey::NextZone | DocumentKey::PreviousZone)
            && !self.lists.is_empty()
        {
            self.next_zone(key == DocumentKey::NextZone);
            return Ok(Outcome::Continue);
        }
        if let Some(Zone::Tiles(tiles)) = self.zone.map(|zone| &mut self.lists[zone]) {
            let tile_key = match key {
                DocumentKey::Previous => TileKey::Up,
                DocumentKey::Next => TileKey::Down,
                DocumentKey::Left => TileKey::Left,
                DocumentKey::Right => TileKey::Right,
                DocumentKey::Activate => TileKey::Activate,
                DocumentKey::Back => TileKey::Back,
                DocumentKey::Cancel => return Ok(Outcome::Cancel),
                DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
                DocumentKey::LineUp | DocumentKey::PageUp | DocumentKey::Top => {
                    return Ok(self.scroll_key(DocumentKey::LineUp));
                }
                DocumentKey::LineDown | DocumentKey::PageDown | DocumentKey::Bottom => {
                    return Ok(self.scroll_key(DocumentKey::LineDown));
                }
                _ => return Ok(Outcome::Continue),
            };
            return Ok(match tiles.handle(document, tile_key) {
                Some(intent) => Outcome::Intent(intent),
                None => Outcome::Continue,
            });
        }
        if let Some(zone) = self.zone {
            let page = self
                .page
                .map_or(1, |page| page.visible_content_rows.max(1) as u64);
            let list_key = match key {
                DocumentKey::Previous => ListKey::Up,
                DocumentKey::Next => ListKey::Down,
                DocumentKey::PageUp => ListKey::PageUp,
                DocumentKey::PageDown => ListKey::PageDown,
                DocumentKey::Top => ListKey::Home,
                DocumentKey::Bottom => ListKey::End,
                DocumentKey::Left => ListKey::Left,
                DocumentKey::Right => ListKey::Right,
                DocumentKey::Activate => ListKey::Activate,
                DocumentKey::SortNext => ListKey::SortNext,
                DocumentKey::SortReverse => ListKey::SortReverse,
                DocumentKey::LineUp | DocumentKey::LineDown => {
                    return Ok(self.scroll_key(key));
                }
                DocumentKey::Cancel => return Ok(Outcome::Cancel),
                DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
                DocumentKey::NextZone | DocumentKey::PreviousZone | DocumentKey::Back => {
                    return Ok(Outcome::Continue)
                }
            };
            let Zone::List(list) = &mut self.lists[zone] else {
                unreachable!("tiles handled above");
            };
            return Ok(match list.handle(document, list_key, page) {
                Some(intent) => Outcome::Intent(intent),
                None => Outcome::Continue,
            });
        }
        let has_focus = self.navigation.focused().is_some();
        match key {
            DocumentKey::Previous | DocumentKey::PreviousZone if has_focus => {
                self.navigation.handle(&self.screen, Key::Previous)?;
            }
            DocumentKey::Next | DocumentKey::NextZone if has_focus => {
                self.navigation.handle(&self.screen, Key::Next)?;
            }
            DocumentKey::Previous | DocumentKey::PreviousZone | DocumentKey::LineUp => {
                self.scroll_to(|o, _| o.saturating_sub(1))
            }
            DocumentKey::Next | DocumentKey::NextZone | DocumentKey::LineDown => {
                self.scroll_to(|o, _| o.saturating_add(1))
            }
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
            // Tree and table keys do nothing on choices.
            DocumentKey::Left
            | DocumentKey::Right
            | DocumentKey::SortNext
            | DocumentKey::SortReverse
            | DocumentKey::Back => {}
        }
        Ok(Outcome::Continue)
    }

    fn scroll_key(&mut self, key: DocumentKey) -> Outcome {
        if key == DocumentKey::LineUp {
            self.scroll_to(|o, _| o.saturating_sub(1));
        } else {
            self.scroll_to(|o, _| o.saturating_add(1));
        }
        Outcome::Continue
    }

    /// Zones in order: each tree or table, then the choices when one is
    /// enabled.
    fn next_zone(&mut self, forward: bool) {
        let choices = self.navigation.focused().is_some();
        let zones = self.lists.len() + usize::from(choices);
        let current = self.zone.unwrap_or(self.lists.len());
        let next = if forward {
            (current + 1) % zones
        } else {
            (current + zones - 1) % zones
        };
        self.zone = (next < self.lists.len()).then_some(next);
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
/// characters never activate, cancel or move focus. `s` and `S` sort a
/// table: valid only while no zone takes text input; once one does, typed
/// letters must go to the field, never to sorting.
#[cfg(feature = "crossterm")]
pub fn decode_key(event: &ratatui::crossterm::event::KeyEvent) -> Option<DocumentKey> {
    use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
    if event.kind == KeyEventKind::Release {
        return None;
    }
    // A held Enter, where the terminal reports repeats, does not activate
    // again: it would go on to the next screen once drawn (MUI-022).
    if event.kind == KeyEventKind::Repeat && event.code == KeyCode::Enter {
        return None;
    }
    let modifiers = event.modifiers;
    if modifiers == KeyModifiers::CONTROL && event.code == KeyCode::Char('c') {
        return Some(DocumentKey::Interrupt);
    }
    if event.code == KeyCode::BackTab && (modifiers - KeyModifiers::SHIFT).is_empty() {
        return Some(DocumentKey::PreviousZone);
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
            // Sorting changes no focus and activates nothing.
            's' => Some(DocumentKey::SortNext),
            'S' => Some(DocumentKey::SortReverse),
            _ => None,
        };
    }
    if !modifiers.is_empty() {
        return None;
    }
    Some(match event.code {
        KeyCode::Up => DocumentKey::Previous,
        KeyCode::Down => DocumentKey::Next,
        KeyCode::Tab => DocumentKey::NextZone,
        KeyCode::Left => DocumentKey::Left,
        KeyCode::Backspace => DocumentKey::Back,
        KeyCode::Right => DocumentKey::Right,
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

    fn buffer_of(draw_with: impl FnOnce(&mut Frame<'_>)) -> ratatui::buffer::Buffer {
        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
        terminal.draw(draw_with).unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn host_focus_draws_like_the_paged_renderer() {
        let doc = document(
            "list",
            40,
            vec![
                choice("item-0", true),
                choice("item-1", true),
                choice("item-2", true),
            ],
        );
        for id in [Some("item-0"), Some("item-2"), None] {
            let mut c = DocumentController::new(&doc);
            c.set_focused_choice(&doc, id).unwrap();
            assert_eq!(c.focused_choice(), id);
            let ours = buffer_of(|frame| {
                c.render(frame, frame.area(), &doc, &Labels::english())
                    .unwrap();
            });
            let paged = buffer_of(|frame| {
                crate::render_document_paged(frame, frame.area(), &doc, id, 0, &Labels::english())
                    .unwrap();
            });
            assert_eq!(ours, paged, "focus {id:?}");
        }
    }

    #[test]
    fn host_focus_is_refused_never_moved() {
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
        c.set_focused_choice(&doc, Some("go")).unwrap();
        for bad in ["off", "missing", "line-0", "root"] {
            assert_eq!(
                c.set_focused_choice(&doc, Some(bad)),
                Err(FocusError::UnknownChoice),
                "{bad}"
            );
            assert_eq!(c.focused_choice(), Some("go"), "unchanged after {bad}");
        }
        let other = document("t", 2, vec![choice("go", true)]);
        assert_eq!(
            c.set_focused_choice(&other, Some("go")),
            Err(FocusError::StaleScreen)
        );
        assert_eq!(c.focused_choice(), Some("go"));
    }

    #[test]
    fn host_focus_then_keys_and_activate() {
        let doc = document(
            "s",
            2,
            vec![choice("a", true), choice("b", true), choice("c", true)],
        );
        let mut c = DocumentController::new(&doc);
        c.set_focused_choice(&doc, Some("b")).unwrap();
        assert_eq!(c.handle(&doc, DocumentKey::Next), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), Some("c"));
        c.set_focused_choice(&doc, Some("b")).unwrap();
        match c.handle(&doc, DocumentKey::Activate) {
            Ok(Outcome::Select(event)) => assert_eq!(event.choice_id, "b"),
            other => panic!("{other:?}"),
        }
        c.set_focused_choice(&doc, None).unwrap();
        assert_eq!(c.focused_choice(), None);
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    }

    #[test]
    fn host_focus_follows_a_new_revision_of_the_screen() {
        let first = document("s", 2, vec![choice("a", true), choice("b", true)]).with_revision(1);
        let second = document(
            "s",
            2,
            vec![choice("a", false), choice("b", true), choice("new", true)],
        )
        .with_revision(2);
        let mut c = DocumentController::new(&first);
        c.set_focused_choice(&first, Some("a")).unwrap();
        assert_eq!(
            c.set_focused_choice(&second, Some("a")),
            Err(FocusError::UnknownChoice),
            "disabled in the new revision"
        );
        c.set_focused_choice(&second, Some("new")).unwrap();
        assert_eq!(c.focused_choice(), Some("new"));
        assert_eq!(
            c.handle(&second, DocumentKey::Previous),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.focused_choice(), Some("b"));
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

    #[test]
    fn render_with_draws_the_presentation_given() {
        let doc = Document::new(
            "s".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Text {
                        id: "t".into(),
                        text: "Café \u{1F600}".into(),
                    },
                    choice("go", true),
                ],
            },
        )
        .unwrap();
        let console = Presentation::console(Labels::english(), crate::Theme::plain());
        let screen = |with: bool| {
            let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
            let mut c = DocumentController::new(&doc);
            terminal
                .draw(|frame| {
                    if with {
                        c.render_with(frame, frame.area(), &doc, &console).unwrap();
                    } else {
                        render_document_paged_focus(
                            frame,
                            frame.area(),
                            &doc,
                            Some(Focus::Choice("go")),
                            0,
                            &console,
                        )
                        .unwrap();
                    }
                })
                .unwrap();
            terminal.backend().buffer().clone()
        };
        // The same cells as the console profile drawn directly.
        assert_eq!(screen(true), screen(false));
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn a_held_enter_does_not_activate_again() {
        use ratatui::crossterm::event::{
            KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers,
        };
        let event = |code, kind| KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind,
            state: KeyEventState::NONE,
        };
        assert_eq!(
            decode_key(&event(KeyCode::Enter, KeyEventKind::Press)),
            Some(DocumentKey::Activate)
        );
        assert_eq!(
            decode_key(&event(KeyCode::Enter, KeyEventKind::Repeat)),
            None
        );
        // Navigation keys may repeat.
        assert_eq!(
            decode_key(&event(KeyCode::Down, KeyEventKind::Repeat)),
            Some(DocumentKey::Next)
        );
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
            ('s', KeyModifiers::NONE, DocumentKey::SortNext),
            ('S', KeyModifiers::SHIFT, DocumentKey::SortReverse),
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
            Some(DocumentKey::PreviousZone)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Tab, KeyModifiers::NONE)),
            Some(DocumentKey::NextZone)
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

    fn files(revision: u64, focused: Option<&str>) -> Document {
        let rows = (0..10)
            .map(|n| manyui_core::TableRow {
                id: format!("r{n}"),
                cells: vec![format!("file {n}")],
            })
            .collect();
        Document::new(
            "files".into(),
            "Files".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Table {
                        id: "t".into(),
                        columns: vec![manyui_core::Column {
                            header: "Name".into(),
                            align: manyui_core::Align::Start,
                        }],
                        sort: None,
                        rows,
                        window: Some(manyui_core::Window {
                            offset: 0,
                            total: 100,
                        }),
                        focused: focused.map(Into::into),
                    },
                    choice("back", true),
                ],
            },
        )
        .unwrap()
        .with_revision(revision)
    }

    fn item_action(outcome: Result<Outcome, StaleScreen>) -> Option<manyui_core::ItemAction> {
        match outcome {
            Ok(Outcome::Intent(intent)) => Some(intent.action),
            _ => None,
        }
    }

    #[test]
    fn rows_have_focus_and_activate_only_once_drawn() {
        use manyui_core::ItemAction;
        let doc = files(1, None);
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_item(), Some(("t", "r0")));
        assert_eq!(c.focused_choice(), None);
        // Not drawn yet: Enter does nothing.
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut terminal, &mut c, &doc);
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Activate)),
            Some(ItemAction::Activate("r0".into()))
        );
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Next)),
            Some(ItemAction::Select("r1".into()))
        );
        // Down then Enter before the redraw: the new row is not activated.
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut terminal, &mut c, &doc);
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Activate)),
            Some(ItemAction::Activate("r1".into()))
        );
        assert!(matches!(
            item_action(c.handle(&doc, DocumentKey::Bottom)),
            Some(ItemAction::Need { .. })
        ));
        assert_eq!(c.focused_item(), Some(("t", "r1")));
        // Tab moves to the choices and back; a choice is selected as before.
        assert_eq!(c.handle(&doc, DocumentKey::NextZone), Ok(Outcome::Continue));
        assert_eq!(c.focused_item(), None);
        assert_eq!(c.focused_choice(), Some("back"));
        assert_eq!(
            c.handle(&doc, DocumentKey::Activate),
            Ok(Outcome::Select(Select {
                screen_id: "files".into(),
                choice_id: "back".into(),
            }))
        );
        assert_eq!(c.handle(&doc, DocumentKey::NextZone), Ok(Outcome::Continue));
        assert_eq!(c.focused_item(), Some(("t", "r1")));
        // A revision moving focus: nothing activated until drawn.
        draw(&mut terminal, &mut c, &doc);
        let next = files(2, Some("r5"));
        assert_eq!(
            c.handle(&next, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.focused_item(), Some(("t", "r5")));
        draw(&mut terminal, &mut c, &next);
        assert_eq!(
            item_action(c.handle(&next, DocumentKey::Activate)),
            Some(ItemAction::Activate("r5".into()))
        );
        // Tree keys and sorting do nothing on choices.
        c.handle(&next, DocumentKey::NextZone).unwrap();
        for key in [DocumentKey::Left, DocumentKey::Right, DocumentKey::SortNext] {
            assert_eq!(c.handle(&next, key), Ok(Outcome::Continue));
        }
    }

    #[test]
    fn without_trees_or_tables_tab_moves_between_choices() {
        let doc = document("s", 1, vec![choice("back", true), choice("go", true)]);
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_choice(), Some("back"));
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("go"));
        c.handle(&doc, DocumentKey::PreviousZone).unwrap();
        assert_eq!(c.focused_choice(), Some("back"));
        assert_eq!(c.focused_item(), None);
    }

    fn treemap(selected: Option<&str>) -> Document {
        let tile = |id: &str, frame: bool, (x, y, w, h)| manyui_core::Tile {
            id: id.into(),
            x,
            y,
            w,
            h,
            tone: manyui_core::Tone::Category(1),
            depth: usize::from(!frame),
            frame,
            label: Some(id.into()),
            detail: None,
        };
        let row = |id: &str, depth| manyui_core::TreeRow {
            id: id.into(),
            depth,
            expandable: depth == 0,
            expanded: depth == 0,
            cells: vec![id.into()],
        };
        Document::new(
            "map".into(),
            "Disk usage".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "tiles".into(),
                        equivalent: "tree".into(),
                        tiles: vec![
                            tile("home", true, (0, 0, 10_000, 10_000)),
                            tile("docs", false, (0, 2_000, 5_000, 8_000)),
                            tile("pics", false, (5_000, 2_000, 5_000, 8_000)),
                        ],
                        selected: selected.map(Into::into),
                        shading: manyui_core::Shading::Flat,
                        fallback: "Treemap".into(),
                    },
                    Widget::Tree {
                        id: "tree".into(),
                        columns: vec![manyui_core::Column {
                            header: "Name".into(),
                            align: manyui_core::Align::Start,
                        }],
                        rows: vec![row("home", 0), row("docs", 1), row("pics", 1)],
                        window: None,
                        ancestors: Vec::new(),
                        focused: None,
                    },
                ],
            },
        )
        .unwrap()
    }

    #[test]
    fn tiles_are_drawn_and_navigated_by_the_controller() {
        use manyui_core::ItemAction;
        let doc = treemap(Some("docs"));
        let mut terminal = Terminal::new(TestBackend::new(30, 16)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_item(), Some(("tiles", "docs")));
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut terminal, &mut c, &doc);
        let screen: String = (0..16)
            .map(|y| {
                (0..30)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        assert!(screen.contains("home"), "{screen}");
        // The selected tile keeps its label inside its border.
        assert!(screen.contains("│docs "), "{screen}");
        assert!(screen.contains("pics"), "{screen}");
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Activate)),
            Some(ItemAction::Activate("docs".into()))
        );
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Right)),
            Some(ItemAction::Select("pics".into()))
        );
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Back)),
            Some(ItemAction::Back)
        );
        // Tab goes to the equivalent tree.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_item(), Some(("tree", "home")));
        draw(&mut terminal, &mut c, &doc);
    }
}
