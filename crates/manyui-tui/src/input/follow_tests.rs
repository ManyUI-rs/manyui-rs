// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! A new revision of the same screen (MUI-027): the controller takes its
//! choices and text entries, keeps the focus by ID, and never moves it onto
//! a choice or an entry the person did not choose, nor activates anything.
use super::*;
use manyui_core::{Align, Choice, Column, RegionRole, TableRow};
use ratatui::{backend::TestBackend, Terminal};

fn choice(id: &str, enabled: bool) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled,
    })
}

fn entry(id: &str, enabled: bool) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: id.into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled,
        error: None,
    }
}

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

fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
    Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    }
}

/// The screen `s` at `revision`, holding `children`.
fn screen(revision: u64, children: Vec<Widget>) -> Document {
    Document::new("s".into(), "Folder".into(), group("root", "", children))
        .unwrap()
        .with_revision(revision)
}

fn select(id: &str) -> Result<Outcome, StaleScreen> {
    Ok(Outcome::Select(Select {
        screen_id: "s".into(),
        choice_id: id.into(),
    }))
}

fn draw(c: &mut DocumentController, doc: &Document) {
    let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
    terminal
        .draw(|frame| {
            c.render(frame, frame.area(), doc, &Labels::english())
                .unwrap();
        })
        .unwrap();
}

fn insert(text: &str) -> DocumentKey {
    DocumentKey::Edit(TextEdit::Insert(text.into()))
}

/// FileManager's case: a remote folder fails authentication, and the next
/// revision adds "Try Again" and "Connect As…" under the error. Tab reaches
/// them and Enter activates them, with the same controller.
#[test]
fn choices_a_revision_adds_are_reached_and_activated() {
    let first = screen(1, vec![table("files", &["a1", "b7"])]);
    let mut c = DocumentController::new(&first);
    draw(&mut c, &first);
    assert_eq!(c.focused_item(), Some(("files", "a1")));
    let error = Widget::Text {
        id: "error".into(),
        text: "Authentication failed".into(),
    };
    let second = screen(
        2,
        vec![
            table("files", &["a1", "b7"]),
            error,
            choice("retry", true),
            choice("connect-as", true),
        ],
    );
    draw(&mut c, &second);
    // The revision moves no focus by itself.
    assert_eq!(c.focused_item(), Some(("files", "a1")));
    assert_eq!(c.focused_choice(), None);
    // Tab goes to the new choices, on the first one.
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("retry"));
    c.handle(&second, DocumentKey::Next).unwrap();
    assert_eq!(c.focused_choice(), Some("connect-as"));
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        select("connect-as")
    );
    // Tab comes back to the table.
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_item(), Some(("files", "a1")));
}

/// A choice added beside a focused one: the focus stays on its ID, and the
/// arrows reach the new one.
#[test]
fn a_focused_choice_is_kept_by_id_when_choices_are_added() {
    let first = screen(1, vec![choice("close", true)]);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_choice(), Some("close"));
    let second = screen(
        2,
        vec![
            choice("retry", true),
            choice("connect-as", true),
            choice("close", true),
        ],
    );
    draw(&mut c, &second);
    assert_eq!(c.focused_choice(), Some("close"));
    c.handle(&second, DocumentKey::Previous).unwrap();
    assert_eq!(c.focused_choice(), Some("connect-as"));
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        select("connect-as")
    );
}

/// A screen with no choice and an entry: Enter in the entry selects
/// nothing until a choice is focused, and a revision that adds one does not
/// focus it by itself (never activate what the person did not choose).
#[test]
fn a_choice_a_revision_adds_is_not_taken_by_enter_in_an_entry() {
    let first = screen(1, vec![entry("user", true)]);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(
        c.handle(&first, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    let second = screen(2, vec![entry("user", true), choice("ok", true)]);
    draw(&mut c, &second);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    // Tab reaches it; then Enter, in the entry too, selects it.
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("ok"));
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("ok"));
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("ok"));
}

