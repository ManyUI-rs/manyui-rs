// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Focus shortcuts in the terminal (MUI-061 IA-18 to IA-18g): a focus move
//! to a tree, table, text entry or text area, as Tab reaching it is, with
//! no intent of its own, not held behind edits in flight, and its hint
//! drawn beside the widget's label only where the key is received.
use super::*;
use manyui_core::{Align, Choice, Column, ShortcutKey, TableRow, TreeRow, Widget};
#[cfg(feature = "crossterm")]
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const SEARCH: Shortcut = Shortcut::new(ShortcutKey::Letter('f')).with_primary();
const FILES: Shortcut = Shortcut::new(ShortcutKey::Letter('l')).with_primary();
const FOLDERS: Shortcut = Shortcut::new(ShortcutKey::Letter('t')).with_primary();
const MESSAGE: Shortcut = Shortcut::new(ShortcutKey::Letter('m')).with_alt();
const ARCHIVE: Shortcut = Shortcut::new(ShortcutKey::Letter('e')).with_primary();

fn entry(id: &str, label: &str, enabled: bool) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: label.into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled,
        error: None,
    }
}

fn area() -> Widget {
    Widget::TextArea {
        id: "message".into(),
        label: "Message".into(),
        value: "ab".into(),
        caret: 2,
        anchor: 2,
        max_length: 10_000,
        max_lines: 1000,
        enabled: true,
        error: None,
        marks: Vec::new(),
    }
}

fn folders() -> Widget {
    Widget::Tree {
        id: "folders".into(),
        columns: vec![Column {
            header: "Folder".into(),
            align: Align::Start,
        }],
        rows: vec![TreeRow {
            id: "inbox".into(),
            depth: 0,
            expandable: false,
            expanded: false,
            cells: vec!["inbox".into()],
        }],
        window: None,
        ancestors: Vec::new(),
        focused: None,
    }
}

fn files() -> Widget {
    Widget::Table {
        id: "files".into(),
        columns: vec![Column {
            header: "Subject".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: ["a1", "b7"]
            .into_iter()
            .map(|id| TableRow {
                id: id.into(),
                cells: vec![id.into()],
            })
            .collect(),
        window: None,
        focused: None,
    }
}

fn choice(id: &str) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled: true,
    })
}

/// MailClient's main screen without marks: a search entry, the folders,
/// the messages, a reply area, a disabled filter, then Archive, an action,
/// and Quit.
fn unmarked() -> Document {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children: vec![
            entry("search", "Search", true),
            folders(),
            files(),
            area(),
            entry("filter", "Filter", false),
            choice("archive"),
            choice("quit"),
        ],
    };
    Document::new("mail".into(), "Inbox".into(), root)
        .unwrap()
        .with_revision(1)
        .with_action("archive")
        .unwrap()
        .with_shortcut("archive", ARCHIVE)
        .unwrap()
}

/// [`unmarked`] with a focus shortcut on the entry, the tree, the table,
/// the area and the disabled entry.
fn mail() -> Document {
    unmarked()
        .with_focus_shortcut("search", SEARCH)
        .unwrap()
        .with_focus_shortcut("folders", FOLDERS)
        .unwrap()
        .with_focus_shortcut("files", FILES)
        .unwrap()
        .with_focus_shortcut("message", MESSAGE)
        .unwrap()
        .with_focus_shortcut("filter", Shortcut::new(ShortcutKey::F(7)))
        .unwrap()
}

