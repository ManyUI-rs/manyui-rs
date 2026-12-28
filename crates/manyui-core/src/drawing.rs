//! A drawing area and its strokes (MUI-055).
//!
//! The host owns the strokes: it builds them from pen events and puts them
//! in each document it sends. A renderer draws them and never stores, saves
//! or sends them. Coordinates are the area's own, from 0 to 1, so that the
//! same document draws at any size.

use alloc::{format, string::String, vec::Vec};

use crate::Labels;

/// The most strokes a drawing area holds.
pub const MAX_STROKES: usize = 4096;

/// The most points all the drawing areas of one document hold together:
/// with three `f32` per point, at most 768 KiB of points per document.
pub const MAX_DRAWING_POINTS: usize = 65_536;

/// One point of a stroke, in the area's own coordinates.
///
/// `x` grows to the right and `y` downwards, from 0 to 1 inclusive; `width`
/// is a factor from 0 to 1 of the widest line the renderer draws, such as
/// the pen's pressure. Validation refuses a value that is not finite or out
/// of range. Two points are equal when their bits are, so that equality
/// stays an equivalence even for values validation would refuse.
#[derive(Clone, Copy, Debug)]
pub struct StrokePoint {
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

impl PartialEq for StrokePoint {
    fn eq(&self, other: &Self) -> bool {
        self.x.to_bits() == other.x.to_bits()
            && self.y.to_bits() == other.y.to_bits()
            && self.width.to_bits() == other.width.to_bits()
    }
}

impl Eq for StrokePoint {}

impl StrokePoint {
    fn in_range(self) -> bool {
        [self.x, self.y, self.width]
            .iter()
            .all(|value| (0.0..=1.0).contains(value))
    }
}

/// A line drawn without lifting the pen: at least one point, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub points: Vec<StrokePoint>,
}

/// What is wrong with a [`crate::Widget::Drawing`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingProblem {
    /// The accessible name is empty.
    Name,
    /// The text equivalent is empty.
    Text,
    /// A stroke has no point.
    EmptyStroke,
    /// More than [`MAX_STROKES`] strokes.
    TooManyStrokes,
    /// The document's drawing areas hold more than [`MAX_DRAWING_POINTS`]
    /// points together.
    TooManyPoints,
    /// A coordinate or width is not finite or not between 0 and 1.
    Point,
}

/// Check one drawing area; `points` counts the points of the document's
/// areas seen so far and grows by this area's.
pub(crate) fn check_drawing(
    name: &str,
    text: &str,
    strokes: &[Stroke],
    points: &mut usize,
) -> Result<(), DrawingProblem> {
    if name.is_empty() {
        return Err(DrawingProblem::Name);
    }
    if text.is_empty() {
        return Err(DrawingProblem::Text);
    }
    if strokes.len() > MAX_STROKES {
        return Err(DrawingProblem::TooManyStrokes);
    }
    for stroke in strokes {
        if stroke.points.is_empty() {
            return Err(DrawingProblem::EmptyStroke);
        }
        *points = points.saturating_add(stroke.points.len());
        if *points > MAX_DRAWING_POINTS {
            return Err(DrawingProblem::TooManyPoints);
        }
        if !stroke.points.iter().all(|point| point.in_range()) {
            return Err(DrawingProblem::Point);
        }
    }
    Ok(())
}

/// What text renderers show for a drawing area (MUI-055): its name and the
/// host's text equivalent, joined by `labels.separator`, never the strokes.
pub fn drawing_text(labels: &Labels<'_>, name: &str, text: &str) -> String {
    format!("{name}{}{text}", labels.separator)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32, width: f32) -> StrokePoint {
        StrokePoint { x, y, width }
    }

    fn check(strokes: &[Stroke]) -> Result<(), DrawingProblem> {
        check_drawing("Pad", "2 strokes", strokes, &mut 0)
    }

    #[test]
    fn points_within_the_area_pass_and_others_are_refused() {
        let ok = Stroke {
            points: vec![point(0.0, 0.0, 0.0), point(1.0, 1.0, 1.0)],
        };
        assert_eq!(check(core::slice::from_ref(&ok)), Ok(()));
        assert_eq!(check(&[]), Ok(()), "an empty area is valid");
        for bad in [
            point(-0.1, 0.5, 0.5),
            point(0.5, 1.01, 0.5),
            point(0.5, 0.5, 2.0),
            point(f32::NAN, 0.5, 0.5),
            point(0.5, f32::INFINITY, 0.5),
            point(0.5, 0.5, f32::NEG_INFINITY),
        ] {
            let stroke = Stroke {
                points: vec![point(0.5, 0.5, 0.5), bad],
            };
            assert_eq!(check(&[ok.clone(), stroke]), Err(DrawingProblem::Point));
        }
        assert_eq!(
            check(&[Stroke { points: vec![] }]),
            Err(DrawingProblem::EmptyStroke)
        );
    }

    #[test]
    fn name_and_text_are_required() {
        assert_eq!(
            check_drawing("", "x", &[], &mut 0),
            Err(DrawingProblem::Name)
        );
        assert_eq!(
            check_drawing("x", "", &[], &mut 0),
            Err(DrawingProblem::Text)
        );
    }

    #[test]
    fn counts_are_bounded() {
        let dot = Stroke {
            points: vec![point(0.5, 0.5, 0.5)],
        };
        assert_eq!(check(&vec![dot.clone(); MAX_STROKES]), Ok(()));
        assert_eq!(
            check(&vec![dot; MAX_STROKES + 1]),
            Err(DrawingProblem::TooManyStrokes)
        );
        let long = Stroke {
            points: vec![point(0.5, 0.5, 0.5); MAX_DRAWING_POINTS],
        };
        assert_eq!(check(core::slice::from_ref(&long)), Ok(()));
        // The limit is per document: points seen in an earlier area count.
        let mut seen = 1;
        assert_eq!(
            check_drawing("Pad", "x", &[long], &mut seen),
            Err(DrawingProblem::TooManyPoints)
        );
    }

    #[test]
    fn equality_is_bitwise() {
        let nan = point(f32::NAN, 0.0, 0.0);
        assert_eq!(nan, nan);
        assert_ne!(point(0.0, 0.0, 0.0), point(-0.0, 0.0, 0.0));
    }

    #[test]
    fn text_shows_the_name_and_the_equivalent() {
        let french = Labels {
            separator: "\u{202F}: ",
            ..Labels::english()
        };
        assert_eq!(
            drawing_text(&Labels::english(), "Pad", "3 strokes"),
            "Pad: 3 strokes"
        );
        assert_eq!(
            drawing_text(&french, "Zone", "3 traits"),
            "Zone\u{202F}: 3 traits"
        );
    }
}
