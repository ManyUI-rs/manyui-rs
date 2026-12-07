# Roadmap

- Shared read-only choice with CLI and TUI renderers and explicit selection events: implemented for the prototype.
- Add a TUI terminal input loop, text wrapping and scrolling. Extend CLI parsing to typed actions and arguments after specifying their behavior and exit status.
- Minimal ordered widget tree and CLI/TUI projections: implemented for the prototype. Explore semantic action descriptions and a headless target, guided by the specification's ManyUI.jl design note.
- Explore typed operation results, errors and progress, cancellation capabilities, localization and accessibility with an actual adopter.
- Explore independent Slint and web adapters only after their contracts and licences are reviewed.

The first slice performs no destructive action or installation. Interfaces never replace backend validation and authorization.
