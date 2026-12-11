# Roadmap

- Shared read-only choice with CLI and TUI renderers and explicit selection events: implemented for the prototype.
- Explicit document pagination, grapheme-safe wrapping with a pinned choice, and a key controller with optional crossterm decoding are prototyped. Qualify serial-console and VT behavior (including terminals without Page Up/Down) with the Installer TUI owners. Extend CLI parsing to typed actions and arguments after specifying their behavior and exit status.
- Minimal ordered widget tree and CLI/TUI projections: implemented for the prototype. Explore semantic action descriptions and a headless target, guided by the specification's ManyUI.jl design note.
- Public fields, unknown/absent values and distinct check states can be localized in the document renderers. Explore typed operation results, errors and progress, cancellation and accessibility with an actual adopter.
- A standalone experimental, display-only projection of every `installer-frontend::Screen` kind keeps the Installer session as the only input path, refuses on-screen-only content in public projections (a private projection for recovery keys and QR codes awaits Installer security review on the `on-screen-only` branch) and requires a complete view for plans and warnings; it is not a frontend and cannot be used on a medium. Before adoption, retain Installer's session, protocol, input, confirmation and secret handling, and coordinate boundaries with the future ConsoleHub core.
- An alternative proposal would converge the ConsoleHub work under a multi-repository ManyUI-rs umbrella. This remains an open decision; see the specification's `architecture/consolehub-convergence.md` before migration or repository changes.
- Explore independent Slint and web adapters only after their contracts and licences are reviewed.

The first slice performs no destructive action or installation. Interfaces never replace backend validation and authorization.
