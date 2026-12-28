// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    Align, Column, Document, DocumentError, OnScreen, OnScreenError, PrivateView, TableRow,
    TreeRow, Widget,
};

fn columns() -> Vec<Column> {
    ["Name", "Size"]
        .iter()
        .map(|header| Column {
            header: (*header).into(),
            align: Align::Start,
        })
        .collect()
}

fn browser() -> Document {
    let files = Widget::Table {
        id: "files".into(),
        columns: columns(),
        sort: None,
        rows: vec![TableRow {
            id: "docs".into(),
            cells: vec!["Documents".into(), String::new()],
        }],
        window: None,
        focused: None,
    };
    let places = Widget::Tree {
        id: "places".into(),
        columns: columns(),
        rows: vec![TreeRow {
            id: "home".into(),
            depth: 0,
            expandable: false,
            expanded: false,
            cells: vec!["home".into(), String::new()],
        }],
        window: None,
        ancestors: Vec::new(),
        focused: None,
    };
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children: vec![places, files],
    };
    Document::new("browser".into(), "Home".into(), root).unwrap()
}

fn invalid(widget: &str, problem: PresentationProblem) -> DocumentError {
    DocumentError::InvalidPresentation {
        widget: widget.into(),
        problem,
    }
}

/// GV-20: a table as a grid, with or without a detail column.
#[test]
fn a_table_is_presented_as_a_grid() {
    for detail in [None, Some(0), Some(1)] {
        let grid = Presentation::Grid { detail };
        let document = browser().with_presentation("files", grid).unwrap();
        assert_eq!(document.presentation("files"), Some(grid));
        assert_eq!(document.presentation("places"), None);
        assert_eq!(document.presentations(), [("files".to_owned(), grid)]);
    }
}

/// GV-20: a grid on anything but a table of the body, a detail naming no
/// column, a presentation given twice.
#[test]
fn invalid_presentations_are_refused() {
    let grid = Presentation::Grid { detail: None };
    for widget in ["places", "root", "missing"] {
        assert_eq!(
            browser().with_presentation(widget, grid).unwrap_err(),
            invalid(widget, PresentationProblem::Widget)
        );
    }
    assert_eq!(
        browser()
            .with_presentation("files", Presentation::Grid { detail: Some(2) })
            .unwrap_err(),
        invalid("files", PresentationProblem::Column)
    );
    assert_eq!(
        browser()
            .with_presentation("files", grid)
            .unwrap()
            .with_presentation("files", grid)
            .unwrap_err(),
        invalid("files", PresentationProblem::Repeated)
    );
}

/// CR-01: a document without a presentation prints as before; the
/// presentation is part of its equality.
#[test]
fn presentations_are_in_equality_and_debug_only_when_given() {
    let plain = browser();
    assert!(!format!("{plain:?}").contains("presentations"));
    let grid = browser()
        .with_presentation("files", Presentation::Grid { detail: Some(1) })
        .unwrap();
    assert_ne!(grid, plain);
    assert!(format!("{grid:?}").contains(r#"presentations: [("files", Grid { detail: Some(1) })]"#));
}

/// GV-38: never in a private view.
#[test]
fn a_presentation_is_never_in_a_private_view() {
    let root = Widget::Group {
        id: "outer".into(),
        label: String::new(),
        children: vec![Widget::Slot { id: "key".into() }, browser().root().clone()],
    };
    let document = Document::new("key".into(), "Key".into(), root)
        .unwrap()
        .with_presentation("files", Presentation::Grid { detail: None })
        .unwrap();
    let content = vec![("key".into(), OnScreen::text("secret".into()))];
    assert_eq!(
        PrivateView::new(document, content).err(),
        Some(OnScreenError::PresentationInPrivateView {
            widget: "files".into()
        })
    );
}
