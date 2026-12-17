//! Keys act only on the frame actually on screen.
//!
//! A [`ControllerGate`] owns the document and its [`DocumentController`].
//! A frame is drawn from a copy, bound to the gate's epoch, and committed
//! only when the platform acknowledges exactly that frame while nothing
//! has changed since. Anything else (a key, a new document, a loss, a
//! late or foreign acknowledgement) discards the frame, and an
//! acknowledgement that cannot be committed closes keys until a current
//! frame is presented.
//!
//! # Keys
//!
//! Each key is first applied to a copy of the controller and classified
//! by its outcome:
//!
//! - **exit** ([`Outcome::Cancel`], [`Outcome::Interrupt`]): returned in
//!   any state, even closed or exhausted; the copy is discarded, so it
//!   changes nothing;
//! - **navigation** ([`Outcome::Continue`], and item intents
//!   [`ItemAction::Select`] and [`ItemAction::Need`], which are host state
//!   and data requests): accepted while the current frame is on screen,
//!   including keys that change nothing;
//! - **action**: every other outcome, including variants added later.
//!   Accepted only while the controller is exactly the one of the
//!   presented frame: no key has been accepted since that frame was
//!   committed. Otherwise [`GateError::UnseenFocus`], and nothing changes.
//!
//! An accepted navigation or action key replaces the controller, advances
//! the epoch (discarding the pending frame) and marks the state as moved
//! until the next committed frame. So focus moved by a key, in this zone,
//! another zone or another page, is never acted on before a frame showing
//! it is presented, whatever `seen` state a zone kept from an older frame.
//!
//! # Host focus
//!
//! A host that keeps the selection itself, as the TUI does with its
//! `focused_choice`, makes the gate with [`ControllerGate::new_focused`]
//! and replaces documents with [`ControllerGate::replace_document_focused`],
//! so the frame drawn and the choice an action selects are the host's. A
//! choice that is not an enabled choice of the document is refused, never
//! moved: the gate then draws nothing until a document is accepted.
//!
//! # Identity scope
//!
//! Gate IDs come from a process-wide counter and are never reused within
//! one process; frame numbers and epochs are per gate. They do not survive
//! a process restart and a forked child shares its parent's counter, so a
//! token must never cross a process boundary. On exhaustion of any counter
//! the gate is permanently closed ([`GateError::Exhausted`]) instead of
//! wrapping.

use std::sync::atomic::{AtomicU64, Ordering};

use manyui_core::{Document, ItemAction};
use manyui_tui::{DocumentController, DocumentKey, Outcome, PageInfo};

static GATES: AtomicU64 = AtomicU64::new(1);

/// The next value of `counter`, never wrapping: `None` once exhausted.
fn next_id(counter: &AtomicU64) -> Option<u64> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .ok()
}

/// Proof that the renderer drew one frame for one gate. Not `Clone`:
/// [`ControllerGate::presented`] consumes it.
#[must_use = "pass it to ControllerGate::presented once the platform acknowledges this frame"]
#[derive(Debug, PartialEq, Eq)]
pub struct FrameToken {
    gate: u64,
    frame: u64,
}

/// Why a key, a draw or an acknowledgement was refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateError {
    /// No frame matching the current state is known to be on screen: keys
    /// other than exits stay closed until one is drawn and acknowledged.
    NotOnScreen,
    /// The acknowledged frame is not the pending frame of the current
    /// epoch (late, superseded, from before a change or a loss, or from
    /// another gate). Keys are now closed: redraw.
    StaleFrame,
    /// An action while the state moved since the presented frame; redraw
    /// and acknowledge first.
    UnseenFocus,
    /// The controller refused the document.
    StaleScreen,
    /// A counter would wrap: this gate is closed for good. Make a new one.
    Exhausted,
    /// The host's focused choice is not an enabled choice of the document.
    /// Nothing is drawn until a document is accepted.
    UnknownChoice,
}

struct Pending {
    frame: u64,
    epoch: u64,
    controller: DocumentController,
    page: PageInfo,
}

enum Kind {
    Exit,
    Navigation,
    Action,
}

fn kind(outcome: &Outcome) -> Kind {
    match outcome {
        Outcome::Cancel | Outcome::Interrupt => Kind::Exit,
        Outcome::Continue => Kind::Navigation,
        Outcome::Intent(intent) => match intent.action {
            ItemAction::Select(_) | ItemAction::Need { .. } => Kind::Navigation,
            _ => Kind::Action,
        },
        _ => Kind::Action,
    }
}

