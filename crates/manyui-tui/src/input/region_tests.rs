// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Layout regions in the TUI (MUI-070): stacked below 80 columns, as their
//! groups always were (LR-14), one at a time from 80 and side by side from
//! 100 (§4), the region bar (LR-12), F6 and Tab between regions (LR-18 to
//! LR-23), and the first focus in `Main` (LR-17).
use super::*;
use manyui_core::{Align, Choice, Column, Direction, RegionRole, SplitHint, TableRow};
use ratatui::{
    backend::TestBackend,
    buffer::{Buffer, Cell},
    style::Modifier,
    Terminal,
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

/// FileManager's screen without regions: a path bar, places, files and a
/// preview, then a status footer.
fn browser() -> Document {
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
            group("bar", "Location", vec![entry("path")]),
            group("places", "Places", vec![table("place-list", &["home"])]),
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            group("preview", "Preview", vec![preview]),
        ],
    );
    Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_footer(vec![status])
        .unwrap()
}

const ROLES: [(&str, RegionRole); 4] = [
    ("bar", RegionRole::Toolbar),
    ("places", RegionRole::Navigation),
    ("files", RegionRole::Main),
    ("preview", RegionRole::Aside),
];

/// `doc` drawn by `c` at 80 × 24: what it gives and what the terminal
/// shows.
fn frame(c: &mut DocumentController, doc: &Document) -> (Result<PageInfo, RenderError>, Buffer) {
    frame_at(c, doc, 80, 24)
}

/// `doc` drawn by `c` in a terminal of `width` × `height`.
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

fn shown(buffer: &Buffer) -> String {
    buffer.content.iter().map(|cell| cell.symbol()).collect()
}

/// The row `y` of `buffer`, cell by cell.
fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// The cells of the row `y` drawn in reverse video.
fn reversed(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| &buffer[(x, y)])
        .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
        .map(|cell| cell.symbol())
        .collect()
}

/// The first row of `buffer` that holds `text`.
fn row_of(buffer: &Buffer, text: &str) -> Option<u16> {
    (0..buffer.area.height).find(|&y| row(buffer, y).contains(text))
}

