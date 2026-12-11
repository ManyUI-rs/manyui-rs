//! Content shown on screen only (MUI-018 amendment, proposed).
//!
//! A `Document` stays public: it can only hold a `Widget::Slot` placeholder.
//! The content itself lives in an [`OnScreen`] value inside a [`PrivateView`],
//! which is not `Clone`, not `Copy`, has no `Display`, no serialization, and a
//! `Debug` that never prints the content. Owned buffers are zeroized on drop.
//!
//! The only way to read the content is [`OnScreen::expose_for_display`], whose
//! name is meant to be searched for and forbidden outside renderer crates, for
//! example with Clippy `disallowed-methods`. Rust cannot restrict a public
//! method to some crates; this is the honest limit of the type.

use std::fmt;

use zeroize::Zeroizing;

use crate::{Document, Widget};

/// Text or a QR module matrix to draw on screen and nowhere else.
pub struct OnScreen(Content);

enum Content {
    Text(Zeroizing<String>),
    Matrix {
        width: usize,
        modules: Zeroizing<Vec<bool>>,
        fallback: String,
    },
}

/// A borrowed view for a renderer; neither `Clone` nor `Debug`.
pub enum Exposed<'a> {
    Text(&'a str),
    /// Square matrix, row by row; `fallback` is public text shown when the
    /// matrix does not fit.
    Matrix {
        width: usize,
        modules: &'a [bool],
        fallback: &'a str,
    },
}

/// Why on-screen content or a private view was refused. Never contains content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnScreenError {
    /// The module count is not `width * width`, or the width is zero.
    InvalidMatrix,
    /// A slot of the document has no content.
    MissingContent,
    /// Content was given for an ID that is not a slot of the document.
    UnknownSlot,
    /// Content was given twice for the same slot.
    DuplicateContent,
}

impl OnScreen {
    /// Take ownership of the text; it is zeroized when dropped.
    pub fn text(text: String) -> Self {
        Self(Content::Text(Zeroizing::new(text)))
    }

    /// Take ownership of a square module matrix (`true` is dark), row by row.
    pub fn matrix(
        width: usize,
        modules: Vec<bool>,
        fallback: String,
    ) -> Result<Self, OnScreenError> {
        let modules = Zeroizing::new(modules);
        if width == 0 || width.checked_mul(width) != Some(modules.len()) {
            return Err(OnScreenError::InvalidMatrix);
        }
        Ok(Self(Content::Matrix {
            width,
            modules,
            fallback,
        }))
    }

    /// Borrow the content to draw it. Only renderers should call this.
    pub fn expose_for_display(&self) -> Exposed<'_> {
        match &self.0 {
            Content::Text(text) => Exposed::Text(text),
            Content::Matrix {
                width,
                modules,
                fallback,
            } => Exposed::Matrix {
                width: *width,
                modules,
                fallback,
            },
        }
    }
}

impl fmt::Debug for OnScreen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OnScreen([on screen only])")
    }
}

/// A public document together with the content of its slots.
///
/// Every `Widget::Slot` of the document has exactly one content, and every
/// content belongs to a slot. Dropping the view zeroizes the content.
pub struct PrivateView {
    document: Document,
    slots: Vec<(String, OnScreen)>,
}

