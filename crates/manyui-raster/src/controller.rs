//! Focus, selection and scroll for the graphical renderer.
//!
//! Keys mean what they mean in the text console (`manyui-tui`'s
//! `DocumentController` on choice screens), so the hints stay true:
//! Previous and Next move between enabled choices, or scroll one line
//! without them; Page Up and Down, Top and Bottom scroll; Activate selects
//! the focused enabled choice; Cancel and Interrupt leave. Trees, tables
//! and tiles are not drawn by this stage, so their keys do not exist here.
//!
//! # OK and Back (MUI-052)
//!
//! A screen marked `with_back()` gets a Back button, and one marked
//! `with_ok()` without actions of its own (MUI-051) gets an OK button.
//! They are not choices of the document: Back does what Escape does
//! ([`RasterOutcome::Cancel`]); OK does what Enter does on the list, the
//! selection of the selected choice, or [`RasterOutcome::Confirm`] on a
//! screen without choices. The selected choice and the focus are kept
//! apart: in the list they move together; Tab moves the focus to the
//! buttons (Back, then OK) and the selection stays.
//!
//! # Pointer
//!
//! A press on a target is [`RasterKey::Point`]: it focuses it, a
//! navigation key. A release is [`RasterKey::Press`]: it acts only when
//! the target already has the focus, else it only focuses; through the
//! gate, it acts only on the frame on screen. [`Clicks`] turns presses
//! and releases into these keys: a release acts on a button, and on a list
//! row only as the second click of a double click.

use manyui_core::{Document, Screen, Select};
use manyui_gate::{Controller, FocusRefused, KeyKind, StaleScreen};

use crate::canvas::PixelRect;

/// What a pointer can hit in a drawn frame. A choice is its index among
/// the document's choices, in the order of `Document::choice_screen`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A choice drawn as a list row.
    Row(usize),
    /// A choice drawn as a button: an action of the document (MUI-051).
    Button(usize),
    /// The OK button (MUI-052).
    Ok,
    /// The Back button (MUI-052).
    Back,
}

impl Target {
    /// Whether one click acts on it: every target but a list row.
    pub fn is_button(self) -> bool {
        !matches!(self, Target::Row(_))
    }
}

/// Abstract keys; decoding the keyboard and the pointer is the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterKey {
    /// Focus the previous enabled choice or button, or scroll one line
    /// without one.
    Previous,
    /// Focus the next enabled choice or button, or scroll one line
    /// without one.
    Next,
    /// The previous zone: from the buttons to the list (Shift+Tab). As
    /// `Previous` on a screen without OK or Back.
    PreviousZone,
    /// The next zone: from the list to the buttons (Tab). As `Next` on a
    /// screen without OK or Back.
    NextZone,
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// Act on the focus: select the selected enabled choice in the list,
    /// or press the focused OK or Back.
    Activate,
    /// The user asked to leave this screen without choosing.
    Cancel,
    /// The user interrupted the program, for example with Ctrl+C.
    Interrupt,
    /// A pointer press on a target of the frame on screen: focus it (a
    /// choice is also selected). A target this screen does not have, or a
    /// disabled choice, changes nothing.
    Point(Target),
    /// A pointer release that acts: on the focused target, as `Activate`
    /// on it; on any other target, as `Point`.
    Press(Target),
}

/// What a key gave. More variants may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RasterOutcome {
    /// Focus or offset may have changed; redraw.
    Continue,
    Select(Select),
    /// OK on a screen without choices: the host handles it as its Enter
    /// (MUI-052). An action.
    Confirm,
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

/// Where the focus is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Zone {
    /// The choices: the list and the document's own buttons.
    Choices,
    Back,
    Ok,
}

/// Focus, selection and scroll state for one document instance.
#[derive(Clone, Debug)]
pub struct RasterController {
    screen: Screen,
    /// The selected choice; it has the focus when `zone` is `Choices`.
    selected: Option<usize>,
    zone: Zone,
    /// Whether the screen draws OK and Back.
    ok: bool,
    back: bool,
    offset: u32,
    page: Option<RasterPage>,
    /// Focus moved since the last draw: the next draw scrolls it into view.
    reveal: bool,
}

fn first_enabled(screen: &Screen) -> Option<usize> {
    screen.choices.iter().position(|choice| choice.enabled)
}