/// LR-14: below 80 columns, the regions are drawn stacked, in document
/// order, each under its label, exactly as the same groups without marks,
/// but the title of the region that holds the focus, between brackets in
/// reverse video (LR-25).
#[test]
fn regions_are_drawn_stacked_as_their_groups() {
    let plain = browser();
    let marked = plain.clone().with_regions(&ROLES).unwrap();
    let mut before = DocumentController::new(&plain);
    let mut after = DocumentController::new(&marked);
    // Without regions, the first list has the focus, as before; with them,
    // `Main`'s list (LR-17). Move the first one there, then compare.
    assert_eq!(before.focused_item(), Some(("place-list", "home")));
    assert_eq!(after.focused_item(), Some(("file-list", "a1")));
    before.handle(&plain, DocumentKey::NextZone).unwrap();
    assert_eq!(before.focused_item(), after.focused_item());
    let (drawn, buffer) = frame_at(&mut after, &marked, 79, 24);
    assert!(drawn.is_ok(), "{drawn:?}");
    let (drawn_before, plain_buffer) = frame_at(&mut before, &plain, 79, 24);
    assert_eq!(drawn, drawn_before);
    let files = row_of(&buffer, "[Files]").unwrap();
    for y in 0..24 {
        if y == files {
            let unmarked = row(&buffer, y).replacen("[Files]", "Files  ", 1);
            assert_eq!(unmarked, row(&plain_buffer, y));
            assert_eq!(reversed(&buffer, y), "[Files]");
            assert_eq!(reversed(&plain_buffer, y), "");
        } else {
            let cells = |buffer: &Buffer| -> Vec<Cell> {
                (0..79).map(|x| buffer[(x, y)].clone()).collect()
            };
            assert_eq!(cells(&buffer), cells(&plain_buffer), "row {y}");
        }
    }
    let text = shown(&buffer);
    let headings: Vec<usize> = ["Location", "Places", "Files", "Preview", "2 files"]
        .iter()
        .map(|heading| text.find(heading).unwrap())
        .collect();
    assert!(headings.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
}

/// LR-17: the first focus is `Main`'s first zone: a list, else an entry,
/// else a choice, rather than the region that comes first.
#[test]
fn the_first_focus_is_in_main() {
    let roles = [("bar", RegionRole::Toolbar), ("files", RegionRole::Main)];
    let screen = |bar: Widget, files: Vec<Widget>| {
        let root = group(
            "root",
            "",
            vec![
                group("bar", "Location", vec![bar]),
                group("files", "Files", files),
            ],
        );
        Document::new("browser".into(), "Home".into(), root).unwrap()
    };
    // An entry in `Main`, after the path bar's.
    let plain = screen(entry("path"), vec![entry("name")]);
    let before = DocumentController::new(&plain);
    assert_eq!(before.focused_entry(), Some("path"));
    let marked = plain.with_regions(&roles).unwrap();
    let after = DocumentController::new(&marked);
    assert_eq!(after.focused_entry(), Some("name"));
    // A choice in `Main`, after the toolbar's.
    let plain = screen(choice("up"), vec![choice("open")]);
    let before = DocumentController::new(&plain);
    assert_eq!(before.focused_choice(), Some("up"));
    let marked = plain.with_regions(&roles).unwrap();
    let after = DocumentController::new(&marked);
    assert_eq!(after.focused_choice(), Some("open"));
    assert_eq!(after.focused_entry(), None);
    // Nothing to focus in `Main`: the first zone, as without regions.
    let text = Widget::Text {
        id: "empty".into(),
        text: "Empty folder".into(),
    };
    let marked = screen(entry("path"), vec![text]).with_regions(&roles);
    let controller = DocumentController::new(&marked.unwrap());
    assert_eq!(controller.focused_entry(), Some("path"));
}

/// The screen with its regions marked.
fn marked() -> Document {
    browser().with_regions(&ROLES).unwrap()
}

/// The text of the row `y` between the frame's borders, without the
/// spaces that pad it.
fn inside(buffer: &Buffer, y: u16) -> String {
    let cells: Vec<&str> = (1..buffer.area.width - 1)
        .map(|x| buffer[(x, y)].symbol())
        .collect();
    cells.concat().trim().to_owned()
}

/// §4, LR-12, LR-21, LR-25: from 80 columns, the region that holds the
/// focus is drawn in full width under its title, marked, below the path
/// bar; the regions not drawn are named in the region bar, above the
/// footer. F6 alone reaches each region that has a focus zone, the footer
/// last, wrapping around, and the frame then shows it (LR-18a).
#[test]
fn one_region_is_drawn_at_a_time_from_80_columns() {
    let doc = marked();
    let mut c = DocumentController::new(&doc);
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert_eq!(inside(&buffer, 1), "Location");
    assert!(inside(&buffer, 2).contains("/home"), "{text}");
    assert_eq!(inside(&buffer, 3), "[Files]");
    assert_eq!(reversed(&buffer, 3), "[Files]");
    assert!(inside(&buffer, 5).contains("a1"), "{text}");
    assert_eq!(inside(&buffer, 21), "F6 Places | Preview");
    assert_eq!(inside(&buffer, 22), "2 files");
    // The regions not drawn are only named, once.
    assert_eq!(text.matches("Places").count(), 1, "{text}");
    assert_eq!(text.matches("home").count(), 1, "{text}");
    assert!(!text.contains("4 KiB"), "{text}");
    // F6 shows the preview, which holds no focus zone, read-only, since
    // the bar names it (LR-12, LR-18): nothing has the focus.
    assert_eq!(
        c.handle(&doc, DocumentKey::NextRegion),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_item(), None);
    assert_eq!(c.focused_entry(), None);
    assert_eq!(c.focused_choice(), None);
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(inside(&buffer, 1), "Location");
    assert_eq!(inside(&buffer, 3), "[Preview]");
    assert_eq!(reversed(&buffer, 3), "[Preview]");
    assert_eq!(inside(&buffer, 4), "a1: 4 KiB");
    assert_eq!(inside(&buffer, 21), "F6 Places | Files");
    assert_eq!(inside(&buffer, 22), "2 files");
    // F6 again skips the footer, which holds no focus zone and is drawn,
    // to the path bar, drawn above the region shown (LR-16).
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(inside(&buffer, 1), "[Location]");
    assert_eq!(reversed(&buffer, 1), "[Location]");
    assert_eq!(inside(&buffer, 3), "Preview");
    assert_eq!(reversed(&buffer, 3), "");
    assert_eq!(inside(&buffer, 21), "F6 Places | Files");
    // F6 again: the places, in full width; `Main` is named in the bar.
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(inside(&buffer, 1), "Location");
    assert_eq!(inside(&buffer, 3), "[Places]");
    assert_eq!(inside(&buffer, 21), "F6 Files | Preview");
    // F6 again: back to the row that had the focus in `Main` (LR-19).
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let (_, buffer) = frame(&mut c, &doc);
    assert_eq!(inside(&buffer, 3), "[Files]");
    // Shift+F6, where it is received, goes back.
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
}

/// LR-20, LR-22: F6 moves the focus only, and until a frame has shown
/// the region it moved to, a key that would act there acts on nothing, but
/// a relative edit to a text entry the person's move reached, which is
/// sent at once (MUI-061 IA-18c, LR-20's exception).
#[test]
fn a_region_is_shown_before_a_key_acts_in_it() {
    let doc = marked();
    let mut c = DocumentController::new(&doc);
    frame(&mut c, &doc).0.unwrap();
    // The preview, read-only, the path bar, then the places.
    for _ in 0..3 {
        c.handle(&doc, DocumentKey::NextRegion).unwrap();
    }
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    // Not drawn yet: Enter gives nothing, the focus stays.
    assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    assert_eq!(c.handle(&doc, DocumentKey::Next), Ok(Outcome::Continue));
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    // In the path bar, reached by Shift+F6, a relative edit is sent at
    // once, in key order: it commits nothing (IA-18c).
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    let edit = DocumentKey::Edit(TextEdit::Insert("x".into()));
    assert!(matches!(
        c.handle(&doc, edit.clone()),
        Ok(Outcome::Entry(_))
    ));
    frame(&mut c, &doc).0.unwrap();
    assert!(matches!(c.handle(&doc, edit), Ok(Outcome::Entry(_))));
}

/// MUI-061 IA-18c, LR-19, LR-20: a focus shortcut into another region
/// moves the focus as Tab or F6 would, a region shown read-only left; the
/// region it reached is shown before a key acts there, but for a relative
/// edit of the text entry it reached, sent at once, in key order.
#[test]
fn a_focus_shortcut_reaches_another_region_as_f6_does() {
    use manyui_core::ShortcutKey;
    let to_path = Shortcut::new(ShortcutKey::Letter('l')).with_primary();
    let to_places = Shortcut::new(ShortcutKey::Letter('p')).with_alt();
    let doc = marked()
        .with_focus_shortcut("path", to_path)
        .unwrap()
        .with_focus_shortcut("place-list", to_places)
        .unwrap();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let shortcut = |c: &mut DocumentController, key| c.handle(&doc, DocumentKey::Shortcut(key));
    assert_eq!(shortcut(&mut c, to_places), Ok(Outcome::Continue));
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    // Not drawn yet: Enter gives nothing.
    assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    let (_, buffer) = frame(&mut c, &doc);
    assert!(shown(&buffer).contains("[Places]"), "{}", shown(&buffer));
    // Into the path bar: typing is sent before a frame shows it.
    assert_eq!(shortcut(&mut c, to_path), Ok(Outcome::Continue));
    assert_eq!(c.focused_entry(), Some("path"));
    let edit = DocumentKey::Edit(TextEdit::Insert("x".into()));
    assert!(matches!(c.handle(&doc, edit), Ok(Outcome::Entry(_))));
    // From a region shown read-only, the preview, too.
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    assert_eq!((c.focused_entry(), c.focused_item()), (None, None));
    assert_eq!(shortcut(&mut c, to_places), Ok(Outcome::Continue));
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
}

fn ctrl_l() -> Shortcut {
    Shortcut::new(manyui_core::ShortcutKey::Letter('l')).with_primary()
}

fn insert_x() -> DocumentKey {
    DocumentKey::Edit(TextEdit::Insert("x".into()))
}

fn is_edit(outcome: Result<Outcome, StaleScreen>) -> bool {
    matches!(outcome, Ok(Outcome::Entry(_)))
}

/// IA-18c (Installer's review of `51948ae`): the host moves the focus to
/// a choice of a region no frame shows yet, then the person's own move,
/// Shift+Tab or a focus shortcut, reaches a text entry of that same
/// region: a relative edit typed before a frame is sent, as after a move
/// into the region.
#[test]
fn the_persons_move_after_the_hosts_in_the_same_region_sends_an_edit() {
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("filter"), choice("go")]),
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
        ],
    );
    let doc = Document::new("b".into(), "H".into(), root)
        .unwrap()
        .with_regions(&[("bar", RegionRole::Navigation), ("files", RegionRole::Main)])
        .unwrap()
        .with_focus_shortcut("filter", ctrl_l())
        .unwrap();
    for key in [DocumentKey::PreviousZone, DocumentKey::Shortcut(ctrl_l())] {
        for host in [false, true] {
            let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
            frame(&mut c, &doc).0.unwrap();
            if host {
                c.set_focused_choice(&doc, Some("go")).unwrap();
                // The host's move: nothing is sent on the choice.
                assert_eq!(c.focused_choice(), Some("go"));
            }
            for _ in 0..3 {
                if c.focused_entry() != Some("filter") {
                    c.handle(&doc, key.clone()).unwrap();
                }
            }
            assert_eq!(c.focused_entry(), Some("filter"), "{key:?} {host}");
            assert!(is_edit(c.handle(&doc, insert_x())), "{key:?} {host}");
        }
    }
}

