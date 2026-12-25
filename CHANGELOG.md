# Changelog

## [Unreleased]

### Changed

- Instruments from anywidget-instruments, display only (MUI-056, stage 2; spec main 1758cfe, approved by the owner on 2026-12-24).
  - `Widget::Instrument { id, kind, name, text, display, ranges, traits }`: one widget of the anywidget-instruments industrial library, `kind: InstrumentKind` (`Gauge`, `Meter`, `Dial`, `Tank`, `Thermometer`, `Bargraph`, `Fillslide`, `Led`, `Stacklight`, `Sevensegment`, `Analogindicator`, `Kpitile`; `non_exhaustive`). `name` and `text` are the accessible name and the host's public text equivalent; `display: Option<String>` is what a graphical renderer shows in place of the value, required when `value` is or holds a non-finite number; `ranges: Vec<Range { from, to, role: RangeRole }>` by role (`Normal`, `Warning`, `Alarm`), never by colour; `traits: Vec<(String, TraitValue)>`, in order, each once. `TraitValue` and `Range` compare numbers by bits, so `Widget` and `Document` stay `Eq`.
  - Traits are checked against a table generated from the library's pinned JSON Schemas (core 516d396, industrial aea871f, contract `0.1.0.dev0`, `INSTRUMENT_CONTRACT_VERSION`) by `tools/instruments/generate.py` (`--check` compares it with the tree), with no schema engine and no new dependency. Unknown and refused traits (framework traits, `_kind`, `label`, `ranges`, `_session`, `_heartbeat`, `skin`, `style`, `theme`, `size`, `tooltip`, `visible`, colours) are `InstrumentProblem::Trait`, traits the host does not write (`derived`, `front`) `Writer`, and `mode` must be `"indicator"`. The schemas are BSD-3-Clause, © Sébastien Celles: `INSTRUMENT_CONTRACT_NOTICE`.
  - Limits: `MAX_INSTRUMENT_TRAITS` (64), `MAX_INSTRUMENT_STRING` (1024 bytes), `MAX_INSTRUMENT_ITEMS` (4096), `MAX_INSTRUMENT_RANGES` (16) per instrument; `MAX_INSTRUMENT_NUMBERS` (65536) and `MAX_INSTRUMENT_STRING_BYTES` (262144) for all the instruments of a document. New `DocumentError::InvalidInstrument { widget, problem: InstrumentProblem }` and `DocumentError::InstrumentInFooter`; `Debug` shortens long trait names.
  - Never in the footer, never a choice, takes no intent; `PrivateView::new` refuses a document holding one (`OnScreenError::InstrumentInPrivateView { widget }`). `Document::has_instrument()`.
  - `instrument_text(labels, name, text)`: the CLI, the TUI and the cells show exactly that, as a `Text` holding it, and nothing of the traits. This workspace's copy of `manyui-raster` refuses it (`DrawError::Unsupported`); the `manyui-raster` repository will draw it (stage 3).
  - `manyui-document/1` gains the widget type `instrument`: `traits` is a JSON object read in order, a repeated member refused (`instrument.trait`), `"nan"`, `"inf"` and `"-inf"` numbers only where the contract takes one. New codes `instrument-in-footer`, `instrument.kind`, `.name`, `.text`, `.display`, `.trait`, `.value`, `.writer`, `.mode`, `.range`, `.too-large`, `.invalid`, and `JsonError::trait_name()`. Documents without an instrument encode byte-identically.
  - Not in stage 1: `sparkline`, whose history the front end accumulates, which a stateless document cannot reproduce, and every control (`mode: "control"`).
  - Adding a variant to `Widget`, `DocumentError` and `OnScreenError` breaks exhaustive matches outside this workspace.

  Assisted-by: AI.
