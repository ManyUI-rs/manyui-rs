// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    Align, Choice, Column, DocumentError, OnScreen, OnScreenError, PrivateView, SecretRepeat,
    TableRow,
};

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

fn document(root: Widget) -> Document {
    Document::new("browser".into(), "Home".into(), root).unwrap()
}

/// FileManager's screen: a path bar, places, files holding `files` and a
/// preview, in that order, then a status footer.
fn browser_with(files: Vec<Widget>) -> Document {
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path", true)]),
            group("places", "Places", vec![table("place-list", &["home"])]),
            group("files", "Files", files),
            group("preview", "Preview", vec![text("details")]),
        ],
    );
    document(root)
        .with_revision(3)
        .with_footer(vec![text("status")])
        .unwrap()
}

fn browser() -> Document {
    browser_with(vec![table("file-list", &["a1", "b7"])])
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

fn region_error(widget: &str, problem: RegionProblem) -> Result<Document, DocumentError> {
    Err(DocumentError::InvalidRegion {
        widget: widget.into(),
        problem,
    })
}

fn split_error(widget: &str, problem: SplitProblem) -> Result<Document, DocumentError> {
    Err(DocumentError::InvalidSplit {
        widget: widget.into(),
        problem,
    })
}

fn ids<T>(marks: &[(String, T)]) -> Vec<&str> {
    marks.iter().map(|(id, _)| id.as_str()).collect()
}

fn pixels(width: u16) -> SplitHint {
    SplitHint {
        pixels: Some(width),
        ..SplitHint::default()
    }
}

/// LR-02: without regions, nothing changes; the marks are empty and absent
/// from `Debug`.
#[test]
fn a_document_without_regions_is_unchanged() {
    let plain = browser();
    assert!(plain.regions().is_empty());
    assert!(plain.split_hints().is_empty());
    assert_eq!(plain.region("files"), None);
    assert_eq!(plain.first_focus(), None);
    let debug = format!("{plain:?}");
    assert!(!debug.contains("regions"), "{debug}");
    assert!(!debug.contains("splits"), "{debug}");
    assert!(debug.ends_with("revision: 3 }"), "{debug}");
    // An empty list marks nothing.
    assert_eq!(plain.clone().with_regions(&[]).unwrap(), plain);
    assert_ne!(marked(), plain);
}

#[test]
fn regions_are_kept_in_order_and_shown_only_when_set() {
    let marked = marked();
    assert_eq!(marked.region("bar"), Some(RegionRole::Toolbar));
    assert_eq!(marked.region("places"), Some(RegionRole::Navigation));
    assert_eq!(marked.region("files"), Some(RegionRole::Main));
    assert_eq!(marked.region("preview"), Some(RegionRole::Aside));
    assert_eq!(marked.region("root"), None);
    assert_eq!(marked.region("file-list"), None);
    let groups = ids(marked.regions());
    assert_eq!(groups, ["bar", "places", "files", "preview"]);
    // The order given is kept, and two documents are equal only with the
    // same marks in the same order.
    let reversed: Vec<(&str, RegionRole)> = ROLES.iter().rev().copied().collect();
    let other = browser().with_regions(&reversed).unwrap();
    assert_eq!(other.regions()[0].0, "preview");
    assert_ne!(other, marked);
    let debug = format!("{marked:?}");
    let start = r#"regions: [("bar", Toolbar), ("places", Navigation), "#;
    let end = r#"("files", Main), ("preview", Aside)] }"#;
    assert!(debug.contains(start), "{debug}");
    assert!(debug.ends_with(end), "{debug}");
    // A screen of `Main` alone is allowed.
    let root = group("root", "", vec![group("files", "Files", vec![text("t")])]);
    let alone = document(root).with_regions(&ROLES[2..3]);
    assert!(alone.is_ok());
}

/// LR-04: a region is a group directly under the root group.
#[test]
fn a_region_is_a_group_under_the_root_group() {
    let nested = browser_with(vec![group("inner", "Inner", vec![text("t")])]);
    let mut roles = ROLES.to_vec();
    roles.push(("inner", RegionRole::Aside));
    assert_eq!(
        nested.with_regions(&roles),
        region_error("inner", RegionProblem::Place)
    );
    for target in ["root", "path", "status", "nothing"] {
        let mut roles = ROLES;
        roles[0].0 = target;
        assert_eq!(
            browser().with_regions(&roles),
            region_error(target, RegionProblem::Place)
        );
    }
    // A child of the root group that is not a group.
    let children = vec![text("loose"), group("g", "G", Vec::new())];
    let loose = document(group("root", "", children));
    let main = [("loose", RegionRole::Main)];
    assert_eq!(
        loose.with_regions(&main),
        region_error("loose", RegionProblem::Place)
    );
    // A root that is not a group has no region.
    let main = [("t", RegionRole::Main)];
    assert_eq!(
        document(text("t")).with_regions(&main),
        region_error("t", RegionProblem::Place)
    );
}

/// LR-05: every child of the root group is a region, exactly one is
/// `Main`, and each role appears once.
#[test]
fn regions_cover_the_root_group_with_one_main() {
    assert_eq!(
        browser().with_regions(&ROLES[..3]),
        region_error("preview", RegionProblem::Main)
    );
    let mut toolbars = ROLES;
    toolbars[3].1 = RegionRole::Toolbar;
    assert_eq!(
        browser().with_regions(&toolbars),
        region_error("preview", RegionProblem::Duplicate)
    );
    let mut two_mains = ROLES;
    two_mains[3].1 = RegionRole::Main;
    assert_eq!(
        browser().with_regions(&two_mains),
        region_error("preview", RegionProblem::Duplicate)
    );
    let sides = vec![group("a", "A", Vec::new()), group("b", "B", Vec::new())];
    let roles = [("a", RegionRole::Navigation), ("b", RegionRole::Aside)];
    assert_eq!(
        document(group("root", "", sides)).with_regions(&roles),
        region_error("root", RegionProblem::Main)
    );
}

#[test]
fn a_group_is_marked_once_and_regions_once() {
    let mut roles = ROLES.to_vec();
    roles.push(("files", RegionRole::Main));
    assert_eq!(
        browser().with_regions(&roles),
        region_error("files", RegionProblem::Repeated)
    );
    let empty: &[(&str, RegionRole)] = &[];
    for again in [&ROLES[..], empty] {
        assert_eq!(
            marked().with_regions(again),
            region_error("bar", RegionProblem::Repeated)
        );
    }
}

/// LR-06: the label names the landmark.
#[test]
fn a_region_has_a_label() {
    let files = group("files", "", vec![table("file-list", &["a1"])]);
    let unnamed = document(group("root", "", vec![files]));
    assert_eq!(
        unnamed.with_regions(&ROLES[2..3]),
        region_error("files", RegionProblem::Label)
    );
}

/// LR-36: a secret entry is in `Main` or the footer only.
#[test]
fn a_secret_entry_is_in_main_or_the_footer() {
    let secret = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: Some(SecretRepeat::First),
        length: 0,
        cursor: true,
    };
    let in_main = browser_with(vec![group("deep", "", vec![secret.clone()])]);
    assert!(in_main.with_regions(&ROLES).is_ok());
    let in_footer = browser().with_footer(vec![secret.clone()]).unwrap();
    assert!(in_footer.with_regions(&ROLES).is_ok());
    let places = group("places", "Places", vec![group("g", "", vec![secret])]);
    let files = group("files", "Files", vec![text("t")]);
    let root = group("root", "", vec![places, files]);
    assert_eq!(
        document(root).with_regions(&ROLES[1..3]),
        region_error("places", RegionProblem::Secret)
    );
}