/// IA-18c, LR-20: Tab and Shift+Tab across regions are the person's own
/// moves, from a region drawn and from a region shown read-only: the
/// relative edits typed before a frame are sent, an insert, Home and End;
/// not a caret move to an offset, nor an edit of stage 2 (TA-60).
#[test]
fn tab_into_a_region_not_shown_yet_sends_the_relative_edits() {
    let doc = marked();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    // To the places, drawn, then to the path bar.
    c.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    let caret = |to| DocumentKey::Edit(TextEdit::Caret(to));
    for key in [
        insert_x(),
        DocumentKey::Edit(TextEdit::Backspace),
        caret(CaretMove::Home),
        caret(CaretMove::End),
        caret(CaretMove::Left),
        DocumentKey::Top,
        DocumentKey::Bottom,
        DocumentKey::Left,
    ] {
        assert!(is_edit(c.handle(&doc, key.clone())), "{key:?}");
    }
    for key in [
        caret(CaretMove::To(0)),
        DocumentKey::Edit(TextEdit::Undo),
        caret(CaretMove::SelectAll),
        DocumentKey::Activate,
    ] {
        assert_eq!(
            c.handle(&doc, key.clone()),
            Ok(Outcome::Continue),
            "{key:?}"
        );
    }
    // From the preview, shown read-only and drawn, Tab to the path bar.
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!((c.focused_entry(), c.focused_item()), (None, None));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    assert!(is_edit(c.handle(&doc, insert_x())));
}

