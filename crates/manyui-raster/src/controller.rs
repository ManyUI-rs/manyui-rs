//! Focus and scroll for the graphical renderer.
//!
//! Keys mean what they mean in the text console (`manyui-tui`'s
//! `DocumentController` on choice screens), so the hints stay true:
//! Previous and Next move between enabled choices, or scroll one line
//! without them; Page Up and Down, Top and Bottom scroll; Activate selects
//! the focused enabled choice; Cancel and Interrupt leave. Trees, tables
//! and tiles are not drawn by this stage, so their keys do not exist here.

use manyui_core::{Document, Screen, Select};
use manyui_gate::{Controller, FocusRefused, KeyKind, StaleScreen};

/// Abstract keys; decoding the keyboard is the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterKey {
    /// Focus the previous enabled choice, or scroll one line without one.
    Previous,
    /// Focus the next enabled choice, or scroll one line without one.
    Next,
    /// As `Previous` (Shift+Tab).
    PreviousZone,
    /// As `Next` (Tab).
    NextZone,
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// Select the focused enabled choice.
    Activate,
    /// The user asked to leave this screen without choosing.
    Cancel,
    /// The user interrupted the program, for example with Ctrl+C.
    Interrupt,
}

/// What a key gave. More variants may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RasterOutcome {
    /// Focus or offset may have changed; redraw.
    Continue,
    Select(Select),
    Cancel,
    Interrupt,
}

/// What a draw laid out: scroll bounds, in pixels. No document text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RasterPage {
    /// First content row shown.
    pub offset: u32,
    /// Largest offset; 0 when everything fits.
    pub max_offset: u32,
    /// Height of the scrolling content area.
    pub visible: u32,
    /// One line of body text, the step of `LineUp` and `LineDown`.
    pub line: u32,
}

/// Focus and scroll state for one document instance.
#[derive(Clone, Debug)]
pub struct RasterController {
    screen: Screen,
    focused: Option<usize>,
    offset: u32,
    page: Option<RasterPage>,
    /// Focus moved since the last draw: the next draw scrolls it into view.
    reveal: bool,
}

fn first_enabled(screen: &Screen) -> Option<usize> {
    screen.choices.iter().position(|choice| choice.enabled)
}

impl RasterController {
    /// The document may be a new revision of this screen: keep the focused
    /// choice by ID when it is still enabled, else the first enabled one.
    pub(crate) fn follow(&mut self, document: &Document) {
        let screen = document.choice_screen();
        if screen == self.screen {
            return;
        }
        let kept = self.focused_choice().and_then(|id| {
            screen
                .choices
                .iter()
                .position(|choice| choice.id == id && choice.enabled)
        });
        self.focused = kept.or_else(|| first_enabled(&screen));
        self.screen = screen;
    }

    pub(crate) fn offset(&self) -> u32 {
        self.offset
    }

    pub(crate) fn reveal(&self) -> bool {
        self.reveal
    }

    /// Record what a draw laid out, with the offset it used.
    pub(crate) fn laid_out(&mut self, page: RasterPage) {
        self.offset = page.offset;
        self.page = Some(page);
        self.reveal = false;
    }

    fn scroll(&mut self, next: impl FnOnce(u32, RasterPage) -> u32) {
        if let Some(page) = self.page {
            self.offset = next(self.offset, page).min(page.max_offset);
        }
    }

    fn step(&mut self, forward: bool) {
        let Some(current) = self.focused else {
            return;
        };
        let enabled = |index: &usize| {
            self.screen
                .choices
                .get(*index)
                .is_some_and(|choice| choice.enabled)
        };
        let next = if forward {
            (current + 1..self.screen.choices.len()).find(enabled)
        } else {
            (0..current).rev().find(enabled)
        };
        if let Some(next) = next {
            self.focused = Some(next);
        }
        self.reveal = true;
    }
}

impl Controller for RasterController {
    type Key = RasterKey;
    type Outcome = RasterOutcome;
    type Page = RasterPage;

    fn new(document: &Document) -> Self {
        let screen = document.choice_screen();
        let focused = first_enabled(&screen);
        Self {
            screen,
            focused,
            offset: 0,
            page: None,
            reveal: true,
        }
    }

    fn handle(
        &mut self,
        document: &Document,
        key: RasterKey,
    ) -> Result<RasterOutcome, StaleScreen> {
        if document.screen_id() != self.screen.id {
            return Err(StaleScreen);
        }
        self.follow(document);
        let has_focus = self.focused.is_some();
        match key {
            RasterKey::Previous | RasterKey::PreviousZone if has_focus => self.step(false),
            RasterKey::Next | RasterKey::NextZone if has_focus => self.step(true),
            RasterKey::Previous | RasterKey::PreviousZone | RasterKey::LineUp => {
                self.scroll(|offset, page| offset.saturating_sub(page.line.max(1)));
            }
            RasterKey::Next | RasterKey::NextZone | RasterKey::LineDown => {
                self.scroll(|offset, page| offset.saturating_add(page.line.max(1)));
            }
            RasterKey::PageUp => {
                self.scroll(|offset, page| offset.saturating_sub(page.visible.max(1)));
            }
            RasterKey::PageDown => {
                self.scroll(|offset, page| offset.saturating_add(page.visible.max(1)));
            }
            RasterKey::Top => self.scroll(|_, _| 0),
            RasterKey::Bottom => self.scroll(|_, page| page.max_offset),
            RasterKey::Activate => {
                if let Some(choice) = self
                    .focused
                    .and_then(|index| self.screen.choices.get(index))
                    .filter(|choice| choice.enabled)
                {
                    return Ok(RasterOutcome::Select(Select {
                        screen_id: self.screen.id.clone(),
                        choice_id: choice.id.clone(),
                    }));
                }
            }
            RasterKey::Cancel => return Ok(RasterOutcome::Cancel),
            RasterKey::Interrupt => return Ok(RasterOutcome::Interrupt),
        }
        Ok(RasterOutcome::Continue)
    }

