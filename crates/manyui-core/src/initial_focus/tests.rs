// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    Align, Choice, Column, LinkTarget, OnScreen, OnScreenError, PrivateView, RegionRole,
    SecretRepeat, Shading, SplitHint, TableRow,
};
use alloc::{format, string::String, vec};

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

fn tree(id: &str) -> Widget {
    Widget::Tree {
        id: id.into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        rows: Vec::new(),
        window: None,
        ancestors: Vec::new(),
        focused: None,
    }
}

fn tiles(id: &str, equivalent: &str) -> Widget {
    Widget::Tiles {
        id: id.into(),
        equivalent: equivalent.into(),
        tiles: Vec::new(),
        selected: None,
        shading: Shading::Flat,
        fallback: String::new(),
    }
}

fn entry(id: &str, enabled: bool) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: "Path".into(),
        value: "/home".into(),
        caret: 5,
        max_length: 1024,
        enabled,
        error: None,
    }
}

fn secret(id: &str) -> Widget {
    Widget::SecretEntry {
        id: id.into(),
        label: "Passphrase".into(),
        repeat: Some(SecretRepeat::First),
        length: 0,
        cursor: true,
    }
}

fn choice(id: &str, enabled: bool) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.into(),
        enabled,
    })
}

fn text(id: &str) -> Widget {
    Widget::Text {
        id: id.into(),
        text: id.into(),
    }
}

fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
    Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    }
}

/// FileManager's browser (MUI-075 §1): a path bar, the places, the files
/// and a preview, then a status footer.
fn browser() -> Document {
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path", true)]),
            group("places", "Places", vec![table("place-list", &["home"])]),
            group(
                "files",
                "Files",
                vec![table("file-list", &["a1", "b7"]), choice("open", true)],
            ),
            group(
                "preview",
                "Preview",
                vec![
                    text("details"),
                    Widget::Link {
                        id: "help".into(),
                        label: "Help".into(),
                        target: LinkTarget::Route("help".into()),
                    },
                    entry("note", false),
                    choice("share", false),
                ],
            ),
        ],
    );
    Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_footer(vec![text("status")])
        .unwrap()
}

const ROLES: [(&str, RegionRole); 4] = [
    ("bar", RegionRole::Toolbar),
    ("places", RegionRole::Navigation),
    ("files", RegionRole::Main),
    ("preview", RegionRole::Aside),
];

fn marked() -> Document {
    browser().with_regions(&ROLES).unwrap()
}

fn collapsed() -> SplitHint {
    SplitHint {
        collapsed: true,
        ..SplitHint::default()
    }
}

fn refused(widget: &str, problem: InitialFocusProblem) -> Result<Document, DocumentError> {
    Err(DocumentError::InitialFocus {
        widget: widget.into(),
        problem,
    })
}

/// IF-02: without the mark, nothing changes: no initial focus, nothing in
/// `Debug`, and equal documents stay equal.
#[test]
fn a_document_without_the_mark_is_unchanged() {
    let plain = marked();
    assert_eq!(plain.initial_focus(), None);
    assert!(!format!("{plain:?}").contains("initial_focus"));
    assert_eq!(plain, marked());
    assert_eq!(plain.first_focus(), Some("file-list"));
}

/// IF-04, IF-05, IF-06: the zones a host may name, the places' table in
/// `Navigation` first among them. The mark is kept, shown in `Debug`, and
/// makes the document differ from the same one without it.
#[test]
fn a_zone_is_accepted_and_kept() {
    for id in ["place-list", "file-list", "path", "open"] {
        let document = marked().with_initial_focus(id).unwrap();
        assert_eq!(document.initial_focus(), Some(id));
        assert!(format!("{document:?}").contains(&format!("initial_focus: \"{id}\"")));
        assert_ne!(document, marked());
        // `first_focus()` is unchanged: the mark comes before it.
        assert_eq!(document.first_focus(), Some("file-list"));
    }
    // On a screen without regions too.
    let plain = browser().with_initial_focus("place-list").unwrap();
    assert_eq!(plain.initial_focus(), Some("place-list"));
}

/// IF-07: setting the mark again replaces it.
#[test]
fn setting_the_mark_again_replaces_it() {
    let document = marked()
        .with_initial_focus("place-list")
        .unwrap()
        .with_initial_focus("open")
        .unwrap();
    assert_eq!(document.initial_focus(), Some("open"));
    assert_eq!(document, marked().with_initial_focus("open").unwrap());
}

/// IF-06: a tree, table or tiles holding no row or tile is a zone, and is
/// accepted, never refused nor replaced.
#[test]
fn an_empty_collection_is_accepted() {
    let root = group(
        "root",
        "",
        vec![
            group(
                "places",
                "Places",
                vec![tree("place-tree"), table("servers", &[])],
            ),
            group(
                "files",
                "Files",
                vec![table("file-list", &[]), tiles("map", "file-list")],
            ),
        ],
    );
    let roles = [
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
    ];
    let document = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&roles)
        .unwrap();
    for id in ["place-tree", "servers", "file-list", "map"] {
        let marked = document.clone().with_initial_focus(id).unwrap();
        assert_eq!(marked.initial_focus(), Some(id));
    }
}