/// IA-18c, LR-20: a focus the host's revision gave back, not the
/// person's move, still waits for a frame: the path bar disabled then
/// enabled again by two revisions, after the person reached it with
/// Shift+F6 and before any frame, takes no edit until drawn.
#[test]
fn a_focus_given_back_by_a_revision_takes_no_edit_before_a_frame() {
    let with_path = |revision, enabled| {
        let path = Widget::TextEntry {
            id: "path".into(),
            label: "Path".into(),
            value: "/home".into(),
            caret: 5,
            max_length: 1024,
            enabled,
            error: None,
        };
        let root = group(
            "root",
            "",
            vec![
                group("bar", "Location", vec![path]),
                group("places", "Places", vec![table("place-list", &["home"])]),
                group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            ],
        );
        Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_revision(revision)
            .with_regions(&ROLES[..3])
            .unwrap()
    };
    let doc = with_path(1, true);
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    for _ in 0..2 {
        c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    }
    assert_eq!(c.focused_entry(), Some("path"));
    // The host takes it away, then gives it back.
    c.release(&with_path(2, false)).unwrap();
    assert_eq!(c.focused_entry(), None);
    let three = with_path(3, true);
    c.release(&three).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    assert_eq!(c.handle(&three, insert_x()), Ok(Outcome::Continue));
    frame(&mut c, &three).0.unwrap();
    assert!(is_edit(c.handle(&three, insert_x())));
}

/// IA-18c, LR-18, LR-20: a region shown read-only that a revision takes
/// away sends the focus back to `Main`, the host's move, not the
/// person's: an entry there takes no edit before a frame, although the
/// person's F6 reached the region shown read-only.
#[test]
fn main_given_back_by_a_revision_takes_no_edit_before_a_frame() {
    let preview = Widget::Text {
        id: "details".into(),
        text: "a1: 4 KiB".into(),
    };
    let screen = |revision, with_preview: bool| {
        let mut children = vec![
            group("bar", "Location", vec![entry("path")]),
            group("files", "Files", vec![entry("name")]),
        ];
        let mut roles = vec![("bar", RegionRole::Toolbar), ("files", RegionRole::Main)];
        if with_preview {
            children.push(group("preview", "Preview", vec![preview.clone()]));
            roles.push(("preview", RegionRole::Aside));
        }
        Document::new("browser".into(), "Home".into(), group("root", "", children))
            .unwrap()
            .with_revision(revision)
            .with_regions(&roles)
            .unwrap()
    };
    let doc = screen(1, true);
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    assert_eq!(c.focused_entry(), Some("name"));
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), None);
    // The host takes the preview away before a frame.
    let two = screen(2, false);
    c.release(&two).unwrap();
    assert_eq!(c.focused_entry(), Some("name"));
    assert_eq!(c.handle(&two, insert_x()), Ok(Outcome::Continue));
    frame(&mut c, &two).0.unwrap();
    assert!(is_edit(c.handle(&two, insert_x())));
    // The host's focus on a choice, after the person's move and before a
    // frame, is the host's too; the person's next move sends again.
    let bar = group("bar", "Location", vec![entry("path"), choice("go")]);
    let files = group("files", "Files", vec![entry("name")]);
    let doc = Document::new(
        "browser".into(),
        "Home".into(),
        group("root", "", vec![bar, files]),
    )
    .unwrap()
    .with_revision(1)
    .with_regions(&[("bar", RegionRole::Toolbar), ("files", RegionRole::Main)])
    .unwrap();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    c.set_focused_choice(&doc, Some("go")).unwrap();
    assert_eq!(c.handle(&doc, insert_x()), Ok(Outcome::Continue));
    c.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    assert!(is_edit(c.handle(&doc, insert_x())));
}

/// TA-21, IA-18c: in a text area the person's move reached in a region
/// not shown yet, a relative edit is sent, but Home, End, Up and Down,
/// computed from the layout of a frame, wait for one that shows it, even
/// when an earlier frame laid the area out.
#[test]
fn a_computed_move_in_an_area_waits_for_the_frame() {
    let notes = Widget::TextArea {
        id: "notes".into(),
        label: "Notes".into(),
        value: "one\ntwo".into(),
        caret: 5,
        anchor: 5,
        max_length: 1000,
        max_lines: 10,
        enabled: true,
        error: None,
        marks: Vec::new(),
    };
    let root = group(
        "root",
        "",
        vec![
            group("places", "Places", vec![table("place-list", &["home"])]),
            group("files", "Files", vec![notes]),
        ],
    );
    // Without revisions, so that no edit is in flight to hold a move.
    let doc = Document::new("notes".into(), "Notes".into(), root)
        .unwrap()
        .with_regions(&[
            ("places", RegionRole::Navigation),
            ("files", RegionRole::Main),
        ])
        .unwrap();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    // Side by side: both regions drawn, the area laid out focused.
    frame_at(&mut c, &doc, 120, 40).0.unwrap();
    assert_eq!(c.focused_area(), Some("notes"));
    assert!(is_edit(c.handle(&doc, DocumentKey::Top)));
    frame_at(&mut c, &doc, 120, 40).0.unwrap();
    // Away and back before a frame.
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_area(), Some("notes"));
    for key in [
        DocumentKey::Top,
        DocumentKey::Bottom,
        DocumentKey::Previous,
        DocumentKey::Next,
    ] {
        assert_eq!(
            c.handle(&doc, key.clone()),
            Ok(Outcome::Continue),
            "{key:?}"
        );
    }
    for key in [
        insert_x(),
        DocumentKey::Left,
        DocumentKey::Edit(TextEdit::Backspace),
    ] {
        assert!(is_edit(c.handle(&doc, key.clone())), "{key:?}");
    }
}