fn draw(c: &mut DocumentController, doc: &Document) -> String {
    let mut terminal = Terminal::new(TestBackend::new(60, 30)).unwrap();
    terminal
        .draw(|frame| {
            c.render(frame, frame.area(), doc, &Labels::english())
                .unwrap();
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

/// The controller on `doc` with `input`, drawn once.
fn on(doc: &Document, input: KeyInput) -> DocumentController {
    let mut c = DocumentController::new(doc).with_key_input(input);
    draw(&mut c, doc);
    c
}

fn key(c: &mut DocumentController, doc: &Document, shortcut: Shortcut) -> Outcome {
    c.handle(doc, DocumentKey::Shortcut(shortcut)).unwrap()
}

fn insert(text: &str) -> DocumentKey {
    DocumentKey::Edit(TextEdit::Insert(text.into()))
}

/// The widget the focus is on: an entry's or area's, a tree's or table's.
fn focused(c: &DocumentController) -> Option<&str> {
    c.focused_entry()
        .or_else(|| c.focused_item().map(|(widget, _)| widget))
}

/// IA-18, IA-18c: a focus shortcut moves the focus to its text entry,
/// tree, table or text area from anywhere, a choice included, as Tab
/// reaching it does, and gives nothing else: no selection, no intent, no
/// edit. On the widget that already has the focus it does nothing.
#[test]
fn a_focus_shortcut_moves_into_an_entry_a_tree_a_table_and_an_area() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    // From a choice.
    c.set_focused_choice(&doc, Some("quit")).unwrap();
    assert_eq!(focused(&c), None);
    for (shortcut, widget) in [
        (SEARCH, "search"),
        (FILES, "files"),
        (FOLDERS, "folders"),
        (MESSAGE, "message"),
        (FILES, "files"),
        (SEARCH, "search"),
    ] {
        assert_eq!(key(&mut c, &doc, shortcut), Outcome::Continue, "{widget}");
        assert_eq!(focused(&c), Some(widget));
        // A move, not a select: the core gets nothing either once drawn.
        draw(&mut c, &doc);
        assert_eq!(c.release(&doc).unwrap(), Outcome::Continue, "{widget}");
        // Again on the widget it reached: nothing.
        assert_eq!(key(&mut c, &doc, shortcut), Outcome::Continue, "{widget}");
        assert_eq!(focused(&c), Some(widget));
    }
    // In the table, on the row the focus held; an Enter there is the
    // table's own, once drawn.
    key(&mut c, &doc, FILES);
    assert_eq!(c.focused_item(), Some(("files", "a1")));
    assert_eq!(c.focused_area(), None);
    key(&mut c, &doc, MESSAGE);
    assert_eq!(c.focused_area(), Some("message"));
    // Typing goes to the widget reached.
    key(&mut c, &doc, SEARCH);
    match c.handle(&doc, insert("x")).unwrap() {
        Outcome::Entry(intent) => assert_eq!(intent.widget, "search"),
        outcome => panic!("{outcome:?}"),
    }
}

/// IA-18c: a focus shortcut on a disabled text entry does nothing, the
/// key consumed; and none acts before a frame has been drawn.
#[test]
fn a_focus_shortcut_acts_only_once_drawn_and_not_on_a_disabled_entry() {
    let doc = mail();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    let before = focused(&c).map(str::to_owned);
    assert_eq!(key(&mut c, &doc, SEARCH), Outcome::Continue);
    assert_eq!(focused(&c).map(str::to_owned), before);
    draw(&mut c, &doc);
    key(&mut c, &doc, SEARCH);
    assert_eq!(focused(&c), Some("search"));
    let f7 = Shortcut::new(ShortcutKey::F(7));
    assert_eq!(key(&mut c, &doc, f7), Outcome::Continue);
    assert_eq!(focused(&c), Some("search"));
    // Still F7 in the entry, not an edit.
    assert_eq!(c.held_key(), None);
}

/// IA-18d, MK-03: a focus shortcut is not held behind edits in flight,
/// as Tab is not, so that the characters typed after it go to the widget
/// it reached, in key order; it drops a key held there, the person having
/// gone on. An action's shortcut is held.
#[test]
fn a_focus_move_is_not_held_behind_edits_in_flight() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    key(&mut c, &doc, SEARCH);
    assert!(matches!(
        c.handle(&doc, insert("a")).unwrap(),
        Outcome::Entry(_)
    ));
    // The action's shortcut waits for the host's answer.
    assert_eq!(key(&mut c, &doc, ARCHIVE), Outcome::Continue);
    assert_eq!(c.held_key(), Some(&DocumentKey::Shortcut(ARCHIVE)));
    // The focus shortcut does not, and drops it.
    assert_eq!(key(&mut c, &doc, MESSAGE), Outcome::Continue);
    assert_eq!(c.focused_area(), Some("message"));
    assert_eq!(c.held_key(), None);
    match c.handle(&doc, insert("b")).unwrap() {
        Outcome::Entry(intent) => assert_eq!(intent.widget, "message"),
        outcome => panic!("{outcome:?}"),
    }
    // Into the table too, edits still in flight.
    assert_eq!(key(&mut c, &doc, FILES), Outcome::Continue);
    assert_eq!(c.focused_item(), Some(("files", "a1")));
}

/// MK-12a, IA-18d: the one shortcut outcome a revision gives does not
/// count a focus move, which repeats harmlessly: after an action's
/// shortcut has given its selection, focus shortcuts still move, and
/// moving does not use the guard up.
#[test]
fn a_focus_move_neither_waits_for_nor_uses_the_repeat_guard() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    key(&mut c, &doc, FILES);
    key(&mut c, &doc, SEARCH);
    key(&mut c, &doc, FILES);
    assert!(matches!(key(&mut c, &doc, ARCHIVE), Outcome::Select(_)));
    assert_eq!(key(&mut c, &doc, SEARCH), Outcome::Continue);
    assert_eq!(focused(&c), Some("search"));
    assert_eq!(key(&mut c, &doc, FOLDERS), Outcome::Continue);
    assert_eq!(focused(&c), Some("folders"));
}