/// IF-04: an ID naming no widget, or a widget that is not a focus zone: a
/// group, a region included, a text, a link, and a secret entry, which is
/// no zone until MUI-073 makes it one (`initial-focus.widget`).
#[test]
fn what_is_not_a_zone_is_refused() {
    for id in [
        "nowhere", "", "root", "places", "files", "details", "help", "status",
    ] {
        assert_eq!(
            marked().with_initial_focus(id),
            refused(id, InitialFocusProblem::Widget),
            "{id}"
        );
    }
    let root = group("root", "", vec![secret("passphrase"), choice("ok", true)]);
    let secret = Document::new("unlock".into(), "Unlock".into(), root).unwrap();
    assert_eq!(
        secret.with_initial_focus("passphrase"),
        refused("passphrase", InitialFocusProblem::Widget)
    );
}

/// IF-05: a disabled text entry or choice (`initial-focus.disabled`).
#[test]
fn a_disabled_zone_is_refused() {
    for id in ["note", "share"] {
        assert_eq!(
            marked().with_initial_focus(id),
            refused(id, InitialFocusProblem::Disabled),
            "{id}"
        );
    }
}

/// IF-06a: a zone in a region the person collapsed is refused, whichever
/// of the mark and the split hint comes first; a region that is not
/// collapsed, or another region collapsed, leaves it.
#[test]
fn a_zone_in_a_region_the_person_collapsed_is_refused() {
    assert_eq!(
        marked()
            .with_split_hint("places", collapsed())
            .unwrap()
            .with_initial_focus("place-list"),
        refused("place-list", InitialFocusProblem::Collapsed)
    );
    assert_eq!(
        marked()
            .with_initial_focus("place-list")
            .unwrap()
            .with_split_hint("places", collapsed()),
        refused("place-list", InitialFocusProblem::Collapsed)
    );
    // Not collapsed: a width only.
    let wide = SplitHint {
        cells: Some(30),
        ..SplitHint::default()
    };
    let document = marked()
        .with_initial_focus("place-list")
        .unwrap()
        .with_split_hint("places", wide)
        .unwrap();
    assert_eq!(document.initial_focus(), Some("place-list"));
    // Another region collapsed.
    let document = marked()
        .with_split_hint("preview", collapsed())
        .unwrap()
        .with_initial_focus("place-list")
        .unwrap()
        .with_split_hint("places", wide)
        .unwrap();
    assert_eq!(document.initial_focus(), Some("place-list"));
}

/// IF-07: every later builder that adds or replaces widgets checks the mark
/// again, so that no order of calls gives an invalid one: a footer that
/// replaces the entry named, and the region marks.
#[test]
fn later_builders_check_the_mark_again() {
    let root = group("root", "", vec![table("file-list", &["a1"])]);
    let document = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_footer(vec![entry("search", true)])
        .unwrap()
        .with_initial_focus("search")
        .unwrap();
    assert_eq!(document.initial_focus(), Some("search"));
    // The footer replaced: the entry named is gone.
    assert_eq!(
        document.clone().with_footer(vec![text("status")]),
        refused("search", InitialFocusProblem::Widget)
    );
    // Replaced by a disabled one.
    assert_eq!(
        document.clone().with_footer(vec![entry("search", false)]),
        refused("search", InitialFocusProblem::Disabled)
    );
    // Kept by a footer that holds it.
    let kept = document.with_footer(vec![entry("search", true)]).unwrap();
    assert_eq!(kept.initial_focus(), Some("search"));
    // The body's mark through the footer and the regions.
    let document = browser()
        .with_initial_focus("place-list")
        .unwrap()
        .with_footer(vec![text("count")])
        .unwrap()
        .with_regions(&ROLES)
        .unwrap();
    assert_eq!(document.initial_focus(), Some("place-list"));
}

/// IF-08: a private view carries no initial focus.
#[test]
fn a_private_view_refuses_the_mark() {
    let root = group(
        "root",
        "",
        vec![Widget::Slot { id: "key".into() }, choice("done", true)],
    );
    let document = Document::new("recovery".into(), "Recovery key".into(), root)
        .unwrap()
        .with_initial_focus("done")
        .unwrap();
    let slots = vec![("key".into(), OnScreen::text("ABCD-EFGH".into()))];
    assert_eq!(
        PrivateView::new(document, slots).err(),
        Some(OnScreenError::InitialFocusInPrivateView {
            widget: "done".into()
        })
    );
    // The same view without the mark is accepted, its focused choice the
    // renderer's own.
    let root = group(
        "root",
        "",
        vec![Widget::Slot { id: "key".into() }, choice("done", true)],
    );
    let plain = Document::new("recovery".into(), "Recovery key".into(), root).unwrap();
    let slots = vec![("key".into(), OnScreen::text("ABCD-EFGH".into()))];
    assert!(PrivateView::new(plain, slots).is_ok());
}

/// `Debug` of the error shortens a long ID, as every widget error does.
#[test]
fn the_error_names_the_widget_and_the_problem() {
    let long = "x".repeat(100);
    let error = marked().with_initial_focus(&long).unwrap_err();
    let shown = format!("{error:?}");
    assert!(
        shown.starts_with("InitialFocus { widget: \"xxxx"),
        "{shown}"
    );
    assert!(shown.contains("(100 bytes)"), "{shown}");
    assert!(shown.ends_with("problem: Widget }"), "{shown}");
}
