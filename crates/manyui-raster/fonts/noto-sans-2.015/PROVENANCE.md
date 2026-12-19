# Noto Sans 2.015: provenance and licence

`NotoSans-Regular.ttf`, `NotoSans-Bold.ttf` and `OFL.txt` here are
byte-for-byte copies from the upstream release archive. They are not
modified, converted or subset: this crate embeds the two hinted static
TrueType files unchanged (`include_bytes!`) and reads them at run time.

- Upstream: Noto Sans by the Noto Project Authors,
  <https://github.com/notofonts/latin-greek-cyrillic>
- Release: `NotoSans-v2.015` (published 2024-11-20), archive
  `NotoSans-v2.015.zip` from
  <https://github.com/notofonts/latin-greek-cyrillic/releases/download/NotoSans-v2.015/NotoSans-v2.015.zip>
- Archive SHA-256:
  `0c34df072a3fa7efbb7cbf34950e1f971a4447cffe365d3a359e2d4089b958f5`
  (downloaded and checked 2026-12-18).
- Files taken from the archive: `NotoSans/hinted/ttf/NotoSans-Regular.ttf`,
  `NotoSans/hinted/ttf/NotoSans-Bold.ttf`, `OFL.txt`.

| File | SHA-256 |
|---|---|
| `NotoSans-Regular.ttf` | `478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823` |
| `NotoSans-Bold.ttf` | `1df075a380fc7cb898acf64c1f7b3b4dd780de3caa860178bf929de35817a913` |
| `OFL.txt` | `cee9892f9f0cc8fe882c9e9537ee6a89621d86ee7ceaf70b02e2b2b1c25c061a` |

`SHA256SUMS` lists the same hashes for `sha256sum -c`.

## Licence

"Copyright 2022 The Noto Project Authors", licensed under the SIL Open Font
License 1.1 (`OFL.txt`). The licence names no Reserved Font Name.

What redistribution requires (OFL 1.1, conditions 1–2):

- every copy, including a binary that embeds these files, is accompanied by
  the copyright notice and the licence. `manyui_raster::NOTO_SANS_NOTICE`
  is `OFL.txt` unmodified; a package that ships a binary using this crate
  must also install `OFL.txt` (for example under `share/licenses/`) or show
  it;
- the font files are not sold by themselves;
- if they are ever subset or modified, record it here.

## Size

621 572 + 631 484 bytes, 1.20 MiB for both weights, embedded whole. The
design estimated 0.5–1 MiB for a Latin subset; subsetting is left for later
and would be recorded here.

## Coverage

Checked on 2026-12-18 against the corpus in `src/font.rs` (`required`):
ASCII, Latin-1, Latin Extended-A, French punctuation and spaces (U+00A0,
U+202F, U+2009), `œ Œ æ Æ ’ « » … – — €`, in both weights. Noto Sans has no
glyph for `← ↑ → ↓ ⏎ ◀ ▶ ● ✓ ✗`: the renderer draws its marks (checks, steps,
dots, the warning sign) as shapes, never as glyphs, and refuses a frame
whose text needs a missing glyph, so the host draws that screen with the
cells.