/// Whether `document` draws OK and Back: OK on a screen marked `with_ok()`
/// that has no actions of its own drawn as buttons.
pub(crate) fn chrome(document: &Document) -> (bool, bool) {
    let ok = document.has_ok() && crate::layout::buttons(document).is_empty();
    (ok, document.has_back())
}

impl RasterController {
    /// The document may be a new revision of this screen: keep the
    /// selected choice by ID when it is still enabled, else the first
    /// enabled one; keep the focus on OK or Back while the screen has it.
    pub(crate) fn follow(&mut self, document: &Document) {
        (self.ok, self.back) = chrome(document);
        if !self.has(self.zone) {
            self.zone = Zone::Choices;
        }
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
        self.selected = kept.or_else(|| first_enabled(&screen));
        self.screen = screen;
    }

    /// Whether this screen has `zone`. The list zone always exists: it
    /// scrolls when there is nothing to focus.
    fn has(&self, zone: Zone) -> bool {
        match zone {
            Zone::Choices => true,
            Zone::Back => self.back,
            Zone::Ok => self.ok,
        }
    }

    pub(crate) fn zone(&self) -> Zone {
        self.zone
    }

    pub(crate) fn offset(&self) -> u32 {
        self.offset
    }

    pub(crate) fn reveal(&self) -> bool {
        self.reveal
    }

    /// The focused target, as drawn: the selected choice in the list zone,
    /// else OK or Back. A row and a button of the same choice are the same
    /// focus.
    pub fn focus(&self) -> Option<Target> {
        match self.zone {
            Zone::Choices => self.selected.map(Target::Row),
            Zone::Back => Some(Target::Back),
            Zone::Ok => Some(Target::Ok),
        }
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
        let Some(current) = self.selected else {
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
            self.selected = Some(next);
        }
        self.reveal = true;
    }

    /// Move to the previous or next zone, in the order list, Back, OK.
    /// Returns whether it moved. The list is skipped when it has nothing
    /// to focus.
    fn change_zone(&mut self, forward: bool) -> bool {
        let order = [Zone::Choices, Zone::Back, Zone::Ok];
        let Some(at) = order.iter().position(|zone| *zone == self.zone) else {
            return false;
        };
        let usable = |zone: &Zone| match zone {
            Zone::Choices => self.selected.is_some(),
            other => self.has(*other),
        };
        let next = if forward {
            order[at + 1..].iter().find(|zone| usable(zone))
        } else {
            order[..at].iter().rev().find(|zone| usable(zone))
        };
        match next {
            Some(zone) => {
                self.zone = *zone;
                self.reveal = true;
                true
            }
            None => false,
        }
    }

    /// Whether the screen has a button for OK or Back.
    fn has_buttons(&self) -> bool {
        self.ok || self.back
    }

    /// Act on the focus, as Enter or a click on it.
    fn activate(&self) -> RasterOutcome {
        match self.zone {
            Zone::Back => RasterOutcome::Cancel,
            Zone::Choices | Zone::Ok => {
                if let Some(choice) = self
                    .selected
                    .and_then(|index| self.screen.choices.get(index))
                    .filter(|choice| choice.enabled)
                {
                    return RasterOutcome::Select(Select {
                        screen_id: self.screen.id.clone(),
                        choice_id: choice.id.clone(),
                    });
                }
                if self.zone == Zone::Ok && self.screen.choices.is_empty() {
                    RasterOutcome::Confirm
                } else {
                    RasterOutcome::Continue
                }
            }
        }
    }

    /// Focus `target`; false when this screen has no such enabled target.
    fn point(&mut self, target: Target) -> bool {
        match target {
            Target::Row(index) | Target::Button(index) => {
                if !self
                    .screen
                    .choices
                    .get(index)
                    .is_some_and(|choice| choice.enabled)
                {
                    return false;
                }
                self.selected = Some(index);
                self.zone = Zone::Choices;
            }
            Target::Ok if self.ok => self.zone = Zone::Ok,
            Target::Back if self.back => self.zone = Zone::Back,
            Target::Ok | Target::Back => return false,
        }
        self.reveal = true;
        true
    }

    /// Whether `target` has the focus.
    fn is_focused(&self, target: Target) -> bool {
        match (target, self.focus()) {
            (Target::Row(a) | Target::Button(a), Some(Target::Row(b))) => a == b,
            (a, b) => Some(a) == b,
        }
    }
}

impl Controller for RasterController {
    type Key = RasterKey;
    type Outcome = RasterOutcome;
    type Page = RasterPage;