/// The focused choice removed: no choice is focused, Enter selects
/// nothing, and the next arrow focuses an enabled choice (MUI-027: or to
/// none, and nothing is activated).
#[test]
fn a_removed_focused_choice_leaves_no_choice_focused() {
    let first = screen(
        1,
        vec![choice("a", true), choice("b", true), choice("c", true)],
    );
    let mut c = DocumentController::new(&first);
    c.set_focused_choice(&first, Some("b")).unwrap();
    let second = screen(2, vec![choice("a", true), choice("c", true)]);
    draw(&mut c, &second);
    assert_eq!(c.focused_choice(), None);
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    c.handle(&second, DocumentKey::Next).unwrap();
    assert_eq!(c.focused_choice(), Some("a"));
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("a"));
}

/// The focused choice disabled: the same as removed.
#[test]
fn a_disabled_focused_choice_leaves_no_choice_focused() {
    let first = screen(
        1,
        vec![choice("a", true), choice("b", true), choice("c", true)],
    );
    let mut c = DocumentController::new(&first);
    c.set_focused_choice(&first, Some("b")).unwrap();
    let second = screen(
        2,
        vec![choice("a", true), choice("b", false), choice("c", true)],
    );
    // Through `handle` and `release` too, not only `render`.
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_choice(), None);
    assert_eq!(c.release(&second), Ok(Outcome::Continue));
    draw(&mut c, &second);
    c.handle(&second, DocumentKey::Previous).unwrap();
    assert_eq!(c.focused_choice(), Some("c"));
    // Enabled again later: the focus stays where the person put it.
    let third = screen(
        3,
        vec![choice("a", true), choice("b", true), choice("c", true)],
    );
    draw(&mut c, &third);
    assert_eq!(c.focused_choice(), Some("c"));
}

/// Choices reordered: the focus follows its ID, and the arrows move from
/// where it now stands.
#[test]
fn a_focused_choice_follows_its_id_when_choices_are_reordered() {
    let first = screen(
        1,
        vec![choice("a", true), choice("b", true), choice("c", true)],
    );
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_choice(), Some("a"));
    let second = screen(
        2,
        vec![choice("c", true), choice("b", true), choice("a", true)],
    );
    draw(&mut c, &second);
    assert_eq!(c.focused_choice(), Some("a"));
    c.handle(&second, DocumentKey::Next).unwrap();
    assert_eq!(c.focused_choice(), Some("a"), "the last one now");
    c.handle(&second, DocumentKey::Previous).unwrap();
    assert_eq!(c.focused_choice(), Some("b"));
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("b"));
}

/// The choice Enter takes from an entry is kept by ID too, and dropped when
/// the revision removes it.
#[test]
fn the_choice_enter_takes_from_an_entry_follows_the_revision() {
    let first = screen(
        1,
        vec![
            entry("user", true),
            choice("ok", true),
            choice("back", true),
        ],
    );
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(c.handle(&first, DocumentKey::Activate), select("ok"));
    let second = screen(
        2,
        vec![
            entry("user", true),
            choice("back", true),
            choice("ok", true),
        ],
    );
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("ok"));
    let third = screen(3, vec![entry("user", true), choice("back", true)]);
    assert_eq!(
        c.handle(&third, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_entry(), Some("user"));
}

/// An entry added before the focused one: the focus stays on its ID, and
/// Shift+Tab reaches the new one, whose edits name it.
#[test]
fn a_focused_entry_is_kept_by_id_when_an_entry_is_added() {
    let first = screen(1, vec![entry("user", true), choice("ok", true)]);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    let second = screen(
        2,
        vec![
            entry("server", true),
            entry("user", true),
            choice("ok", true),
        ],
    );
    draw(&mut c, &second);
    assert_eq!(c.focused_entry(), Some("user"));
    c.handle(&second, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_entry(), Some("server"));
    match c.handle(&second, insert("x")) {
        Ok(Outcome::Entry(intent)) => assert_eq!(intent.widget, "server"),
        other => panic!("{other:?}"),
    }
}

