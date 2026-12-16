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
at most. Anything else refuses the whole screen before a pixel is written;
nothing is normalized or substituted. Errors carry positions, never text.

Use `Presentation::new` or another profile that does not transliterate:
`Presentation::console` replaces characters outside Latin-1 by `?` for the
512-glyph console font, which this renderer does not need.

`PublicPixels` is the target interface (`size`, `fill_rect`). An adapter for
`manyui_kms_core::surface::Surface` lives outside this workspace in
`adapters/manyui-cells-kms`.

Licence: MIT. The embedded font is under the SIL Open Font License 1.1; see
`fonts/terminus-font-4.49.1/PROVENANCE.md`, and ship `OFL.TXT` (also
`TERMINUS_NOTICE`) with any binary that uses this crate.