/// The document, its controller and the frame on screen.
pub struct ControllerGate {
    id: u64,
    document: Document,
    controller: DocumentController,
    /// Advanced by every accepted key, document change and loss.
    epoch: u64,
    next_frame: u64,
    pending: Option<Pending>,
    /// Whether the frame on screen is known to be a committed frame.
    on_screen: bool,
    /// Whether a key was accepted since the last committed frame.
    moved: bool,
    exhausted: bool,
    /// The host's focus was refused: draw nothing until a document is
    /// accepted.
    refused: bool,
    page: Option<PageInfo>,
}

impl ControllerGate {
    /// Closed until a first frame is presented. Refused only when gate
    /// IDs are exhausted in this process.
    pub fn new(document: Document) -> Result<Self, GateError> {
        let id = next_id(&GATES).ok_or(GateError::Exhausted)?;
        let controller = DocumentController::new(&document);
        Ok(Self {
            id,
            document,
            controller,
            epoch: 0,
            next_frame: 0,
            pending: None,
            on_screen: false,
            moved: false,
            exhausted: false,
            refused: false,
            page: None,
        })
    }

    /// [`Self::new`] with the host's focused choice: `Some(id)` focuses
    /// that enabled choice, `None` focuses no choice. Refused with
    /// [`GateError::UnknownChoice`] when `id` is not an enabled choice of
    /// the document.
    pub fn new_focused(document: Document, focus: Option<&str>) -> Result<Self, GateError> {
        let mut gate = Self::new(document)?;
        gate.controller
            .set_focused_choice(&gate.document, focus)
            .map_err(|_| GateError::UnknownChoice)?;
        Ok(gate)
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The focused tree or table row, or the selected tile, of the state
    /// keys act on: its widget and item IDs. The controller itself is
    /// never lent out, so no copy of it can handle a key outside the gate.
    pub fn focused_item(&self) -> Option<(&str, &str)> {
        self.controller.focused_item()
    }

    /// The focused choice of the state keys act on.
    pub fn focused_choice(&self) -> Option<&str> {
        self.controller.focused_choice()
    }

    /// Page bounds of the last presented frame.
    pub fn page(&self) -> Option<PageInfo> {
        self.page
    }

    /// Whether a committed frame is known to be on screen. It does not
    /// mean an action is allowed: see [`Self::can_act`].
    pub fn is_on_screen(&self) -> bool {
        self.on_screen
    }

    /// Whether an action key would be accepted now: a committed frame is
    /// on screen, no key moved the state since, and the gate is open.
    pub fn can_act(&self) -> bool {
        self.on_screen && !self.moved && !self.exhausted
    }

    /// A new document or revision. The frame on screen no longer matches:
    /// any pending frame is discarded and keys close until a frame of the
    /// new document is presented, even with the same screen ID.
    pub fn replace_document(&mut self, document: Document) {
        if document.screen_id() != self.document.screen_id() {
            self.controller = DocumentController::new(&document);
        }
        self.document = document;
        self.refused = false;
        self.close();
    }

    /// [`Self::replace_document`] with the host's focused choice, which
    /// replaces the gate's own: `Some(id)` focuses that enabled choice,
    /// `None` focuses no choice. Keys close until a frame of the new
    /// document is presented, as with `replace_document`.
    ///
    /// When `id` is not an enabled choice of the new document, nothing is
    /// replaced, keys close, and draws are refused
    /// ([`crate::DrawError::FocusRefused`]) until a document is accepted:
    /// no frame with another focus can be drawn instead.
    pub fn replace_document_focused(
        &mut self,
        document: Document,
        focus: Option<&str>,
    ) -> Result<(), GateError> {
        let mut controller = if document.screen_id() == self.document.screen_id() {
            self.controller.clone()
        } else {
            DocumentController::new(&document)
        };
        let focused = controller.set_focused_choice(&document, focus);
        self.close();
        if focused.is_err() {
            self.refused = true;
            return Err(GateError::UnknownChoice);
        }
        self.controller = controller;
        self.document = document;
        self.refused = false;
        Ok(())
    }

    /// The surface, seat, VT or keyboard focus was lost or changed: what
    /// is on screen is unknown. Discards any pending frame and closes keys
    /// until a new frame is presented.
    pub fn invalidate(&mut self) {
        self.close();
    }

    /// Apply one key to the frame on screen; see the module documentation
    /// for which keys are accepted when.
    pub fn handle(&mut self, key: DocumentKey) -> Result<Outcome, GateError> {
        let mut next = self.controller.clone();
        let outcome = next
            .handle(&self.document, key)
            .map_err(|_| GateError::StaleScreen)?;
        match kind(&outcome) {
            Kind::Exit => return Ok(outcome),
            _ if self.exhausted => return Err(GateError::Exhausted),
            _ if !self.on_screen => return Err(GateError::NotOnScreen),
            Kind::Action if self.moved => return Err(GateError::UnseenFocus),
            Kind::Navigation | Kind::Action => {}
        }
        self.advance()?;
        self.controller = next;
        self.moved = true;
        Ok(outcome)
    }

    /// The platform acknowledged that the frame of `token` is on screen.
    ///
    /// The committed copy replaces the gate's controller in one move and
    /// the previous controller is dropped; no other copy survives (drafts
    /// live only inside a draw or a key and are moved or dropped there).
    ///
    /// Commits that frame's controller only if it is this gate's pending
    /// frame and nothing changed since it was drawn. Otherwise the screen
    /// shows a frame that does not match the state: keys close until a
    /// current frame is acknowledged (a newer pending one, or a redraw).
    pub fn presented(&mut self, token: FrameToken) -> Result<(), GateError> {
        if self.exhausted {
            return Err(GateError::Exhausted);
        }
        let current = token.gate == self.id
            && self
                .pending
                .as_ref()
                .is_some_and(|p| p.frame == token.frame && p.epoch == self.epoch);
        let pending = match self.pending.take() {
            Some(pending) if current => pending,
            other => {
                // A newer pending frame, drawn from the current state, may
                // still be acknowledged and reopen keys.
                self.pending = other;
                self.on_screen = false;
                return Err(GateError::StaleFrame);
            }
        };
        self.controller = pending.controller;
        self.page = Some(pending.page);
        self.on_screen = true;
        self.moved = false;
        Ok(())
    }

    /// Discard the pending frame and close keys, advancing the epoch; on
    /// exhaustion, close for good.
    fn close(&mut self) {
        self.on_screen = false;
        let _ = self.advance();
    }

    /// Discard the pending frame and advance the epoch. Discarding alone
    /// already makes its token stale; the epoch check in `presented` is a
    /// second, independent binding.
    fn advance(&mut self) -> Result<(), GateError> {
        self.pending = None;
        match self.epoch.checked_add(1) {
            Some(epoch) => {
                self.epoch = epoch;
                Ok(())
            }
            None => Err(self.exhaust()),
        }
    }

    fn exhaust(&mut self) -> GateError {
        self.exhausted = true;
        self.on_screen = false;
        self.pending = None;
        GateError::Exhausted
    }

    /// The target is about to be written: the pending frame's pixels may
    /// no longer be intact, so it can never be committed.
    pub(crate) fn discard_pending(&mut self) {
        self.pending = None;
    }

    /// A copy of the controller to lay out from.
    pub(crate) fn draft(&self) -> Result<DocumentController, GateError> {
        if self.exhausted {
            return Err(GateError::Exhausted);
        }
        if self.refused {
            return Err(GateError::UnknownChoice);
        }
        Ok(self.controller.clone())
    }

    /// Record a drawn frame; it supersedes any earlier pending frame.
    pub(crate) fn drawn(
        &mut self,
        controller: DocumentController,
        page: PageInfo,
    ) -> Result<FrameToken, GateError> {
        let Some(frame) = self.next_frame.checked_add(1) else {
            return Err(self.exhaust());
        };
        self.next_frame = frame;
        self.pending = Some(Pending {
            frame,
            epoch: self.epoch,
            controller,
            page,
        });
        Ok(FrameToken {
            gate: self.id,
            frame,
        })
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

    fn page() -> PageInfo {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 6)).unwrap();
        let mut controller = DocumentController::new(&document());
        let mut page = None;
        terminal
            .draw(|frame| {
                page = Some(
                    controller
                        .render_with(
                            frame,
                            frame.area(),
                            &document(),
                            &manyui_tui::Presentation::new(manyui_core::Labels::english()),
                        )
                        .unwrap(),
                )
            })
            .unwrap();
        page.unwrap()
    }