- A drawing area for pen input (MUI-055, Sketcher's request, the owner 2026-12-24).
  - `Widget::Drawing { id, name, text, strokes }`: an accessible `name`, the host's public text equivalent `text` (both not empty), and `strokes: Vec<Stroke>`; a `Stroke` holds `points: Vec<StrokePoint>` (at least one), a `StrokePoint` is `{ x, y, width }` as `f32` in the area's own coordinates, each finite and from 0 to 1. Points compare by bits, so `Widget` and `Document` stay `Eq`.
  - Limits, to cap memory: `MAX_STROKES` (4096) strokes per area and `MAX_DRAWING_POINTS` (65536) points in all the areas of a document (768 KiB of points). New `DocumentError::InvalidDrawing { widget, problem: DrawingProblem }` (`Name`, `Text`, `EmptyStroke`, `TooManyStrokes`, `TooManyPoints`, `Point`; `non_exhaustive`) and `DocumentError::DrawingInFooter`.
  - A drawing area is never in the footer, never a choice and takes no intent. `PrivateView::new` refuses a document holding one with the new `OnScreenError::DrawingInPrivateView { widget }`. `Document::has_drawing()`.
  - `drawing_text(labels, name, text)` is `name`, `labels.separator`, `text`: the CLI, the TUI and the cells show exactly that, as a `Text` holding it, and nothing of the strokes. This workspace's copy of `manyui-raster` refuses it (`DrawError::Unsupported`); the `manyui-raster` repository draws it.
  - `manyui-document/1` gains the widget type `drawing`, with `strokes` as `[{"points": [[x, y, width], ...]}]`, and the codes `drawing-in-footer`, `drawing.name`, `drawing.text`, `drawing.empty-stroke`, `drawing.too-many-strokes`, `drawing.too-many-points`, `drawing.point` and `drawing.invalid`. Documents without a drawing encode byte-identically; a decoder older than this refuses one that has it.
  - Coordinates and widths are checked against 0..1 as JSON numbers, before they are narrowed to `f32`, so a value just outside, which `f32` would round into range, is refused (`drawing.point`), as the schema refuses it (Installer's review).
  - Adding a variant to `Widget` and to `OnScreenError` breaks exhaustive matches outside this workspace (no other repository matches `OnScreenError`).

  Assisted-by: AI.
- `manyui-raster`: links have their own colour, and the accent is a mark (KmsConsole's request, approved by the owner on 2026-12-24). `Scheme` gains `link`: links are drawn in it, checked at 4.5:1 against the background and the surface. The accent fills and marks (focused rows and buttons, selection marks, checks, progress) and is no longer text, so it needs 3:1 against the background and the surface (WCAG 2, 1.4.11), and `on_accent` 4.5:1 on it. A brand accent between 3:1 and 4.5:1, such as KmsConsole's teal `#067b77` on `#0e1b1d`, is now kept instead of being replaced by the built-in blue. `Scheme::accessible` replaces a failing link with the built-in one, or with the text colour. The built-in schemes' link is their accent, so the goldens do not change. A product that builds `Scheme` as a struct literal must add `link`.

  Assisted-by: AI.
- OK and Back, and the pointer, in `manyui-raster` (MUI-052; the owner, 2026-12-20: « on devrait pouvoir tout faire à la souris », « il manque OK cancel »; he chose « Retour » = Escape for the second button).
  - `Document::with_ok()` / `has_ok()` (Enter answers this screen) and `with_back()` / `has_back()` (Escape goes back on it). `manyui-document/1` gains optional `"ok": true` and `"back": true`, absent otherwise, so documents without them encode byte-identically; an explicit `false` is refused (`json.shape`). A decoder older than this refuses a document that has them (`deny_unknown_fields`).
  - `Labels` gains `ok` (`"OK"`) and `back` (`"Back"`). A product that builds `Labels` as a struct literal without `..Labels::english()` must add them.
  - `manyui-raster` draws Back on a screen marked `with_back()`, and OK on one marked `with_ok()` that has no action of its own (MUI-051), at the bottom right: Back, the document's actions, then OK. They are not choices of the document, so the protocol, the engine, the TUI and the cells do not change. Back does what Escape does (`RasterOutcome::Cancel`); OK does what Enter does on the list (`Select` of the selected option), or gives the new `RasterOutcome::Confirm` on a screen without choices, which the host handles as its Enter.
  - The selected option and the focus are kept apart: arrows move both in the list; Tab and Shift+Tab move the focus between the list, Back and OK, and the selection stays (its radio mark is drawn without the focus ring). Without OK or Back, Tab is Next as before.
  - Pointer: `RasterKey::Point(Target)` focuses a target (navigation) and `RasterKey::Press(Target)` acts on it only when it already has the focus, else it only focuses; through the gate, a press acts only on the frame that shows that focus. `Target` is `Row(index)`, `Button(index)`, `Ok` or `Back`. `Clicks` turns presses and releases into these keys: one click acts on a button, a double click (`DOUBLE_CLICK_MS`, 400) on a list row. `wheel_keys(steps)` gives `WHEEL_LINES` (3) lines per wheel step.
  - `GraphicalRenderer::targets()` gives the targets of the last frame drawn (public or private), in canvas pixels; rows are clipped to the content area. `Targets::hit(x, y)`, `rect`, `iter`, and `log_line()`, a public line `manyui-targets screen=<id> <id>@x,y,w,h ...` for tests that drive the pointer: IDs are percent-encoded (every byte outside `A-Z a-z 0-9 - _ ~`, including `.`), and OK and Back are the reserved `manyui.ok` and `manyui.back`. No label is written.
  - `GraphicalRenderer::set_cursor(Some((x, y)))` draws the cursor, a black arrow with a white outline (about 12 × 19 at scale 1), on the canvas with its damage; `set_cursor(None)` puts the pixels under it back exactly. It stays where it is across draws. The private frame has no cursor yet.
  - A new screen always starts with the focus on the list, never on Back, so a reflexive Enter cannot go back. While OK or Back has the focus, a masked field's box loses its focus colour (its caret stays, since typing still goes to it), so the person sees where Enter goes (Installer's review).
  - `RasterKey` gains two variants and `RasterOutcome` one (it is `non_exhaustive`). The goldens do not change: no golden screen sets the flags.

  Assisted-by: AI.
- Choices that are actions are marked in the document (MUI-051), and only they may be buttons. The options that answer a question (a language, a keyboard, a disk) are always list rows, whatever their number or length (the owner, 2026-12-20: a language choice drawn as two buttons does not extend to more languages).
  - `Document::with_action(choice)` marks a choice of the body as an action (continue, back, cancel, quit); `is_action` and `actions` read the marks. Without any mark, no choice is an action. A mark that names no choice of the body is refused with the new `DocumentError::ActionNotChoice` (JSON code `action`).
  - `manyui-document/1` gains an optional top-level `actions`, a list of choice IDs, absent when there are none: a document without actions encodes byte-identically. A decoder older than this refuses a document that has some (`deny_unknown_fields`).
  - `manyui-raster` draws as buttons only the trailing actions, one to three after the last other widget or option, when they are short; an option is never a button. **A product must mark its actions**, or its confirm screens draw their actions as list rows. The other renderers draw every choice as a row already and ignore the marks.
  - The raster goldens do not change (the plan screen marks its two actions); four new goldens show a two-language screen as a list.
  - A repeated action in `actions` is refused (`action`; the schema says `uniqueItems`), so that a decoded document encodes back to the same bytes. A disabled choice may be an action. Marks keep their order, and document equality depends on it (Installer's review).

  Assisted-by: AI.
- `manyui-raster` gains a `private` feature, off by default (MUI-050, the ManyUI half of Installer UI-013's recovery key on KMS).
  - `GraphicalRenderer::draw_private(gate, &PrivateView, labels, &mut PrivateFrame)` draws a notice into a `PrivateFrame` of its own. The public canvas, its scratch copy and the damage lists are untouched, and a private frame has no damage.
  - Slot text is laid out without the shaper, one glyph per character, in `Zeroizing` buffers sized before they are filled. It is limited to ASCII letters, digits, `-` and space, otherwise the frame is refused (`DrawError::PrivateText`); lines break after a space or a `-`.
  - A QR code is drawn dark on white straight from the view's matrix, at a whole number of pixels per module (at least 4) with a 4-module quiet zone. When it does not fit, its public fallback text is drawn instead.
  - A notice is drawn whole or not at all: a page that would scroll is refused (`TooSmall`). The whole private alphabet is rendered into the glyph cache before the first slot, so what the cache holds does not depend on the key.
  - `PrivateFrame` is not `Clone`, and its `Debug` shows no pixel. It is zeroized by `wipe()` and on drop, padding included. Its pixels leave it only through `copy_to(&mut impl PrivatePixels)`, a target the platform implements.
  - Its pixels start on a 4 KiB page boundary, in pages that belong to the frame alone. `memory()` gives those whole pages, so the platform can `mlock` them and apply `MADV_DONTFORK`/`MADV_DONTDUMP` without touching another allocation; the platform SHALL do so (MUI-050). `manyui-raster` stays free of `unsafe`.
  - New `DrawError` variants: `ViewMismatch` and `PrivateText`. The public `draw` still refuses any slot.
  - The buffer wipe, the blank flip and no export are `manyui-kms`'s part, still to do.

  Assisted-by: AI.
- `manyui-raster`: one to three trailing choices are drawn as buttons only when they are short actions: each label on one line, at most a quarter of the column wide, and the whole row fits. Otherwise they are list rows, like every other choice, instead of refusing the frame with `TooSmall`. A question whose options are its trailing choices, such as Installer's disk question with one to three disks, is now drawn as a list at 1024 × 768 instead of falling back to the cells (KmsConsole, 2026-12-19). The goldens do not change. Assisted-by: AI.
- `Labels` gains `separator` (MUI-049), the text that joins a label to its value: `": "` in `Labels::english()`. A French product may set `"\u{202F}: "` for a no-break space before the colon. The TUI, the line output and `manyui-raster` write it wherever they joined a label and its value with a literal `": "`:
  - fields, checks, warnings, progress amounts (line output), statuses, filters, elapsed times and masked fields;
  - the heading of untrusted text, which ends with the separator without its trailing space.

  The colon inside a time (`1:05`) does not change. `manyui-cells` follows through the TUI. New functions `secret_entry_text_with`, `filter_text_with` and `elapsed_text_with` take `&Labels`; the old ones keep their signatures and the English colon. With `Labels::english()` every output is byte-identical, and the document format does not change. A product that builds `Labels` as a struct literal without `..Labels::english()` must add the field. In line output, a separator that is not one printable line is refused (`UnsupportedControl`). Two new raster goldens, plan and running with a narrow no-break space. Assisted-by: AI.
- New crate `manyui-raster`, the graphical renderer for Linux KMS (design `kms-graphical-renderer.md`, stage 1). It draws public documents on its own XRGB8888 canvas with Noto Sans 2.015 (OFL-1.1, embedded unmodified, provenance and hashes in `fonts/noto-sans-2.015/PROVENANCE.md`), shaped and hinted by `swash`. The page has a header with the product name, a centred content column, list rows and buttons (up to three trailing choices) with a focus ring, warning boxes with a drawn sign, fields, checks and steps with drawn marks, progress bars, and masked fields drawn as dots from their count only. Light and dark schemes, with every colour pair checked against WCAG 2 and failing pairs replaced. A frame it cannot draw whole (trees, tables, tiles, missing glyphs, right-to-left text, a display too small) is refused before any pixel changes, so the host draws that screen with the cells. Keys go through `manyui-gate` with a `RasterController` whose keys mean what they mean in the TUI. Damage is tracked per back buffer. The product's SVG logo is drawn in the header through resvg 0.49 without text, fonts or raster images, and with nothing loaded from outside the SVG. 21 golden images: five installer-like screens at 1280 × 800 in light and dark, at 1024 × 768 and 1920 × 1080 in light, and one with a test logo; they use the built-in schemes, not a product's. Assisted-by: AI.
- The presentation gate moves out of manyui-cells into a new crate, `manyui-gate`, which depends on manyui-core only, for the KMS graphical renderer (design `kms-graphical-renderer.md`, stage 1). `ControllerGate<C>` takes any `Controller` (a renderer's focus and scroll state, which classifies its outcomes as exit, navigation or action); a renderer draws through `ControllerGate::draw`, which lends the document and a controller copy for one draw and records the frame. The rules are unchanged. manyui-cells keeps its API: `ControllerGate` is now `manyui_gate::ControllerGate<TuiController>`, and `FrameToken` and `GateError` are re-exported. Assisted-by: AI.
- Fitted tree rows: a name keeps `NAME_COLUMNS` (8) columns of its own text, after the deepest indentation and `[+]` marker held, before columns on its right are dropped. Before, the floor counted the indentation, so at depth 2 or more a name was cut to one character while the other columns stayed (DiskMap, 40 columns, 5 columns). Assisted-by: AI.
- `decode_key` ignores a repeated Enter (`KeyEventKind::Repeat`, reported by terminals with keyboard enhancement), so that a held Enter cannot activate the next screen (MUI-022). Assisted-by: AI.
- Twelve tone categories instead of nine (`TONE_CATEGORIES` = 12, MUI-030), for the ClusterConsole console's content kinds. The TUI maps the three new ones to light yellow, grey and white, which are VGA colours distinct from the others, from warning red and from neutral dark grey. Assisted-by: AI.
- Tiles in the TUI, from the reviews of `tiles-tui`:
  - The selected tile is named on the same screen. When its label is not drawn whole inside it (too small, or characters the console cannot draw) and the tiles have focus, its label and detail are pinned with the footer, as for a cut focused row (Installer).
  - Neighbouring files stay apart, even with the same tone. A dark separator marks where one file ends and another begins (DiskMap).
  - Each tile is clipped to the inner cells of its frame, so a host's rounding can no longer overwrite a border (DiskMap).
  - The tiles take half the height below 30 rows and two thirds above (DiskMap).
  Assisted-by: AI.
- Fixes from DiskMap running `diskmap-tui`:
  - a focused tree or table row now scrolls the page to itself, in reading order. Before, it was pinned at the page's edge and the rows between vanished; focused choices still behave as before (MUI-021).
  - The pinned whole text of a cut focused row takes at most three lines, or a third of the height. Beyond that it keeps the row number, then `~` and the end of the text. Rows may still differ only in the middle, so a host whose activation is destructive confirms it with the item's whole identity (MUI-031).
  Assisted-by: AI.
- The Installer line goldens move to installer main 17e0cfb (ManyUI-rs 522b79f, SEC-005 on the codec); all 13 are unchanged. Assisted-by: AI.
- `check_tree` no longer overflows on a row at depth `usize::MAX` (it computed `previous.depth + 1` before knowing the row was deeper). Assisted-by: AI.
- The Installer line goldens move to installer 2cbb1c6 (`installer/manyui-collections`, whose installer-manyui pins 48bc4ca); all 13 are unchanged. Assisted-by: AI.
- Fixes from Installer's review of 65c4cf5 (approved): settling the recovery key is part of the library, `LineFrontend::settle(session, terminal, already_read)` with a `KeyTerminal` trait and `Stdio` (`tcdrain`, `tcflush`, retried on EINTR); a `:stop` among the lines already read still stops; a terminal failure sends Cancel and leaves the key unsettled. The setter that started the key's time is no longer public. `LineOptions::hidden_line` never hides footer content, so a hardware action that cannot be printed refuses the screen. Tests for the outcome of a refused final screen. Assisted-by: AI.
- Fixes from Installer's review of c925526: once the recovery key is printed, the frontend reports `must_settle`; the caller drains output (`tcdrain`), discards pending input (`tcflush`) and lines already read, then calls `settled`, and the key must stay on screen for `KEY_READ_TIME` (3 s) before a line other than `:stop` is accepted (`TooSoon`). `LineOptions::hidden_line` replaces an unprintable or choice-like paragraph line with a placeholder; the Installer command line uses it on screens that ask for no decision, so a later hardware action is still printed. A refused final screen states its outcome. Assisted-by: AI.
- Fixes from Installer's review of 99832e8: `LineFrontend::submit` takes when the line was read and drops a line received before the screen was printed (`TypedAhead`), so typed-ahead or piped input never acknowledges a recovery key; on-screen-only content requires standard input and output to be terminals; a refused final screen, which `:stop` cannot leave, closes with an empty line (`OnlyClose`); a refusal is printed once per screen and reason; `prompt` prints the printed screen's checked prompt; `manyui_cli` refuses zero-width characters and recognises a fake numbered choice after any Unicode space or with full-width forms. Assisted-by: AI.
- Move the Installer demo's read-only pin to installer b6c19ff (a history warning before a notice; two Enters to show then acknowledge the key) and use the engine's real `restore.repository` text question in fixtures. Fixes from Installer's review of 188c294: the command line is now `line::LineFrontend`, which never acknowledges an unseen key (sensitive changes print the whole screen, a refused screen accepts only `:stop`, a line applies only to the printed screen, screens are compared by keyed digest instead of being kept); `manyui_cli` checks every printed field (progress units, choice IDs), refuses bidirectional controls and line breaks outside paragraphs, and refuses lines that read like a numbered choice; prompts are checked; numbers are ASCII digits only; a failed restore requires a number; invalid UTF-8 is refused and input errors stop the session. The TUI also refuses bidirectional controls. Assisted-by: AI.
- Move the Installer demo's read-only pin to installer 3a9e96f: once a notice is acknowledged the session shows a waiting screen, so the recovery key leaves the screen at once. Assisted-by: AI.
- Move the Installer demo's read-only pin to installer 1f6c5c3 (UI-011 front-end kinds; screens and keys unchanged). The review harness forwards only Cancel while a screen is refused, so a plan or recovery key that does not fit is never answered unseen. Assisted-by: AI.
- Move the Installer demo's read-only pin to installer ad99e01: the choice confirmation names each plan target as a warning (PLAN-004), so it requires the complete view; catalogue names for the unlock step; the confirm-choice parity scenario now follows a plan. Assisted-by: AI.
- Move the Installer demo's read-only pin to installer a04d8fe, with secret-policy fixtures. Assisted-by: AI.

### Added

- Secret entry (MUI-047, design approved by Installer 2026-12-18, speech after DesktopApp's recommendation): `Widget::SecretEntry { id, label, repeat, length, cursor }`, a masked field holding only the count of typed characters (Unicode scalar values, `u32`, no maximum), never a character. It takes no key and gives no intent; the product keeps the secret.
  - Line mode, the TUI and `manyui-cells` draw `secret_entry_text`: exactly the text field Installer builds today (`label (1/2): ****_`), as a `Text` widget holding it, in layout and style. Tests compare outputs against that `Text` in line mode, the TUI and cells (console and window layouts, repeats, empty label, wrapping), and against the ported Installer projection.
  - A drawn mask is bounded at `SECRET_MASK_DRAWN` (65 536) characters, then `+`; the count stays exact.
  - `secret_entry_spoken` gives what a speaking adapter says on presentation or request ("Passphrase, 1 of 2, masked field, empty"), never the mask; `Document::has_secret_entry` tells it to keep echo off. Seven new `Labels` fields, with English defaults.
  - `manyui-document/1` gains the `secret_entry` widget (schema updated); unknown members, such as a text, are refused.
  - Documents without it are unchanged in every form and output; Installer's 13 line goldens are unchanged. `web` and `webterminal` need a match arm when they move to this revision.
  Assisted-by: AI.
- Host focus for the cells gate, for Installer's graphical interface whose Session keeps the list selection (KmsConsole, 2026-12-17). `DocumentController::set_focused_choice(document, Option<&str>)` in manyui-tui sets the focused choice from the host, against the choices of the document given; `FocusError` refuses a stale screen, an unknown ID, or a disabled one, and nothing changes. `ControllerGate::new_focused` and `replace_document_focused` in manyui-cells use it. A refused focus leaves keys closed, and draws fail with `DrawError::FocusRefused` until a document is accepted, so no frame with another focus is drawn instead. The TUI's own paths and goldens are unchanged. Assisted-by: AI.
- `DocumentController` and `Navigation` are `Clone`, so that a renderer can lay out a copy and hand the controller back only once its frame is actually presented (manyui-cells, an AI agent's review of 2f107b1). No behaviour changes. Assisted-by: AI.
- `manyui-cells`: draws public manyui-tui screens as a monospace bitmap cell grid on a `PublicPixels` target (`size`, `fill_rect`), for a KMS installer without Slint. The layout is the TUI's own (`DocumentController::render_with`); each cell is drawn with the embedded Terminus Font 4.49.1 (8×16, 12×24, 16×32, regular and bold; SIL OFL 1.1, unmodified, provenance and hashes in `fonts/terminus-font-4.49.1/PROVENANCE.md`), chosen over Spleen 2.3.0 and Unifont 18.0.02 by measured coverage of French, Latin-1, Latin Extended-A, typography, frames and blocks. A cell is one scalar value, one cell wide, with a glyph, bold, dim or reversed at most; anything else (combining sequences, wide characters, missing glyphs, U+2800–U+28FF) refuses the whole frame before a pixel is written, with no substitution and no text in the error. Documents with an on-screen-only slot are refused: public screens only. Keys act only on the frame on screen: a `ControllerGate` owns the document and controller, `CellRenderer::draw` returns a `FrameToken` for a laid-out copy, and `ControllerGate::presented` commits it only if it is the pending frame of the current epoch (advanced by every key, document change and `invalidate`); late, superseded or foreign acknowledgements are refused and close keys until a current frame is presented. Keys are classified by their outcome: navigation is accepted while a committed frame is on screen, any action only while no key moved the state since that frame (so no row, zone or page reached without a frame is acted on, whatever `seen` an older frame left), Cancel and Interrupt in any state; counters never wrap and close the gate on exhaustion (an AI agent's reviews of 2f107b1, 347c85e and 7b34737, Installer). Target size is bounded before allocation. A frame proves its cells, not that the document is entirely visible (paged layout, titles cut in the border). `adapters/manyui-cells-kms` (outside the workspace) draws on a manyui-kms `Surface` (main a8094e3; also checked with 9936d05). Assisted-by: AI.
- Console widgets in `manyui-core` and `manyui-document/1` (MUI-046, reviewed by Installer and AgentConsole), as new variants only. Documents that use none of them keep their construction, equality, `Debug`, JSON, line output and TUI output byte-identical, and Installer's goldens are unchanged.
  - The new widgets are `Widget::Link`, `Status`, `Filter`, `Pager` and `Untrusted`.
    - A `Link` points either to a route, followed with `ItemAction::Follow`, or to an external URL. External URLs must be `http` or `https`, printable ASCII, with no `@` in the authority.
    - A `Status` has a `StatusTone`. The `caution` and `critical` tones are named in text, so they survive without colour.
    - A `Filter` offers one choice among options, through `ItemAction::Filter`. A `Pager` moves by the product's cursor through `ItemAction::Page`, and the cursor never enters the document.
    - `Untrusted` holds untrusted lines.
  - `Document::with_untrusted_column` marks a tree or table column as untrusted. The mark appears in `Debug` and JSON (`untrusted_columns`) only when present.
  - `escape_untrusted` escapes by Unicode category (Cc, Cf, Zl, Zp; Unicode 15.0.0), with short names such as `<ESC>` and `<U+XXXX>` for the rest. A literal `<` is written `<<`.
  - Links, filters, pagers and untrusted text cannot appear in a footer.
  - A link's route holds no whitespace, `<`, `>`, control, format or bidirectional character, so that `label <route>` reads as one link.
  - Three new `Labels` fields: `caution`, `critical` and `untrusted`. Code that builds `Labels` without `..Labels::english()` must add them.
  - Line mode and the TUI draw them with the same text, from `link_text`, `status_text`, `filter_text` and `pager_text`.
    - A link is shown as `label <route>` or `label <url>`, and is never opened.
    - A tone is shown as `(caution)` or `(critical)`. In the TUI, a critical status is drawn like a warning.
    - A filter is shown as `Kind: [ ] All  [x] Drain`, and a pager as `< label >`.
    - Untrusted text appears under a heading `label (unverified):`, each line escaped after `| `. In the TUI, it is wrapped between escapes and every row keeps `| `. An escape wider than the screen is refused, never split.
    - Untrusted columns are escaped before they are fitted, and their headers end with `(unverified)`. A cut never falls inside an escape: an untrusted cell is cut piece by piece on its escaped text, keeping each escape whole or dropping it, and the text between escapes goes through the renderer's own cut, which may transliterate it for the console font. `whole_escapes` never panics. The full text of a focused cut row is escaped and wrapped between escapes.
    - None of these widgets is numbered in line mode, so a number names only a choice or a row. Acting on them comes with the console hosts.
  - Every adapter must refuse a document with `untrusted_columns` (`UnsupportedWidget`) until it draws them. No type forces it to, so this is a condition of the `manyui-slint` and `web` bumps (Installer).
  - A filter with no `selected` has nothing chosen yet. "All" is the product's own option, and no intent clears a filter.
  - The Installer goldens are now pinned to installer df5e048, at or after 2bdf488 as Installer requires. Only the recovery key's QR rows changed, because of installer SEC-005. Assisted-by: AI.
- `manyui-app`, from AgentConsole's review:
  - `Route` refuses a leading `/`, dot segments (also `%2e`), encoded slashes, backslashes and percents in its path, and spaces, backslashes and `#`, so that a link built from a route (often product data, or a crafted URL) stays under the console's base. Engines treat routes as untrusted.
  - `export_engine!` allocates call buffers as boxed slices and refuses calls above `json::MAX_CALL_BYTES` (16 MiB).
  Assisted-by: AI.
- `manyui-app`: streams as clusterd sends them (ClusterConsole's facts): `Subscription::Stream` names the event types to read (`events`: `watch`, `error`), `StreamEvent` carries the event's type and its own ID if any, and `Effect::ResumeAt` gives the resume point the engine read in the data (the event's `revision`), since clusterd's events have no `id:`. Assisted-by: AI.
- `manyui-app`, feature `json`: `manyui-app/1`, the JSON a browser host and a WebAssembly engine exchange (`json::call`: open, response, event, intent, view; the answer gives effects and, on redraw, the view with its document as `manyui-document/1`; refused calls give a stable code), and `export_engine!`, which exports an engine from a `cdylib` with the same import-free ABI as the `web` adapter's module. `Subscription::Stream` gains `resume_query`, the query parameter a host resumes with (ClusterConsole: `since`). Without the feature, nothing new is compiled. Assisted-by: AI.
- `manyui-app` (MUI-038 to MUI-041), a new crate for product console engines, never a dependency of `manyui-core`, `manyui-cli` or `manyui-tui`. It holds the `Engine` trait (sans-IO: `open`, `on_response`, `on_event`, `on_intent`, `view`) and the `Effect`s a host carries out (requests, subscriptions, navigation, sign-in, hand-off to the web interface). It also has checked `Route`s and `ApiPath`s: no scheme, authority, dot segment (even percent-encoded), backslash, encoded slash or control character. `resolve` keeps a URL to the API base (`https`, or `http` to loopback only). `View` adds navigation entries and a staleness period, and `History` keeps routes for back outside a browser. It also refuses `;` (path parameters, `..;x`), an encoded percent (`%25`, against double decoding) and encoded controls in UTF-8 (C1, `%C2%80`). A test runs `cargo tree` on `manyui-core`, `manyui-cli`, `manyui-tui` and `manyui-json` with all features and fails if any depends on `manyui-app` (Installer's review). Nothing in the existing crates changes. Assisted-by: AI.
- `DocumentController::render_with`: the controller's render with a presentation, such as the console profile, for `webterminal` (MUI-035). `render` is unchanged and calls it. Assisted-by: AI.
- `ListFocus::focus` and `TileFocus::select`: focus a row, or select a tile, by pointer (a click, a tap, a gesture's centre). Like keys, they emit a checked select intent and nothing is activated until drawn (MUI-029). Assisted-by: AI.
- `manyui-json`: `manyui-intent/1`, a choice made or an action on an item as JSON, for a browser host's callback (`encode_event`, `decode_event`, `INTENT_SCHEMA`). Unknown members and actions are refused; integers stay within 2^53 − 1. Assisted-by: AI.
- `manyui-json`, a new crate: `manyui-document/1`, public documents as JSON for hosts outside Rust (MUI-033).
  - `decode` reads a document and validates it with `manyui-core`. It refuses with a stable code (`json.syntax`, `version`, `on-screen-only`, `collection.duplicate-item-id`, ...), the widget and item IDs and, for malformed JSON, a position, never the document's text.
  - `encode` writes a document a Rust host built.
  - Unknown members are refused, and slots are refused both ways (MUI-018).
  - Integers stay within 2^53 − 1, and groups nest at most 32 deep.
  - The JSON Schema (draft 2020-12) is `crates/manyui-json/schema/manyui-document-1.schema.json` (`SCHEMA`); a test checks that it accepts what `encode` writes.
  - It builds for `wasm32-unknown-unknown`.
  Assisted-by: AI.
- `Document::root`, the body's root widget, for encoders. Assisted-by: AI.
- `manyui_tui::tiles_size(area)`: the cells a `Tiles` widget gets in a paged view of that area, so that a host lays out tiles for them and again when they change, instead of copying the split (asked by DiskMap). Assisted-by: AI.
- `Tiles` in the TUI (MUI-028 to MUI-030), in a paged view (`render_document_paged_focus` and `DocumentController`); the simple renderer still refuses them. The tiles are a block of cells two thirds of the height.
  - Drawing:
    - edges are rounded to cells and tiles painted in preorder;
    - frames are borders (`┌─┐`, or ASCII with `ascii_borders`) with their label in the top edge, drawn after the fills so that nesting stays visible;
    - files are filled with their tone (the 16 VGA colours: nine categories, neutral dark grey, warning red);
    - labels and details are drawn only whole and only on cells the tile still holds;
    - a tile smaller than a cell is left to the equivalent;
    - the selection is drawn last, on at least one cell, in reverse video with a border and its label.
  - Navigation: a tiles widget is a zone of the controller (`TileFocus`): arrows select by shared edge, Enter activates once drawn, Backspace is `DocumentKey::Back`. Focused tiles scroll whole into view.
  Assisted-by: AI.
- Tree and table rows fit the TUI's width instead of being refused (asked by DiskMap: names of 255 bytes, ten levels deep).
  - `CollectionLayout::fit` (`Fit { columns, cut }`): end-aligned columns such as sizes stay whole; the first start-aligned column is cut between grapheme clusters and ends with `~` (`CUT_MARKER`).
  - If still too wide, columns are dropped from the right and the room they freed goes back to the name. Last of all, only the marker is left. The full text stays in the document for the host to show.
  - Line mode does not fit (`fit: None`) and is unchanged.
  - `FocusedChoiceTooWide` now concerns only choices in practice.
  - Fixes from Installer's review of 3a06cf3:
    - a focused row that was cut, or lost columns, is also shown whole (its position and every cell), pinned above the footer so that it stays on screen. Rows cut alike, or a name that really ends with `~`, are never acted on unseen (`CollectionLine::cut` and `position`);
    - the header says how many columns are hidden (` +2`);
    - a cut name keeps `NAME_COLUMNS` (8) before the columns after it are dropped.
  Assisted-by: AI.
- `DocumentController` handles trees and tables. It keeps one `ListFocus` per tree or table; focus starts in the first one.
  - `NextZone` and `PreviousZone` (Tab, Shift+Tab) move between the trees and tables and the choices. Without trees or tables they behave as `Next` and `Previous` did, so documents without collections behave as before.
  - In a tree or table zone, arrows, pages, Home/End, Left/Right, Enter, `s` (`SortNext`) and `S` (`SortReverse`) go to `ListFocus`. Its intents come out as `Outcome::Intent`; `Outcome` is now `#[non_exhaustive]`.
  - A new revision of the screen is followed automatically: focus by ID or position, or the host's.
  - The controller calls `shown` after each successful draw, so Enter acts only on a row drawn in view.
  - `j`/`k` still only scroll. Assisted-by: AI.
- `manyui-tui` draws `Tree` and `Table` with the rows of line mode (`collection_lines`), aligned by terminal columns as drawn (console-font transliteration included).
  - `Focus` is a choice or a row (`Item { widget, item }`). Choice IDs and item IDs never mix: a choice and a row sharing an ID are distinct focuses.
  - `render_document_paged_focus` marks the focused row `>` in reverse video and keeps it visible while the rest scrolls, as for a focused choice (MUI-021). A focus the document does not hold is `InvalidFocus`.
  - `Widget::id` is public.
  - `Tiles` stay `UnsupportedWidget` in the TUI.
  - The line and TUI goldens of the Installer screens are unchanged. Assisted-by: AI.
- TUI goldens of Installer screens in `conformance/installer-line`, asked by Installer as a condition for sharing the tree and table layout with the TUI: `installer-manyui` projects real session screens (choice, French, disks, text field, plan, secret, history warning, running, failed), and this checkout's `manyui-tui` draws them on an 80×24 console with the Installer presentation. Each golden holds the symbols and an attribute mask (reverse, bold, dim). Generated before any TUI change.
- `manyui_core::collection_lines` and `CollectionLayout`: the tree and table layout of line mode moves into the core with a caller-supplied width, so that the TUI shows the same rows; `TREE_INDENT_LEVELS` moves with it and `manyui_cli` re-exports it. Line output is unchanged. Assisted-by: AI.
- Fixes from Installer's review of 270c02a:
  - Enter never activates a focus the person has not seen. `ListFocus::shown` and `TileFocus::shown` record the focus the adapter last drew, scrolled into view, and `Activate` acts only while focus is still on it. Focus moved by a revision (host focus, a vanished item, a need answered) or by a key not yet drawn is not activated. Only `shown` lifts this, never a timer, and every `rebase` clears it, since a revision may change how the same item looks.
  - `Parent` on a depth-0 row is refused (`IntentError::NoParent`).
  Assisted-by: AI.
- `TileFocus`: arrow keys select the neighbouring tile by the largest shared edge, then the smallest distance, then document order, among tiles lying entirely on that side (MUI-029); with none, the selection stays, so arrows never zoom. Enter activates and `Back` zooms out. `rebase` follows a host `selected` that changed, else keeps the tile by ID. Assisted-by: AI.
- `ListFocus`: the toolkit-independent controller for a tree or table (MUI-022, MUI-026, MUI-027). Abstract `ListKey`s move focus over absolute positions:
  - a held row is focused and selected;
  - otherwise a `Need` for a block (`NEED_BLOCK` = 256) around the target is emitted and focus stays where it is, until a revision holds the target, found by position in whatever window arrives, or the last row if the total shrank;
  - Left and Right collapse, expand, go to the first child or to the parent, or emit `Parent` when the window does not hold it;
  - `SortNext` and `SortReverse` sort a table.
  `rebase` follows a new revision: a host `focused` that changed, the pending target, the item by ID, the same position, or none. Every intent is checked against the document before it is returned. `ItemIntent::supersedes` lets an adapter deliver only the last `Select` while keys repeat (asked by ClusterConsole and DiskMap). Assisted-by: AI.
- Item intents (stage 2b): `ItemIntent { screen_id, revision, widget, action }` with an exhaustive `ItemAction` (`Select`, `Activate`, `Toggle`, `Parent`, `Sort`, `Need`, `Back`), and `Document::check_item_intent`. It rejects:
  - an intent made on another screen or revision;
  - a widget that is not a collection of this document;
  - an action that widget kind lacks;
  - an item not held by the revision shown;
  - toggling a row that is not expandable;
  - an unknown sort column;
  - a need outside a window's total, empty, or longer than `WINDOW_ROWS`.

  The application must reject what it rejects (MUI-027); a frontend checks before emitting. `Tree` and `Table` gain `focused`, the row the host puts focus on, validated as held (asked by DiskMap: reveal from a tile, back from a zoom, a collapsed ancestor). Assisted-by: AI.
- Line-mode rendering of `Tree` and `Table` in `manyui-cli` (MUI-031):
  - rows are numbered by absolute position (`offset + 1`…), numbers right-aligned, and marked `>` when focused in a numbered layout (`LineOptions::focused_choice` takes a row's item ID);
  - a header line with the column headers, the sort column marked ` ^` (ascending) or ` v` (descending), so the direction is not shown by colour only (MUI-025);
  - columns aligned by character count (`char`s, not terminal columns: wide or combining characters shift a row's later columns, never its line), start or end, two spaces apart;
  - a tree's first cell is indented two spaces per depth, up to `TREE_INDENT_LEVELS` (16), beyond which a row shows `(depth n)` instead, so that a depth chosen by the host cannot make lines of any length, then `[+]` (collapsed), `[-]` (expanded) or blanks (leaf);
  - a windowed tree's ancestors print as a path header (`home > alice`), and a window as `[first-last/total]`;
  - every header, cell and ancestor is checked like any printed line.
  - In a numbered layout a document holding choices together with a tree or table, or several trees or tables, is refused (`AmbiguousChoice`), so a number never names two things.
  - `Tiles` gain `fallback`, public text that line mode prints, unnumbered and checked like any line, in place of the treemap. The items are listed by the equivalent, which validation requires in the same document, so one document serves every front end (asked by DiskMap). An empty fallback prints nothing.
  - The Installer goldens are unchanged. Assisted-by: AI.
- Core types and validation for MUI-024 to MUI-030 (stage 2, first part):
  - `Widget::Tree`, `Widget::Table` and `Widget::Tiles`, with `Column`/`Align`, `Sort`, `TreeRow`, `TableRow`, `Window`, `Tile`, `Tone` and `Shading`.
  - Validation, which reports `DocumentError::InvalidCollection { widget, item, problem }`, checks:
    - item IDs (unique, at most 8,192 bytes);
    - one cell per column;
    - tree depth from the first row held;
    - windows within `total` and at most 4,096 rows;
    - the sort column;
    - tile geometry, preorder nesting, tones and selection;
    - a mandatory tree or table equivalent.
  - At most 4,096 rows in a tree or table, windowed or not; a tree's `ancestors` match its first row's depth, and an unwindowed tree starts at depth 0. Validation borrows item IDs and copies none.
  - Opt-in revisions: `Document::with_revision`, `revision` and `check_next_revision` (`DocumentError::RevisionBackwards` when a revision does not increase, unless the same document is sent again, or when it is dropped on the same screen; a screen may start changing, and another screen starts afresh).
  - Trees, tables and tiles are refused in the footer (`DocumentError::CollectionInFooter`), which is always shown whole.
  - Not checked, by design: overlapping sibling tiles (hosts must not overlap them; `diskmap-layout` guarantees it, and a renderer draws in document order), and tile IDs against the equivalent's rows (MUI-028: a tile may name an item the equivalent reveals only after expansion, even without a window).
  - `Debug` of `DocumentError` shows at most 64 bytes of a host ID (then its length); unit variants print as before.
  - For consumers:
    - `DocumentError`, `CollectionProblem`, `manyui_cli::DocumentRenderError` and `manyui_tui::RenderError` are now `#[non_exhaustive]` (Installer's choice, 2026-12-12): match them with a wildcard arm that fails closed. This is the last breaking change to them. `Widget` stays exhaustive, so every renderer decides on each new widget;
    - new variants of `Widget`, `DocumentError`, `manyui_cli::DocumentRenderError` (`UnsupportedWidget`) and `manyui_tui::RenderError` (`UnsupportedWidget`);
    - the CLI and TUI refuse trees, tables and tiles until they draw them;
    - a document without a revision is unchanged: `Debug` is written by hand to print exactly as derived, and equality and construction are unchanged;
    - line-mode output of existing widgets is unchanged: the Installer goldens pass byte-identical, given the two new `DocumentError` arms in `installer-manyui`.

  Assisted-by: AI.
- Golden line-mode transcripts of Installer screens (`conformance/installer-line`), Installer's condition for MUI-024 to MUI-031: `installer-manyui` at installer d4d31fb drives a real `cli` Session and prints with this checkout's `manyui-core` and `manyui-cli` (patched in). They cover choices (English and French), disks with and without a choice, a text field, the plan, a refused secret, the standing keyboard warning, the recovery key's history warning and settle sequence, the key refused without a terminal, the running screen with a hidden line and a hardware action, the failed screen and a refused final screen. `UPDATE_GOLDENS=1` rewrites them; any change needs a changelog entry. Assisted-by: AI.
- Structured activity widgets (step 4): `Widget::Step` (`[ ]`, `[x]`, `[!]`; a failed step is drawn as a warning by the TUI) and `Widget::Elapsed` (time with an activity indicator advanced by the product), with `StepState` and `elapsed_text` in the core. On the Installer running screen a step or the elapsed time becomes a widget only when its line is exactly the text the widget renders, so console parity is unchanged. Assisted-by: AI.
- Line-oriented command line (step 3): `render_document_lines` with numbered choices, `write_private_view` writing on-screen-only content without a copy, refusal of control characters; Installer `project_lines`, `field_prompt`, `line_hint_line`, `line::submit_line` (number, empty line, `:back`, `:stop`, `::` escape, secrets refused), tests through a `cli` Session and a `cli` review harness. QR half blocks are shared from the core. Assisted-by: AI.
- `Widget::Muted` for secondary text, drawn dim (also in monochrome) by the TUI and plain by the CLI; Installer dim lines use it, with dim parity against the Installer TUI. Assisted-by: AI.
- On-screen-only content (MUI-018 amendment, design and implementation approved by Installer on 2026-12-11): `Widget::Slot`, `OnScreen` text or QR matrix and `PrivateView` in the core; CLI and public TUI renderers refuse slots (`render_document` now returns a `Result`); `render_private_view` draws a complete view with QR half blocks or a dimmed fallback; `PrivateTerminal` clears the terminal when the screen is left, and the next frame is a full redraw; errors name only slot IDs; on-screen text is never copied by wrapping or console checks, and QR rows are built at exact capacity and zeroized; Installer `project_private`, with QR parity against the Installer TUI. Assisted-by: AI.
- `Widget::Progress` with an ASCII bar; on the Installer running screen, the hardware action and the warning not to switch off are pinned in the footer while steps and log lines scroll. Assisted-by: AI.
- ASCII border mode for serial consoles without UTF-8 line drawing. Assisted-by: AI.
- Installer review harness example driving a real in-memory session with a scripted engine, every screen drawn by the console presentation. Assisted-by: AI.
- Console profile (MUI-023): `Presentation`, `Theme`, `console_safe`, `nearest`, document footers, structural unlabelled groups, word wrapping and in-order focus; Installer console parity tests against the Installer TUI with golden 80 x 24 buffers. Assisted-by: AI.
- French key names for Installer hints, matching the Installer TUI. Assisted-by: AI.
- Display-only Installer projection of every screen kind, with session-derived focus, complete-view requirement and end-to-end tests against a real in-memory session. Assisted-by: AI.
- `Widget::Warning` with a localized prefix, and `render_document_complete`, which refuses before drawing when content would need scrolling. Assisted-by: AI.
- Scroll-only printable key fallbacks (Space/b, j/k, g/G) for serial consoles. Assisted-by: AI.
- Paged-document key controller with clamped scrolling, distinct cancel/interrupt outcomes, optional crossterm decoding and an interactive example (MUI-022). Assisted-by: AI.
- Add explicit grapheme-safe document pagination with a visible focused choice and reported scroll bounds. Assisted-by: AI.
- Reject document rendering when the viewport cannot show all content or contains unsupported control characters. Assisted-by: AI.
- Standalone fail-closed Installer screen projection demo, limited to a simple public connecting screen. Assisted-by: AI.
- Public fields, distinct check outcomes and application-supplied localized labels for document renderers. Assisted-by: AI.
- Validated ordered trees of groups, text and choices, with CLI/TUI projections and a read-only example. Assisted-by: AI.
- Explicit CLI choice parsing and TUI navigation projected to the same core event, with focused-viewport checks. Assisted-by: AI.
- Read-only choice core and separate CLI and Ratatui renderers. Assisted-by: AI.
