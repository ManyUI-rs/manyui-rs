# manyui-raster

Draws public ManyUI documents as antialiased graphics on a pixel canvas,
for Linux KMS: Noto Sans text shaped and hinted by `swash`, a header, a
centred content column, list rows and buttons with a focus ring, warning
boxes, progress bars, and masked fields drawn as dots, in a light or dark
scheme whose contrast is checked.

It is the graphical renderer of the design `architecture/kms-graphical-renderer.md`
(stage 1). Keys act only on the frame on screen, through `manyui-gate`, as
with `manyui-cells`. A frame this stage cannot draw whole (trees, tables,
tiles, text without glyphs, right-to-left text, a display too small) is
refused before any pixel changes, and the host draws that screen with
`manyui-cells`.

The embedded font is Noto Sans 2.015 under the SIL Open Font License 1.1;
see `fonts/noto-sans-2.015/PROVENANCE.md`. Ship `NOTO_SANS_NOTICE` with any
binary using this crate.