/// An entry removed before the focused one: the focus stays on its ID, and
/// Tab never reaches the one removed.
#[test]
fn a_focused_entry_is_kept_by_id_when_an_entry_before_it_is_removed() {
    let first = screen(
        1,
        vec![
            entry("server", true),
            entry("user", true),
            choice("ok", true),
        ],
    );
    let mut c = DocumentController::new(&first);
    c.handle(&first, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("user"));
    let second = screen(2, vec![entry("user", true), choice("ok", true)]);
    draw(&mut c, &second);
    assert_eq!(c.focused_entry(), Some("user"));
    match c.handle(&second, insert("x")) {
        Ok(Outcome::Entry(intent)) => assert_eq!(intent.widget, "user"),
        other => panic!("{other:?}"),
    }
    c.handle(&second, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_choice(), Some("ok"));
    c.handle(&second, DocumentKey::PreviousZone).unwrap();
    assert_eq!(c.focused_entry(), Some("user"));
}

/// The focused entry removed, or disabled: nothing has the focus, nothing
/// typed is sent, Enter selects nothing, and Tab starts again from the
/// first zone. The focus never lands on a choice by itself.
#[test]
fn a_removed_or_disabled_focused_entry_leaves_no_focus() {
    let gone = vec![entry("server", true), choice("ok", true)];
    let off = vec![
        entry("server", true),
        entry("user", false),
        choice("ok", true),
    ];
    for children in [gone, off] {
        let first = screen(
            1,
            vec![
                entry("server", true),
                entry("user", true),
                choice("ok", true),
            ],
        );
        let mut c = DocumentController::new(&first);
        c.handle(&first, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("user"));
        let second = screen(2, children);
        draw(&mut c, &second);
        assert_eq!(c.focused_entry(), None);
        assert_eq!(c.focused_choice(), None);
        assert_eq!(c.handle(&second, insert("x")), Ok(Outcome::Continue));
        assert_eq!(
            c.handle(&second, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        c.handle(&second, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("server"));
    }
}

/// An entry added while a choice has the focus: Tab reaches it.
#[test]
fn an_entry_a_revision_adds_is_a_zone() {
    let first = screen(1, vec![choice("ok", true), choice("back", true)]);
    let mut c = DocumentController::new(&first);
    let second = screen(
        2,
        vec![
            entry("user", true),
            choice("ok", true),
            choice("back", true),
        ],
    );
    draw(&mut c, &second);
    assert_eq!(c.focused_choice(), Some("ok"));
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("user"));
}

/// On a screen with regions, the entry a region remembers (LR-19) is kept
/// by ID when an entry is added before it.
#[test]
fn a_region_remembers_its_entry_by_id_across_revisions() {
    let roles = [("bar", RegionRole::Toolbar), ("files", RegionRole::Main)];
    let browser = |revision: u64, bar: Vec<Widget>| {
        let root = group(
            "root",
            "",
            vec![
                group("bar", "Location", bar),
                group("files", "Files", vec![table("file-list", &["a1", "b7"])]),
            ],
        );
        Document::new("s".into(), "Home".into(), root)
            .unwrap()
            .with_regions(&roles)
            .unwrap()
            .with_revision(revision)
    };
    let first = browser(1, vec![entry("path", true)]);
    let mut c = DocumentController::new(&first);
    draw(&mut c, &first);
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    c.handle(&first, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
    draw(&mut c, &first);
    c.handle(&first, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_item(), Some(("file-list", "a1")));
    let second = browser(2, vec![entry("host", true), entry("path", true)]);
    draw(&mut c, &second);
    c.handle(&second, DocumentKey::NextRegion).unwrap();
    assert_eq!(c.focused_entry(), Some("path"));
}
