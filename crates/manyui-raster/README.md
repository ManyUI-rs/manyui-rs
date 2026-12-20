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

A screen marked `with_ok()` or `with_back()` (MUI-052) gets OK and Back
buttons, and every step can be done with the pointer alone: each frame
keeps its pointer targets, `Clicks` turns presses and releases into keys,
and the renderer draws the cursor with its damage.

The `private` feature (off by default) draws one kind of private screen, a
notice with a recovery key and its QR code, into a `PrivateFrame` that is
never the public canvas and is overwritten when wiped or dropped
(`architecture/private-notice-kms.md`, MUI-050). It is meant only for a
platform that wipes and never exports the buffers the frame is copied to.

The embedded font is Noto Sans 2.015 under the SIL Open Font License 1.1;
see `fonts/noto-sans-2.015/PROVENANCE.md`. Ship `NOTO_SANS_NOTICE` with any
binary using this crate.
