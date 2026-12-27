// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use std::collections::HashSet;

use super::*;
use crate::{
    Align, Column, Document, DocumentError, Labels, OnScreen, OnScreenError, PrivateView, Shading,
    TableRow, Tile, Tone, TreeRow, Widget,
};

fn column() -> Column {
    Column {
        header: "Name".into(),
        align: Align::Start,
    }
}

fn table(id: &str, rows: &[&str]) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![column()],
        sort: None,
        rows: rows
            .iter()
            .map(|row| TableRow {
                id: (*row).into(),
                cells: vec![(*row).into()],
            })
            .collect(),
        window: None,
        focused: None,
    }
}

fn tree(id: &str, rows: &[&str]) -> Widget {
    Widget::Tree {
        id: id.into(),
        columns: vec![column()],
        rows: rows
            .iter()
            .map(|row| TreeRow {
                id: (*row).into(),
                depth: 0,
                expandable: false,
                expanded: false,
                cells: vec![(*row).into()],
            })
            .collect(),
        window: None,
        ancestors: Vec::new(),
        focused: None,
    }
}

fn tiles(id: &str, equivalent: &str, tile: &str) -> Widget {
    Widget::Tiles {
        id: id.into(),
        tiles: vec![Tile {
            id: tile.into(),
            x: 0,
            y: 0,
            w: 10_000,
            h: 10_000,
            tone: Tone::Neutral,
            depth: 0,
            frame: false,
            label: Some(tile.into()),
            detail: None,
        }],
        equivalent: equivalent.into(),
        selected: None,
        shading: Shading::Flat,
        fallback: String::new(),
    }
}

/// FileManager's places and files, a treemap of the files and a text.
fn browser() -> Document {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children: vec![
            tree("places", &["home", "usb"]),
            table("files", &["docs", "run", "latest"]),
            tiles("map", "files", "docs"),
            Widget::Text {
                id: "status".into(),
                text: "3 files".into(),
            },
        ],
    };
    Document::new("browser".into(), "Home".into(), root).unwrap()
}

fn invalid(widget: &str, item: &str, problem: IconProblem) -> DocumentError {
    DocumentError::InvalidIcon {
        widget: widget.into(),
        item: item.into(),
        problem,
    }
}

/// GV-02: twenty names, in kebab case, each read back; no other name.
#[test]
fn every_icon_has_a_distinct_name_read_back() {
    let names: HashSet<&str> = Icon::ALL.iter().map(|icon| icon.name()).collect();
    assert_eq!(names.len(), 20);
    for icon in Icon::ALL {
        let name = icon.name();
        assert!(
            name.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
            "{name}"
        );
        assert_eq!(Icon::from_name(name), Some(icon));
    }
    assert_eq!(Icon::Folder.name(), "folder");
    assert_eq!(Icon::Executable.name(), "executable");
    for unknown in [
        "",
        "Folder",
        "padlock",
        "warning",
        "/usr/share/icons/x.png",
        "📁",
    ] {
        assert_eq!(Icon::from_name(unknown), None, "{unknown}");
    }
}

/// GV-11 and GV-11a: ASCII within the console font, `/` and `@` only, and
/// never the selection's `*`; an executable has no marker.
#[test]
fn text_markers_are_a_folder_a_link_or_a_space() {
    for icon in Icon::ALL {
        let marker = icon.text_marker();
        assert!(marker.is_ascii() && !marker.is_ascii_control(), "{icon:?}");
        assert_ne!(marker, '*', "{icon:?}");
        let expected = match icon {
            Icon::Folder => '/',
            Icon::Link => '@',
            _ => ' ',
        };
        assert_eq!(marker, expected, "{icon:?}");
    }
    assert_eq!(Icon::Executable.text_marker(), ' ');
}

/// GV-03: each icon has its own word, `"folder"` in English, and a
/// product gives its own.
#[test]
fn every_icon_has_a_word_in_the_labels() {
    let labels = Labels::english();
    assert_eq!(labels.icon(Icon::Folder), "folder");
    assert_eq!(labels.icon(Icon::Removable), "removable drive");
    let words: HashSet<&str> = Icon::ALL.iter().map(|icon| labels.icon(*icon)).collect();
    assert_eq!(words.len(), 20);
    assert!(words.iter().all(|word| !word.is_empty()));
    let french = Labels {
        icons: IconLabels {
            folder: "dossier",
            ..IconLabels::english()
        },
        ..Labels::english()
    };
    assert_eq!(french.icon(Icon::Folder), "dossier");
    assert_eq!(french.icon(Icon::Link), "link");
}

