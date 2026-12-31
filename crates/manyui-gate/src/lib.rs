//! Keys act only on the frame actually on screen (MUI-022, MUI-029), for
//! any renderer.
//!
//! A [`ControllerGate`] owns the document and a [`Controller`]: the focus
//! and scroll state of one renderer (the cells' `manyui-tui` controller, the
//! graphical renderer's own). A frame is drawn from a copy, bound to the
//! gate's epoch, and committed only when the platform acknowledges exactly
//! that frame while nothing has changed since. Anything else (a key, a new
//! document, a loss, a late or foreign acknowledgement) discards the frame,
//! and an acknowledgement that cannot be committed closes keys until a
//! current frame is presented.
//!
//! # Keys
//!
//! Each key is first applied to a copy of the controller and classified
//! by its outcome ([`Controller::kind`]):
//!
//! - **exit** ([`KeyKind::Exit`]): returned in any state, even closed or
//!   exhausted; the copy is discarded, so it changes nothing;
//! - **navigation** ([`KeyKind::Navigation`]): accepted while the current
//!   frame is on screen, including keys that change nothing;
//! - **action** ([`KeyKind::Action`]): accepted only while the controller
//!   is exactly the one of the presented frame: no key has been accepted
//!   since that frame was committed. Otherwise [`GateError::UnseenFocus`],
//!   and nothing changes.
//!
//! An accepted navigation or action key replaces the controller, advances
//! the epoch (discarding the pending frame) and marks the state as moved
//! until the next committed frame.
//!
//! A splitter's move that ends, by a drag, a key or assistive technology,
//! gives a [`manyui_core::SplitIntent`] (MUI-070 LR-27). A controller
//! classifies that outcome as navigation: it needs the frame on screen,
//! but not an unmoved focus, since it changes no decision. It is never
//! held behind edits or counted in flight, and the host accepts it on a
//! later revision of the same screen ([`Document::check_split_intent`]).
//!
//! # Host focus
//!
//! A host that keeps the selection itself makes the gate with
//! [`ControllerGate::new_focused`] and replaces documents with
//! [`ControllerGate::replace_document_focused`]. A choice that is not an
//! enabled choice of the document is refused, never moved: the gate then
//! draws nothing until a document is accepted.
//!
//! A document may name the zone a new screen starts in
//! ([`Document::initial_focus`], MUI-075): [`Controller::new`] focuses it,
//! and a controller that follows a revision of the same screen ignores it
//! (IF-11, IF-12). On a new screen, a focused choice the host gives wins
//! over it, and `None` leaves it (IF-13, IF-14).
//!
//! On the same screen, the host says why its focus changed with
//! [`ControllerGate::replace_document_focused_by`] and a [`FocusCause`]:
//! the person's key, or anything else, such as a revision that made the
//! selected choice unavailable. A controller may then show a focus the
//! person did not move to before an action takes it. Without a cause, the
//! gate assumes [`FocusCause::Revision`], the safe default.
//!
//! # Drawing
//!
//! A renderer draws through [`ControllerGate::draw`]: it gets the document
//! and a copy of the controller ([`Draft`]) for the length of one draw, calls
//! [`Draft::before_writing`] before its first write to the target, and
//! returns the page it laid out. The copy is committed only by
//! [`ControllerGate::presented`]. A renderer must not keep the copy.
//!
//! # Identity scope
//!
//! Gate IDs come from a process-wide counter and are never reused within
//! one process; frame numbers and epochs are per gate. They do not survive
//! a process restart and a forked child shares its parent's counter, so a
//! token must never cross a process boundary. On exhaustion of any counter
//! the gate is permanently closed ([`GateError::Exhausted`]) instead of
//! wrapping.
//!
//! Gate IDs are 32 bits wide, so that the counter is a native atomic on
//! targets without 64-bit atomics, such as `riscv32imafc-unknown-none-elf`:
//! the counter starts at 1 and never issues `u32::MAX`, so once 2^32 - 2
//! gates have been made in a process, [`ControllerGate::new`]
//! (and so [`ControllerGate::new_focused`]) refuses every later gate with
//! [`GateError::Exhausted`]; gates made before keep working. Frame numbers
//! and epochs stay 64 bits wide: they are plain fields, not atomics.
//!
//! # `no_std`
//!
//! The gate is `no_std`; it needs `alloc` only through `manyui-core`. Only
//! its own unit tests link `std`, for the test harness.
#![cfg_attr(not(test), no_std)]