    fn presented() -> ControllerGate {
        let mut gate = ControllerGate::new(document()).unwrap();
        let token = gate.drawn(gate.draft().unwrap(), page()).unwrap();
        gate.presented(token).unwrap();
        gate
    }

    #[test]
    fn ids_never_wrap() {
        let counter = AtomicU64::new(u64::MAX - 1);
        assert_eq!(next_id(&counter), Some(u64::MAX - 1));
        assert_eq!(next_id(&counter), None);
        assert_eq!(next_id(&counter), None);
        assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
    }

    #[test]
    fn an_exhausted_epoch_closes_the_gate_for_good() {
        let mut gate = presented();
        gate.epoch = u64::MAX;
        assert_eq!(gate.handle(DocumentKey::Next), Err(GateError::Exhausted));
        // The key was not applied.
        assert_eq!(gate.focused_choice(), Some("a"));
        assert_eq!(
            gate.handle(DocumentKey::Activate),
            Err(GateError::Exhausted)
        );
        assert_eq!(gate.draft().err(), Some(GateError::Exhausted));
        // Exits still pass, changing nothing.
        assert_eq!(gate.handle(DocumentKey::Cancel), Ok(Outcome::Cancel));
        assert!(!gate.is_on_screen());
    }

    #[test]
    fn an_exhausted_epoch_on_loss_closes_the_gate() {
        let mut gate = presented();
        gate.epoch = u64::MAX;
        gate.invalidate();
        assert_eq!(gate.handle(DocumentKey::Next), Err(GateError::Exhausted));
        let mut gate = presented();
        gate.epoch = u64::MAX;
        gate.replace_document(document());
        assert_eq!(gate.handle(DocumentKey::Next), Err(GateError::Exhausted));
    }