/// IA-18g, MK-12, MK-15: the hint stands beside the widget's label in the
/// platform's form, with the labels given; a tree or table, with no label
/// of its own, has it on a row above.
#[test]
fn the_hint_stands_beside_the_label() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    let text = draw(&mut c, &doc);
    assert!(text.contains("Search (Ctrl+F)"), "{text}");
    assert!(text.contains("Message (Alt+M)"), "{text}");
    assert!(text.contains("(Ctrl+T)"), "{text}");
    assert!(text.contains("(Ctrl+L)"), "{text}");
    // The disabled entry keeps its hint: the key is bound there.
    assert!(text.contains("Filter (F7)"), "{text}");
    // Without marks, no hint.
    let doc = unmarked();
    let text = draw(&mut on(&doc, KeyInput::Kitty), &doc);
    assert!(!text.contains("(Ctrl+"), "{text}");
    assert!(!text.contains("(Alt+"), "{text}");
}

/// IA-18f, MK-12, MK-14: where the terminal does not report the key, its
/// hint is not drawn and the key does nothing; Alt with a letter is never
/// received without a keyboard protocol, where it is Escape then the
/// letter.
#[test]
fn a_hint_is_hidden_where_the_key_is_not_received() {
    let alt_l = Shortcut::new(ShortcutKey::Letter('l')).with_alt();
    let doc = unmarked()
        .with_focus_shortcut("files", alt_l)
        .unwrap()
        .with_focus_shortcut("search", SEARCH)
        .unwrap();
    for input in [
        KeyInput::Legacy,
        KeyInput::LegacyScreen,
        KeyInput::LegacyXterm,
    ] {
        let mut c = on(&doc, input);
        assert!(!c.receivable(&alt_l), "{input:?}");
        let text = draw(&mut c, &doc);
        assert!(!text.contains("Alt+L"), "{input:?}: {text}");
        assert!(text.contains("Search (Ctrl+F)"), "{input:?}: {text}");
        key(&mut c, &doc, SEARCH);
        assert_eq!(key(&mut c, &doc, alt_l), Outcome::Continue);
        assert_eq!(focused(&c), Some("search"), "{input:?}");
    }
    let mut c = on(&doc, KeyInput::Kitty);
    let text = draw(&mut c, &doc);
    assert!(text.contains("(Alt+L)"), "{text}");
    key(&mut c, &doc, SEARCH);
    key(&mut c, &doc, alt_l);
    assert_eq!(focused(&c), Some("files"));
}