    fn kind(outcome: &RasterOutcome) -> KeyKind {
        match outcome {
            RasterOutcome::Cancel | RasterOutcome::Interrupt => KeyKind::Exit,
            RasterOutcome::Continue => KeyKind::Navigation,
            _ => KeyKind::Action,
        }
    }

    fn focused_item(&self) -> Option<(&str, &str)> {
        None
    }

    fn focused_choice(&self) -> Option<&str> {
        self.focused
            .and_then(|index| self.screen.choices.get(index))
            .map(|choice| choice.id.as_str())
    }

    fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusRefused> {
        if document.screen_id() != self.screen.id {
            return Err(FocusRefused);
        }
        let screen = document.choice_screen();
        let focused = match id {
            None => None,
            Some(id) => Some(
                screen
                    .choices
                    .iter()
                    .position(|choice| choice.id == id && choice.enabled)
                    .ok_or(FocusRefused)?,
            ),
        };
        self.screen = screen;
        self.focused = focused;
        self.reveal = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Widget};

    fn document(choices: &[(&str, bool)]) -> Document {
        Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: choices
                    .iter()
                    .map(|(id, enabled)| {
                        Widget::Choice(Choice {
                            id: (*id).into(),
                            label: (*id).into(),
                            enabled: *enabled,
                        })
                    })
                    .collect(),
            },
        )
        .unwrap()
    }

    #[test]
    fn next_and_previous_skip_disabled_choices_and_stop_at_the_ends() {
        let doc = document(&[("a", true), ("off", false), ("b", true)]);
        let mut c = RasterController::new(&doc);
        assert_eq!(c.focused_choice(), Some("a"));
        c.handle(&doc, RasterKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("b"));
        c.handle(&doc, RasterKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("b"));
        c.handle(&doc, RasterKey::Previous).unwrap();
        assert_eq!(c.focused_choice(), Some("a"));
    }

    #[test]
    fn activate_selects_the_focused_choice_and_exits_are_exits() {
        let doc = document(&[("a", true), ("b", true)]);
        let mut c = RasterController::new(&doc);
        c.handle(&doc, RasterKey::Next).unwrap();
        let outcome = c.handle(&doc, RasterKey::Activate).unwrap();
        assert_eq!(
            outcome,
            RasterOutcome::Select(Select {
                screen_id: "s".into(),
                choice_id: "b".into()
            })
        );
        assert_eq!(RasterController::kind(&outcome), KeyKind::Action);
        let cancel = c.handle(&doc, RasterKey::Cancel).unwrap();
        assert_eq!(RasterController::kind(&cancel), KeyKind::Exit);
        assert_eq!(
            RasterController::kind(&c.handle(&doc, RasterKey::Top).unwrap()),
            KeyKind::Navigation
        );
    }

    #[test]
    fn without_choices_keys_scroll_within_the_last_page() {
        let doc = document(&[]);
        let mut c = RasterController::new(&doc);
        // Before any draw, scrolling does nothing.
        c.handle(&doc, RasterKey::Next).unwrap();
        assert_eq!(c.offset(), 0);
        c.laid_out(RasterPage {
            offset: 0,
            max_offset: 50,
            visible: 40,
            line: 20,
        });
        c.handle(&doc, RasterKey::Next).unwrap();
        assert_eq!(c.offset(), 20);
        c.handle(&doc, RasterKey::PageDown).unwrap();
        assert_eq!(c.offset(), 50);
        c.handle(&doc, RasterKey::Top).unwrap();
        assert_eq!(c.offset(), 0);
    }

    #[test]
    fn host_focus_is_validated_and_a_stale_screen_refused() {
        let doc = document(&[("a", true), ("off", false)]);
        let mut c = RasterController::new(&doc);
        assert_eq!(c.set_focused_choice(&doc, Some("off")), Err(FocusRefused));
        assert_eq!(c.set_focused_choice(&doc, Some("z")), Err(FocusRefused));
        assert_eq!(c.focused_choice(), Some("a"));
        assert_eq!(c.set_focused_choice(&doc, None), Ok(()));
        assert_eq!(c.focused_choice(), None);
        let other = Document::new(
            "t".into(),
            "T".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![],
            },
        )
        .unwrap();
        assert_eq!(c.handle(&other, RasterKey::Next), Err(StaleScreen));
    }

    #[test]
    fn a_new_revision_keeps_the_focused_choice_by_id() {
        let doc = document(&[("a", true), ("b", true)]);
        let mut c = RasterController::new(&doc);
        c.handle(&doc, RasterKey::Next).unwrap();
        let revised = document(&[("new", true), ("b", true)]);
        c.follow(&revised);
        assert_eq!(c.focused_choice(), Some("b"));
        let without_b = document(&[("x", true)]);
        c.follow(&without_b);
        assert_eq!(c.focused_choice(), Some("x"));
    }
}