use core::sync::atomic::{AtomicU32, Ordering};

use manyui_core::Document;

static GATES: AtomicU32 = AtomicU32::new(1);

/// The next value of `counter`, never wrapping: `None` once exhausted.
fn next_id(counter: &AtomicU32) -> Option<u32> {
    // A compare-exchange loop: `fetch_update` is deprecated in newer
    // toolchains and its replacement is newer than this crate's MSRV.
    let mut id = counter.load(Ordering::Relaxed);
    loop {
        let next = id.checked_add(1)?;
        match counter.compare_exchange_weak(id, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return Some(id),
            Err(current) => id = current,
        }
    }
}

/// How the gate treats a key, from its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// Leaving the screen or stopping: passes in any state, changes nothing.
    Exit,
    /// Moving focus or scrolling: needs the current frame on screen.
    Navigation,
    /// Acting: needs the presented frame, with no key taken since. Any
    /// outcome a controller does not know must be classified as this.
    Action,
}

/// The controller refused the document: another screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaleScreen;

/// The host's focus is not an enabled choice of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusRefused;

/// Why the host's focus changed on the screen on display, as the host
/// declares it with [`ControllerGate::replace_document_focused_by`].
///
/// A host whose own session keeps the selection gives the gate its focus
/// with each new document, whatever moved it. A controller may treat the
/// two causes apart: a focus the person moved is theirs, and an action may
/// take it once a frame shows it; a focus that moved by itself is one the
/// person never chose, and a controller may show it first and let only a
/// later press act on it (the graphical renderer's KG-08d). More causes may
/// come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusCause {
    /// The host moved its selection because of the person's key in this
    /// turn: Up or Down, for example, which the host's session took.
    Person,
    /// Anything else: a new revision made the selected choice unavailable
    /// or removed it and the host's session moved its selection, the host
    /// chose a default, or the host does not know. The safe default.
    Revision,
}

/// The focus and scroll state of one renderer for one document.
pub trait Controller: Clone {
    /// The renderer's abstract keys. A key is applied once, so it needs
    /// no `Copy`: the text console's keys carry typed text (MUI-048).
    type Key;
    /// What a key gives.
    type Outcome;
    /// What a draw laid out, such as page bounds.
    type Page: Copy;

    /// The initial state for `document`, a new screen: its focus on the
    /// document's initial focus when it names one
    /// ([`Document::initial_focus`], MUI-075 IF-11), else on the
    /// renderer's first focus. The gate calls it for its first document
    /// and for every document with another screen ID, never for a revision
    /// of the screen on display, which the controller follows by ID and on
    /// which it ignores the mark (IF-12).
    fn new(document: &Document) -> Self;
    /// Apply one key to the document drawn from this state.
    fn handle(&mut self, document: &Document, key: Self::Key)
        -> Result<Self::Outcome, StaleScreen>;
    /// How the gate treats `outcome`. Unknown outcomes are actions.
    fn kind(outcome: &Self::Outcome) -> KeyKind;
    /// The focused tree or table row, or the selected tile: widget and item.
    fn focused_item(&self) -> Option<(&str, &str)>;
    /// The focused choice, if any.
    fn focused_choice(&self) -> Option<&str>;
    /// Set the focused choice from the host's selection, changing nothing
    /// when it is refused.
    fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusRefused>;

    /// [`Self::set_focused_choice`] on the screen on display, told why the
    /// host's focus changed. The gate calls it from
    /// [`ControllerGate::replace_document_focused_by`] with the same screen
    /// ID, and from [`ControllerGate::replace_document_focused`] with
    /// [`FocusCause::Revision`]. By default the cause is ignored.
    fn set_focused_choice_by(
        &mut self,
        document: &Document,
        id: Option<&str>,
        _cause: FocusCause,
    ) -> Result<(), FocusRefused> {
        self.set_focused_choice(document, id)
    }
}