/// IA-18e, IA-13: a focus shortcut is decoded as the shortcut from a text
/// entry and a text area, where Ctrl+F is no typing, and from a table.
#[cfg(feature = "crossterm")]
#[test]
fn a_focus_shortcut_is_decoded_from_every_zone() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    let ctrl_f = KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL);
    let alt_m = KeyEvent::new(KeyCode::Char('m'), KeyModifiers::ALT);
    for shortcut in [FILES, SEARCH, MESSAGE] {
        key(&mut c, &doc, shortcut);
        assert_eq!(
            c.decode_key(&ctrl_f),
            Some(DocumentKey::Shortcut(SEARCH)),
            "{shortcut:?}"
        );
        assert_eq!(
            c.decode_key(&alt_m),
            Some(DocumentKey::Shortcut(MESSAGE)),
            "{shortcut:?}"
        );
    }
    // Decoded and handled, in the area, it moves: no line, no edit.
    let decoded = c.decode_key(&ctrl_f).unwrap();
    assert_eq!(c.handle(&doc, decoded).unwrap(), Outcome::Continue);
    assert_eq!(focused(&c), Some("search"));
    // Without a keyboard protocol Ctrl+F is received too, from the area.
    c.set_key_input(KeyInput::Legacy);
    key(&mut c, &doc, MESSAGE);
    assert_eq!(focused(&c), Some("search"));
    c.set_key_input(KeyInput::Kitty);
    key(&mut c, &doc, MESSAGE);
    c.set_key_input(KeyInput::Legacy);
    assert_eq!(c.decode_key(&ctrl_f), Some(DocumentKey::Shortcut(SEARCH)));
    assert_ne!(c.decode_key(&alt_m), Some(DocumentKey::Shortcut(MESSAGE)));
}

/// IA-18c, CM-09, CM-17: while a row menu is open, the menu takes every
/// key, so a focus shortcut does nothing; once it is closed, it moves.
#[test]
fn a_focus_shortcut_does_nothing_while_a_menu_is_open() {
    let open = manyui_core::ItemCommand::new("open", "Open");
    let doc = mail().with_item_commands("files", vec![open]).unwrap();
    let mut c = on(&doc, KeyInput::Kitty);
    key(&mut c, &doc, FILES);
    draw(&mut c, &doc);
    assert_eq!(
        c.handle(&doc, DocumentKey::Menu).unwrap(),
        Outcome::Continue
    );
    assert_eq!(c.menu_target(), Some(("files", "a1")));
    assert_eq!(key(&mut c, &doc, SEARCH), Outcome::Continue);
    assert_eq!(c.menu_target(), Some(("files", "a1")));
    assert_eq!(c.focused_item(), Some(("files", "a1")));
    c.handle(&doc, DocumentKey::Cancel).unwrap();
    assert_eq!(c.menu_target(), None);
    key(&mut c, &doc, SEARCH);
    assert_eq!(focused(&c), Some("search"));
}

/// Whether `doc` could be drawn by `c` in a terminal of `width` × `height`.
fn drawn_at(c: &mut DocumentController, doc: &Document, width: u16, height: u16) -> bool {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut result = None;
    terminal
        .draw(|frame| {
            result = Some(c.render(frame, frame.area(), doc, &Labels::english()));
        })
        .unwrap();
    result.unwrap().is_ok()
}

