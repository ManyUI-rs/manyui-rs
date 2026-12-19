//! The product's logo: an SVG rasterised once per renderer, with nothing
//! loaded from outside it.
//!
//! `resvg` is built without text, system fonts or raster images, and the
//! parser is given no resource directory and image resolvers that resolve
//! nothing: an `<image>` pointing at a file, a URL or embedded data draws
//! nothing. The SVG is bounded in size, and in aspect ratio once laid out.

use resvg::{tiny_skia, usvg};

/// Largest accepted SVG, in bytes.
pub const MAX_LOGO_BYTES: usize = 256 * 1024;

/// Widest accepted logo, as a multiple of its height.
const MAX_ASPECT: f32 = 8.0;

/// A rasterised logo: premultiplied RGBA, row-major.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Logo {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Rasterise `svg` at `height` pixels, keeping its aspect ratio. `None`
/// when it is too large, unreadable, empty or too wide: the header then
/// shows the product's name alone.
pub(crate) fn rasterise(svg: &[u8], height: u32) -> Option<Logo> {
    if svg.len() > MAX_LOGO_BYTES || height == 0 {
        return None;
    }
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(svg, &options).ok()?;
    // usvg sizes are always positive and finite.
    let size = tree.size();
    let scale = height as f32 / size.height();
    let width = (size.width() * scale).ceil();
    if width < 1.0 || width > height as f32 * MAX_ASPECT {
        return None;
    }
    let width = width as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(Logo {
        width,
        height,
        rgba: pixmap.take(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <rect x="0" y="0" width="10" height="10" fill="#0a6"/></svg>"##;

    #[test]
    fn a_logo_is_drawn_at_the_height_asked() {
        let logo = rasterise(SQUARE.as_bytes(), 32).unwrap();
        assert_eq!((logo.width, logo.height), (32, 32));
        assert_eq!(logo.rgba.len(), 32 * 32 * 4);
        // Opaque, in the logo's colour.
        assert_eq!(&logo.rgba[..4], &[0x00, 0xAA, 0x66, 0xFF]);
    }

    #[test]
    fn nothing_is_loaded_from_outside() {
        for href in [
            "file:///etc/hostname",
            "/etc/hostname",
            "logo.png",
            "https://example.invalid/logo.png",
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10" xlink:href="{href}"/></svg>"#
            );
            let logo = rasterise(svg.as_bytes(), 16).unwrap();
            assert!(logo.rgba.iter().all(|byte| *byte == 0), "{href}");
        }
    }

    #[test]
    fn bad_logos_are_refused() {
        assert_eq!(rasterise(b"not svg", 32), None);
        assert_eq!(rasterise(SQUARE.as_bytes(), 0), None);
        let wide = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="1"><rect width="100" height="1"/></svg>"#;
        assert_eq!(rasterise(wide.as_bytes(), 32), None);
        let mut huge =
            String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">"#);
        while huge.len() <= MAX_LOGO_BYTES {
            huge.push_str("<!-- padding -->");
        }
        huge.push_str("</svg>");
        assert_eq!(rasterise(huge.as_bytes(), 32), None);
    }
}
