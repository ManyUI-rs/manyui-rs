# ManyUI-rs

An experimental MIT Rust prototype for presenting the same interaction through several interfaces. The independent [specification](../specification) is a draft; this repository implements only its first read-only choice example.

- `manyui-core`: view, choice events, validation and intent; no I/O or toolkit.
- `manyui-cli`: plain-text renderer and a read-only demonstration.
- `manyui-tui`: Ratatui renderer; no interactive terminal runner yet.

A choice produces an intent, not an executed operation. There is no backend, networking, installer, secret input, authorization, GUI or web adapter. Names, API and format are not stable. This prototype does not integrate with KmsConsole or Installer.

```sh
cargo run -p manyui-cli --example read_only
cargo test --workspace
```

The TUI adapter currently renders into a Ratatui frame; it does not yet read keyboard input. See the [roadmap](ROADMAP.md).
