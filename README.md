# ManyUI-rs

An experimental MIT Rust prototype for presenting the same interaction through several interfaces. The independent [specification](../specification) is a draft; this repository implements only its first read-only choice example.

- `manyui-core`: validated trees of groups, public text, warnings, fields, check states and choices, plus choice events and intent; no I/O or toolkit.
- `manyui-cli`: tree and text rendering (optionally with numbered choices), explicit choice-ID parsing, a direct writer for on-screen-only content, and read-only demonstrations. Text with control characters is refused.
- `manyui-tui`: Ratatui tree rendering, focus navigation and a paged-document key controller; optional crossterm key decoding.

A choice produces an intent, not an executed operation. There is no backend, networking, installer, secret input, authorization, GUI or web adapter. Names, API and format are not stable. This prototype does not integrate with KmsConsole or Installer.

```sh
cargo run -p manyui-cli --example read_only
cargo run -p manyui-cli --example read_only -- first
cargo run -p manyui-cli --example tree
cargo run -p manyui-cli --example public_views
cargo run -p manyui-tui --features crossterm --example paged_document
cargo test --workspace --features manyui-tui/crossterm
```

The tree example combines groups, text and choices. Project a document with `Document::choice_screen()` to feed the same choice interaction and navigation in either adapter. Widget IDs must be unique within the document, and screen instance IDs must not be reused while stale events can arrive.

Public fields distinguish a known value, an unknown value and a value not provided; checks distinguish passed, failed, skipped and pending. Applications supply translated labels. The `public_views` example uses synthetic data: it is not an adapter to KmsConsole or Installer. Documents and their `Debug` output contain public text; product adapters must exclude secrets and one-time recovery material before constructing them.

An independent Installer screen projection demo, kept with the installer and not published here, projects every `installer-frontend` b6c19ff screen kind for display only, against a real in-memory session in its tests. The Installer session keeps all input; on-screen-only content such as recovery keys and QR codes is refused by public projections. Approved by Installer on 2026-12-11 (MUI-018 amendment), `Widget::Slot` placeholders keep such content out of the public document; it travels in `OnScreen` values (no `Clone`, `Display` or `Serialize`, redacted `Debug`, zeroed on drop) and is drawn only by `render_private_view` inside a clearing `PrivateTerminal`. It is not an Installer frontend or intended for a medium.

A document may carry a footer (input line, feedback, key hints) that renderers keep visible; a group with an empty label is purely structural. `Presentation::console` follows the Linux console profile (MUI-023): every drawn character transliterated like Installer's `console_safe`, a `> ` marker plus reverse video on the focused choice, choice IDs hidden, bold warnings, and colour tokens mapped to the 16 VGA colours by `Theme::from_tokens`; `ascii_borders` draws the frame with `+`, `-` and `|` for terminals without UTF-8 line drawing. Text wraps at word boundaries without splitting graphemes, and a focused choice stays in reading order when its position is on the page.

The TUI adapter renders into a Ratatui frame and maps abstract navigation keys to the same selection events as the CLI. `render_document` remains strict; `render_document_paged` wraps public text at grapheme boundaries, exposes scroll bounds and pins the focused choice. The title and focused choice must fit on one line, and unsupported controls are rejected. `DocumentController` maps abstract keys to focus, clamped scrolling, activation, cancellation and interruption without executing anything; the optional `crossterm` feature decodes terminal keys (Up/Down, Tab/Shift+Tab, Page Up/Down, Home/End, Enter, Escape, Ctrl+C), ignoring releases. For serial consoles without navigation keys, Space/`b`, `j`/`k` and `g`/`G` only scroll; no printable key activates, cancels or moves focus. The `paged_document` example runs this loop on a real terminal with synthetic data. The caller still owns terminal lifecycle and what to do with an intent or cancellation. This is not yet a qualified Installer frontend: serial consoles, terminals without Page Up/Down and screen readers are untested. See the [roadmap](ROADMAP.md).
