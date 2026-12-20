//! The off-screen public canvas, its painter and its damage.
//!
//! The canvas holds only what documents put on screen, never a secret: a
//! [`manyui_core::Widget::SecretEntry`] reaches it as a count of dots.

use zeno::{Command, Fill, Mask, PathBuilder, Stroke};

use crate::style::Rgb;

/// Largest accepted canvas width or height, in pixels.
pub const MAX_TARGET_SIDE: u32 = 16_384;
/// Largest accepted canvas area, in pixels: 8K UHD (7680 × 4320).
pub const MAX_TARGET_PIXELS: u64 = 7_680 * 4_320;

/// A rectangle of the canvas, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    /// The smallest rectangle holding both.
    pub fn union(self, other: PixelRect) -> PixelRect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        PixelRect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }
}

/// Where painting may write: `x0..x1`, `y0..y1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Clip {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

/// XRGB8888 pixels, row-major, no padding: `width × height` pixels at
/// `origin` in `store`.
#[derive(Clone)]
pub(crate) struct Canvas {
    width: u32,
    height: u32,
    store: Vec<u32>,
    origin: usize,
}

/// Pixels per 4 KiB page.
#[cfg(feature = "private")]
const PAGE_PIXELS: usize = 1024;

fn blend(background: u32, colour: Rgb, alpha: u8) -> u32 {
    let a = u32::from(alpha);
    let mix = |bg: u32, fg: u8| (u32::from(fg) * a + bg * (255 - a) + 127) / 255;
    let r = mix((background >> 16) & 0xFF, colour.0);
    let g = mix((background >> 8) & 0xFF, colour.1);
    let b = mix(background & 0xFF, colour.2);
    (r << 16) | (g << 8) | b
}

impl Canvas {
    pub fn new(width: u32, height: u32, fill: Rgb) -> Self {
        Self {
            width,
            height,
            store: vec![fill.value(); (width as usize) * (height as usize)],
            origin: 0,
        }
    }

    /// A canvas whose pixels start on a 4 KiB page boundary and that owns
    /// every page it covers ([`Self::pages`]), so that the platform can
    /// lock them and keep them out of forks and core dumps without
    /// touching another allocation. The store is allocated once. `None`
    /// if no page boundary can be found in it.
    #[cfg(feature = "private")]
    pub fn new_paged(width: u32, height: u32, fill: Rgb) -> Option<Self> {
        let length = (width as usize) * (height as usize);
        let pages = length.div_ceil(PAGE_PIXELS) * PAGE_PIXELS;
        // One page more than needed, so that an aligned window fits.
        let mut store = vec![0; pages + PAGE_PIXELS];
        // `align_offset` may give up (`usize::MAX`): refuse, never panic.
        let origin = store.as_ptr().align_offset(PAGE_PIXELS * 4);
        if origin >= PAGE_PIXELS {
            return None;
        }
        store[origin..origin + length].fill(fill.value());
        Some(Self {
            width,
            height,
            store,
            origin,
        })
    }

    /// The whole pages under the pixels: from `origin`, a multiple of 4 KiB
    /// long, within the store.
    #[cfg(feature = "private")]
    pub fn pages(&self) -> &[u32] {
        let length = self.len().div_ceil(PAGE_PIXELS) * PAGE_PIXELS;
        &self.store[self.origin..(self.origin + length).min(self.store.len())]
    }

    /// Overwrite the whole store, pixels and padding, with zero.
    #[cfg(feature = "private")]
    pub fn zeroize_store(&mut self) {
        use zeroize::Zeroize;
        self.store.as_mut_slice().zeroize();
    }

    fn len(&self) -> usize {
        (self.width as usize) * (self.height as usize)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u32] {
        &self.store[self.origin..self.origin + self.len()]
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        let (origin, length) = (self.origin, self.len());
        &mut self.store[origin..origin + length]
    }

    /// A copy of `rect`'s pixels, row by row; `rect` must be inside.
    pub fn read_rect(&self, rect: PixelRect) -> Vec<u32> {
        let stride = self.width as usize;
        let mut out = Vec::with_capacity((rect.width * rect.height) as usize);
        for row in rect.y..rect.y + rect.height {
            let start = row as usize * stride + rect.x as usize;
            out.extend_from_slice(&self.pixels()[start..start + rect.width as usize]);
        }
        out
    }