/// LR-15a: a screen seen whole is never split, whichever mark comes first.
#[test]
fn a_full_view_document_has_no_region() {
    let full = browser().with_requires_full_view().unwrap();
    assert_eq!(
        full.with_regions(&ROLES),
        region_error("bar", RegionProblem::FullView)
    );
    assert_eq!(
        marked().with_requires_full_view(),
        region_error("bar", RegionProblem::FullView)
    );
}

/// LR-35: a private view holds no region.
#[test]
fn a_private_view_has_no_region() {
    let slot = Widget::Slot { id: "key".into() };
    let root = group("root", "", vec![group("files", "Files", vec![slot])]);
    let marked = document(root).with_regions(&ROLES[2..3]).unwrap();
    let content = vec![("key".into(), OnScreen::text("ABCD-EFGH".into()))];
    let refused = OnScreenError::RegionInPrivateView {
        widget: "files".into(),
    };
    assert_eq!(PrivateView::new(marked, content).unwrap_err(), refused);
}

/// LR-07: hints name `Navigation` or `Aside`, with widths of at least 1.
#[test]
fn split_hints_name_a_sidebar() {
    let hint = SplitHint {
        pixels: Some(220),
        cells: Some(24),
        collapsed: false,
    };
    let hinted = marked()
        .with_split_hint("places", hint)
        .unwrap()
        .with_split_hint("preview", SplitHint::default())
        .unwrap();
    assert_eq!(hinted.split_hint("places"), Some(hint));
    assert_eq!(hinted.split_hint("preview"), Some(SplitHint::default()));
    assert_eq!(hinted.split_hint("files"), None);
    assert_eq!(ids(hinted.split_hints()), ["places", "preview"]);
    let debug = format!("{hinted:?}");
    let shown = r#"splits: [("places", SplitHint {"#;
    assert!(debug.contains(shown), "{debug}");
    assert!(!format!("{:?}", marked()).contains("splits"));
    for group in ["files", "bar", "file-list", "nothing"] {
        assert_eq!(
            marked().with_split_hint(group, pixels(220)),
            split_error(group, SplitProblem::Region)
        );
    }
    // Only once regions are marked.
    assert_eq!(
        browser().with_split_hint("places", pixels(220)),
        split_error("places", SplitProblem::Region)
    );
    let cells = SplitHint {
        cells: Some(0),
        ..SplitHint::default()
    };
    for zero in [pixels(0), cells] {
        assert_eq!(
            marked().with_split_hint("places", zero),
            split_error("places", SplitProblem::Extent)
        );
    }
    assert_eq!(
        hinted.with_split_hint("places", hint),
        split_error("places", SplitProblem::Repeated)
    );
    for width in [1, u16::MAX] {
        let hinted = marked().with_split_hint("places", pixels(width));
        assert!(hinted.is_ok(), "{width}");
    }
}