/// LR-19, IA-18c: a focus shortcut out of a region remembers the zone it
/// left there, as F6 does: F6 back into that region reaches it, not the
/// region's first.
#[test]
fn a_focus_shortcut_out_of_a_region_remembers_its_zone() {
    let places = group(
        "places",
        "Places",
        vec![table("place-list", &["home"]), entry("find")],
    );
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path")]),
            places,
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
        ],
    );
    let doc = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&ROLES[..3])
        .unwrap()
        .with_focus_shortcut("path", ctrl_l())
        .unwrap();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    let first = (
        c.focused_entry().map(str::to_owned),
        c.focused_item().map(|(w, _)| w.to_owned()),
    );
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    let second = (
        c.focused_entry().map(str::to_owned),
        c.focused_item().map(|(w, _)| w.to_owned()),
    );
    assert_ne!(first, second);
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::Shortcut(ctrl_l())).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    let back = (
        c.focused_entry().map(str::to_owned),
        c.focused_item().map(|(w, _)| w.to_owned()),
    );
    assert_eq!(back, second);
}

/// §4, LR-07, LR-09, LR-25: from 100 columns, `Navigation`, `Main` and
/// `Aside` stand side by side, one column apart, under their titles, the
/// path bar above them; nothing is collapsed, so there is no region bar.
/// A right-to-left document mirrors the row.
#[test]
fn regions_stand_side_by_side_from_100_columns() {
    let doc = marked();
    let mut c = DocumentController::new(&doc);
    let (drawn, buffer) = frame_at(&mut c, &doc, 120, 40);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert_eq!(inside(&buffer, 1), "Location");
    // Places, 24 columns; Files, the rest; Preview, 32 columns.
    let cells: Vec<String> = (0..120)
        .map(|x| buffer[(x, 3)].symbol().to_owned())
        .collect();
    assert_eq!(cells[1..7].concat(), "Places");
    assert_eq!(cells[25], "│");
    assert_eq!(cells[26..33].concat(), "[Files]");
    assert_eq!(cells[86], "│");
    assert_eq!(cells[87..94].concat(), "Preview");
    assert_eq!(reversed(&buffer, 3), "[Files]");
    for y in 3..38 {
        assert_eq!(buffer[(25, y)].symbol(), "│", "row {y}");
        assert_eq!(buffer[(86, y)].symbol(), "│", "row {y}");
    }
    assert!(text.contains("4 KiB"), "{text}");
    assert!(!text.contains("F6 "), "{text}");
    assert_eq!(inside(&buffer, 38), "2 files");
    // Mirrored: the preview on the left, the places on the right.
    let rtl = marked().with_dir(Direction::Rtl);
    let mut c = DocumentController::new(&rtl);
    let (drawn, buffer) = frame_at(&mut c, &rtl, 120, 40);
    assert!(drawn.is_ok(), "{drawn:?}");
    for y in 3..38 {
        assert_eq!(buffer[(33, y)].symbol(), "│", "row {y}");
        assert_eq!(buffer[(94, y)].symbol(), "│", "row {y}");
    }
    let title = row(&buffer, 3);
    let preview = title.find("Preview").unwrap();
    let files = title.find("[Files]").unwrap();
    let places = title.find("Places").unwrap();
    assert!(preview < files && files < places, "{title}");
}

/// LR-07, LR-11, LR-31, LR-32: a split hint's `cells` is clamped to what
/// leaves `Main` 40 columns, `Aside` collapsing first where both sidebars
/// do not fit, and to 12 columns at least; a region the hint collapses is
/// named in the region bar, and F6 still reaches it.
#[test]
fn split_hints_are_clamped_and_collapse() {
    let hint = |cells, collapsed| SplitHint {
        pixels: None,
        cells: Some(cells),
        collapsed,
    };
    let wide = marked()
        .with_split_hint("places", hint(200, false))
        .unwrap();
    let mut c = DocumentController::new(&wide);
    let (drawn, buffer) = frame_at(&mut c, &wide, 120, 40);
    assert!(drawn.is_ok(), "{drawn:?}");
    // 118 inside, 40 for `Main`, one for the separator: 77 for places.
    assert_eq!(buffer[(78, 3)].symbol(), "│");
    assert_eq!(inside(&buffer, 37), "F6 Preview");
    let narrow = marked().with_split_hint("places", hint(3, false)).unwrap();
    let mut c = DocumentController::new(&narrow);
    let (_, buffer) = frame_at(&mut c, &narrow, 120, 40);
    assert_eq!(buffer[(13, 3)].symbol(), "│");
    let collapsed = marked().with_split_hint("places", hint(24, true)).unwrap();
    let mut c = DocumentController::new(&collapsed);
    let (_, buffer) = frame_at(&mut c, &collapsed, 120, 40);
    assert_eq!(inside(&buffer, 37), "F6 Places");
    assert!(
        row(&buffer, 3).starts_with("│[Files]"),
        "{}",
        row(&buffer, 3)
    );
    // F6 to the path bar, then to the places: drawn while they hold it.
    c.handle(&collapsed, DocumentKey::NextRegion).unwrap();
    frame_at(&mut c, &collapsed, 120, 40).0.unwrap();
    c.handle(&collapsed, DocumentKey::NextRegion).unwrap();
    let (_, buffer) = frame_at(&mut c, &collapsed, 120, 40);
    assert!(
        row(&buffer, 3).starts_with("│[Places]"),
        "{}",
        row(&buffer, 3)
    );
}

