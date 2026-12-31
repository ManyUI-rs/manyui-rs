// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The initial focus chosen by the host (MUI-075) in the TUI: a new screen
//! starts on it (IF-11, IF-25), the region holding it is shown and active
//! (IF-16, IF-17), a revision never moves the focus to it (IF-12), and a
//! key acts there only once a frame has shown it (IF-19, IF-32).
use super::*;
use manyui_core::{Align, Choice, Column, RegionRole, Select, SplitHint, TableRow};
use ratatui::{backend::TestBackend, buffer::Buffer, style::Modifier, Terminal};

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

fn entry(id: &str, label: &str) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: label.into(),
        value: "/home".into(),
        caret: 5,
        max_length: 1024,
        enabled: true,
        error: None,
    }
}

fn choice(id: &str) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled: true,
    })
}

fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
    Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    }
}

const ROLES: [(&str, RegionRole); 4] = [
    ("bar", RegionRole::Toolbar),
    ("places", RegionRole::Navigation),
    ("files", RegionRole::Main),
    ("preview", RegionRole::Aside),
];

/// FileManager's browser, screen instance `screen`: a path bar, the places
/// with `places` and their `focused` row, the files, and a preview with a
/// Share choice.
fn browser_with(screen: &str, places: &[&str], focused: Option<&str>) -> Document {
    let preview = Widget::Text {
        id: "details".into(),
        text: "a1: 4 KiB".into(),
    };
    let status = Widget::Text {
        id: "status".into(),
        text: "2 files".into(),
    };
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path", "Path")]),
            group(
                "places",
                "Places",
                vec![table("place-list", places, focused)],
            ),
            group(
                "files",
                "Files",
                vec![table("file-list", &["a1", "b7"], None)],
            ),
            group("preview", "Preview", vec![preview, choice("share")]),
        ],
    );
    Document::new(screen.into(), "Home".into(), root)
        .unwrap()
        .with_revision(1)
        .with_footer(vec![status])
        .unwrap()
        .with_regions(&ROLES)
        .unwrap()
}

fn browser(screen: &str) -> Document {
    browser_with(screen, &["home", "server-1", "server-2"], Some("server-2"))
}

/// "Forget Server?", the question between the two browsers.
fn question() -> Document {
    let root = group(
        "root",
        "",
        vec![
            Widget::Text {
                id: "text".into(),
                text: "Forget server-1?".into(),
            },
            choice("cancel"),
            choice("forget"),
        ],
    );
    Document::new("forget-1".into(), "Forget Server?".into(), root)
        .unwrap()
        .with_initial_focus("cancel")
        .unwrap()
}

fn frame_at(
    c: &mut DocumentController,
    doc: &Document,
    width: u16,
    height: u16,
) -> (Result<PageInfo, RenderError>, Buffer) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut result = Err(RenderError::AreaTooSmall);
    terminal
        .draw(|frame| {
            let labels = Labels::english();
            result = c.render(frame, frame.area(), doc, &labels);
        })
        .unwrap();
    (result, terminal.backend().buffer().clone())
}

/// The text of the row `y` between the frame's borders, trimmed.
fn inside(buffer: &Buffer, y: u16) -> String {
    let cells: Vec<&str> = (1..buffer.area.width - 1)
        .map(|x| buffer[(x, y)].symbol())
        .collect();
    cells.concat().trim().to_owned()
}

/// Every cell drawn in reverse video, row by row.
fn reversed(buffer: &Buffer) -> String {
    buffer
        .content
        .iter()
        .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
        .map(|cell| cell.symbol())
        .collect()
}

fn shown(buffer: &Buffer) -> String {
    buffer.content.iter().map(|cell| cell.symbol()).collect()
}

/// IF-32, FileManager's case at 80 × 24, one region at a time: back from
/// the question, the browser starts on the places, on their `focused`
/// row; the places are shown and marked, `Main` named in the region bar
/// (IF-16, IF-17). F6 then reaches `Main`'s first zone, and back.
#[test]
fn back_from_a_question_the_places_have_the_focus_at_80_columns() {
    let first = browser("browser-1");
    let c = DocumentController::new(&first);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let mut asked = DocumentController::new(&question());
    assert_eq!(asked.focused_choice(), Some("cancel"));
    frame_at(&mut asked, &question(), 80, 24).0.unwrap();
    let back = browser("browser-2")
        .with_initial_focus("place-list")
        .unwrap();
    let mut c = DocumentController::new(&back);
    assert_eq!(c.focused_item(), Some(("place-list", "server-2")));
    let (drawn, buffer) = frame_at(&mut c, &back, 80, 24);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(inside(&buffer, 1), "Location");
    assert_eq!(inside(&buffer, 3), "[Places]");
    assert_eq!(inside(&buffer, 21), "F6 Files | Preview");
    assert!(reversed(&buffer).contains("[Places]"));
    assert!(reversed(&buffer).contains("server-2"));
    // F6: `Main`'s first zone, its row the controller's default.
    c.handle(&back, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let (_, buffer) = frame_at(&mut c, &back, 80, 24);
    assert_eq!(inside(&buffer, 3), "[Files]");
    assert_eq!(inside(&buffer, 21), "F6 Places | Preview");
    // Shift+F6: back to the row the places kept (LR-19).
    c.handle(&back, DocumentKey::PreviousRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("place-list", "server-2")));
}