    /// Put back pixels `read_rect` copied from `rect`.
    pub fn write_rect(&mut self, rect: PixelRect, pixels: &[u32]) {
        let stride = self.width as usize;
        let width = rect.width as usize;
        for (index, row) in (rect.y..rect.y + rect.height).enumerate() {
            let start = row as usize * stride + rect.x as usize;
            self.pixels_mut()[start..start + width]
                .copy_from_slice(&pixels[index * width..(index + 1) * width]);
        }
    }

    pub fn full(&self) -> Clip {
        Clip {
            x0: 0,
            y0: 0,
            x1: self.width as i32,
            y1: self.height as i32,
        }
    }

    fn bounded(&self, clip: Clip) -> Clip {
        Clip {
            x0: clip.x0.max(0),
            y0: clip.y0.max(0),
            x1: clip.x1.min(self.width as i32),
            y1: clip.y1.min(self.height as i32),
        }
    }

    pub fn clear(&mut self, colour: Rgb) {
        self.pixels_mut().fill(colour.value());
    }

    /// An opaque rectangle.
    pub fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, colour: Rgb, clip: Clip) {
        let clip = self.bounded(clip);
        let (x0, y0) = (x.max(clip.x0), y.max(clip.y0));
        let (x1, y1) = (
            x.saturating_add(width).min(clip.x1),
            y.saturating_add(height).min(clip.y1),
        );
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let value = colour.value();
        let stride = self.width as usize;
        let pixels = self.pixels_mut();
        for row in y0..y1 {
            let start = row as usize * stride;
            pixels[start + x0 as usize..start + x1 as usize].fill(value);
        }
    }

    /// Blend `colour` through a coverage mask whose top-left pixel is at
    /// (`left`, `top`).
    pub fn blend_mask(
        &mut self,
        (left, top): (i32, i32),
        (width, height): (u32, u32),
        mask: &[u8],
        colour: Rgb,
        clip: Clip,
    ) {
        let clip = self.bounded(clip);
        let stride = self.width as usize;
        let pixels = self.pixels_mut();
        for my in 0..height as i32 {
            let y = top + my;
            if y < clip.y0 || y >= clip.y1 {
                continue;
            }
            for mx in 0..width as i32 {
                let x = left + mx;
                if x < clip.x0 || x >= clip.x1 {
                    continue;
                }
                let alpha = mask[(my as usize) * (width as usize) + mx as usize];
                if alpha == 0 {
                    continue;
                }
                let index = y as usize * stride + x as usize;
                pixels[index] = if alpha == 255 {
                    colour.value()
                } else {
                    blend(pixels[index], colour, alpha)
                };
            }
        }
    }

    /// Draw premultiplied RGBA pixels over the canvas, their top-left
    /// pixel at (`left`, `top`).
    pub fn composite(
        &mut self,
        (left, top): (i32, i32),
        (width, height): (u32, u32),
        rgba: &[u8],
        clip: Clip,
    ) {
        let clip = self.bounded(clip);
        let stride = self.width as usize;
        let pixels = self.pixels_mut();
        for sy in 0..height as i32 {
            let y = top + sy;
            if y < clip.y0 || y >= clip.y1 {
                continue;
            }
            for sx in 0..width as i32 {
                let x = left + sx;
                if x < clip.x0 || x >= clip.x1 {
                    continue;
                }
                let at = ((sy as usize) * (width as usize) + sx as usize) * 4;
                let Some(&[r, g, b, a]) = rgba
                    .get(at..at + 4)
                    .and_then(|p| <&[u8; 4]>::try_from(p).ok())
                else {
                    return;
                };
                if a == 0 {
                    continue;
                }
                let index = y as usize * stride + x as usize;
                let under = pixels[index];
                let keep = 255 - u32::from(a);
                let over = |source: u8, shift: u32| {
                    (u32::from(source) + (((under >> shift) & 0xFF) * keep + 127) / 255).min(255)
                };
                pixels[index] = (over(r, 16) << 16) | (over(g, 8) << 8) | over(b, 0);
            }
        }
    }

    /// Fill a path (non-zero), antialiased.
    pub fn fill_path(&mut self, path: &[Command], colour: Rgb, clip: Clip) {
        let (mask, placement) = Mask::new(path).style(Fill::NonZero).render();
        self.blend_mask(
            (placement.left, placement.top),
            (placement.width, placement.height),
            &mask,
            colour,
            clip,
        );
    }

    /// Stroke a path `width` pixels wide, antialiased.
    pub fn stroke_path(&mut self, path: &[Command], width: f32, colour: Rgb, clip: Clip) {
        let (mask, placement) = Mask::new(path).style(Stroke::new(width)).render();
        self.blend_mask(
            (placement.left, placement.top),
            (placement.width, placement.height),
            &mask,
            colour,
            clip,
        );
    }

    /// A filled rounded rectangle.
    pub fn round_rect(
        &mut self,
        (x, y, w, h): (i32, i32, i32, i32),
        radius: f32,
        colour: Rgb,
        clip: Clip,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        if radius <= 0.0 {
            self.fill_rect(x, y, w, h, colour, clip);
            return;
        }
        let mut path: Vec<Command> = Vec::new();
        path.add_round_rect([x as f32, y as f32], w as f32, h as f32, radius, radius);
        self.fill_path(&path, colour, clip);
    }

    /// A filled circle.
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, colour: Rgb, clip: Clip) {
        let mut path: Vec<Command> = Vec::new();
        path.add_circle([cx, cy], r);
        self.fill_path(&path, colour, clip);
    }

    /// Copy `source` over this canvas and record what changed, row by row,
    /// as rectangles in `changed`.
    pub fn take_from(&mut self, source: &Canvas, changed: &mut Vec<PixelRect>) {
        debug_assert_eq!((self.width, self.height), (source.width, source.height));
        let stride = self.width as usize;
        let mut open: Option<PixelRect> = None;
        for row in 0..self.height as usize {
            let range = row * stride..(row + 1) * stride;
            let old = &self.pixels()[range.clone()];
            let new = &source.pixels()[range.clone()];
            let first = old.iter().zip(new).position(|(a, b)| a != b);
            match first {
                Some(first) => {
                    let last = old
                        .iter()
                        .zip(new)
                        .rposition(|(a, b)| a != b)
                        .unwrap_or(first);
                    let rect = PixelRect {
                        x: first as u32,
                        y: row as u32,
                        width: (last - first + 1) as u32,
                        height: 1,
                    };
                    open = Some(match open {
                        Some(previous) => previous.union(rect),
                        None => rect,
                    });
                    self.pixels_mut()[range].copy_from_slice(new);
                }
                None => {
                    if let Some(rect) = open.take() {
                        changed.push(rect);
                    }
                }
            }
        }
        if let Some(rect) = open {
            changed.push(rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = Rgb(255, 255, 255);
    const BLACK: Rgb = Rgb(0, 0, 0);

    #[test]
    fn rectangles_are_clipped() {
        let mut canvas = Canvas::new(8, 4, WHITE);
        let clip = Clip {
            x0: 2,
            y0: 1,
            x1: 6,
            y1: 3,
        };
        canvas.fill_rect(-10, -10, 100, 100, BLACK, clip);
        let black = canvas.pixels().iter().filter(|p| **p == 0).count();
        assert_eq!(black, 8);
    }

    #[test]
    fn half_coverage_blends_halfway() {
        let mut canvas = Canvas::new(1, 1, WHITE);
        let full = canvas.full();
        canvas.blend_mask((0, 0), (1, 1), &[128], BLACK, full);
        assert_eq!(canvas.pixels()[0], Rgb(127, 127, 127).value());
    }

    #[test]
    fn damage_is_exactly_the_changed_rows_and_columns() {
        let mut shown = Canvas::new(10, 10, WHITE);
        let mut next = shown.clone();
        let full = next.full();
        next.fill_rect(2, 3, 3, 2, BLACK, full);
        next.fill_rect(6, 8, 1, 1, BLACK, full);
        let mut changed = Vec::new();
        shown.take_from(&next, &mut changed);
        assert_eq!(
            changed,
            vec![
                PixelRect {
                    x: 2,
                    y: 3,
                    width: 3,
                    height: 2
                },
                PixelRect {
                    x: 6,
                    y: 8,
                    width: 1,
                    height: 1
                },
            ]
        );
        assert!(shown.pixels() == next.pixels());
        changed.clear();
        shown.take_from(&next, &mut changed);
        assert!(changed.is_empty());
    }

    #[test]
    fn shapes_are_antialiased_inside_their_bounds() {
        let mut canvas = Canvas::new(20, 20, WHITE);
        let full = canvas.full();
        canvas.circle(10.0, 10.0, 5.0, BLACK, full);
        assert_eq!(canvas.pixels()[10 * 20 + 10], 0);
        assert_eq!(canvas.pixels()[0], WHITE.value());
        assert!(canvas
            .pixels()
            .iter()
            .any(|p| *p != 0 && *p != WHITE.value()));
    }
}
