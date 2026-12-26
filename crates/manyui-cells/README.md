# manyui-cells

Draws **public** manyui-tui screens as a monospace bitmap cell grid on a
pixel target, such as a KMS surface. The layout is manyui-tui's: a
`Document` is laid out by a `DocumentController` exactly as on a text
console, then every cell is drawn with a glyph of the embedded Terminus Font
4.49.1 (8×16, 12×24 or 16×32, regular and bold).

Public only: a document with an on-screen-only slot is refused, no API takes
a `PrivateView`, and nothing is zeroized. Secrets, PINs and join strings stay
on their qualified path until a separate private end-to-end contract exists.

Supported cells are defined in the crate documentation (`src/lib.rs`): one
Unicode scalar value, one cell wide, with a glyph, and bold, dim or reversed
at most. Anything else refuses the whole frame before a pixel is written;
nothing is normalized or substituted. Errors carry positions, never text.

Drawn is not presented: a `ControllerGate` owns the document and its
`DocumentController`. `CellRenderer::draw` lays out a copy and returns a
`FrameToken`; `ControllerGate::presented(token)` commits that copy only when
it is the pending frame of the current epoch, which every accepted key,
document change and loss (`invalidate`) advances. A late, superseded or
foreign acknowledgement is refused and closes keys until a current frame is
presented. Each key is classified by its outcome on a copy: navigation
(`Continue`, item `Select`, `Need`) is accepted while a committed frame is on
screen; any action (Activate, Toggle, a choice, and outcomes added later)
only while no key has been accepted since that frame, so focus moved to
another row, zone or page is never acted on unseen; Cancel and Interrupt
pass in any state and change nothing. Counters never wrap: on exhaustion the
gate closes for good. Tokens are valid within one process only (not across
restart or fork). A draw that starts writing discards the pending frame,
even if it then fails. `is_on_screen` means a committed frame is on screen,
not that an action is allowed (`can_act`).

A host that keeps the selection itself, as Installer's Session does, gives
it to the gate with `ControllerGate::new_focused(document, focus)` and
`replace_document_focused(document, focus)`: the frame drawn and the choice
`Activate` selects are then the host's, as with the TUI's `focused_choice`.
On the same screen, `replace_document_focused_by(document, focus, cause)`
also says why the focus changed: `FocusCause::Person` when the person's key
moved it this turn, else `FocusCause::Revision`, which
`replace_document_focused` assumes. The cells ignore the cause; the
graphical renderer shows a focus that moved by itself before acting on it.
An ID that is not an enabled choice of the document is refused
(`GateError::UnknownChoice`), never moved to another choice, and draws are
refused (`DrawError::FocusRefused`) until a document is accepted. A host
that forwards keys to its own state must still drop any key the gate
refuses, and admit Enter only while `can_act()`.

Host duties, which the token cannot prove: own the framebuffers; draw only
into a buffer distinct from those displayed or in flight for scanout, and
keep it unchanged from the draw until its acknowledgement (discarding a
pending frame neither removes the committed image nor protects a buffer
being scanned out); bind each
`FrameToken` to the platform's own submission (flip cookie, CRTC,
generation) and acknowledge only an authenticated event for that very
submission; when content or context is uncertain, call `invalidate` rather
than acknowledge; call `invalidate` on any surface, seat, VT, resize or
focus change; keep documents public. The token proves a logical draw, not
that pixels stayed intact until scanout.

A frame proves its cells, not that the document is entirely visible: the
layout is paged (`PageInfo::max_offset`), a title may be cut in the border,
and a slot refusal does not prove other text holds no secret. Target size
is bounded (`MAX_TARGET_SIDE`, `MAX_TARGET_PIXELS`) before any allocation.
Nothing here claims an actual KMS presentation or safe private memory.

Use `Presentation::new` or another profile that does not transliterate:
`Presentation::console` replaces characters outside Latin-1 by `?` for the
512-glyph console font, which this renderer does not need.

`PublicPixels` is the target interface (`size`, `fill_rect`). An adapter for
`manyui_kms_core::surface::Surface` lives outside this workspace in
`adapters/manyui-cells-kms`.

Licence: MIT. The embedded font is under the SIL Open Font License 1.1; see
`fonts/terminus-font-4.49.1/PROVENANCE.md`, and ship `OFL.TXT` (also
`TERMINUS_NOTICE`) with any binary that uses this crate.