    #[test]
    fn an_exhausted_frame_counter_closes_the_gate() {
        let mut gate = presented();
        gate.next_frame = u64::MAX - 1;
        let last = gate.drawn(gate.draft().unwrap(), page()).unwrap();
        assert_eq!(
            gate.drawn(gate.draft().unwrap(), page()).err(),
            Some(GateError::Exhausted)
        );
        // The frame drawn before exhaustion can no longer commit either.
        assert_eq!(gate.presented(last), Err(GateError::Exhausted));
        assert_eq!(
            gate.handle(DocumentKey::Activate),
            Err(GateError::Exhausted)
        );
    }

    #[test]
    fn exits_pass_while_closed_and_change_nothing() {
        let mut gate = ControllerGate::new(document()).unwrap();
        assert_eq!(gate.handle(DocumentKey::Next), Err(GateError::NotOnScreen));
        assert_eq!(gate.handle(DocumentKey::Cancel), Ok(Outcome::Cancel));
        assert_eq!(gate.handle(DocumentKey::Interrupt), Ok(Outcome::Interrupt));
        let mut gate = presented();
        let epoch = gate.epoch;
        assert_eq!(gate.handle(DocumentKey::Cancel), Ok(Outcome::Cancel));
        assert_eq!(gate.epoch, epoch);
        assert!(!gate.moved);
    }

    #[test]
    fn a_key_that_changes_nothing_still_counts_as_moved() {
        let mut gate = presented();
        // Already on the first choice: Top changes nothing.
        assert_eq!(gate.handle(DocumentKey::Top), Ok(Outcome::Continue));
        assert_eq!(gate.focused_choice(), Some("a"));
        assert_eq!(
            gate.handle(DocumentKey::Activate),
            Err(GateError::UnseenFocus)
        );
    }

    #[test]
    fn every_accepted_key_and_change_advances_the_epoch() {
        let mut gate = presented();
        let start = gate.epoch;
        gate.handle(DocumentKey::Next).unwrap();
        assert_eq!(gate.epoch, start + 1);
        gate.invalidate();
        assert_eq!(gate.epoch, start + 2);
        gate.replace_document(document());
        assert_eq!(gate.epoch, start + 3);
        // Refused keys change nothing.
        assert_eq!(gate.handle(DocumentKey::Next), Err(GateError::NotOnScreen));
        assert_eq!(gate.epoch, start + 3);
    }
}
