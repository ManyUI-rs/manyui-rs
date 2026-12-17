# Terminus Font 4.49.1: provenance and licence

The `.bdf` files, `OFL.TXT`, `AUTHORS` and `README` here are byte-for-byte
copies from the upstream release archive. They are not modified: this crate
embeds the BDF files unchanged (`include_str!`) and reads them at run time.

- Upstream: Terminus Font by Dimitar Toshkov Zhekov,
  <https://terminus-font.sourceforge.net/>
- Archive: `terminus-font-4.49.1.tar.gz` from
  <https://downloads.sourceforge.net/project/terminus-font/terminus-font-4.49/terminus-font-4.49.1.tar.gz>
- Archive SHA-256:
  `d961c1b781627bf417f9b340693d64fc219e0113ad3a3af1a3424c7aa373ef79`
  (SRI `sha256-2WHBt4Fie/QX+bNAaT1k/CGeAROtOjrxo0JMeqNz73k=`, identical to
  the fixed-output hash nixpkgs uses for this archive; checked 2026-12-16).

| File | SHA-256 |
|---|---|
| `ter-u16n.bdf` | `5197662b22bf9f3e68d4af9f969a7fefa3edae40dd82ae969a147381130fb4ae` |
| `ter-u16b.bdf` | `92861fecd6f94c5ecc764fc43df5a69eb000ae13a75f652c6525db0495274f0a` |
| `ter-u24n.bdf` | `ff640e9e097983355e8f70ed8fb645bd850184a0d590de17f6fc9ceec1bf8eaf` |
| `ter-u24b.bdf` | `759e0dbbd137d0132cee5d83b681cea1c8a656f161e04f83e121525ea4eb1824` |
| `ter-u32n.bdf` | `5ad01972d58adfee75077e2c65ba5947e260043031664cb8ad8f98b5473b23a4` |
| `ter-u32b.bdf` | `f6295e92ebbf95afbb6274f4621608d255c1287ec90d3fefbc50f077bf09dab4` |
| `OFL.TXT` | `c14f8d795784a547ea35e69c51dee2957bb71a1cdb492ec5321e4b61d3d97630` |
| `AUTHORS` | `7a5e955baaf28951cf5d75d8f13b48273b02a9569d25210d6486ba8656f8af27` |
| `README` | `ee3cc8a9e2fc9177329cbe160f4dd0e0fcd9816bd8690ce8809589f11b29c312` |

## Licence

The font is "Copyright (C) 2020 Dimitar Toshkov Zhekov, with Reserved Font
Name "Terminus Font"" and licensed under the SIL Open Font License 1.1
(`OFL.TXT`). Only the font files are used; upstream's configure, Python and
JavaScript sources (GPL-2.0-or-later) are not included.

What redistribution requires (OFL 1.1, conditions 1–2):

- every copy, including a binary that embeds these files, is accompanied by
  the copyright notice and the licence. `manyui_cells::TERMINUS_NOTICE` is
  `OFL.TXT` unmodified; a package that ships a binary using this crate must
  also install `OFL.TXT` (for example under `share/licenses/`) or show it;
- the font files are not sold by themselves;
- a modified version must not use the Reserved Font Name. These files are
  unmodified; if they are ever converted or subset, the result must be
  renamed and its provenance recorded here.

## Why Terminus

Measured on 2026-12-16 against Spleen 2.3.0
(`7b5729aaa8378e9987eccdb98c644180a875dcc22ee7258d8be3791238b87a02`) and
GNU Unifont 18.0.02 (`unifont-18.0.02.bdf.gz`,
`3d73068bacf35522cd5f6d13bdc7491f933e320a7c04662162b61b05700085aa`) over
the corpus in `src/corpus.rs`:

- Terminus covers all of it in every embedded size and both weights, except
  U+202F, which the renderer draws as an inkless space by rule. Every glyph's
  bounding box is the cell (8×16, 12×24, 16×32), so none is clipped;
- Spleen lacks ‚ „ ‑ U+202F U+2009 − ◀ ▶ ✗ U+FFFD and has no bold weight,
  which manyui-tui uses;
- Unifont covers everything but exists only as 8×16 (16×16 wide), with no
  bold weight, so larger displays would need scaling.

Terminus has glyphs in U+2800–U+28FF but its README states it "does not
support Braille in any way": the renderer refuses that range.