/// Proof that a renderer drew one frame for one gate. Not `Clone`:
/// [`ControllerGate::presented`] consumes it.
#[must_use = "pass it to ControllerGate::presented once the platform acknowledges this frame"]
#[derive(Debug, PartialEq, Eq)]
pub struct FrameToken {
    gate: u32,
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

/// Why [`ControllerGate::draw`] gave no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawFailure<E> {
    /// The gate draws nothing: exhausted, or its host focus was refused.
    Gate(GateError),
    /// The renderer's own refusal or failure.
    Draw(E),
}

struct Pending<C: Controller> {
    frame: u64,
    epoch: u64,
    controller: C,
    page: C::Page,
}

/// The document and a copy of the controller, for one draw.
pub struct Draft<'a, C: Controller> {
    document: &'a Document,
    controller: C,
    pending: &'a mut Option<Pending<C>>,
}

impl<'a, C: Controller> Draft<'a, C> {
    /// The document to draw. It outlives the draft, so it can be held
    /// while the controller copy is borrowed or the target written.
    pub fn document(&self) -> &'a Document {
        self.document
    }

    /// The controller copy to lay the document out with.
    pub fn controller(&mut self) -> &mut C {
        &mut self.controller
    }

    /// The target is about to be written: the pending frame's pixels may
    /// no longer be intact, so it can never be committed. Call it before
    /// the first write, even if the draw then fails.
    pub fn before_writing(&mut self) {
        *self.pending = None;
    }
}

/// The document, its controller and the frame on screen.
pub struct ControllerGate<C: Controller> {
    id: u32,
    document: Document,
    controller: C,
    /// Advanced by every accepted key, document change and loss.
    epoch: u64,
    next_frame: u64,
    pending: Option<Pending<C>>,
    /// Whether the frame on screen is known to be a committed frame.
    on_screen: bool,
    /// Whether a key was accepted since the last committed frame.
    moved: bool,
    exhausted: bool,
    /// The host's focus was refused: draw nothing until a document is
    /// accepted.
    refused: bool,
    page: Option<C::Page>,
}

impl<C: Controller> ControllerGate<C> {
    /// Closed until a first frame is presented. Refused only when gate
    /// IDs are exhausted in this process.
    pub fn new(document: Document) -> Result<Self, GateError> {
        Self::counted(&GATES, document)
    }