/// LR-13: a region that holds a warning is never collapsed; where it
/// cannot stand beside `Main`, below 100 columns, the regions are drawn
/// stacked.
#[test]
fn a_region_holding_a_warning_is_never_collapsed() {
    let warning = Widget::Warning {
        id: "low".into(),
        // Short enough for a 24-column sidebar: "Warning: Disk full".
        text: "Disk full".into(),
    };
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path")]),
            group(
                "places",
                "Places",
                vec![table("place-list", &["home"]), warning],
            ),
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            group("preview", "Preview", vec![choice("open")]),
        ],
    );
    let doc = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&ROLES)
        .unwrap();
    let mut c = DocumentController::new(&doc);
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert!(text.contains("Disk full"), "{text}");
    assert!(
        text.contains("[Files]") && text.contains("Preview"),
        "{text}"
    );
    assert!(!text.contains("F6 "), "{text}");
    // At 120 columns, it stands beside `Main`.
    let (drawn, buffer) = frame_at(&mut c, &doc, 120, 40);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!(buffer[(25, 3)].symbol(), "│");
    // Drawn in the places' 24 columns, left of the separator.
    let y = row_of(&buffer, "Disk full").unwrap();
    let at = |x: u16| {
        (x..x + 4)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    let x = (0..116).find(|&x| at(x) == "Disk").unwrap();
    assert!(x < 25, "{}", row(&buffer, y));
    assert_eq!(buffer[(25, y)].symbol(), "│");
}

/// LR-23: Tab goes through every focus zone in document order, region by
/// region, each region's zones in MUI-022's order (lists, entries, then
/// choices), where without regions all lists come first.
#[test]
fn tab_follows_the_regions() {
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path")]),
            group("places", "Places", vec![table("place-list", &["home"])]),
            group(
                "files",
                "Files",
                vec![table("file-list", &["a1", "b7"]), choice("open")],
            ),
        ],
    );
    let plain = Document::new("browser".into(), "Home".into(), root).unwrap();
    let roles = &ROLES[..3];
    let doc = plain.clone().with_regions(roles).unwrap();
    let mut before = DocumentController::new(&plain);
    before.handle(&plain, DocumentKey::NextZone).unwrap();
    assert_eq!(before.focused_item(), Some(("file-list", "a1")));
    before.handle(&plain, DocumentKey::NextZone).unwrap();
    assert_eq!(before.focused_entry(), Some("path"));
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("open"));
    // Into the next region, which the next frame shows.
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_choice(), Some("open"));
}

/// LR-18 to LR-18b, LR-22, LR-24: F6 gives the next region, in a text
/// entry too; Shift+F6 the previous one where the terminal reports it,
/// and F16 on the Linux console only; never on auto-repeat, and nothing
/// on a screen without regions.
#[cfg(feature = "crossterm")]
#[test]
fn f6_is_decoded_on_a_screen_with_regions() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    let key = |code, modifiers| KeyEvent::new(code, modifiers);
    let f6 = key(KeyCode::F(6), KeyModifiers::NONE);
    let shift_f6 = key(KeyCode::F(6), KeyModifiers::SHIFT);
    let f16 = key(KeyCode::F(16), KeyModifiers::NONE);
    let ctrl_f6 = key(KeyCode::F(6), KeyModifiers::CONTROL);
    let repeated = KeyEvent::new_with_kind(KeyCode::F(6), KeyModifiers::NONE, KeyEventKind::Repeat);
    let doc = marked();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.decode_key(&f6), Some(DocumentKey::NextRegion));
    assert_eq!(c.decode_key(&shift_f6), Some(DocumentKey::PreviousRegion));
    assert_eq!(c.decode_key(&f16), None);
    assert_eq!(c.decode_key(&ctrl_f6), None);
    assert_eq!(c.decode_key(&repeated), None);
    c.set_linux_console(true);
    assert_eq!(c.decode_key(&f16), Some(DocumentKey::PreviousRegion));
    // In the path bar's entry.
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    assert_eq!(c.decode_key(&f6), Some(DocumentKey::NextRegion));
    // Without regions, as before.
    let plain = browser();
    let c = DocumentController::new(&plain).with_linux_console(true);
    for event in [f6, shift_f6, f16] {
        assert_eq!(c.decode_key(&event), decode_key(&event));
        assert_ne!(c.decode_key(&event), Some(DocumentKey::NextRegion));
    }
}

