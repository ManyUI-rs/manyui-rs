# ManyUI-rs

An experimental MIT Rust toolkit for presenting the same interaction through several interfaces. An application builds a validated document; renderers draw it; what the person does comes back as an intent, and the application decides. The independent [specification](https://github.com/ManyUI-rs/specification) is a draft. Website: <https://manyui-rs.github.io>.

Crates of this workspace:
- `manyui-core`: validated documents (groups, text, warnings, fields, choices, progress, trees and tables with windowing, tiles, links, statuses, filters, pagers, untrusted text, secret and text entries, text areas, drawing areas, instruments), revisions, intents and the checks applications run on them; no I/O or toolkit.
- `manyui-json`: the `manyui-document/1` and `manyui-intent/1` JSON formats.
- `manyui-cli`: line-mode rendering with numbered choices and explicit choice IDs. Public text in both directions: controls shown escaped (`<U+0007>`), each field a bidirectional isolate, lines in visual order (MUI-057); a private view still refuses controls.
- `manyui-tui`: Ratatui rendering, focus zones, a paged-document key controller, text entry and text areas; optional crossterm key decoding.
- `manyui-app`: product console engines (routes, live views, actions), run natively or in WebAssembly.
- `manyui-cells`: documents drawn as bitmap console cells.
- `manyui-gate`: the presentation gate shared by pixel renderers.
- `manyui-raster`: the copy of the pixel renderer kept in this workspace; the maintained renderer is the [manyui-raster](https://github.com/ManyUI-rs/manyui-raster) repository.

Other renderers live in their own repositories: [web](https://github.com/ManyUI-rs/web) and [webterminal](https://github.com/ManyUI-rs/webterminal) for pages, [manyui-raster](https://github.com/ManyUI-rs/manyui-raster) and [manyui-kms](https://github.com/ManyUI-rs/manyui-kms) for Linux KMS, and [gui-desktop](https://github.com/ManyUI-rs/gui-desktop) for desktop windows.

A choice produces an intent, not an executed operation: renderers execute nothing, and the application owns every value. There is no networking, authorization or secret storage here. Names, API and formats are not stable, and nothing is released on crates.io yet.

```sh
cargo run -p manyui-cli --example read_only
cargo run -p manyui-cli --example read_only -- first
cargo run -p manyui-cli --example tree
cargo run -p manyui-cli --example public_views
cargo run -p manyui-tui --features crossterm --example paged_document
cargo run -p manyui-tui --features crossterm --example compose
cargo test --workspace --features manyui-tui/crossterm
cargo deny check
```

`manyui-core` and `manyui-gate` are `no_std` with `alloc`, and so is `manyui-json` without its default `std` feature, so that documents can be built and checked on a microcontroller without an operating system. `tools/no-std/check.sh` checks them for `riscv32imafc-unknown-none-elf` (no 64-bit atomics), or for the target given as its argument, after `rustup target add riscv32imafc-unknown-none-elf`. The renderers and other crates use `std`.

The tree example combines groups, text and choices. Project a document with `Document::choice_screen()` to feed the same choice interaction and navigation in either adapter. Widget IDs must be unique within the document, and screen instance IDs must not be reused while stale events can arrive.

Public fields distinguish a known value, an unknown value and a value not provided; checks distinguish passed, failed, skipped and pending. Applications supply translated labels. The `public_views` example uses synthetic data: it is not an adapter to KmsConsole or Installer. Documents and their `Debug` output contain public text; product adapters must exclude secrets and one-time recovery material before constructing them.

An independent Installer screen projection demo, kept with the installer and not published here, projects every `installer-frontend` b6c19ff screen kind for display only, against a real in-memory session in its tests. The Installer session keeps all input; on-screen-only content such as recovery keys and QR codes is refused by public projections. Approved by Installer on 2026-12-11 (MUI-018 amendment), `Widget::Slot` placeholders keep such content out of the public document; it travels in `OnScreen` values (no `Clone`, `Display` or `Serialize`, redacted `Debug`, zeroed on drop) and is drawn only by `render_private_view` inside a clearing `PrivateTerminal`. It is not an Installer frontend or intended for a medium.

A document may carry a footer (input line, feedback, key hints) that renderers keep visible; a group with an empty label is purely structural. `Presentation::console` follows the Linux console profile (MUI-023): every drawn character transliterated like Installer's `console_safe`, a `> ` marker plus reverse video on the focused choice, choice IDs hidden, bold warnings, and colour tokens mapped to the 16 VGA colours by `Theme::from_tokens`; `ascii_borders` draws the frame with `+`, `-` and `|` for terminals without UTF-8 line drawing. Text wraps at word boundaries without splitting graphemes, and a focused choice stays in reading order when its position is on the page.

The TUI adapter renders into a Ratatui frame and maps abstract navigation keys to the same selection events as the CLI. `render_document` remains strict; `render_document_paged` wraps public text at grapheme boundaries, exposes scroll bounds and pins the focused choice. The title and focused choice must fit on one line. Public text in any script is drawn as line mode prints it: controls escaped, each field isolated, each line reordered to visual order (or left to a terminal that reorders, `Presentation::terminal_bidi`), and on the Linux console each right-to-left run shown as a placeholder such as `[Arabic, 12]`, or refused with `MissingGlyphs::Refuse`; on-screen content and private views still refuse controls and bidirectional formatting characters. `DocumentController` maps abstract keys to focus, clamped scrolling, activation, cancellation and interruption without executing anything; the optional `crossterm` feature decodes terminal keys (Up/Down, Tab/Shift+Tab, Page Up/Down, Home/End, Enter, Escape, Ctrl+C), ignoring releases. For serial consoles without navigation keys, Space/`b`, `j`/`k` and `g`/`G` only scroll; no printable key activates, cancels or moves focus. The `paged_document` example runs this loop on a real terminal with synthetic data. The caller still owns terminal lifecycle and what to do with an intent or cancellation. This is not yet a qualified Installer frontend: serial consoles, terminals without Page Up/Down and screen readers are untested. See the [roadmap](ROADMAP.md).
