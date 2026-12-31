// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Layout regions (MUI-070): the semantic role of a part of the screen (a
//! landmark), marked on a group, never a position, a size or a colour
//! (LR-01). Each renderer arranges the regions in the room it has; one
//! that does not know them yet draws their groups in document order, each
//! under its label, which is the stacked arrangement (LR-14). A split hint
//! gives a sidebar's width back to the renderer, and a [`SplitIntent`]
//! reports a width the person chose. Nothing here lays anything out.
use alloc::{borrow::ToOwned, string::String, vec, vec::Vec};

use crate::{Document, IntentError, Widget};

/// The role of a region (MUI-070 §3), marked on a group with
/// [`Document::with_regions`]. The bottom region is the footer, which has
/// no role of its own.
///
/// More roles may come (LR-40): match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RegionRole {
    /// Above the other regions: a path bar, a search entry, view switches.
    Toolbar,
    /// On the start side: places, folders, sections.
    Navigation,
    /// The content, such as a file list: never collapsed (LR-10).
    Main,
    /// On the end side, complementary: a preview, details of the focused
    /// item.
    Aside,
}

impl RegionRole {
    /// Whether a region of this role takes a split hint and a split intent
    /// (LR-07, LR-27): `Navigation` and `Aside`. `Main` takes the rest of
    /// the width, and `Toolbar` the whole of it.
    pub const fn takes_split(self) -> bool {
        matches!(self, Self::Navigation | Self::Aside)
    }
}

/// The width of a `Navigation` or `Aside` region that the host keeps for
/// the person and gives back (MUI-070 LR-07, LR-28), set with
/// [`Document::with_split_hint`]. Each unit is given or not, and at least 1
/// when given; a renderer reads the unit it draws in, uses its own default
/// where that unit is absent, and clamps the width. A hint changes no
/// meaning, and text renderers may ignore it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SplitHint {
    /// The region's width in logical pixels, for graphical renderers.
    pub pixels: Option<u16>,
    /// The region's width in columns, for the TUI.
    pub cells: Option<u16>,
    /// The person collapsed this region (LR-31).
    pub collapsed: bool,
}

/// Why region marks were refused ([`crate::DocumentError::InvalidRegion`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionProblem {
    /// The mark names something other than a group that is a direct child
    /// of the body's root group (LR-04).
    Place,
    /// A child of the root group is not a region, or no region is `Main`
    /// (LR-05): the child concerned, or the root group when `Main` is
    /// missing.
    Main,
    /// A role is given to two regions (LR-05).
    Duplicate,
    /// The region's group has an empty label, which would leave the
    /// landmark without a name (LR-06).
    Label,
    /// The group is marked twice, or the document's regions were already
    /// marked.
    Repeated,
    /// The document must be seen whole (MUI-072): it is never split into
    /// regions (LR-15a).
    FullView,
    /// A secret entry is in a region other than `Main`, which a renderer
    /// may collapse (LR-36).
    Secret,
}

/// Why a split hint was refused ([`crate::DocumentError::InvalidSplit`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitProblem {
    /// The hint names no `Navigation` or `Aside` region (LR-07).
    Region,
    /// A width is given as 0 (LR-07).
    Extent,
    /// The region's hint was already given.
    Repeated,
}

/// The width the person gave a `Navigation` or `Aside` region, by a drag or
/// a keyboard or assistive-technology move of its splitter (MUI-070 LR-27),
/// sent once the move ends, through the gate, on the presented frame. The
/// host keeps it and gives it back as a [`SplitHint`] (LR-28). It changes
/// no decision: it is never held behind edits, never counted in flight,
/// and never refused for an older revision of the same screen. Check it
/// with [`Document::check_split_intent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitIntent {
    pub screen_id: String,
    /// The revision shown when the move ended, `None` for a document
    /// without revisions.
    pub revision: Option<u64>,
    /// The group ID of the region.
    pub region: String,
    /// The region's new width in logical pixels, at least 1; the width to
    /// restore when `collapsed`.
    pub pixels: u16,
    /// The person collapsed the region (LR-31).
    pub collapsed: bool,
}

