# Roadmap

- Shared read-only choice with CLI and TUI renderers and explicit selection events: implemented for the prototype.
- Add a TUI terminal input loop, text wrapping and scrolling. Extend CLI parsing to typed actions and arguments after specifying their behavior and exit status.
- Minimal ordered widget tree and CLI/TUI projections: implemented for the prototype. Explore semantic action descriptions and a headless target, guided by the specification's ManyUI.jl design note.
- Public fields, unknown/absent values and distinct check states can be localized in the document renderers. Explore typed operation results, errors and progress, cancellation and accessibility with an actual adopter.
- Before any Installer adoption, design a fail-closed in-memory projection from `installer-frontend::Screen`; retain Installer's session, protocol, input, confirmation and secret handling. Coordinate boundaries with the future ConsoleHub core.
- Explore independent Slint and web adapters only after their contracts and licences are reviewed.

The first slice performs no destructive action or installation. Interfaces never replace backend validation and authorization.