#[test]
fn only_navigation_and_aside_take_a_split() {
    assert!(RegionRole::Navigation.takes_split());
    assert!(RegionRole::Aside.takes_split());
    assert!(!RegionRole::Main.takes_split());
    assert!(!RegionRole::Toolbar.takes_split());
}

fn split(revision: Option<u64>, region: &str, pixels: u16) -> SplitIntent {
    SplitIntent {
        screen_id: "browser".into(),
        revision,
        region: region.into(),
        pixels,
        collapsed: false,
    }
}

/// LR-27: a split changes no decision, so an older revision passes.
#[test]
fn a_split_intent_is_checked_but_never_stale_on_its_screen() {
    let shown = marked();
    let check = |intent: SplitIntent| shown.check_split_intent(&intent);
    for revision in [Some(3), Some(2), Some(0), None] {
        assert_eq!(check(split(revision, "places", 220)), Ok(()));
    }
    let collapsed = SplitIntent {
        collapsed: true,
        ..split(Some(3), "preview", 1)
    };
    assert_eq!(check(collapsed), Ok(()));
    // A revision this document cannot follow.
    let later = check(split(Some(4), "places", 220));
    assert_eq!(later, Err(IntentError::StaleRevision));
    let root = shown.root().clone();
    let fresh = document(root).with_regions(&ROLES).unwrap();
    let made = |revision| fresh.check_split_intent(&split(revision, "places", 9));
    assert_eq!(made(Some(0)), Err(IntentError::StaleRevision));
    assert_eq!(made(None), Ok(()));
    let other = SplitIntent {
        screen_id: "settings".into(),
        ..split(Some(3), "places", 220)
    };
    assert_eq!(check(other), Err(IntentError::StaleScreen));
    for region in ["nothing", "file-list", "root"] {
        let unknown = check(split(Some(3), region, 220));
        assert_eq!(unknown, Err(IntentError::UnknownWidget), "{region}");
    }
    let request = split(Some(3), "places", 220);
    let plain = browser().check_split_intent(&request);
    assert_eq!(plain, Err(IntentError::UnknownWidget));
    for region in ["files", "bar"] {
        let fixed = check(split(Some(3), region, 220));
        assert_eq!(fixed, Err(IntentError::UnsupportedAction), "{region}");
    }
    let zero = check(split(Some(3), "places", 0));
    assert_eq!(zero, Err(IntentError::InvalidWidth));
}

/// LR-17: the first focus is `Main`'s, not the path bar that comes first.
#[test]
fn the_first_focus_is_in_main() {
    assert_eq!(marked().first_focus(), Some("file-list"));
    // A tree, table or tiles first, then an enabled entry, then an enabled
    // choice, whatever their order in `Main`.
    let files = vec![
        choice("off", false),
        choice("open", true),
        entry("disabled", false),
        group("g", "", vec![entry("name", true)]),
        table("file-list", &["a1"]),
    ];
    let first = |files: &[Widget]| {
        let document = browser_with(files.to_vec());
        let marked = document.with_regions(&ROLES).unwrap();
        marked.first_focus().map(str::to_owned)
    };
    assert_eq!(first(&files).as_deref(), Some("file-list"));
    assert_eq!(first(&files[..4]).as_deref(), Some("name"));
    assert_eq!(first(&files[..3]).as_deref(), Some("open"));
    // Nothing to focus in `Main`: the renderer keeps its own first focus.
    assert_eq!(first(&[text("empty")]), None);
    assert_eq!(first(&files[..1]), None);
}