    fn new(document: &Document) -> Self {
        let screen = document.choice_screen();
        let selected = first_enabled(&screen);
        let (ok, back) = chrome(document);
        Self {
            screen,
            selected,
            zone: Zone::Choices,
            ok,
            back,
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
        let in_list = self.zone == Zone::Choices;
        let has_focus = self.selected.is_some();
        match key {
            RasterKey::PreviousZone | RasterKey::NextZone if self.has_buttons() => {
                self.change_zone(key == RasterKey::NextZone);
            }
            // Between the buttons, Up and Down move along them; the list
            // is reached with Shift+Tab.
            RasterKey::Previous if !in_list => {
                if self.zone == Zone::Ok && self.back {
                    self.zone = Zone::Back;
                }
            }
            RasterKey::Next if !in_list => {
                if self.zone == Zone::Back && self.ok {
                    self.zone = Zone::Ok;
                }
            }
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
            RasterKey::Activate => return Ok(self.activate()),
            RasterKey::Cancel => return Ok(RasterOutcome::Cancel),
            RasterKey::Interrupt => return Ok(RasterOutcome::Interrupt),
            RasterKey::Point(target) => {
                self.point(target);
            }
            RasterKey::Press(target) => {
                if self.is_focused(target) {
                    return Ok(self.activate());
                }
                self.point(target);
            }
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

    /// The selected choice, which has the focus unless OK or Back has it.
    fn focused_choice(&self) -> Option<&str> {
        self.selected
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
        let selected = match id {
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
        self.selected = selected;
        (self.ok, self.back) = chrome(document);
        if !self.has(self.zone) {
            self.zone = Zone::Choices;
        }
        self.reveal = true;
        Ok(())
    }
}

/// How long a second click may come after the first, as a double click.
pub const DOUBLE_CLICK_MS: u64 = 400;

/// Wheel lines per wheel step.
pub const WHEEL_LINES: u32 = 3;

/// Turns pointer presses and releases into keys (design 6.2).
///
/// A press on a target gives [`RasterKey::Point`]. A release on the target
/// pressed gives [`RasterKey::Press`] when it is a button, or a list row
/// pressed for the second time within [`DOUBLE_CLICK_MS`]; anything else
/// gives nothing. The host sends the key to the gate: a `Press` refused
/// because the frame focusing the target is not on screen yet acts on
/// nothing, so the person clicks again. Hit-test against the targets of
/// the frame on screen. Times are a monotonic clock in milliseconds.
#[derive(Clone, Debug, Default)]
pub struct Clicks {
    down: Option<Target>,
    /// The last release on a row, for a double click: the row and when.
    last: Option<(Target, u64)>,
}

impl Clicks {
    pub fn new() -> Self {
        Self::default()
    }

    /// The button went down over `target` (`None`: nothing).
    pub fn press(&mut self, target: Option<Target>, now_ms: u64) -> Option<RasterKey> {
        self.down = target;
        if let Some((last, at)) = self.last {
            if Some(last) != target || now_ms.saturating_sub(at) > DOUBLE_CLICK_MS {
                self.last = None;
            }
        }
        target.map(RasterKey::Point)
    }

    /// The button went up over `target` (`None`: nothing).
    pub fn release(&mut self, target: Option<Target>, now_ms: u64) -> Option<RasterKey> {
        let down = self.down.take();
        let Some(target) = target.filter(|target| Some(*target) == down) else {
            self.last = None;
            return None;
        };
        if target.is_button() {
            self.last = None;
            return Some(RasterKey::Press(target));
        }
        match self.last.take() {
            Some((last, at)) if last == target && now_ms.saturating_sub(at) <= DOUBLE_CLICK_MS => {
                Some(RasterKey::Press(target))
            }
            _ => {
                self.last = Some((target, now_ms));
                None
            }
        }
    }

    /// Forget any press, after a key, a new screen or a loss.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The keys for `steps` wheel steps, counted as evdev's `REL_WHEEL`
/// (positive away from the user: up): [`WHEEL_LINES`] lines per step.
pub fn wheel_keys(steps: i32) -> impl Iterator<Item = RasterKey> {
    let key = if steps > 0 {
        RasterKey::LineUp
    } else {
        RasterKey::LineDown
    };
    let count = steps.unsigned_abs().saturating_mul(WHEEL_LINES).min(300);
    (0..count).map(move |_| key)
}

/// The pointer targets of one drawn frame, in canvas pixels: list rows
/// as far as they are visible in the content area, and buttons. Keep them
/// with the frame's token and hit-test against those of the frame on
/// screen, never of one being drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Targets {
    screen: String,
    entries: Vec<(Target, String, PixelRect)>,
}

impl Targets {
    pub(crate) fn new(screen: String, entries: Vec<(Target, String, PixelRect)>) -> Self {
        Self { screen, entries }
    }

    /// The target at pixel (`x`, `y`), if any.
    pub fn hit(&self, x: u32, y: u32) -> Option<Target> {
        let inside =
            |r: &PixelRect| x >= r.x && x - r.x < r.width && y >= r.y && y - r.y < r.height;
        self.entries
            .iter()
            .rev()
            .find(|(_, _, rect)| inside(rect))
            .map(|(target, _, _)| *target)
    }

    /// Where `target` is drawn, if it is.
    pub fn rect(&self, target: Target) -> Option<PixelRect> {
        self.entries
            .iter()
            .find(|(t, _, _)| *t == target)
            .map(|(_, _, rect)| *rect)
    }

    /// Every target and its rectangle, in drawing order.
    pub fn iter(&self) -> impl Iterator<Item = (Target, PixelRect)> + '_ {
        self.entries
            .iter()
            .map(|(target, _, rect)| (*target, *rect))
    }

    /// A public line for tests that drive the pointer:
    /// `manyui-targets screen=<id> <id>@x,y,w,h ...`. Screen and choice
    /// IDs are percent-encoded: every byte outside `A-Z a-z 0-9 - _ ~`,
    /// including `.`, so that the reserved `manyui.ok` and `manyui.back`
    /// never collide with a choice. No label is written.
    pub fn log_line(&self) -> String {
        let mut line = format!("manyui-targets screen={}", encode(&self.screen));
        for (target, id, r) in &self.entries {
            let id = match target {
                Target::Ok | Target::Back => id.clone(),
                Target::Row(_) | Target::Button(_) => encode(id),
            };
            line.push_str(&format!(" {id}@{},{},{},{}", r.x, r.y, r.width, r.height));
        }
        line
    }
}

/// Percent-encoding of every byte outside `A-Z a-z 0-9 - _ ~`.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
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

    #[test]
    fn tab_moves_from_the_list_to_back_then_ok_and_the_selection_stays() {
        let doc = document(&[("a", true), ("b", true)]).with_ok().with_back();
        let mut c = RasterController::new(&doc);
        c.handle(&doc, RasterKey::Next).unwrap();
        assert_eq!(c.focus(), Some(Target::Row(1)));
        c.handle(&doc, RasterKey::NextZone).unwrap();
        assert_eq!(c.focus(), Some(Target::Back));
        assert_eq!(
            c.handle(&doc, RasterKey::Activate),
            Ok(RasterOutcome::Cancel)
        );
        c.handle(&doc, RasterKey::Next).unwrap();
        assert_eq!(c.focus(), Some(Target::Ok));
        c.handle(&doc, RasterKey::NextZone).unwrap();
        assert_eq!(c.focus(), Some(Target::Ok));
        assert_eq!(c.focused_choice(), Some("b"));
        let outcome = c.handle(&doc, RasterKey::Activate).unwrap();
        assert_eq!(
            outcome,
            RasterOutcome::Select(Select {
                screen_id: "s".into(),
                choice_id: "b".into()
            })
        );
        c.handle(&doc, RasterKey::Previous).unwrap();
        assert_eq!(c.focus(), Some(Target::Back));
        c.handle(&doc, RasterKey::PreviousZone).unwrap();
        assert_eq!(c.focus(), Some(Target::Row(1)));
    }

    #[test]
    fn ok_on_a_screen_without_choices_confirms() {
        let doc = document(&[]).with_ok();
        let mut c = RasterController::new(&doc);
        // Enter in the list is the host's on such a screen.
        assert_eq!(
            c.handle(&doc, RasterKey::Activate),
            Ok(RasterOutcome::Continue)
        );
        c.handle(&doc, RasterKey::NextZone).unwrap();
        assert_eq!(c.focus(), Some(Target::Ok));
        let outcome = c.handle(&doc, RasterKey::Activate).unwrap();
        assert_eq!(outcome, RasterOutcome::Confirm);
        assert_eq!(RasterController::kind(&outcome), KeyKind::Action);
        // Without the flag, there is no OK to point at.
        let plain = document(&[]);
        let mut c = RasterController::new(&plain);
        c.handle(&plain, RasterKey::Point(Target::Ok)).unwrap();
        assert_eq!(c.focus(), None);
    }

    #[test]
    fn a_press_acts_only_on_the_focused_target() {
        let doc = document(&[("a", true), ("off", false), ("b", true)]).with_ok();
        let mut c = RasterController::new(&doc);
        assert_eq!(
            c.handle(&doc, RasterKey::Press(Target::Row(2))),
            Ok(RasterOutcome::Continue)
        );
        assert_eq!(c.focused_choice(), Some("b"));
        assert!(matches!(
            c.handle(&doc, RasterKey::Press(Target::Row(2))),
            Ok(RasterOutcome::Select(_))
        ));
        // A disabled choice or a missing one changes nothing.
        c.handle(&doc, RasterKey::Point(Target::Row(1))).unwrap();
        c.handle(&doc, RasterKey::Point(Target::Row(9))).unwrap();
        c.handle(&doc, RasterKey::Point(Target::Back)).unwrap();
        assert_eq!(c.focus(), Some(Target::Row(2)));
        c.handle(&doc, RasterKey::Point(Target::Ok)).unwrap();
        assert_eq!(c.focus(), Some(Target::Ok));
        assert_eq!(c.focused_choice(), Some("b"));
    }

    #[test]
    fn clicks_act_on_buttons_and_on_double_clicked_rows() {
        let mut clicks = Clicks::new();
        let ok = Some(Target::Ok);
        assert_eq!(clicks.press(ok, 0), Some(RasterKey::Point(Target::Ok)));
        assert_eq!(clicks.release(ok, 50), Some(RasterKey::Press(Target::Ok)));
        // Released elsewhere: nothing.
        clicks.press(ok, 100);
        assert_eq!(clicks.release(None, 150), None);
        clicks.press(ok, 200);
        assert_eq!(clicks.release(Some(Target::Back), 250), None);
        // A row: the second click within the delay acts.
        let row = Some(Target::Row(3));
        assert_eq!(
            clicks.press(row, 1000),
            Some(RasterKey::Point(Target::Row(3)))
        );
        assert_eq!(clicks.release(row, 1050), None);
        clicks.press(row, 1200);
        assert_eq!(
            clicks.release(row, 1250),
            Some(RasterKey::Press(Target::Row(3)))
        );
        // Too slow, or another row in between: no double click.
        clicks.press(row, 2000);
        assert_eq!(clicks.release(row, 2050), None);
        clicks.press(row, 2050 + DOUBLE_CLICK_MS + 1);
        assert_eq!(clicks.release(row, 2100 + DOUBLE_CLICK_MS), None);
        let other = Some(Target::Row(4));
        clicks.press(other, 3000);
        clicks.release(other, 3050);
        clicks.press(row, 3100);
        assert_eq!(clicks.release(row, 3150), None);
        assert_eq!(clicks.press(None, 4000), None);
    }

    #[test]
    fn wheel_steps_are_three_lines_each() {
        let up: Vec<RasterKey> = wheel_keys(1).collect();
        assert_eq!(up, vec![RasterKey::LineUp; 3]);
        let down: Vec<RasterKey> = wheel_keys(-2).collect();
        assert_eq!(down, vec![RasterKey::LineDown; 6]);
        assert_eq!(wheel_keys(0).count(), 0);
    }

    #[test]
    fn the_targets_line_encodes_ids_and_writes_no_label() {
        let rect = |x| PixelRect {
            x,
            y: 2,
            width: 3,
            height: 4,
        };
        let targets = Targets::new(
            "disk choice".into(),
            vec![
                (Target::Row(0), "manyui.ok".into(), rect(1)),
                (Target::Ok, "manyui.ok".into(), rect(5)),
            ],
        );
        assert_eq!(
            targets.log_line(),
            "manyui-targets screen=disk%20choice manyui%2Eok@1,2,3,4 manyui.ok@5,2,3,4"
        );
        assert_eq!(targets.hit(1, 2), Some(Target::Row(0)));
        assert_eq!(targets.hit(4, 2), None);
        assert_eq!(targets.hit(5, 5), Some(Target::Ok));
        assert_eq!(targets.hit(5, 6), None);
    }
}