/// IA-18c, IA-18d, MK-03 (Installer's review of `51948ae`): a focus
/// shortcut pressed between the host's answer and its frame moves, as
/// Shift+Tab does there, so that the next characters go to the widget it
/// reached, never to the one it left. It is read against the last frame
/// drawn: the same key to the same widget.
#[test]
fn a_focus_shortcut_moves_between_a_revision_and_its_frame() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    key(&mut c, &doc, MESSAGE);
    draw(&mut c, &doc);
    match c.handle(&doc, insert("x")).unwrap() {
        Outcome::Entry(intent) => assert_eq!(intent.widget, "message"),
        outcome => panic!("{outcome:?}"),
    }
    // The host's answer, not drawn yet.
    let two = mail().with_revision(2);
    assert_eq!(key(&mut c, &two, SEARCH), Outcome::Continue);
    assert_eq!(focused(&c), Some("search"));
    match c.handle(&two, insert("y")).unwrap() {
        Outcome::Entry(intent) => assert_eq!(intent.widget, "search"),
        outcome => panic!("{outcome:?}"),
    }
}

/// IA-18c, MK-03: a key the last frame drawn did not show for that widget
/// does nothing until a frame shows it: a focus shortcut a revision adds,
/// or one it gives to another widget; once drawn, it moves.
#[test]
fn a_focus_shortcut_a_revision_changes_waits_for_its_frame() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    key(&mut c, &doc, MESSAGE);
    // Ctrl+F now goes to the table, and Ctrl+K to the tree.
    let ctrl_k = Shortcut::new(ShortcutKey::Letter('k')).with_primary();
    let two = unmarked()
        .with_revision(2)
        .with_focus_shortcut("files", SEARCH)
        .unwrap()
        .with_focus_shortcut("folders", ctrl_k)
        .unwrap()
        .with_focus_shortcut("message", MESSAGE)
        .unwrap();
    for shortcut in [SEARCH, ctrl_k] {
        assert_eq!(key(&mut c, &two, shortcut), Outcome::Continue);
        assert_eq!(focused(&c), Some("message"), "{shortcut:?}");
    }
    // Nor one the revision no longer binds.
    assert_eq!(key(&mut c, &two, FILES), Outcome::Continue);
    assert_eq!(focused(&c), Some("message"));
    // What both show moves.
    c.set_focused_choice(&two, Some("quit")).unwrap();
    key(&mut c, &two, MESSAGE);
    assert_eq!(focused(&c), Some("message"));
    draw(&mut c, &two);
    key(&mut c, &two, SEARCH);
    assert_eq!(focused(&c), Some("files"));
    key(&mut c, &two, ctrl_k);
    assert_eq!(focused(&c), Some("folders"));
}

/// IA-18c, MK-03: nothing before the first frame, and nothing after a
/// frame that failed, until one is drawn.
#[test]
fn a_focus_shortcut_does_nothing_after_a_frame_that_failed() {
    let doc = mail();
    let mut c = on(&doc, KeyInput::Kitty);
    key(&mut c, &doc, MESSAGE);
    assert!(!drawn_at(&mut c, &doc, 2, 1));
    assert_eq!(key(&mut c, &doc, SEARCH), Outcome::Continue);
    assert_eq!(focused(&c), Some("message"));
    assert!(drawn_at(&mut c, &doc, 60, 30));
    key(&mut c, &doc, SEARCH);
    assert_eq!(focused(&c), Some("search"));
}

/// IA-18c, IF-19: without regions, the host's initial focus waits for a
/// frame that shows it; Tab before that frame is the person's own move,
/// and the relative edit typed in the entry it reached is sent.
#[test]
fn tab_before_the_first_frame_sends_an_edit_to_the_entry_reached() {
    let doc = mail().with_initial_focus("files").unwrap();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    assert_eq!(c.focused_item(), Some(("files", "a1")));
    // The host's focus: nothing acts there before a frame.
    assert_eq!(
        c.handle(&doc, DocumentKey::Activate).unwrap(),
        Outcome::Continue
    );
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(focused(&c), Some("search"));
    match c.handle(&doc, insert("x")).unwrap() {
        Outcome::Entry(intent) => assert_eq!(intent.widget, "search"),
        outcome => panic!("{outcome:?}"),
    }
}