/// IF-32 at 120 × 40, side by side: the places' title is marked, `Main`
/// drawn beside them, and F6 reaches `Main`'s first zone.
#[test]
fn back_from_a_question_the_places_are_marked_side_by_side() {
    let back = browser("browser-2")
        .with_initial_focus("place-list")
        .unwrap();
    let mut c = DocumentController::new(&back);
    let (drawn, buffer) = frame_at(&mut c, &back, 120, 40);
    assert!(drawn.is_ok(), "{drawn:?}");
    let title: String = (0..120).map(|x| buffer[(x, 3)].symbol()).collect();
    assert!(title.contains("[Places]"), "{title}");
    assert!(
        title.contains("Files") && !title.contains("[Files]"),
        "{title}"
    );
    let marked: String = (0..120)
        .map(|x| &buffer[(x, 3)])
        .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
        .map(|cell| cell.symbol())
        .collect();
    assert_eq!(marked, "[Places]");
    c.handle(&back, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let (_, buffer) = frame_at(&mut c, &back, 120, 40);
    let title: String = (0..120).map(|x| buffer[(x, 3)].symbol()).collect();
    assert!(title.contains("[Files]"), "{title}");
}

/// IF-02: the same browser without the mark starts in `Main`, as before,
/// and draws the same frame as before at both sizes.
#[test]
fn without_the_mark_the_first_focus_is_unchanged() {
    let plain = browser("browser-2");
    let mut c = DocumentController::new(&plain);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let (_, buffer) = frame_at(&mut c, &plain, 80, 24);
    assert_eq!(inside(&buffer, 3), "[Files]");
    // A mark naming `Main`'s first zone draws exactly that frame.
    let same = plain.clone().with_initial_focus("file-list").unwrap();
    let mut marked = DocumentController::new(&same);
    for (width, height) in [(80, 24), (120, 40), (60, 24)] {
        let (_, before) = frame_at(&mut c, &plain, width, height);
        let (_, after) = frame_at(&mut marked, &same, width, height);
        assert_eq!(before, after, "{width} × {height}");
    }
}

/// IF-32: an initial focus on the path bar's entry, in `Toolbar`: the
/// entry has the focus and the cursor, `Main` is drawn below it.
#[test]
fn an_entry_in_the_toolbar_takes_the_focus() {
    let doc = browser("browser-2").with_initial_focus("path").unwrap();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_entry(), Some("path"));
    assert_eq!(c.focused_item(), None);
    let (drawn, buffer) = frame_at(&mut c, &doc, 80, 24);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(inside(&buffer, 1), "[Location]");
    assert_eq!(inside(&buffer, 3), "Files");
    // Typed text goes to the entry once the frame has shown it.
    let edit = DocumentKey::Edit(TextEdit::Insert("x".into()));
    assert!(matches!(c.handle(&doc, edit), Ok(Outcome::Entry(_))));
}

/// IF-32, IF-16: an initial focus on a choice in `Aside`, which the
/// renderer collapses for lack of room: shown for the focus, one at a
/// time at 80 columns and side by side where `Aside` would not fit.
#[test]
fn a_choice_in_a_region_collapsed_for_room_is_shown() {
    let wide = SplitHint {
        cells: Some(40),
        ..SplitHint::default()
    };
    let plain = browser("browser-2")
        .with_split_hint("preview", wide)
        .unwrap();
    let mut c = DocumentController::new(&plain);
    let (_, buffer) = frame_at(&mut c, &plain, 100, 30);
    assert!(shown(&buffer).contains("F6 Preview"), "{}", shown(&buffer));
    let doc = plain.with_initial_focus("share").unwrap();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_choice(), Some("share"));
    let (drawn, buffer) = frame_at(&mut c, &doc, 100, 30);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert!(text.contains("[Preview]"), "{text}");
    assert!(text.contains("4 KiB"), "{text}");
    assert!(text.contains("F6 Places"), "{text}");
    // One at a time.
    let mut c = DocumentController::new(&doc);
    let (_, buffer) = frame_at(&mut c, &doc, 80, 24);
    assert_eq!(inside(&buffer, 3), "[Preview]");
    assert_eq!(inside(&buffer, 21), "F6 Places | Files");
    let enter = c.handle(&doc, DocumentKey::Activate);
    assert_eq!(
        enter,
        Ok(Outcome::Select(Select {
            screen_id: "browser-2".into(),
            choice_id: "share".into(),
        }))
    );
}

