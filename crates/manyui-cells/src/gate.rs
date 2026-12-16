//! Keys act only on the frame actually on screen.
//!
//! A [`ControllerGate`] owns the document and its [`DocumentController`].
//! A frame is drawn from a copy, bound to the gate's epoch, and committed
//! only when the platform acknowledges exactly that frame while nothing
//! has changed since. Anything else (a key, a new document, a loss, a
//! late or foreign acknowledgement) discards the frame and closes input
//! until a current frame is presented.

use std::sync::atomic::{AtomicU64, Ordering};

use manyui_core::Document;
use manyui_tui::{DocumentController, DocumentKey, Outcome, PageInfo};

static GATES: AtomicU64 = AtomicU64::new(1);

/// Proof that the renderer drew one frame for one gate. Not `Clone`:
/// [`ControllerGate::presented`] consumes it.
#[must_use = "pass it to ControllerGate::presented once the platform acknowledges this frame"]
#[derive(Debug, PartialEq, Eq)]
pub struct FrameToken {
    gate: u64,
    frame: u64,
}

/// Why a key or an acknowledgement was refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateError {
    /// No frame matching the current state is known to be on screen: keys
    /// stay closed until one is drawn and acknowledged.
    NotOnScreen,
    /// The acknowledged frame is not the pending frame of the current
    /// epoch (late, superseded, from before a change or a loss, or from
    /// another gate). Input is now closed: redraw.
    StaleFrame,
    /// Activate on a choice whose focus moved since the last presented
    /// frame (MUI-029 for choices); redraw first.
    UnseenFocus,
    /// The controller refused the document.
    StaleScreen,
}

struct Pending {
    frame: u64,
    epoch: u64,
    controller: DocumentController,
    page: PageInfo,
}

/// The document, its controller and the frame on screen.
pub struct ControllerGate {
    id: u64,
    document: Document,
    controller: DocumentController,
    /// Bumped by every key, document change and loss.
    epoch: u64,
    next_frame: u64,
    pending: Option<Pending>,
    /// Whether the frame on screen is known to match `controller`.
    on_screen: bool,
    /// The choice focused in the frame on screen.
    shown_choice: Option<String>,
    page: Option<PageInfo>,
}

impl ControllerGate {
    /// Closed until a first frame is presented.
    pub fn new(document: Document) -> Self {
        let controller = DocumentController::new(&document);
        Self {
            id: GATES.fetch_add(1, Ordering::Relaxed),
            document,
            controller,
            epoch: 0,
            next_frame: 0,
            pending: None,
            on_screen: false,
            shown_choice: None,
            page: None,
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The committed controller, matching the last presented frame while
    /// [`Self::is_on_screen`].
    pub fn controller(&self) -> &DocumentController {
        &self.controller
    }

    /// Page bounds of the last presented frame.
    pub fn page(&self) -> Option<PageInfo> {
        self.page
    }

    pub fn is_on_screen(&self) -> bool {
        self.on_screen
    }

    /// A new document or revision. The frame on screen no longer matches:
    /// any pending frame is discarded and keys close until a frame of the
    /// new document is presented, even with the same screen ID.
    pub fn replace_document(&mut self, document: Document) {
        if document.screen_id() != self.document.screen_id() {
            self.controller = DocumentController::new(&document);
        }
        self.document = document;
        self.change();
        self.on_screen = false;
    }

    /// The surface, seat, VT or keyboard focus was lost or changed: what
    /// is on screen is unknown. Discards any pending frame and closes keys
    /// until a new frame is presented.
    pub fn invalidate(&mut self) {
        self.change();
        self.on_screen = false;
    }

    /// Apply one key to the frame on screen.
    ///
    /// Refused while no current frame is on screen. Every accepted key
    /// discards the pending frame, which was drawn from the state before
    /// it. Activate on a choice is refused unless that choice was focused
    /// in the frame on screen.
    pub fn handle(&mut self, key: DocumentKey) -> Result<Outcome, GateError> {
        if !self.on_screen {
            return Err(GateError::NotOnScreen);
        }
        if key == DocumentKey::Activate
            && self.controller.focused_item().is_none()
            && self.controller.focused_choice() != self.shown_choice.as_deref()
        {
            return Err(GateError::UnseenFocus);
        }
        let outcome = self
            .controller
            .handle(&self.document, key)
            .map_err(|_| GateError::StaleScreen)?;
        self.change();
        Ok(outcome)
    }

    /// The platform acknowledged that the frame of `token` is on screen.
    ///
    /// Commits that frame's controller only if it is this gate's pending
    /// frame and nothing changed since it was drawn. Otherwise the screen
    /// shows a frame that does not match the state: keys close until a
    /// current frame is acknowledged (a newer pending one, or a redraw).
    pub fn presented(&mut self, token: FrameToken) -> Result<(), GateError> {
        let current = token.gate == self.id
            && self
                .pending
                .as_ref()
                .is_some_and(|p| p.frame == token.frame && p.epoch == self.epoch);
        if !current {
            // The screen shows a frame that matches nothing committed. A
            // newer pending frame, drawn from the current state, may still
            // be acknowledged and reopen keys.
            self.on_screen = false;
            return Err(GateError::StaleFrame);
        }
        let pending = self.pending.take().expect("checked above");
        self.controller = pending.controller;
        self.page = Some(pending.page);
        self.shown_choice = self.controller.focused_choice().map(str::to_owned);
        self.on_screen = true;
        Ok(())
    }

    fn change(&mut self) {
        self.epoch += 1;
        self.pending = None;
    }

    /// A copy of the controller to lay out from.
    pub(crate) fn draft(&self) -> DocumentController {
        self.controller.clone()
    }

    /// Record a drawn frame; it supersedes any earlier pending frame.
    pub(crate) fn drawn(&mut self, controller: DocumentController, page: PageInfo) -> FrameToken {
        self.next_frame += 1;
        self.pending = Some(Pending {
            frame: self.next_frame,
            epoch: self.epoch,
            controller,
            page,
        });
        FrameToken {
            gate: self.id,
            frame: self.next_frame,
        }
    }
}