/// GV-01: a held row of a tree or table, or a tile, by widget and item.
#[test]
fn rows_and_tiles_take_an_icon() {
    let document = browser()
        .with_icon("places", "home", Icon::Home)
        .unwrap()
        .with_icons(
            "files",
            &[("docs", Icon::Folder), ("run", Icon::Executable)],
        )
        .unwrap()
        .with_icon("files", "latest", Icon::Link)
        .unwrap()
        .with_icon("map", "docs", Icon::Folder)
        .unwrap()
        .with_icons("places", &[])
        .unwrap();
    assert_eq!(document.icon("places", "home"), Some(Icon::Home));
    assert_eq!(document.icon("places", "usb"), None);
    assert_eq!(document.icon("files", "latest"), Some(Icon::Link));
    assert_eq!(document.icon("map", "docs"), Some(Icon::Folder));
    assert_eq!(document.icon("status", "docs"), None);
    let files: Vec<(&str, Icon)> = document
        .icons("files")
        .iter()
        .map(|(item, icon)| (item.as_str(), *icon))
        .collect();
    assert_eq!(
        files,
        [
            ("docs", Icon::Folder),
            ("run", Icon::Executable),
            ("latest", Icon::Link)
        ]
    );
    assert!(document.icons("status").is_empty());
    let widgets: Vec<&str> = document
        .icon_marks()
        .iter()
        .map(|(widget, _)| widget.as_str())
        .collect();
    assert_eq!(widgets, ["places", "files", "map"]);
}

/// GV-01, GV-39: another kind of widget, an item not held, a second icon.
#[test]
fn invalid_icon_marks_are_refused() {
    let cases = [
        (
            "status",
            "docs",
            invalid("status", "docs", IconProblem::Widget),
        ),
        (
            "missing",
            "docs",
            invalid("missing", "docs", IconProblem::Widget),
        ),
        ("root", "docs", invalid("root", "docs", IconProblem::Widget)),
        ("files", "home", invalid("files", "home", IconProblem::Item)),
        ("map", "run", invalid("map", "run", IconProblem::Item)),
    ];
    for (widget, item, error) in cases {
        assert_eq!(
            browser().with_icon(widget, item, Icon::File).unwrap_err(),
            error
        );
    }
    let marked = browser().with_icon("files", "run", Icon::File).unwrap();
    assert_eq!(
        marked
            .clone()
            .with_icon("files", "run", Icon::Executable)
            .unwrap_err(),
        invalid("files", "run", IconProblem::Repeated)
    );
    assert_eq!(
        browser()
            .with_icons("files", &[("docs", Icon::Folder), ("docs", Icon::File)])
            .unwrap_err(),
        invalid("files", "docs", IconProblem::Repeated)
    );
    // The same item of another widget is another row.
    assert!(marked.with_icon("map", "docs", Icon::Folder).is_ok());
}

/// CR-01, CR-07: a document without icons prints and compares as before;
/// icons are part of its equality.
#[test]
fn icons_are_in_equality_and_debug_only_when_given() {
    let plain = browser();
    assert!(!format!("{plain:?}").contains("icons"));
    let folder = browser().with_icon("files", "docs", Icon::Folder).unwrap();
    let file = browser().with_icon("files", "docs", Icon::File).unwrap();
    assert_ne!(folder, plain);
    assert_ne!(folder, file);
    assert!(format!("{folder:?}").contains(r#"icons: [("files", [("docs", Folder)])]"#));
}

/// GV-38: never in a private view.
#[test]
fn icons_are_never_in_a_private_view() {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children: vec![Widget::Slot { id: "key".into() }, table("files", &["a"])],
    };
    let document = Document::new("key".into(), "Key".into(), root).unwrap();
    let content = || vec![("key".into(), OnScreen::text("secret".into()))];
    assert!(PrivateView::new(document.clone(), content()).is_ok());
    let marked = document.with_icon("files", "a", Icon::File).unwrap();
    assert_eq!(
        PrivateView::new(marked, content()).err(),
        Some(OnScreenError::IconInPrivateView {
            widget: "files".into()
        })
    );
}