/// IF-06, IF-32: an initial focus on an empty table, after the last server
/// was forgotten: the places have the focus, no row does, and Enter acts
/// on nothing; F6 moves on.
#[test]
fn an_empty_table_takes_the_focus_and_enter_acts_on_nothing() {
    let doc = browser_with("browser-2", &[], None)
        .with_initial_focus("place-list")
        .unwrap();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_item(), None);
    assert_eq!(c.focused_choice(), None);
    assert_eq!(c.focused_entry(), None);
    let (drawn, buffer) = frame_at(&mut c, &doc, 80, 24);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(inside(&buffer, 3), "[Places]");
    for key in [
        DocumentKey::Activate,
        DocumentKey::Next,
        DocumentKey::Previous,
    ] {
        assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
        assert_eq!(c.focused_item(), None);
        assert_eq!(c.focused_choice(), None);
    }
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    // Back to the empty places: shown again, as the focus's region.
    frame_at(&mut c, &doc, 80, 24).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    assert_eq!(c.focused_item(), None);
    let (_, buffer) = frame_at(&mut c, &doc, 80, 24);
    assert_eq!(inside(&buffer, 3), "[Places]");
}

/// IF-17: an initial focus on an entry in the footer: no region title is
/// marked, and F6 moves from the footer to the first region.
#[test]
fn an_entry_in_the_footer_marks_no_region() {
    let search = entry("search", "Search");
    let doc = browser("browser-2")
        .with_footer(vec![search])
        .unwrap()
        .with_initial_focus("search")
        .unwrap();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_entry(), Some("search"));
    let (drawn, buffer) = frame_at(&mut c, &doc, 80, 24);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    for title in ["[Location]", "[Places]", "[Files]", "[Preview]"] {
        assert!(!text.contains(title), "{text}");
    }
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
}

/// IF-12: a revision of the screen on display, with the mark changed,
/// removed or kept, never moves the focus.
#[test]
fn a_revision_never_moves_the_focus_to_the_mark() {
    let doc = browser("browser-2")
        .with_initial_focus("place-list")
        .unwrap();
    let mut c = DocumentController::new(&doc);
    frame_at(&mut c, &doc, 80, 24).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    frame_at(&mut c, &doc, 80, 24).0.unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    for (revision, mark) in [(2, Some("path")), (3, None), (4, Some("place-list"))] {
        let next = browser("browser-2").with_revision(revision);
        let next = match mark {
            Some(id) => next.with_initial_focus(id).unwrap(),
            None => next,
        };
        let (drawn, buffer) = frame_at(&mut c, &next, 80, 24);
        assert!(drawn.is_ok(), "{drawn:?}");
        assert_eq!(c.focused_item(), Some(("file-list", "a1")), "{revision}");
        assert_eq!(inside(&buffer, 3), "[Files]");
    }
}

/// IF-19: arriving on the mark gives nothing, and Enter acts on it only
/// once a frame has shown it, on a screen with regions or without.
#[test]
fn enter_acts_on_the_mark_only_once_drawn() {
    let doc = browser("browser-2").with_initial_focus("share").unwrap();
    let question = question();
    for doc in [doc, question] {
        let mut c = DocumentController::new(&doc);
        let focused = c.focused_choice().unwrap().to_owned();
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), Some(focused.as_str()));
        frame_at(&mut c, &doc, 80, 24).0.unwrap();
        assert_eq!(
            c.handle(&doc, DocumentKey::Activate),
            Ok(Outcome::Select(Select {
                screen_id: doc.screen_id().into(),
                choice_id: focused,
            }))
        );
    }
}

/// IF-11: on a screen without regions, the mark comes before the
/// renderer's own first focus, the first list.
#[test]
fn without_regions_the_mark_comes_first() {
    let root = group(
        "root",
        "",
        vec![
            table("disks", &["sda", "sdb"], Some("sdb")),
            table("parts", &["sda1"], None),
            choice("next"),
        ],
    );
    let plain = Document::new("disks".into(), "Disks".into(), root).unwrap();
    assert_eq!(
        DocumentController::new(&plain).focused_item(),
        Some(("disks", "sdb"))
    );
    let doc = plain.clone().with_initial_focus("parts").unwrap();
    assert_eq!(
        DocumentController::new(&doc).focused_item(),
        Some(("parts", "sda1"))
    );
    let doc = plain.with_initial_focus("next").unwrap();
    let c = DocumentController::new(&doc);
    assert_eq!(c.focused_choice(), Some("next"));
    assert_eq!(c.focused_item(), None);
}

/// MUI-070 LR-21, LR-25: a focused collection that holds nothing marks
/// its own region, on a document without the mark too: `Main`'s empty
/// table draws its title `[Files]`, one at a time and side by side.
#[test]
fn an_empty_collection_marks_its_region_without_the_mark() {
    let root = group(
        "root",
        "",
        vec![
            group(
                "places",
                "Places",
                vec![table("place-list", &["home"], None)],
            ),
            group("files", "Files", vec![table("file-list", &[], None)]),
        ],
    );
    let roles = [
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
    ];
    let doc = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&roles)
        .unwrap();
    assert_eq!(doc.initial_focus(), None);
    for (width, height) in [(80, 24), (120, 40)] {
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_item(), None);
        let (drawn, buffer) = frame_at(&mut c, &doc, width, height);
        assert!(drawn.is_ok(), "{drawn:?}");
        assert!(shown(&buffer).contains("[Files]"), "{width} × {height}");
        assert!(reversed(&buffer).contains("[Files]"), "{width} × {height}");
    }
}
