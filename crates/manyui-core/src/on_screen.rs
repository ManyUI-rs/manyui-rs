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

use alloc::{borrow::ToOwned, string::String, vec::Vec};

use core::fmt;

use zeroize::Zeroizing;

use crate::{Align, Document, Widget};

/// Text or a QR module matrix to draw on screen and nowhere else.
///
/// Its text stays strict (MUI-057, UT-15): renderers refuse on-screen text
/// holding a control or a bidirectional formatting character, whatever
/// public text may hold.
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

/// Why on-screen content or a private view was refused. Names at most the
/// slot's ID, which is a public widget ID; never contains content.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnScreenError {
    /// The module count is not `width * width`, or the width is zero.
    InvalidMatrix,
    /// A slot of the document has no content.
    MissingContent { slot: String },
    /// Content was given for an ID that is not a slot of the document.
    UnknownSlot { slot: String },
    /// Content was given twice for the same slot.
    DuplicateContent { slot: String },
    /// The document holds a drawing area (MUI-055), which is never in a
    /// private view; names the area's public widget ID.
    DrawingInPrivateView { widget: String },
    /// The document holds an instrument (MUI-056), which is never in a
    /// private view; names the instrument's public widget ID.
    InstrumentInPrivateView { widget: String },
    /// The document holds a text entry (MUI-048), which is never in a
    /// private view; names the entry's public widget ID.
    EntryInPrivateView { widget: String },
    /// The document holds a text area (MUI-059 TA-04), which is never in a
    /// private view; names the area's public widget ID.
    AreaInPrivateView { widget: String },
    /// The document declares an item command, a shortcut, a focus
    /// shortcut (MUI-061 IA-18a), a standard command or an item command
    /// set (MUI-068 MK-04, SC-02): a private
    /// view has no menu and takes no shortcut. Names the public ID of the
    /// widget or choice declaring the first one.
    ShortcutInPrivateView { widget: String },
    /// The document marks regions (MUI-070 LR-35): on-screen content is
    /// shown in a complete, unpaged view, never beside another region and
    /// never collapsed. Names the public ID of the first region's group.
    RegionInPrivateView { widget: String },
    /// A tree or table of the document aligns a column other than at the
    /// start or the end (MUI-071 GV-38): `Center`, `Number` or `Decimal`
    /// are never in a private view. Names the widget's public ID.
    AlignInPrivateView { widget: String },
    /// The document gives a row or tile an icon (MUI-071 GV-38), which is
    /// never in a private view. Names the public ID of the first widget
    /// with icons.
    IconInPrivateView { widget: String },
    /// The document presents a widget another way (MUI-071 GV-38), such
    /// as a table as a grid, which is never in a private view. Names the
    /// public ID of the first widget presented.
    PresentationInPrivateView { widget: String },
    /// The document names an initial focus (MUI-075 IF-08): a private view
    /// keeps the renderer's own first focus and the focused choice the host
    /// gives with it. Names the public ID the mark names.
    InitialFocusInPrivateView { widget: String },
}

impl OnScreen {
    /// Take ownership of the text; it is zeroized when dropped, including
    /// spare capacity. Build it with its final capacity (for example
    /// `String::with_capacity`, or a `clone`): allocations left behind while a
    /// buffer grew cannot be zeroized.
    pub fn text(text: String) -> Self {
        Self(Content::Text(Zeroizing::new(text)))
    }

    /// Take ownership of a square module matrix (`true` is dark), row by row;
    /// it is zeroized when dropped. As for [`OnScreen::text`], build it with
    /// its exact capacity, for example by collecting an exact-size iterator.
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

/// Bidirectional formatting characters, which can reorder what a terminal
/// shows (U+202A–U+202E, U+2066–U+2069, U+200E, U+200F, U+061C).
///
/// Public text may hold them since MUI-057: renderers apply them within
/// the field's isolate, or show them escaped where the host marks the text
/// literal ([`crate::Document::with_literal`]). On-screen content
/// ([`OnScreen`]) never holds them: renderers refuse it, as they refuse a
/// control there (UT-15).
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
    )
}

/// Whether `text` is public text that may be copied as it reads (MUI-018):
/// one line, with no control character (a line break included) and no
/// bidirectional formatting character ([`is_bidi_control`]), so that what
/// lands in a clipboard is what the person read. The empty text is public.
///
/// The one rule of every front end's copy of public text, such as a path
/// or an ID the person asked for: `manyui-desktop`'s `Surface::copy_text`
/// and `manyui-tui`'s `TerminalClipboard::copy_text` (MUI-068 TC-02). It
/// says nothing of where the text came from: a secret or on-screen-only
/// content is never copied, whatever its characters (MUI-018, MUI-073
/// SI-22).
#[must_use]
pub fn is_public_text(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || is_bidi_control(c))
}

/// Quiet zone around a QR matrix drawn in half blocks, in modules.
pub const QR_QUIET_ZONE: usize = 2;

