# ManyUI-rs

An experimental MIT Rust prototype for presenting the same interaction through several interfaces. The independent [specification](../specification) is a draft; this repository implements only its first read-only choice example.

- `manyui-core`: view, choice events, validation and intent; no I/O or toolkit.
- `manyui-cli`: text rendering and explicit choice-ID parsing, with a read-only demonstration.
- `manyui-tui`: Ratatui rendering and focus navigation, without a terminal input loop yet.

A choice produces an intent, not an executed operation. There is no backend, networking, installer, secret input, authorization, GUI or web adapter. Names, API and format are not stable. This prototype does not integrate with KmsConsole or Installer.

```sh
cargo run -p manyui-cli --example read_only
cargo run -p manyui-cli --example read_only -- first
cargo test --workspace
```

The TUI adapter renders into a Ratatui frame and maps abstract navigation keys to the same selection events as the CLI. A caller must still manage terminal input. A focused choice that cannot fit is reported as an error; wrapping and interactive scrolling remain future work. See the [roadmap](ROADMAP.md).