/// Without regions, F6 moves nothing and Tab does what it did.
#[test]
fn a_screen_without_regions_has_no_region_keys() {
    let plain = browser();
    let mut c = DocumentController::new(&plain);
    let (_, before) = frame(&mut c, &plain);
    assert_eq!(
        c.handle(&plain, DocumentKey::NextRegion),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    let (_, after) = frame(&mut c, &plain);
    assert_eq!(before, after);
    assert!(!shown(&after).contains("[Places]"));
}

/// LR-20, LR-21: one region at a time, once F6 has moved the focus to a
/// sidebar, no key reaches `Main`, which is no longer drawn: Enter
/// activates the sidebar's choice, never `Main`'s, and moves stay in the
/// sidebar. F6 back finds `Main`'s choice where it was (LR-19).
#[test]
fn no_key_reaches_a_main_that_is_not_drawn() {
    let root = group(
        "root",
        "",
        vec![
            group("places", "Places", vec![choice("home"), choice("usb")]),
            group("files", "Files", vec![choice("open"), choice("delete")]),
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
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_choice(), Some("open"));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_choice(), Some("home"));
    // Not drawn yet: Enter gives nothing.
    assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert!(text.contains("[Places]"), "{text}");
    assert!(!text.contains("OPEN") && !text.contains("DELETE"), "{text}");
    let in_places =
        |c: &DocumentController| matches!(c.focused_choice(), Some("home") | Some("usb"));
    for key in [
        DocumentKey::Next,
        DocumentKey::Next,
        DocumentKey::Bottom,
        DocumentKey::PageDown,
        DocumentKey::LineDown,
        DocumentKey::Previous,
        DocumentKey::Previous,
        DocumentKey::Top,
        DocumentKey::Next,
    ] {
        assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
        assert!(in_places(&c), "{:?}", c.focused_choice());
        frame(&mut c, &doc).0.unwrap();
    }
    match c.handle(&doc, DocumentKey::Activate) {
        Ok(Outcome::Select(select)) => assert_eq!(select.choice_id, "usb"),
        other => panic!("{other:?}"),
    }
    // Back in `Main`, on the choice it had.
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_choice(), Some("open"));
}

/// MUI-057, LR-06, LR-12, LR-25: a region's label is host text, prepared
/// as every heading is: a control is escaped, and an override (U+202E)
/// reorders its own label only, never the region bar around it nor the
/// title's brackets; neither reaches the terminal.
#[test]
fn a_region_label_is_prepared_as_host_text() {
    let label = "Pla\u{202E}ces\u{7}";
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path")]),
            group("places", label, vec![table("place-list", &["home"])]),
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            group(
                "preview",
                "Preview",
                vec![Widget::Text {
                    id: "details".into(),
                    text: "a1: 4 KiB".into(),
                }],
            ),
        ],
    );
    let doc = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&ROLES)
        .unwrap();
    let mut c = DocumentController::new(&doc);
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert!(!text.contains(['\u{202E}', '\u{7}']), "{text}");
    let bar = inside(&buffer, 22);
    assert!(bar.starts_with("F6 Pla"), "{bar}");
    assert!(bar.ends_with(" | Preview"), "{bar}");
    assert!(bar.contains("<U+0007>"), "{bar}");
    // Its title, once F6 reaches it, after the preview and the path bar.
    for _ in 0..2 {
        c.handle(&doc, DocumentKey::NextRegion).unwrap();
        frame(&mut c, &doc).0.unwrap();
    }
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    let title = inside(&buffer, 3);
    assert!(title.starts_with("[Pla") && title.ends_with(']'), "{title}");
    assert!(title.contains("<U+0007>"), "{title}");
    assert!(!shown(&buffer).contains(['\u{202E}', '\u{7}']));
}

/// LR-18, LR-12: one at a time, F6 cycles through every region the region
/// bar names, the preview shown read-only, the footer last and skipped as
/// it holds no zone; Shift+F6 goes back. Side by side, the preview is
/// drawn, and F6 skips it.
#[test]
fn f6_reaches_every_region_the_bar_names() {
    let doc = marked();
    let mut c = DocumentController::new(&doc);
    let press = |c: &mut DocumentController, key: DocumentKey| {
        c.handle(&doc, key).unwrap();
        let (drawn, buffer) = frame(c, &doc);
        assert!(drawn.is_ok(), "{drawn:?}");
        buffer
    };
    frame(&mut c, &doc).0.unwrap();
    let buffer = press(&mut c, DocumentKey::NextRegion);
    assert_eq!(inside(&buffer, 3), "[Preview]");
    press(&mut c, DocumentKey::NextRegion);
    assert_eq!(c.focused_entry(), Some("path"));
    let buffer = press(&mut c, DocumentKey::NextRegion);
    assert_eq!(c.focused_item(), Some(("place-list", "home")));
    assert_eq!(inside(&buffer, 3), "[Places]");
    let buffer = press(&mut c, DocumentKey::NextRegion);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    assert_eq!(inside(&buffer, 3), "[Files]");
    let buffer = press(&mut c, DocumentKey::NextRegion);
    assert_eq!(inside(&buffer, 3), "[Preview]");
    assert_eq!(c.focused_item(), None);
    // Shift+F6 back to `Main`, on the row it had (LR-19).
    let buffer = press(&mut c, DocumentKey::PreviousRegion);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    assert_eq!(inside(&buffer, 3), "[Files]");
    assert_eq!(inside(&buffer, 21), "F6 Places | Preview");
    // Side by side, the preview is drawn: F6 goes from `Main` past it and
    // the footer to the path bar.
    let mut c = DocumentController::new(&doc);
    frame_at(&mut c, &doc, 120, 40).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
}