/// Columns and rows of a `width`-module QR matrix drawn in half blocks, two
/// modules per cell vertically, quiet zone included.
pub fn qr_half_block_size(width: usize) -> (usize, usize) {
    let side = width + 2 * QR_QUIET_ZONE;
    (side, side.div_ceil(2))
}

/// The half block at column `x` of cell row `row` for a QR matrix (`true` is
/// dark), quiet zone included. Light modules are drawn as blocks, since a
/// console draws light on dark; scanners then see dark modules on light.
/// Computed per cell so that callers can write it without building a copy.
pub fn qr_half_block(width: usize, modules: &[bool], x: usize, row: usize) -> char {
    let side = width + 2 * QR_QUIET_ZONE;
    let inside = QR_QUIET_ZONE..QR_QUIET_ZONE + width;
    let light = |y: usize| {
        y < side
            && !(inside.contains(&x)
                && inside.contains(&y)
                && modules
                    .get((y - QR_QUIET_ZONE) * width + (x - QR_QUIET_ZONE))
                    .copied()
                    .unwrap_or(false))
    };
    match (light(2 * row), light(2 * row + 1)) {
        (true, true) => '\u{2588}',
        (true, false) => '\u{2580}',
        (false, true) => '\u{2584}',
        (false, false) => ' ',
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
        let drawing = document
            .entries()
            .into_iter()
            .chain(document.footer_entries())
            .find(|entry| matches!(entry.widget, Widget::Drawing { .. }));
        if let Some(entry) = drawing {
            return Err(OnScreenError::DrawingInPrivateView {
                widget: entry.widget.id().to_owned(),
            });
        }
        let instrument = document
            .entries()
            .into_iter()
            .chain(document.footer_entries())
            .find(|entry| matches!(entry.widget, Widget::Instrument { .. }));
        if let Some(entry) = instrument {
            return Err(OnScreenError::InstrumentInPrivateView {
                widget: entry.widget.id().to_owned(),
            });
        }
        let entry = document
            .entries()
            .into_iter()
            .chain(document.footer_entries())
            .find(|entry| matches!(entry.widget, Widget::TextEntry { .. }));
        if let Some(entry) = entry {
            return Err(OnScreenError::EntryInPrivateView {
                widget: entry.widget.id().to_owned(),
            });
        }
        // Only in the body: the footer refuses a text area already.
        let area = document
            .entries()
            .into_iter()
            .find(|entry| matches!(entry.widget, Widget::TextArea { .. }));
        if let Some(entry) = area {
            return Err(OnScreenError::AreaInPrivateView {
                widget: entry.widget.id().to_owned(),
            });
        }
        let declared = document
            .item_command_marks()
            .iter()
            .map(|(widget, _)| widget)
            .chain(document.shortcuts().iter().map(|(choice, _)| choice))
            .chain(document.focus_shortcuts().iter().map(|(widget, _)| widget))
            .chain(
                document
                    .standard_command_marks()
                    .iter()
                    .map(|(widget, _)| widget),
            )
            .chain(
                document
                    .item_command_set_marks()
                    .iter()
                    .map(|(widget, _)| widget),
            )
            .next();
        if let Some(widget) = declared {
            return Err(OnScreenError::ShortcutInPrivateView {
                widget: widget.clone(),
            });
        }
        if let Some((group, _)) = document.regions().first() {
            return Err(OnScreenError::RegionInPrivateView {
                widget: group.clone(),
            });
        }
        if let Some(widget) = document.initial_focus() {
            return Err(OnScreenError::InitialFocusInPrivateView {
                widget: widget.to_owned(),
            });
        }
        if let Some((widget, _)) = document.icon_marks().first() {
            return Err(OnScreenError::IconInPrivateView {
                widget: widget.clone(),
            });
        }
        if let Some((widget, _)) = document.presentations().first() {
            return Err(OnScreenError::PresentationInPrivateView {
                widget: widget.clone(),
            });
        }
        let aligned = document
            .entries()
            .into_iter()
            .find(|entry| match entry.widget {
                Widget::Tree { columns, .. } | Widget::Table { columns, .. } => columns
                    .iter()
                    .any(|column| !matches!(column.align, Align::Start | Align::End)),
                _ => false,
            });
        if let Some(entry) = aligned {
            return Err(OnScreenError::AlignInPrivateView {
                widget: entry.widget.id().to_owned(),
            });
        }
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
                return Err(OnScreenError::DuplicateContent { slot: id.clone() });
            }
            let Some(position) = expected.iter().position(|slot| slot == id) else {
                return Err(OnScreenError::UnknownSlot { slot: id.clone() });
            };
            expected.swap_remove(position);
        }
        if let Some(slot) = expected.first() {
            return Err(OnScreenError::MissingContent {
                slot: (*slot).to_owned(),
            });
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

    #[test]
    fn public_text_is_one_line_without_controls() {
        assert!(is_public_text("/home/été/docs"));
        assert!(is_public_text("سجل.txt"));
        assert!(is_public_text(""));
        for text in [
            "a\nb",
            "a\r\nb",
            "a\tb",
            "\u{1b}[0m",
            "\u{1b}]52;c;YQ==\u{7}",
            "a\u{7f}",
            "a\u{85}b",
            "\u{202e}abc",
            "a\u{2066}b",
            "\u{200f}",
            "\u{61c}",
        ] {
            assert!(!is_public_text(text), "{text:?}");
        }
    }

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
        let errors = [
            (
                PrivateView::new(document(), vec![("key".into(), text())]).unwrap_err(),
                OnScreenError::MissingContent { slot: "qr".into() },
            ),
            (
                PrivateView::new(
                    document(),
                    vec![
                        ("key".into(), text()),
                        ("qr".into(), qr()),
                        ("other".into(), text()),
                    ],
                )
                .unwrap_err(),
                OnScreenError::UnknownSlot {
                    slot: "other".into(),
                },
            ),
            (
                PrivateView::new(
                    document(),
                    vec![("key".into(), text()), ("key".into(), text())],
                )
                .unwrap_err(),
                OnScreenError::DuplicateContent { slot: "key".into() },
            ),
        ];
        for (error, expected) in errors {
            // The error names the slot, never the content given for it.
            assert!(!format!("{error:?}").contains(MARKER), "{error:?}");
            assert_eq!(error, expected);
        }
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
    fn a_drawing_area_is_never_in_a_private_view() {
        let doc = Document::new(
            "pad".into(),
            "Pen".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![
                    Widget::Slot { id: "key".into() },
                    Widget::Drawing {
                        id: "area".into(),
                        name: "Test area".into(),
                        text: "No stroke".into(),
                        strokes: Vec::new(),
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(
            PrivateView::new(doc, vec![("key".into(), OnScreen::text(MARKER.into()))]).unwrap_err(),
            OnScreenError::DrawingInPrivateView {
                widget: "area".into()
            }
        );
    }

    #[test]
    fn an_instrument_is_never_in_a_private_view() {
        let doc = Document::new(
            "pump".into(),
            "Pump".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![
                    Widget::Slot { id: "key".into() },
                    Widget::Instrument {
                        id: "led".into(),
                        kind: crate::InstrumentKind::Led,
                        name: "Running".into(),
                        text: "On".into(),
                        display: None,
                        ranges: Vec::new(),
                        traits: Vec::new(),
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(
            PrivateView::new(doc, vec![("key".into(), OnScreen::text(MARKER.into()))]).unwrap_err(),
            OnScreenError::InstrumentInPrivateView {
                widget: "led".into()
            }
        );
    }

    #[test]
    fn a_text_entry_is_never_in_a_private_view() {
        let entry = Widget::TextEntry {
            id: "host".into(),
            label: "Host name".into(),
            value: "node-1".into(),
            caret: 6,
            max_length: 63,
            enabled: true,
            error: None,
        };
        let doc = Document::new(
            "name".into(),
            "Name".into(),
            Widget::Slot { id: "key".into() },
        )
        .unwrap()
        .with_footer(vec![entry])
        .unwrap();
        assert_eq!(
            PrivateView::new(doc, vec![("key".into(), OnScreen::text(MARKER.into()))]).unwrap_err(),
            OnScreenError::EntryInPrivateView {
                widget: "host".into()
            }
        );
    }

    #[test]
    fn a_text_area_is_never_in_a_private_view() {
        let area = Widget::TextArea {
            id: "body".into(),
            label: "Message".into(),
            value: "Hello\nworld".into(),
            caret: 0,
            anchor: 0,
            max_length: 1000,
            max_lines: 100,
            enabled: true,
            error: None,
            marks: Vec::new(),
        };
        let doc = Document::new(
            "reply".into(),
            "Reply".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![Widget::Slot { id: "key".into() }, area],
            },
        )
        .unwrap();
        assert_eq!(
            PrivateView::new(doc, vec![("key".into(), OnScreen::text(MARKER.into()))]).unwrap_err(),
            OnScreenError::AreaInPrivateView {
                widget: "body".into()
            }
        );
    }

    /// MUI-071 GV-38: only start and end columns in a private view.
    #[test]
    fn a_new_alignment_is_never_in_a_private_view() {
        let doc = |align| {
            let table = Widget::Table {
                id: "keys".into(),
                columns: vec![crate::Column {
                    header: "Key".into(),
                    align,
                }],
                sort: None,
                rows: Vec::new(),
                window: None,
                focused: None,
            };
            let root = Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![Widget::Slot { id: "key".into() }, table],
            };
            Document::new("keys".into(), "Keys".into(), root).unwrap()
        };
        let content = || vec![("key".into(), OnScreen::text(MARKER.into()))];
        for align in [Align::Start, Align::End] {
            assert!(PrivateView::new(doc(align), content()).is_ok());
        }
        for align in [Align::Center, Align::Number, Align::Decimal('.')] {
            assert_eq!(
                PrivateView::new(doc(align), content()).unwrap_err(),
                OnScreenError::AlignInPrivateView {
                    widget: "keys".into()
                }
            );
        }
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