impl PrivateView {
    pub fn new(document: Document, slots: Vec<(String, OnScreen)>) -> Result<Self, OnScreenError> {
        let mut expected: Vec<&str> = document
            .display_entries()
            .into_iter()
            .chain(document.footer_entries())
            .filter_map(|entry| match entry.widget {
                Widget::Slot { id } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        for (index, (id, _)) in slots.iter().enumerate() {
            if slots[..index].iter().any(|(other, _)| other == id) {
                return Err(OnScreenError::DuplicateContent);
            }
            let Some(position) = expected.iter().position(|slot| slot == id) else {
                return Err(OnScreenError::UnknownSlot);
            };
            expected.swap_remove(position);
        }
        if !expected.is_empty() {
            return Err(OnScreenError::MissingContent);
        }
        Ok(Self { document, slots })
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The content of a slot, if the ID names one.
    pub fn slot(&self, id: &str) -> Option<&OnScreen> {
        self.slots
            .iter()
            .find(|(slot, _)| slot == id)
            .map(|(_, content)| content)
    }
}

impl fmt::Debug for PrivateView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrivateView")
            .field("document", &self.document)
            .field(
                "slots",
                &self.slots.iter().map(|(id, _)| id).collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use static_assertions::assert_not_impl_any;

    assert_not_impl_any!(OnScreen: Clone, Copy, fmt::Display, serde::Serialize);
    assert_not_impl_any!(PrivateView: Clone, Copy, fmt::Display, serde::Serialize);
    assert_not_impl_any!(Exposed<'static>: Clone, Copy, fmt::Debug, fmt::Display);

    const MARKER: &str = "EXAMPLE-RECOVERY-KEY";

    fn document() -> Document {
        Document::new(
            "notice".into(),
            "Recovery key".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![
                    Widget::Text {
                        id: "intro".into(),
                        text: "Write this down.".into(),
                    },
                    Widget::Slot { id: "key".into() },
                    Widget::Slot { id: "qr".into() },
                ],
            },
        )
        .unwrap()
    }

    fn view() -> PrivateView {
        PrivateView::new(
            document(),
            vec![
                ("key".into(), OnScreen::text(MARKER.into())),
                (
                    "qr".into(),
                    OnScreen::matrix(2, vec![true, false, false, true], "Too large".into())
                        .unwrap(),
                ),
            ],
        )
        .unwrap()
    }

    #[test]
    fn debug_never_reveals_the_content() {
        let view = view();
        let debug = format!("{view:?} {:?} {:?}", view.document(), view.slot("key"));
        assert!(!debug.contains(MARKER), "{debug}");
        assert!(
            debug.contains("key") && debug.contains("[on screen only]"),
            "{debug}"
        );
        match view.slot("key").unwrap().expose_for_display() {
            Exposed::Text(text) => assert_eq!(text, MARKER),
            Exposed::Matrix { .. } => panic!("text expected"),
        }
        match view.slot("qr").unwrap().expose_for_display() {
            Exposed::Matrix {
                width,
                modules,
                fallback,
            } => assert_eq!((width, modules.len(), fallback), (2, 4, "Too large")),
            Exposed::Text(_) => panic!("matrix expected"),
        }
    }

    #[test]
    fn slots_and_contents_must_match_exactly() {
        let text = || OnScreen::text(MARKER.into());
        let qr = || OnScreen::matrix(1, vec![true], String::new()).unwrap();
        assert_eq!(
            PrivateView::new(document(), vec![("key".into(), text())]).unwrap_err(),
            OnScreenError::MissingContent
        );
        assert_eq!(
            PrivateView::new(
                document(),
                vec![
                    ("key".into(), text()),
                    ("qr".into(), qr()),
                    ("other".into(), text())
                ]
            )
            .unwrap_err(),
            OnScreenError::UnknownSlot
        );
        assert_eq!(
            PrivateView::new(
                document(),
                vec![("key".into(), text()), ("key".into(), text())]
            )
            .unwrap_err(),
            OnScreenError::DuplicateContent
        );
        assert_eq!(
            OnScreen::matrix(3, vec![true; 8], String::new()).unwrap_err(),
            OnScreenError::InvalidMatrix
        );
        assert_eq!(
            OnScreen::matrix(0, Vec::new(), String::new()).unwrap_err(),
            OnScreenError::InvalidMatrix
        );
    }

    #[test]
    fn a_public_document_cannot_carry_content() {
        // A slot is only a placeholder: the document's Debug and Clone stay safe.
        let doc = document();
        let copy = doc.clone();
        assert_eq!(doc, copy);
        assert!(!format!("{copy:?}").contains(MARKER));
    }
}