/// LR-18, LR-20: while a region is shown read-only, nothing has the focus:
/// Enter and the other keys reach no choice of `Main`, which the frame
/// does not draw. Tab and Shift+Tab go to the next, or previous, focus
/// zone in another region, which a frame shows before a key acts there.
#[test]
fn a_region_shown_read_only_has_no_focus() {
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![choice("up")]),
            group("places", "Places", vec![table("place-list", &["home"])]),
            group("files", "Files", vec![choice("open"), choice("delete")]),
            group(
                "preview",
                "Preview",
                vec![Widget::Text {
                    id: "details".into(),
                    text: "open: 4 KiB".into(),
                }],
            ),
        ],
    );
    let doc = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&ROLES)
        .unwrap();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_choice(), Some("open"));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_choice(), None);
    let (drawn, buffer) = frame(&mut c, &doc);
    assert!(drawn.is_ok(), "{drawn:?}");
    let text = shown(&buffer);
    assert!(
        text.contains("[Preview]") && text.contains("open: 4 KiB"),
        "{text}"
    );
    assert!(!text.contains("OPEN"), "{text}");
    for key in [
        DocumentKey::Activate,
        DocumentKey::Next,
        DocumentKey::Previous,
        DocumentKey::Bottom,
        DocumentKey::PageDown,
        DocumentKey::Top,
        DocumentKey::Activate,
    ] {
        assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), None);
        frame(&mut c, &doc).0.unwrap();
    }
    // Tab: the path bar's choice, after the footer, which has no zone.
    // Enter waits for a frame (LR-20), then acts.
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("up"));
    assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    frame(&mut c, &doc).0.unwrap();
    match c.handle(&doc, DocumentKey::Activate) {
        Ok(Outcome::Select(select)) => assert_eq!(select.choice_id, "up"),
        other => panic!("{other:?}"),
    }
    // Shift+F6 to `Main`, F6 to the preview again, then Shift+Tab:
    // `Main`'s choices, shown by the next frame before Enter acts.
    c.handle(&doc, DocumentKey::PreviousRegion).unwrap();
    assert_eq!(c.focused_choice(), Some("open"));
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_choice(), None);
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_choice(), Some("open"));
    assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    let (_, buffer) = frame(&mut c, &doc);
    assert_eq!(inside(&buffer, 3), "[Files]");
    match c.handle(&doc, DocumentKey::Activate) {
        Ok(Outcome::Select(select)) => assert_eq!(select.choice_id, "open"),
        other => panic!("{other:?}"),
    }
}

/// LR-18: a new revision that still holds the region shown read-only
/// keeps it shown; one that no longer has it gives the focus back to
/// `Main`.
#[test]
fn a_region_shown_read_only_follows_revisions() {
    let doc = marked().with_revision(1);
    let mut c = DocumentController::new(&doc);
    frame(&mut c, &doc).0.unwrap();
    c.handle(&doc, DocumentKey::NextRegion).unwrap();
    frame(&mut c, &doc).0.unwrap();
    let next = marked().with_revision(2);
    let (_, buffer) = frame(&mut c, &next);
    assert_eq!(inside(&buffer, 3), "[Preview]");
    assert_eq!(c.focused_item(), None);
    // Without the preview.
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![entry("path")]),
            group("places", "Places", vec![table("place-list", &["home"])]),
            group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
        ],
    );
    let without = Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_regions(&ROLES[..3])
        .unwrap()
        .with_revision(3);
    let (_, buffer) = frame(&mut c, &without);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    assert_eq!(inside(&buffer, 3), "[Files]");
}

/// MUI-048 §4: F6, a focus move by the person, drops the Enter held
/// behind an edit in the path bar; without it, the release gives the
/// screen's first choice.
#[test]
fn f6_drops_a_held_enter() {
    let doc = |revision: u64| {
        let root = group(
            "root",
            "",
            vec![
                group("bar", "Location", vec![entry("path"), choice("go")]),
                group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            ],
        );
        let roles = [("bar", RegionRole::Toolbar), ("files", RegionRole::Main)];
        Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_regions(&roles)
            .unwrap()
            .with_ok()
            .with_revision(revision)
            .with_initial_focus("path")
            .unwrap()
    };
    for f6 in [false, true] {
        let first = doc(1);
        let mut c = DocumentController::new(&first);
        frame(&mut c, &first).0.unwrap();
        assert_eq!(c.focused_entry(), Some("path"));
        let typed = c.handle(&first, DocumentKey::Edit(TextEdit::Insert("x".into())));
        assert!(matches!(typed, Ok(Outcome::Entry(_))), "{typed:?}");
        assert_eq!(
            c.handle(&first, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        if f6 {
            frame(&mut c, &first).0.unwrap();
            assert_eq!(
                c.handle(&first, DocumentKey::NextRegion),
                Ok(Outcome::Continue)
            );
            assert_eq!(c.focused_item(), Some(("file-list", "a1")));
            assert_eq!(c.held_key(), None);
        }
        let second = doc(2);
        frame(&mut c, &second).0.unwrap();
        let expected = if f6 {
            Outcome::Continue
        } else {
            Outcome::Select(Select {
                screen_id: "browser".into(),
                choice_id: "go".into(),
            })
        };
        assert_eq!(c.release(&second), Ok(expected), "F6 {f6}");
    }
}