    /// [`Self::new`] with its ID from `counter`, so that tests can exhaust
    /// a counter of their own.
    fn counted(counter: &AtomicU32, document: Document) -> Result<Self, GateError> {
        let id = next_id(counter).ok_or(GateError::Exhausted)?;
        let controller = C::new(&document);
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
    ///
    /// On a document that names an initial focus
    /// ([`Document::initial_focus`], MUI-075), `Some(id)` wins over it, and
    /// `None` means no choice from the host: the initial focus stands
    /// (IF-13, IF-14). A gate built again on a screen already shown starts
    /// again from the mark, so a host that rebuilds one gives the current
    /// focus: its focused choice, or a mark naming the zone that has the
    /// focus now (IF-12).
    pub fn new_focused(document: Document, focus: Option<&str>) -> Result<Self, GateError> {
        let mut gate = Self::new(document)?;
        if focus.is_some() || gate.document.initial_focus().is_none() {
            gate.controller
                .set_focused_choice(&gate.document, focus)
                .map_err(|_| GateError::UnknownChoice)?;
        }
        Ok(gate)
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The focused tree or table row, or the selected tile, of the state
    /// keys act on. The controller itself is never lent out.
    pub fn focused_item(&self) -> Option<(&str, &str)> {
        self.controller.focused_item()
    }

    /// The focused choice of the state keys act on.
    pub fn focused_choice(&self) -> Option<&str> {
        self.controller.focused_choice()
    }

    /// What the last presented frame laid out.
    pub fn page(&self) -> Option<C::Page> {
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
            self.controller = C::new(&document);
        }
        self.document = document;
        self.refused = false;
        self.close();
    }

    /// [`Self::replace_document`] with the host's focused choice, which
    /// replaces the gate's own: `Some(id)` focuses that enabled choice,
    /// `None` focuses no choice. On a new screen whose document names an
    /// initial focus ([`Document::initial_focus`], MUI-075), `Some(id)`
    /// wins over it, and `None` means no choice from the host: the initial
    /// focus stands (IF-13, IF-14). On the same screen, the mark is ignored
    /// and `None` keeps this meaning (IF-12).
    ///
    /// When `id` is not an enabled choice of the new document, nothing is
    /// replaced, keys close, and draws are refused until a document is
    /// accepted: no frame with another focus can be drawn instead.
    ///
    /// The same as [`Self::replace_document_focused_by`] with
    /// [`FocusCause::Revision`]: a change of focus on the same screen is
    /// taken as one the person did not make, the safe default. A host whose
    /// focus moved because of the person's key says so with
    /// [`FocusCause::Person`].
    pub fn replace_document_focused(
        &mut self,
        document: Document,
        focus: Option<&str>,
    ) -> Result<(), GateError> {
        self.replace_document_focused_by(document, focus, FocusCause::Revision)
    }

    /// [`Self::replace_document_focused`], with why the host's focus
    /// changed: [`FocusCause::Person`] when the host moved its selection
    /// because of the person's key in this turn, else
    /// [`FocusCause::Revision`]. On the same screen ID the controller gets
    /// the cause ([`Controller::set_focused_choice_by`]); a new screen has
    /// no earlier focus, so nothing moved and the cause is not passed, as
    /// with [`Self::new_focused`], and `None` leaves a new screen's initial
    /// focus, as there (MUI-075 IF-14).
    pub fn replace_document_focused_by(
        &mut self,
        document: Document,
        focus: Option<&str>,
        cause: FocusCause,
    ) -> Result<(), GateError> {
        let same = document.screen_id() == self.document.screen_id();
        let mut controller = if same {
            self.controller.clone()
        } else {
            C::new(&document)
        };
        let focused = if same {
            controller.set_focused_choice_by(&document, focus, cause)
        } else if focus.is_none() && document.initial_focus().is_some() {
            // No choice from the host: the initial focus stands (IF-14).
            Ok(())
        } else {
            controller.set_focused_choice(&document, focus)
        };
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

    /// Apply one key to the frame on screen; see the crate documentation
    /// for which keys are accepted when.
    pub fn handle(&mut self, key: C::Key) -> Result<C::Outcome, GateError> {
        let mut next = self.controller.clone();
        let outcome = next
            .handle(&self.document, key)
            .map_err(|_| GateError::StaleScreen)?;
        match C::kind(&outcome) {
            KeyKind::Exit => return Ok(outcome),
            _ if self.exhausted => return Err(GateError::Exhausted),
            _ if !self.on_screen => return Err(GateError::NotOnScreen),
            KeyKind::Action if self.moved => return Err(GateError::UnseenFocus),
            KeyKind::Navigation | KeyKind::Action => {}
        }
        self.advance()?;
        self.controller = next;
        self.moved = true;
        Ok(outcome)
    }

    /// Draw one frame. `draw` gets the document and a copy of the
    /// controller, calls [`Draft::before_writing`] before its first write,
    /// and returns what it laid out with any value of its own. On success
    /// the frame is pending, superseding any earlier one, and its token is
    /// returned for [`Self::presented`].
    pub fn draw<T, E>(
        &mut self,
        draw: impl FnOnce(&mut Draft<'_, C>) -> Result<(C::Page, T), E>,
    ) -> Result<(FrameToken, T), DrawFailure<E>> {
        if self.exhausted {
            return Err(DrawFailure::Gate(GateError::Exhausted));
        }
        if self.refused {
            return Err(DrawFailure::Gate(GateError::UnknownChoice));
        }
        let mut draft = Draft {
            document: &self.document,
            controller: self.controller.clone(),
            pending: &mut self.pending,
        };
        let (page, value) = draw(&mut draft).map_err(DrawFailure::Draw)?;
        let controller = draft.controller;
        let token = self.drawn(controller, page).map_err(DrawFailure::Gate)?;
        Ok((token, value))
    }

    /// The platform acknowledged that the frame of `token` is on screen.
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

    /// Record a drawn frame; it supersedes any earlier pending frame.
    fn drawn(&mut self, controller: C, page: C::Page) -> Result<FrameToken, GateError> {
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
mod tests;
