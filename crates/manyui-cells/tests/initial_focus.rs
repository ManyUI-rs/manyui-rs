// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The initial focus (MUI-075) through the gate over the text console's
//! controller, which `manyui-cells` and `webterminal` follow (IF-25): a
//! new screen starts on it, `None` from the host leaves it, a focused
//! choice wins over it, and a revision never moves the focus to it.

use manyui_cells::ControllerGate;
use manyui_core::{Align, Choice, Column, Document, RegionRole, TableRow, Widget};

fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
    Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    }
}

fn table(id: &str, rows: &[&str], focused: Option<&str>) -> Widget {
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
        focused: focused.map(Into::into),
    }
}

/// FileManager's browser, screen `screen`, revision `revision`, its
/// initial focus on `mark`.
fn browser(screen: &str, revision: u64, mark: Option<&str>) -> Document {
    let open = Widget::Choice(Choice {
        id: "open".into(),
        label: "Open".into(),
        enabled: true,
    });
    let root = group(
        "root",
        "",
        vec![
            group(
                "places",
                "Places",
                vec![table("place-list", &["home", "server-2"], Some("server-2"))],
            ),
            group(
                "files",
                "Files",
                vec![table("file-list", &["a1"], None), open],
            ),
        ],
    );
    let roles = [
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
    ];
    let document = Document::new(screen.into(), "Home".into(), root)
        .unwrap()
        .with_revision(revision)
        .with_regions(&roles)
        .unwrap();
    match mark {
        Some(id) => document.with_initial_focus(id).unwrap(),
        None => document,
    }
}

#[test]
fn a_new_screen_starts_on_the_mark_and_none_leaves_it() {
    let gate = ControllerGate::new(browser("browser-2", 1, Some("place-list"))).unwrap();
    assert_eq!(gate.focused_item(), Some(("place-list", "server-2")));
    let gate =
        ControllerGate::new_focused(browser("browser-2", 1, Some("place-list")), None).unwrap();
    assert_eq!(gate.focused_item(), Some(("place-list", "server-2")));
    let gate =
        ControllerGate::new_focused(browser("browser-2", 1, Some("place-list")), Some("open"))
            .unwrap();
    assert_eq!(gate.focused_choice(), Some("open"));
    assert_eq!(gate.focused_item(), None);
    // Without the mark, `Main`'s first zone, as before.
    let gate = ControllerGate::new_focused(browser("browser-2", 1, None), None).unwrap();
    assert_eq!(gate.focused_item(), Some(("file-list", "a1")));
}

#[test]
fn another_screen_starts_on_its_mark_and_a_revision_never_moves_to_it() {
    let mut gate = ControllerGate::new(browser("browser-1", 1, None)).unwrap();
    assert_eq!(gate.focused_item(), Some(("file-list", "a1")));
    gate.replace_document_focused(browser("browser-2", 1, Some("place-list")), None)
        .unwrap();
    assert_eq!(gate.focused_item(), Some(("place-list", "server-2")));
    // A revision whose mark names another zone, or none: the focus stays.
    gate.replace_document(browser("browser-2", 2, Some("file-list")));
    assert_eq!(gate.focused_item(), Some(("place-list", "server-2")));
    gate.replace_document(browser("browser-2", 3, None));
    assert_eq!(gate.focused_item(), Some(("place-list", "server-2")));
}
