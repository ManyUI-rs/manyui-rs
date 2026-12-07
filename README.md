# ManyUI-rs

An experimental MIT Rust prototype for presenting the same interaction through several interfaces. The independent [specification](../specification) is a draft; this repository implements only its first read-only choice example.

- `manyui-core`: validated trees of groups, public text, fields, check states and choices, plus choice events and intent; no I/O or toolkit.
- `manyui-cli`: tree and text rendering, explicit choice-ID parsing, and read-only demonstrations.
- `manyui-tui`: Ratatui tree rendering and focus navigation, without a terminal input loop yet.

A choice produces an intent, not an executed operation. There is no backend, networking, installer, secret input, authorization, GUI or web adapter. Names, API and format are not stable. This prototype does not integrate with KmsConsole or Installer.

```sh
cargo run -p manyui-cli --example read_only
cargo run -p manyui-cli --example read_only -- first
cargo run -p manyui-cli --example tree
cargo run -p manyui-cli --example public_views
cargo test --workspace
```

The tree example combines groups, text and choices. Project a document with `Document::choice_screen()` to feed the same choice interaction and navigation in either adapter. Widget IDs must be unique within the document, and screen instance IDs must not be reused while stale events can arrive.

Public fields distinguish a known value, an unknown value and a value not provided; checks distinguish passed, failed, skipped and pending. Applications supply translated labels. The `public_views` example uses synthetic data: it is not an adapter to KmsConsole or Installer. Documents and their `Debug` output contain public text; product adapters must exclude secrets and one-time recovery material before constructing them.

An independent [Installer screen projection demo](adapters/installer/README.md) tests a very limited in-memory subset against `installer-frontend` 047a8b1. It refuses unsupported or sensitive screens and is not an Installer frontend or intended for a medium.

The TUI adapter renders into a Ratatui frame and maps abstract navigation keys to the same selection events as the CLI. `render_document` remains strict; `render_document_paged` wraps public text at grapheme boundaries, exposes scroll bounds and pins the focused choice. The title and focused choice must fit on one line, and unsupported controls are rejected. A caller must still manage terminal input, scroll commands and terminal lifecycle. This is not yet a qualified Installer frontend. See the [roadmap](ROADMAP.md).
