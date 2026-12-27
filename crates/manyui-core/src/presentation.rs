// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Presentations (MUI-071 §5): a host's hint that a widget be drawn
//! another way, such as a table as a grid of items, set with
//! [`crate::Document::with_presentation`]. The widget's model does not
//! change: the same rows, order, window and `need`, sort, focus, intents,
//! item commands and states (GV-20). A renderer that does not draw a
//! presentation draws the widget as it always has, and never refuses the
//! document for it (GV-40); text renderers draw a grid-presented table as
//! its table, every column kept (GV-26).

/// How a widget is presented (GV-20).
///
/// More presentations may come, such as cascading columns (GV-29): match
/// with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    /// A `Table` drawn as a grid of items (GV-21): each item's icon or
    /// thumbnail, its first column's text below it, and the `detail`
    /// column's text, where given, as a second line.
    Grid { detail: Option<usize> },
}

/// Why a presentation was refused ([`crate::DocumentError::InvalidPresentation`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationProblem {
    /// A grid on anything but a table of the body (GV-20): JSON code
    /// `presentation.widget`.
    Widget,
    /// The `detail` names no column of the table (GV-20):
    /// `presentation.column`.
    Column,
    /// The widget's presentation was already given:
    /// `presentation.repeated`.
    Repeated,
}

#[cfg(test)]
mod tests;