impl Document {
    /// Check a split intent against this document, the one shown (MUI-070
    /// LR-27): the same screen ([`IntentError::StaleScreen`]), a region of
    /// it ([`IntentError::UnknownWidget`]) that takes a split
    /// ([`IntentError::UnsupportedAction`] for `Main` and `Toolbar`), and a
    /// width of at least 1 ([`IntentError::InvalidWidth`]).
    ///
    /// The revision is not required to be this one: a split changes no
    /// decision, so an intent made on an older revision of the screen, or
    /// before it had revisions, passes. Only a revision this document
    /// cannot follow, newer than its own or on a document without
    /// revisions, is [`IntentError::StaleRevision`].
    pub fn check_split_intent(&self, intent: &SplitIntent) -> Result<(), IntentError> {
        if intent.screen_id != self.screen_id() {
            return Err(IntentError::StaleScreen);
        }
        let later = match (intent.revision, self.revision()) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(made), Some(shown)) => made > shown,
        };
        if later {
            return Err(IntentError::StaleRevision);
        }
        let role = self
            .region(&intent.region)
            .ok_or(IntentError::UnknownWidget)?;
        if !role.takes_split() {
            return Err(IntentError::UnsupportedAction);
        }
        if intent.pixels == 0 {
            return Err(IntentError::InvalidWidth);
        }
        Ok(())
    }

    /// The widget a renderer focuses first on a new screen with regions
    /// (MUI-070 LR-17): in `Main`, its first tree, table or tiles, else its
    /// first enabled text entry, else its first enabled choice, in
    /// document order (KG-01), and not the first of the region that comes
    /// first in the document, such as a path bar in `Toolbar`.
    ///
    /// `None` on a screen without regions, or whose `Main` holds none of
    /// them: the renderer then keeps its own first focus. A host's initial
    /// focus ([`Document::initial_focus`], MUI-075) or focus (`focused`, or
    /// a focused choice it gives) still takes precedence, in the order
    /// focused choice, initial focus, then this (IF-13).
    ///
    /// Choices carry no destructive mark in the core, so this may be
    /// `Main`'s first enabled choice even when it erases or deletes, and one
    /// Enter would then act on it. A host whose `Main` holds a destructive
    /// or irreversible choice shall give its own focus, on a safe choice,
    /// such as a [`Widget::Choice`] that goes back; the Back button drawn
    /// for [`Document::with_back`] has no widget ID and cannot be focused
    /// by ID.
    pub fn first_focus(&self) -> Option<&str> {
        let (main, _) = self
            .regions()
            .iter()
            .find(|(_, role)| *role == RegionRole::Main)?;
        let Widget::Group { children, .. } = self.root() else {
            return None;
        };
        let group = children.iter().find(|child| child.id() == main)?;
        let mut zones: [Option<&str>; 3] = [None; 3];
        let mut pending = vec![group];
        while let Some(widget) = pending.pop() {
            let rank = match widget {
                Widget::Tree { .. } | Widget::Table { .. } | Widget::Tiles { .. } => 0,
                Widget::TextEntry { enabled: true, .. }
                | Widget::TextArea { enabled: true, .. } => 1,
                Widget::Choice(choice) if choice.enabled => 2,
                Widget::Group { children, .. } => {
                    pending.extend(children.iter().rev());
                    continue;
                }
                _ => continue,
            };
            if zones[rank].is_none() {
                zones[rank] = Some(widget.id());
            }
        }
        zones.into_iter().flatten().next()
    }
}

/// The region marks' checks that need the body only (MUI-070 LR-04 to
/// LR-06, LR-36), over `root`, for `regions` in the order given. The
/// document-wide ones, repeated marks and the full-view mark, are the
/// builder's.
pub(crate) fn check_regions(
    root: &Widget,
    regions: &[(&str, RegionRole)],
) -> Result<(), (String, RegionProblem)> {
    let children: &[Widget] = match root {
        Widget::Group { children, .. } => children,
        _ => &[],
    };
    for (index, (group, role)) in regions.iter().enumerate() {
        let problem = |problem| Err(((*group).to_owned(), problem));
        let Some(Widget::Group {
            label,
            children: inside,
            ..
        }) = children.iter().find(|child| child.id() == *group)
        else {
            return problem(RegionProblem::Place);
        };
        let earlier = &regions[..index];
        if earlier.iter().any(|(other, _)| other == group) {
            return problem(RegionProblem::Repeated);
        }
        if earlier.iter().any(|(_, other)| other == role) {
            return problem(RegionProblem::Duplicate);
        }
        if label.is_empty() {
            return problem(RegionProblem::Label);
        }
        if *role != RegionRole::Main && holds_secret_entry(inside) {
            return problem(RegionProblem::Secret);
        }
    }
    // Nothing floats between the regions, and one of them is `Main`.
    if let Some(child) = children
        .iter()
        .find(|child| !regions.iter().any(|(group, _)| *group == child.id()))
    {
        return Err((child.id().to_owned(), RegionProblem::Main));
    }
    if !regions.iter().any(|(_, role)| *role == RegionRole::Main) {
        return Err((root.id().to_owned(), RegionProblem::Main));
    }
    Ok(())
}

/// Whether `widgets` or their descendants hold a secret entry.
fn holds_secret_entry(widgets: &[Widget]) -> bool {
    let mut pending: Vec<&Widget> = widgets.iter().collect();
    while let Some(widget) = pending.pop() {
        match widget {
            Widget::SecretEntry { .. } => return true,
            Widget::Group { children, .. } => pending.extend(children.iter()),
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests;
