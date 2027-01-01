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

/// The screen `s` at `revision`, holding `children`, marked OK, so that
/// Enter in an entry answers it with its first choice (MUI-052).
fn screen(revision: u64, children: Vec<Widget>) -> Document {
    Document::new("s".into(), "Folder".into(), group("root", "", children))
        .unwrap()
        .with_revision(revision)
        .with_ok()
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
/// nothing, and a revision that adds a first choice does not focus it by
/// itself (never activate what the person did not choose). Enter in the
/// entry takes it only once a frame has shown it (MUI-052).
#[test]
fn a_choice_a_revision_adds_is_taken_by_enter_in_an_entry_once_drawn() {
    let first = screen(1, vec![entry("user", true)]);
    let mut c = DocumentController::new(&first);
    draw(&mut c, &first);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(
        c.handle(&first, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    let second = screen(2, vec![entry("user", true), choice("ok", true)]);
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    draw(&mut c, &second);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(c.focused_choice(), None);
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("ok"));
    // Tab reaches it; Enter there selects it too.
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("ok"));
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

/// Enter in an entry takes the screen's first choice as a frame showed it:
/// a revision that puts another choice first, or removes it, gives nothing
/// until a frame shows the new first choice (MUI-052). Here the Enter
/// before that frame is also the one that confirms the move, since another
/// choice answered before (KG-08e), so the Enter after it acts.
#[test]
fn enter_in_an_entry_takes_the_first_choice_a_frame_showed() {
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
    // Not drawn yet: nothing.
    assert_eq!(
        c.handle(&first, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    draw(&mut c, &first);
    assert_eq!(c.handle(&first, DocumentKey::Activate), select("ok"));
    let second = screen(
        2,
        vec![
            entry("user", true),
            choice("back", true),
            choice("ok", true),
        ],
    );
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    draw(&mut c, &second);
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("back"));
    let third = screen(3, vec![entry("user", true), choice("ok", true)]);
    assert_eq!(
        c.handle(&third, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_entry(), Some("user"));
    // A first choice drawn disabled, then enabled by a revision: shown
    // first, then taken.
    let fourth = screen(4, vec![entry("user", true), choice("ok", false)]);
    draw(&mut c, &fourth);
    let fifth = screen(5, vec![entry("user", true), choice("ok", true)]);
    assert_eq!(
        c.handle(&fifth, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    draw(&mut c, &fifth);
    assert_eq!(c.handle(&fifth, DocumentKey::Activate), select("ok"));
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

/// A field greyed during a connection and given back after the error, with
/// no key in between: the focus is given back to it, and Enter there
/// answers the screen again (Installer's review).
#[test]
fn an_entry_disabled_then_enabled_again_gets_the_focus_back() {
    let first = screen(1, vec![entry("user", true), choice("ok", true)]);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    let second = screen(2, vec![entry("user", false), choice("ok", true)]);
    draw(&mut c, &second);
    assert_eq!(c.focused_entry(), None);
    assert_eq!(c.focused_choice(), None);
    let third = screen(3, vec![entry("user", true), choice("ok", true)]);
    draw(&mut c, &third);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(c.focused_choice(), None);
    assert_eq!(c.handle(&third, DocumentKey::Activate), select("ok"));
    match c.handle(&third, insert("x")) {
        Ok(Outcome::Entry(intent)) => assert_eq!(intent.widget, "user"),
        other => panic!("{other:?}"),
    }
}

/// The same entry, but the person moved the focus while it was disabled:
/// it stays where the person put it.
#[test]
fn an_entry_enabled_again_after_a_focus_move_stays_unfocused() {
    let first = screen(1, vec![entry("user", true), choice("ok", true)]);
    let mut c = DocumentController::new(&first);
    let second = screen(2, vec![entry("user", false), choice("ok", true)]);
    draw(&mut c, &second);
    c.handle(&second, DocumentKey::Next).unwrap();
    assert_eq!(c.focused_choice(), Some("ok"));
    let third = screen(3, vec![entry("user", true), choice("ok", true)]);
    draw(&mut c, &third);
    assert_eq!(c.focused_entry(), None);
    assert_eq!(c.focused_choice(), Some("ok"));
    // Nor when the host gave the focus.
    let mut c = DocumentController::new(&first);
    draw(&mut c, &second);
    c.set_focused_choice(&second, None).unwrap();
    draw(&mut c, &third);
    assert_eq!(c.focused_entry(), None);
}

/// OK disabled then enabled again by live validation while the person is
/// in an entry: Enter there selects nothing while it is disabled, and OK
/// again once it is enabled.
#[test]
fn the_choice_enter_takes_is_given_back_when_enabled_again() {
    let first = screen(1, vec![entry("user", true), choice("ok", true)]);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    let second = screen(2, vec![entry("user", true), choice("ok", false)]);
    draw(&mut c, &second);
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    let third = screen(3, vec![entry("user", true), choice("ok", true)]);
    draw(&mut c, &third);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(c.handle(&third, DocumentKey::Activate), select("ok"));
    // A focused choice, disabled then enabled again, is focused again.
    let first = screen(1, vec![choice("a", true), choice("b", true)]);
    let mut c = DocumentController::new(&first);
    c.set_focused_choice(&first, Some("b")).unwrap();
    let second = screen(2, vec![choice("a", true), choice("b", false)]);
    draw(&mut c, &second);
    assert_eq!(c.focused_choice(), None);
    let third = screen(3, vec![choice("a", true), choice("b", true)]);
    draw(&mut c, &third);
    assert_eq!(c.focused_choice(), Some("b"));
}

/// Tab with no enabled choice, from no focus: the first zone, and
/// Shift+Tab the last one.
#[test]
fn tab_from_no_focus_without_choices_starts_from_the_first_zone() {
    let all = || {
        vec![
            entry("e1", true),
            entry("e2", true),
            entry("e3", true),
            choice("off", false),
        ]
    };
    let without = screen(
        2,
        vec![entry("e1", true), entry("e2", true), choice("off", false)],
    );
    for (key, expected) in [
        (DocumentKey::NextZone, "e1"),
        (DocumentKey::PreviousZone, "e2"),
    ] {
        let first = screen(1, all());
        let mut c = DocumentController::new(&first);
        c.handle(&first, DocumentKey::NextZone).unwrap();
        c.handle(&first, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("e3"));
        draw(&mut c, &without);
        assert_eq!(c.focused_entry(), None);
        c.handle(&without, key.clone()).unwrap();
        assert_eq!(c.focused_entry(), Some(expected), "{key:?}");
    }
}

/// The focused entry removed, or disabled: a letter alone is still the
/// entry's, never an action's shortcut, while a function key or Ctrl with a
/// letter acts as in an entry (Installer's review, IA-13, IA-14). Once the
/// person moves the focus, the letter acts.
#[test]
fn a_letter_alone_is_no_shortcut_after_the_focused_entry_is_lost() {
    use manyui_core::ShortcutKey;
    let letter = |letter: char| Shortcut::new(ShortcutKey::Letter(letter));
    let shortcut = |shortcut: Shortcut| DocumentKey::Shortcut(shortcut);
    // The form at `revision`, with `user` enabled, disabled or removed.
    let form = |revision: u64, user: Option<bool>| {
        let mut children = vec![entry("server", true)];
        children.extend(user.map(|enabled| entry("user", enabled)));
        children.extend([
            choice("reset", true),
            choice("help", true),
            choice("go", true),
        ]);
        screen(revision, children)
            .with_action("reset")
            .unwrap()
            .with_shortcut("reset", letter('r'))
            .unwrap()
            .with_action("help")
            .unwrap()
            .with_shortcut("help", Shortcut::new(ShortcutKey::F(1)))
            .unwrap()
            .with_action("go")
            .unwrap()
            .with_shortcut("go", letter('g').with_primary())
            .unwrap()
    };
    for user in [None, Some(false)] {
        let first = form(1, Some(true));
        let mut c = DocumentController::new(&first);
        c.handle(&first, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("user"));
        draw(&mut c, &first);
        assert_eq!(
            c.handle(&first, shortcut(letter('r'))),
            Ok(Outcome::Continue)
        );
        let second = form(2, user);
        draw(&mut c, &second);
        assert_eq!(c.focused_entry(), None, "{user:?}");
        assert_eq!(
            c.handle(&second, shortcut(letter('r'))),
            Ok(Outcome::Continue),
            "{user:?}"
        );
        #[cfg(feature = "crossterm")]
        {
            use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
            let r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE);
            assert_ne!(c.decode_key(&r), Some(shortcut(letter('r'))), "{user:?}");
        }
        assert_eq!(
            c.handle(&second, shortcut(Shortcut::new(ShortcutKey::F(1)))),
            select("help"),
            "{user:?}"
        );
        let third = form(3, user);
        draw(&mut c, &third);
        assert_eq!(
            c.handle(&third, shortcut(letter('g').with_primary())),
            select("go"),
            "{user:?}"
        );
        // The person moves the focus: the letter is the action's.
        let fourth = form(4, user);
        draw(&mut c, &fourth);
        c.handle(&fourth, DocumentKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("reset"));
        assert_eq!(
            c.handle(&fourth, shortcut(letter('r'))),
            select("reset"),
            "{user:?}"
        );
    }
}

/// The two-field form (Installer's review): OK disabled by validation, the
/// person Tabs to the next field, OK enabled again: Enter there selects it.
#[test]
fn the_choice_enter_takes_survives_a_tab_between_entries() {
    let form = |revision: u64, ok: bool| {
        screen(
            revision,
            vec![entry("user", true), entry("host", true), choice("ok", ok)],
        )
    };
    let first = form(1, true);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    let second = form(2, false);
    draw(&mut c, &second);
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("host"));
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    let third = form(3, true);
    draw(&mut c, &third);
    assert_eq!(c.focused_entry(), Some("host"));
    assert_eq!(c.handle(&third, DocumentKey::Activate), select("ok"));
}

/// A focused choice disabled, then the person Tabs to an entry, then the
/// choice enabled again: the focus stays in the entry, the choices keep
/// it, and Enter there takes the screen's first choice (MUI-052).
#[test]
fn a_choice_enabled_again_after_a_tab_to_an_entry_keeps_the_entry_focused() {
    let form = |revision: u64, b: bool| {
        screen(
            revision,
            vec![entry("user", true), choice("a", true), choice("b", b)],
        )
    };
    let first = form(1, true);
    let mut c = DocumentController::new(&first);
    c.set_focused_choice(&first, Some("b")).unwrap();
    let second = form(2, false);
    draw(&mut c, &second);
    assert_eq!(c.focused_choice(), None);
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("user"));
    let third = form(3, true);
    draw(&mut c, &third);
    assert_eq!(c.focused_entry(), Some("user"));
    assert_eq!(c.focused_choice(), None);
    assert_eq!(c.handle(&third, DocumentKey::Activate), select("a"));
    c.handle(&third, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("b"));
}

/// The focused entry lost, then Tab to another entry with no revision in
/// between: Enter there answers the screen.
#[test]
fn tab_off_a_lost_entry_gives_enter_its_choice_back() {
    let first = screen(
        1,
        vec![entry("user", true), entry("host", true), choice("ok", true)],
    );
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("user"));
    let second = screen(2, vec![entry("host", true), choice("ok", true)]);
    draw(&mut c, &second);
    assert_eq!(c.focused_entry(), None);
    assert_eq!(
        c.handle(&second, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    c.handle(&second, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("host"));
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("ok"));
}

/// MailClient's reply (KG-08e): a subject, then the message, marked OK,
/// then `choices`, both fields holding `text`.
fn reply(revision: u64, text: &str, choices: Vec<Widget>) -> Document {
    screen(revision, reply_children(text, choices))
}

/// The reply's widgets: a subject, then the message, both holding `text`,
/// then `choices`.
fn reply_children(text: &str, choices: Vec<Widget>) -> Vec<Widget> {
    let subject = Widget::TextEntry {
        id: "subject".into(),
        label: "Subject".into(),
        value: text.into(),
        caret: text.chars().count() as u32,
        max_length: 63,
        enabled: true,
        error: None,
    };
    let message = Widget::TextArea {
        id: "body".into(),
        label: "Message".into(),
        value: text.into(),
        caret: text.chars().count() as u32,
        anchor: text.chars().count() as u32,
        max_length: 10_000,
        max_lines: 1000,
        enabled: true,
        error: None,
        marks: Vec::new(),
    };
    let mut children = vec![subject, message];
    children.extend(choices);
    children
}

/// A controller on `doc`, the focus in the subject or, `in_area`, in the
/// message, once a frame has drawn it.
fn reply_controller(doc: &Document, in_area: bool) -> DocumentController {
    let mut c = DocumentController::new(doc);
    assert_eq!(c.focused_entry(), Some("subject"));
    if in_area {
        c.handle(doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_area(), Some("body"));
    }
    draw(&mut c, doc);
    c
}

/// The person types `x` in the focused field: an edit, which the host
/// answers with the next revision.
fn types_x(c: &mut DocumentController, doc: &Document) {
    let typed = c.handle(doc, insert("x"));
    assert!(matches!(typed, Ok(Outcome::Entry(_))), "{typed:?}");
}

/// Enter as the screen's OK from the field that has the focus. In the
/// message, Enter is a line break (TA-22) and the terminal gives no
/// Primary+Enter, which the area never takes as OK (TA-23), so the person
/// answers from the subject, after Shift+Tab: the rule is the same
/// whichever field had the focus when the revision came.
fn field_enter(c: &mut DocumentController, doc: &Document) -> Result<Outcome, StaleScreen> {
    if c.focused_area().is_some() {
        c.handle(doc, DocumentKey::PreviousZone).unwrap();
        assert_eq!(c.focused_entry(), Some("subject"));
    }
    c.handle(doc, DocumentKey::Activate)
}

/// KG-08e (the owner, 2027-01-01): `a` answered, and the revision that
/// answers a letter typed puts `new` first. The first Enter only shows
/// `new`, even drawn, and takes nothing; the next Enter takes it. Before
/// the change, the TUI took `new` at once.
#[test]
fn a_new_first_choice_after_another_answered_is_shown_first() {
    for in_area in [false, true] {
        let first = reply(1, "", vec![choice("a", true), choice("b", true)]);
        let mut c = reply_controller(&first, in_area);
        types_x(&mut c, &first);
        let second = reply(
            2,
            "x",
            vec![choice("new", true), choice("a", true), choice("b", true)],
        );
        draw(&mut c, &second);
        assert_eq!(
            field_enter(&mut c, &second),
            Ok(Outcome::Continue),
            "area {in_area}"
        );
        // Shown: the next frame pages to it, whole in view.
        assert!(c.reveal_first, "area {in_area}");
        draw(&mut c, &second);
        assert_eq!(
            field_enter(&mut c, &second),
            select("new"),
            "area {in_area}"
        );
        // Confirmed once: a later Enter takes it too.
        assert_eq!(
            field_enter(&mut c, &second),
            select("new"),
            "area {in_area}"
        );
    }
}

/// The same move behind an edit: Enter pressed while `a` answered, held
/// until the host's answer (MUI-048 §4), which puts `new` first. Released,
/// it shows `new` and takes nothing, as before; the next Enter takes it.
#[test]
fn a_held_enter_released_on_a_new_first_choice_shows_it() {
    let first = reply(1, "", vec![choice("a", true), choice("b", true)]);
    let mut c = reply_controller(&first, false);
    types_x(&mut c, &first);
    assert_eq!(
        c.handle(&first, DocumentKey::Activate),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
    let second = reply(
        2,
        "x",
        vec![choice("new", true), choice("a", true), choice("b", true)],
    );
    assert_eq!(c.release(&second), Ok(Outcome::Continue));
    draw(&mut c, &second);
    assert_eq!(c.handle(&second, DocumentKey::Activate), select("new"));
}

/// The owner's case (KG-08e): Send disabled until there is text, Discard
/// an action, so that nothing answered. The revision that answers the
/// letter typed enables Send, and the first Enter, once drawn, sends.
#[test]
fn send_enabled_by_a_revision_is_taken_by_the_first_enter() {
    for in_area in [false, true] {
        let compose = |revision: u64, text: &str, send: bool| {
            reply(
                revision,
                text,
                vec![choice("send", send), choice("discard", true)],
            )
            .with_action("discard")
            .unwrap()
        };
        let first = compose(1, "", false);
        let mut c = reply_controller(&first, in_area);
        types_x(&mut c, &first);
        let second = compose(2, "x", true);
        draw(&mut c, &second);
        assert_eq!(
            field_enter(&mut c, &second),
            select("send"),
            "area {in_area}"
        );
    }
}

/// The first choice disabled, then enabled by a revision, while `a`,
/// enabled, was never an answer, even with the list's cursor put on it by
/// the person: nothing answered, and the first Enter takes it at once.
#[test]
fn a_first_choice_enabled_when_nothing_answered_is_taken_at_once() {
    for in_area in [false, true] {
        let first = reply(1, "", vec![choice("next", false), choice("a", true)]);
        let mut c = reply_controller(&first, in_area);
        let field = c.focused_entry().map(str::to_owned);
        // To the choices, where the cursor is on `a`, and back.
        while c.focused_choice().is_none() {
            c.handle(&first, DocumentKey::NextZone).unwrap();
        }
        assert_eq!(c.focused_choice(), Some("a"));
        while c.focused_entry() != field.as_deref() {
            c.handle(&first, DocumentKey::PreviousZone).unwrap();
        }
        draw(&mut c, &first);
        assert_eq!(
            field_enter(&mut c, &first),
            Ok(Outcome::Continue),
            "area {in_area}"
        );
        let second = reply(2, "", vec![choice("next", true), choice("a", true)]);
        draw(&mut c, &second);
        assert_eq!(
            field_enter(&mut c, &second),
            select("next"),
            "area {in_area}"
        );
    }
}

/// A revision that changes no choice, a letter typed and echoed, changes
/// nothing: `a` is still taken at once, and a move not confirmed yet still
/// needs its confirming Enter (KG-08e: the first Enter shows `new`, the
/// second takes it).
#[test]
fn an_echoed_letter_changes_nothing() {
    for in_area in [false, true] {
        let first = reply(1, "", vec![choice("a", true), choice("b", true)]);
        let mut c = reply_controller(&first, in_area);
        types_x(&mut c, &first);
        let second = reply(2, "x", vec![choice("a", true), choice("b", true)]);
        draw(&mut c, &second);
        assert_eq!(field_enter(&mut c, &second), select("a"), "area {in_area}");
        // `new` put first, then a letter echoed before any Enter.
        let mut c = reply_controller(&second, in_area);
        let third = reply(3, "x", vec![choice("new", true), choice("a", true)]);
        draw(&mut c, &third);
        types_x(&mut c, &third);
        let fourth = reply(4, "xx", vec![choice("new", true), choice("a", true)]);
        draw(&mut c, &fourth);
        assert_eq!(
            field_enter(&mut c, &fourth),
            Ok(Outcome::Continue),
            "area {in_area}"
        );
        draw(&mut c, &fourth);
        assert_eq!(
            field_enter(&mut c, &fourth),
            select("new"),
            "area {in_area}"
        );
    }
}

/// A move not confirmed yet is not lifted by a revision after which
/// nothing answers (text entry §5: only the confirming Enter lifts it), as
/// in `manyui-raster`: `a` answers, `new` comes first, `new` is disabled,
/// then enabled again, with no Enter in between. The first Enter only
/// shows `new`, and the second takes it.
#[test]
fn a_move_is_kept_when_nothing_answers() {
    for in_area in [false, true] {
        let first = reply(1, "", vec![choice("a", true)]);
        let mut c = reply_controller(&first, in_area);
        let second = reply(2, "", vec![choice("new", true), choice("a", true)]);
        draw(&mut c, &second);
        let third = reply(3, "", vec![choice("new", false), choice("a", true)]);
        draw(&mut c, &third);
        let fourth = reply(4, "", vec![choice("new", true), choice("a", true)]);
        draw(&mut c, &fourth);
        assert_eq!(
            field_enter(&mut c, &fourth),
            Ok(Outcome::Continue),
            "area {in_area}"
        );
        draw(&mut c, &fourth);
        assert_eq!(
            field_enter(&mut c, &fourth),
            select("new"),
            "area {in_area}"
        );
    }
}

/// An action first never answered (CA-03), so a revision that puts Send
/// before Discard, an action, moves no answer: the first Enter sends.
#[test]
fn send_put_before_an_action_is_taken_by_the_first_enter() {
    for in_area in [false, true] {
        let first = reply(1, "", vec![choice("discard", true), choice("send", true)])
            .with_action("discard")
            .unwrap();
        let mut c = reply_controller(&first, in_area);
        assert_eq!(
            field_enter(&mut c, &first),
            Ok(Outcome::Continue),
            "area {in_area}"
        );
        let second = reply(2, "", vec![choice("send", true), choice("discard", true)])
            .with_action("discard")
            .unwrap();
        draw(&mut c, &second);
        assert_eq!(
            field_enter(&mut c, &second),
            select("send"),
            "area {in_area}"
        );
    }
}

/// A screen not marked OK has no answer (MUI-052), so a revision that
/// marks it OK and puts `new` first moves no answer: the first Enter takes
/// `new`.
#[test]
fn a_first_choice_on_a_screen_marked_ok_by_a_revision_is_taken_at_once() {
    for in_area in [false, true] {
        let unmarked = reply_children("", vec![choice("a", true), choice("b", true)]);
        let first = Document::new("s".into(), "Folder".into(), group("root", "", unmarked))
            .unwrap()
            .with_revision(1);
        assert!(!first.has_ok());
        let mut c = reply_controller(&first, in_area);
        assert_eq!(
            field_enter(&mut c, &first),
            Ok(Outcome::Continue),
            "area {in_area}"
        );
        let second = reply(2, "", vec![choice("new", true), choice("a", true)]);
        draw(&mut c, &second);
        assert_eq!(
            field_enter(&mut c, &second),
            select("new"),
            "area {in_area}"
        );
    }
}

/// Primary+Enter (TA-23, TA-23a): in the subject, where the terminal sends
/// it as Enter, it is Enter, under the rule above; reported as Ctrl+Enter
/// it gives nothing, in the subject as in the message, where Enter is a
/// line break: it never takes a choice from a field by another path.
#[cfg(feature = "crossterm")]
#[test]
fn primary_enter_is_enter_or_nothing() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let first = reply(1, "", vec![choice("a", true)]);
    let ctrl_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL);
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    for in_area in [false, true] {
        let c = reply_controller(&first, in_area).with_key_input(KeyInput::Kitty);
        assert_eq!(c.decode_key(&ctrl_enter), None, "area {in_area}");
        let expected = if in_area {
            insert("\n")
        } else {
            DocumentKey::Activate
        };
        assert_eq!(c.decode_key(&enter), Some(expected), "area {in_area}");
    }
}
