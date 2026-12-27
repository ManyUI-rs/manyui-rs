//! Keys act only on the frame actually on screen: the `manyui-gate` gate
//! over the text console's [`DocumentController`].
//!
//! Keys are classified by their outcome:
//!
//! - **exit** ([`Outcome::Cancel`], [`Outcome::Interrupt`]): returned in
//!   any state, even closed or exhausted, and change nothing;
//! - **navigation** ([`Outcome::Continue`], and item intents
//!   [`ItemAction::Select`] and [`ItemAction::Need`], which are host state
//!   and data requests): accepted while the current frame is on screen;
//!   opening, moving in and closing a row menu (MUI-068 CM-09, CM-11) are
//!   navigation, and Escape in an open menu closes it, so it is
//!   [`Outcome::Continue`], never the screen's Cancel;
//! - **action**: every other outcome, including a command given by a
//!   shortcut or by a row menu's entry ([`Outcome::Command`], MUI-068) and
//!   variants added later, accepted only while no key has been accepted
//!   since the presented frame was committed. So a menu's entry acts only
//!   on a presented frame showing the menu with that entry focused
//!   (CM-10, CM-13a).
//!
//! So focus moved by a key, in this zone, another zone or another page, is
//! never acted on before a frame showing it is presented, whatever `seen`
//! state a zone kept from an older frame. See `manyui-gate` for the frame,
//! epoch and host focus rules.

use manyui_core::{Document, ItemAction};
use manyui_gate::{Controller, FocusRefused, KeyKind, StaleScreen};
use manyui_tui::{DocumentController, DocumentKey, Outcome, PageInfo};

pub use manyui_gate::{FocusCause, FrameToken, GateError};

/// The gate of the cell renderer and the text console.
pub type ControllerGate = manyui_gate::ControllerGate<TuiController>;

/// The text console's controller, as the gate holds it. Never lent out:
/// only the gate and a draw in progress hold one.
#[derive(Clone, Debug)]
pub struct TuiController(pub(crate) DocumentController);

impl Controller for TuiController {
    type Key = DocumentKey;
    type Outcome = Outcome;
    type Page = PageInfo;

    fn new(document: &Document) -> Self {
        Self(DocumentController::new(document))
    }

    fn handle(&mut self, document: &Document, key: DocumentKey) -> Result<Outcome, StaleScreen> {
        self.0.handle(document, key).map_err(|_| StaleScreen)
    }

    fn kind(outcome: &Outcome) -> KeyKind {
        match outcome {
            Outcome::Cancel | Outcome::Interrupt => KeyKind::Exit,
            Outcome::Continue => KeyKind::Navigation,
            // An edit is relative and composes on the host's echo of the
            // earlier ones (MUI-048): typing fast before the next frame is
            // shown must not be refused as an unseen focus.
            Outcome::Entry(_) => KeyKind::Navigation,
            Outcome::Intent(intent) => match intent.action {
                ItemAction::Select(_) | ItemAction::Need { .. } => KeyKind::Navigation,
                _ => KeyKind::Action,
            },
            // A command acts on what the person saw: a shortcut on the
            // focused row, an entry on the menu shown (MUI-068 MK-03,
            // IA-15, CM-10).
            Outcome::Command(_) => KeyKind::Action,
            _ => KeyKind::Action,
        }
    }

    fn focused_item(&self) -> Option<(&str, &str)> {
        self.0.focused_item()
    }

    fn focused_choice(&self) -> Option<&str> {
        self.0.focused_choice()
    }

    fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusRefused> {
        self.0
            .set_focused_choice(document, id)
            .map_err(|_| FocusRefused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{Choice, Widget};

    fn document() -> Document {
        let choice = |id: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: id.into(),
                enabled: true,
            })
        };
        Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![choice("a"), choice("b")],
            },
        )
        .unwrap()
    }

    #[test]
    fn exits_navigation_and_actions_are_classified_by_outcome() {
        let doc = document();
        let mut controller = TuiController::new(&doc);
        let mut kind = |key| TuiController::kind(&controller.handle(&doc, key).unwrap());
        assert_eq!(kind(DocumentKey::Cancel), KeyKind::Exit);
        assert_eq!(kind(DocumentKey::Interrupt), KeyKind::Exit);
        assert_eq!(kind(DocumentKey::Top), KeyKind::Navigation);
        assert_eq!(kind(DocumentKey::Next), KeyKind::Navigation);
        assert_eq!(kind(DocumentKey::Activate), KeyKind::Action);
    }

    #[test]
    fn a_refused_host_focus_changes_nothing() {
        let doc = document();
        let mut controller = TuiController::new(&doc);
        assert_eq!(controller.set_focused_choice(&doc, Some("b")), Ok(()));
        assert_eq!(
            controller.set_focused_choice(&doc, Some("z")),
            Err(FocusRefused)
        );
        assert_eq!(controller.focused_choice(), Some("b"));
    }
}
