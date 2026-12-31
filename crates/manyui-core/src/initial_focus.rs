// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The initial focus chosen by the host (MUI-075): a document mark naming
//! the focus zone a new screen starts in, and nothing more (IF-01). It
//! moves no row, selects nothing, activates nothing and gives no intent;
//! the row inside a tree or table stays the widget's `focused`. Controllers
//! honour it only when they are built for a new screen, never on a
//! revision of the screen on display (IF-11, IF-12).
use alloc::{borrow::ToOwned, vec::Vec};

use crate::{Document, DocumentError, Widget};

/// Why an initial focus was refused ([`DocumentError::InitialFocus`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitialFocusProblem {
    /// The ID names no widget of the document, or one that is not a focus
    /// zone, such as a group (a region included), a text, a link, a
    /// drawing area, an instrument or, until MUI-073 makes it a zone, a
    /// secret entry (IF-04).
    Widget,
    /// The ID names a disabled text entry or choice (IF-05).
    Disabled,
    /// The zone is in a region whose split hint says the person collapsed
    /// it (IF-06a, MUI-070 LR-31).
    Collapsed,
}

impl Document {
    /// Name the focus zone a new screen starts in (MUI-075): a tree, table
    /// or tiles, even one that holds no row or tile (IF-06), an enabled
    /// text entry, in the body or the footer, an enabled text area
    /// (MUI-059), or an enabled choice. A controller built for this document focuses it before
    /// [`Self::first_focus`] and before its own default, and a host's
    /// focused choice given with the document still takes precedence
    /// (IF-11, IF-13). Within a tree or table, the focused row stays the
    /// widget's `focused`. Setting it again replaces it.
    ///
    /// It applies to a new screen only: a controller ignores it on a new
    /// revision of the screen on display, whether it is unchanged, changed,
    /// added or removed, and keeps following the focus by ID (IF-12). A
    /// host moves the focus on a screen already shown with `focused` or a
    /// focused choice, never with this mark.
    ///
    /// Refused ([`DocumentError::InitialFocus`]), never replaced by another
    /// focus (IF-03): an ID that names no widget or a widget that is not a
    /// focus zone ([`InitialFocusProblem::Widget`], IF-04), a disabled text
    /// entry or choice (`Disabled`, IF-05), and a zone in a region whose
    /// split hint has `collapsed` set (`Collapsed`, IF-06a). The mark is
    /// checked when it is set and again by every later builder that adds or
    /// replaces widgets or collapses a region ([`Self::with_footer`],
    /// [`Self::with_regions`], [`Self::with_split_hint`]), so that no order
    /// of calls gives a document whose initial focus is invalid (IF-07). A
    /// private view refuses a document with an initial focus
    /// ([`crate::OnScreenError::InitialFocusInPrivateView`], IF-08).
    ///
    /// A secret entry is not a focus zone until MUI-073 makes it one, and
    /// is refused as `Widget` for now.
    ///
    /// Choices carry no destructive mark in the core, so it cannot refuse
    /// one whose activation erases or deletes: a host never names such a
    /// choice, and names a safe [`Widget::Choice`] instead, such as one
    /// that goes back (IF-20). The Back button that renderers draw for
    /// [`Self::with_back`] is no widget and has no ID, so it cannot be
    /// named: a screen whose only safe answer is that button names no
    /// initial focus, and its host gives its own safe focus.
    pub fn with_initial_focus(mut self, widget: &str) -> Result<Self, DocumentError> {
        self.initial_focus = Some(widget.to_owned());
        self.check_initial_focus()?;
        Ok(self)
    }

    /// The focus zone a new screen starts in, when the host names one
    /// ([`Self::with_initial_focus`]).
    pub fn initial_focus(&self) -> Option<&str> {
        self.initial_focus.as_deref()
    }

    /// The checks of the initial focus (IF-04, IF-05, IF-06a), when there
    /// is one, against the document as it is now.
    pub(crate) fn check_initial_focus(&self) -> Result<(), DocumentError> {
        let Some(id) = self.initial_focus.as_deref() else {
            return Ok(());
        };
        let refused = |problem| {
            Err(DocumentError::InitialFocus {
                widget: id.to_owned(),
                problem,
            })
        };
        let roots = core::iter::once(self.root()).chain(self.footer());
        let Some(widget) = find(roots, id) else {
            return refused(InitialFocusProblem::Widget);
        };
        match widget {
            Widget::Tree { .. } | Widget::Table { .. } | Widget::Tiles { .. } => {}
            Widget::TextEntry { enabled: true, .. } | Widget::TextArea { enabled: true, .. } => {}
            Widget::Choice(choice) if choice.enabled => {}
            Widget::TextEntry { .. } | Widget::TextArea { .. } | Widget::Choice(_) => {
                return refused(InitialFocusProblem::Disabled)
            }
            _ => return refused(InitialFocusProblem::Widget),
        }
        // The region that holds it, a child of the root group: the person
        // collapsed it on purpose (LR-31).
        let collapsed = match self.root() {
            Widget::Group { children, .. } => children.iter().any(|child| {
                self.split_hint(child.id())
                    .is_some_and(|hint| hint.collapsed)
                    && find(core::iter::once(child), id).is_some()
            }),
            _ => false,
        };
        if collapsed {
            return refused(InitialFocusProblem::Collapsed);
        }
        Ok(())
    }
}

/// The widget `id` among `roots` and their descendants.
fn find<'a>(roots: impl Iterator<Item = &'a Widget>, id: &str) -> Option<&'a Widget> {
    let mut pending: Vec<&Widget> = roots.collect();
    while let Some(widget) = pending.pop() {
        if widget.id() == id {
            return Some(widget);
        }
        if let Widget::Group { children, .. } = widget {
            pending.extend(children.iter());
        }
    }
    None
}

#[cfg(test)]
mod tests;
