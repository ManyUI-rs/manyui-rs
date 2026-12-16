//! [`manyui_cells::PublicPixels`] for a manyui-kms public [`Surface`].
//!
//! The surface is public only, like everything manyui-cells draws: it is
//! not zeroized and may be copied. Presenting it (DRM framebuffer, flip,
//! VT and seat handling) is manyui-kms's business, not this adapter's.

#![forbid(unsafe_code)]

use manyui_cells::{PublicPixels, Rgb, TargetError};
use manyui_kms_core::surface::{Color, Surface};

/// Borrow a surface as a manyui-cells target.
pub struct KmsSurface<'a>(pub &'a mut Surface);

impl PublicPixels for KmsSurface<'_> {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    fn fill_rect(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        Rgb(red, green, blue): Rgb,
    ) -> Result<(), TargetError> {
        self.0
            .fill_rect(x, y, width, height, Color::rgb(red, green, blue))
            .map_err(|_| TargetError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_cells::{CellFont, CellRenderer, Palette, PublicImage, TerminusSize};
    use manyui_core::{Choice, Document, Labels, Widget};
    use manyui_tui::{DocumentController, Presentation};

    #[test]
    fn draws_the_same_pixels_as_a_public_image() {
        let (width, height) = (1024, 768);
        let doc = Document::new(
            "welcome".into(),
            "Bienvenue".into(),
            Widget::Group {
                id: "root".into(),
                label: "Écran public".into(),
                children: vec![Widget::Choice(Choice {
                    id: "go".into(),
                    label: "Continuer".into(),
                    enabled: true,
                })],
            },
        )
        .unwrap();
        let presentation = Presentation::new(Labels::english());
        let draw = |target: &mut dyn FnMut(&mut CellRenderer, &DocumentController)| {
            let font = CellFont::terminus(TerminusSize::for_display(width, height));
            let mut renderer = CellRenderer::new(font, Palette::vga(), width, height).unwrap();
            let controller = DocumentController::new(&doc);
            target(&mut renderer, &controller);
        };

        let mut surface = Surface::new(width, height, 1 << 20, Color::rgb(9, 9, 9)).unwrap();
        draw(&mut |renderer, controller| {
            // Pixels only: this test never presents the frame.
            drop(
                renderer
                    .draw_document(
                        controller,
                        &doc,
                        &presentation,
                        &mut KmsSurface(&mut surface),
                    )
                    .unwrap(),
            );
        });
        let mut image = PublicImage::new(width, height, 1 << 20).unwrap();
        draw(&mut |renderer, controller| {
            drop(
                renderer
                    .draw_document(controller, &doc, &presentation, &mut image)
                    .unwrap(),
            );
        });
        assert_eq!(surface.pixels(), image.pixels());
    }

    #[test]
    fn out_of_bounds_rectangles_are_refused() {
        let mut surface = Surface::new(4, 4, 16, Color::rgb(0, 0, 0)).unwrap();
        let mut target = KmsSurface(&mut surface);
        assert_eq!(target.fill_rect(3, 0, 2, 1, Rgb(1, 1, 1)), Err(TargetError));
        assert_eq!(target.fill_rect(0, 0, 4, 4, Rgb(1, 2, 3)), Ok(()));
        assert!(surface.pixels().iter().all(|p| *p == 0x010203));
    }
}
