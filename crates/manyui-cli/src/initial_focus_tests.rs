// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The initial focus in line mode (MUI-075 IF-26, IF-32): it makes its
//! region active, after the person's region and the focused choice's,
//! when that region has an item a number can name, and changes no number.
use super::*;
use manyui_core::{Align, Choice, Column, RegionRole, TableRow};

fn table(id: &str, rows: &[&str]) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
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

fn entry(id: &str) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: "Path".into(),
        value: "/home".into(),
        caret: 5,
        max_length: 1024,
        enabled: true,
        error: None,
    }
}

fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
    Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    }
}

/// FileManager's browser, revision `revision`: a path bar alone in
/// `Toolbar`, the places and the files, and `footer`.
fn browser(revision: u64, places: &[&str], footer: Vec<Widget>) -> Document {
    let open = Widget::Choice(Choice {
        id: "open".into(),
        label: "Open".into(),
        enabled: true,
    });
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path")]),
            group("places", "Places", vec![table("place-list", places)]),
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            group("actions", "Actions", vec![open]),
        ],
    );
    let roles = [
        ("bar", RegionRole::Toolbar),
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
        ("actions", RegionRole::Aside),
    ];
    let document = Document::new("browser-2".into(), "Home".into(), root)
        .unwrap()
        .with_revision(revision);
    let document = if footer.is_empty() {
        document
    } else {
        document.with_footer(footer).unwrap()
    };
    document.with_regions(&roles).unwrap()
}

fn plain() -> Document {
    browser(1, &["home", "server-1", "server-2"], Vec::new())
}

fn numbered() -> LineOptions<'static> {
    LineOptions {
        numbered: true,
        ..LineOptions::default()
    }
}

/// IF-26, IF-32: back from the question, the places are the active
/// region, numbered exactly as when the person makes them active; `Main`
/// is printed unnumbered.
#[test]
fn the_places_are_active_and_the_numbers_unchanged() {
    let labels = Labels::english();
    let marked = plain().with_initial_focus("place-list").unwrap();
    assert_eq!(active_region(&plain(), &numbered()), Some("files"));
    assert_eq!(active_region(&marked, &numbered()), Some("places"));
    let chosen = LineOptions {
        active_region: Some("places"),
        ..numbered()
    };
    let printed = render_document_lines(&marked, &labels, &numbered()).unwrap();
    assert_eq!(
        printed,
        render_document_lines(&plain(), &labels, &chosen).unwrap()
    );
    assert!(printed.contains("1) home"), "{printed}");
    assert!(printed.contains("3) server-2"), "{printed}");
    assert!(printed.contains("4) Regions"), "{printed}");
    assert!(!printed.contains(") a1"), "{printed}");
    assert_eq!(regions_entry(&marked, &numbered()), Some(4));
    assert_eq!(
        render_region_list(&marked, &labels, &numbered()).unwrap(),
        "Regions\n> 1) Places\n  2) Files\n  3) Actions\n  0) Back\n"
    );
    // Unnumbered, the mark changes nothing.
    let plain_options = LineOptions::default();
    assert_eq!(
        render_document_lines(&marked, &labels, &plain_options),
        render_document_lines(&plain(), &labels, &plain_options)
    );
}

/// IF-26: the person's region, then the focused choice's, come before the
/// mark's.
#[test]
fn the_person_and_the_focused_choice_come_first() {
    let marked = plain().with_initial_focus("place-list").unwrap();
    let chosen = LineOptions {
        active_region: Some("files"),
        ..numbered()
    };
    assert_eq!(active_region(&marked, &chosen), Some("files"));
    let focused = LineOptions {
        focused_choice: Some("open"),
        ..numbered()
    };
    assert_eq!(active_region(&marked, &focused), Some("actions"));
    // A mark on a choice makes its region active.
    let on_choice = plain().with_initial_focus("open").unwrap();
    assert_eq!(active_region(&on_choice, &numbered()), Some("actions"));
}

/// IF-26, IF-32: a mark on an entry alone in `Toolbar`, which has no
/// numbered item, or on an entry in the footer, which is not a region,
/// leaves `Main` active, so that its items keep their numbers; and so does
/// a mark on an empty table (IF-06).
#[test]
fn a_mark_without_numbered_items_leaves_main_active() {
    let labels = Labels::english();
    let toolbar = plain().with_initial_focus("path").unwrap();
    assert_eq!(active_region(&toolbar, &numbered()), Some("files"));
    assert_eq!(
        render_document_lines(&toolbar, &labels, &numbered()),
        render_document_lines(&plain(), &labels, &numbered())
    );
    let search = Widget::TextEntry {
        id: "search".into(),
        label: "Search".into(),
        value: String::new(),
        caret: 0,
        max_length: 64,
        enabled: true,
        error: None,
    };
    let footer = browser(1, &["home"], vec![search])
        .with_initial_focus("search")
        .unwrap();
    assert_eq!(active_region(&footer, &numbered()), Some("files"));
    let empty = browser(1, &[], Vec::new())
        .with_initial_focus("place-list")
        .unwrap();
    assert_eq!(active_region(&empty, &numbered()), Some("files"));
}

/// IF-26, IF-12: the front end keeps the region of the screen's first
/// display for its later revisions: a revision whose mark changed, or was
/// removed, keeps it.
#[test]
fn a_revision_keeps_the_front_end_region() {
    let first = plain().with_initial_focus("place-list").unwrap();
    let kept = active_region(&first, &numbered());
    assert_eq!(kept, Some("places"));
    let options = LineOptions {
        active_region: kept,
        ..numbered()
    };
    let changed = browser(2, &["home", "server-2"], Vec::new())
        .with_initial_focus("open")
        .unwrap();
    assert_eq!(active_region(&changed, &options), Some("places"));
    let removed = browser(3, &["home", "server-2"], Vec::new());
    assert_eq!(active_region(&removed, &options), Some("places"));
    // Without the front end's region, the new mark would move it.
    assert_eq!(active_region(&changed, &numbered()), Some("actions"));
}

/// IF-26: on a screen without regions, the mark changes nothing.
#[test]
fn without_regions_the_mark_changes_nothing() {
    let labels = Labels::english();
    let root = group(
        "root",
        "",
        vec![
            table("disks", &["sda", "sdb"]),
            Widget::Choice(Choice {
                id: "next".into(),
                label: "Next".into(),
                enabled: true,
            }),
        ],
    );
    let plain = Document::new("disks".into(), "Disks".into(), root).unwrap();
    let marked = plain.clone().with_initial_focus("next").unwrap();
    assert_eq!(active_region(&marked, &numbered()), None);
    for options in [LineOptions::default(), numbered()] {
        assert_eq!(
            render_document_lines(&marked, &labels, &options),
            render_document_lines(&plain, &labels, &options)
        );
    }
}
