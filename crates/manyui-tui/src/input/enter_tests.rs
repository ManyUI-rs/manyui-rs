// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! An action's Primary+Enter in the terminal (MUI-068 MK-07c): received
//! only with the kitty protocol, acting from every field, consumed when it
//! gives nothing, and left to OK on a screen marked OK.
use super::*;
use manyui_core::{Choice, ShortcutKey, Widget};
#[cfg(feature = "crossterm")]
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const SEND: Shortcut = Shortcut::new(ShortcutKey::Enter).with_primary();

fn entry(id: &str, label: &str) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: label.into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled: true,
        error: None,
    }
}

fn area() -> Widget {
    Widget::TextArea {
        id: "body".into(),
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

fn choice(id: &str, enabled: bool) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled,
    })
}

/// MailClient's compose screen: To, Subject, the message, then Send, an
/// action, and Discard; not marked OK.
fn unbound(send: bool) -> Document {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children: vec![
            entry("to", "To"),
            entry("subject", "Subject"),
            area(),
            choice("send", send),
            choice("discard", true),
        ],
    };
    Document::new("compose".into(), "New message".into(), root)
        .unwrap()
        .with_revision(1)
        .with_action("send")
        .unwrap()
}

/// [`unbound`] with Send on Primary+Enter, enabled or not.
fn compose(send: bool) -> Document {
    unbound(send).with_shortcut("send", SEND).unwrap()
}

fn draw(c: &mut DocumentController, doc: &Document) -> String {
    let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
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

#[cfg(feature = "crossterm")]
fn ctrl_enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)
}

fn select(choice: &str) -> Outcome {
    Outcome::Select(Select {
        screen_id: "compose".into(),
        choice_id: choice.into(),
    })
}

/// The controller on `doc` with `input`, drawn, its focus moved by Tab
/// `tabs` times from To.
fn on(doc: &Document, input: KeyInput, tabs: usize) -> DocumentController {
    let mut c = DocumentController::new(doc).with_key_input(input);
    for _ in 0..tabs {
        c.handle(doc, DocumentKey::NextZone).unwrap();
    }
    draw(&mut c, doc);
    c
}

/// MK-07c-4, MK-12, MK-15: received only with the kitty protocol, and its
/// hint drawn only there.
#[test]
fn the_hint_is_drawn_only_with_the_kitty_protocol() {
    let doc = compose(true);
    for input in [
        KeyInput::Legacy,
        KeyInput::LegacyScreen,
        KeyInput::LegacyXterm,
    ] {
        let mut c = on(&doc, input, 0);
        assert!(!c.receivable(&SEND), "{input:?}");
        let text = draw(&mut c, &doc);
        assert!(text.contains("SEND (send)"), "{text}");
        assert!(!text.contains("Enter"), "{input:?}: {text}");
        // Not received, it acts on nothing: the person reaches Send by Tab.
        assert_eq!(
            c.handle(&doc, DocumentKey::Shortcut(SEND)).unwrap(),
            Outcome::Continue,
            "{input:?}"
        );
    }
    let mut c = on(&doc, KeyInput::Kitty, 0);
    assert!(c.receivable(&SEND));
    let text = draw(&mut c, &doc);
    assert!(text.contains("SEND (send) [Ctrl+Enter]"), "{text}");
}

/// MK-07c-4, MK-12: with the kitty protocol Ctrl+Enter is decoded as the
/// shortcut in every zone; without it, Ctrl+Enter keeps what it did,
/// nothing in an entry and a line break for the line feed in a text area.
#[cfg(feature = "crossterm")]
#[test]
fn ctrl_enter_is_decoded_only_with_the_kitty_protocol() {
    let doc = compose(true);
    for input in [
        KeyInput::Legacy,
        KeyInput::LegacyScreen,
        KeyInput::LegacyXterm,
    ] {
        let c = on(&doc, input, 0);
        assert_eq!(c.decode_key(&ctrl_enter()), None, "{input:?}");
        let c = on(&doc, input, 2);
        assert_eq!(c.focused_area(), Some("body"));
        assert_eq!(c.decode_key(&ctrl_enter()), None, "{input:?}");
        let ctrl_j = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL);
        assert_eq!(
            c.decode_key(&ctrl_j),
            Some(DocumentKey::Edit(TextEdit::Insert("\n".into()))),
            "{input:?}"
        );
    }
    for tabs in 0..5 {
        let c = on(&doc, KeyInput::Kitty, tabs);
        assert_eq!(
            c.decode_key(&ctrl_enter()),
            Some(DocumentKey::Shortcut(SEND)),
            "{tabs}"
        );
    }
    // Enter with another modifier is still no shortcut, and Enter alone
    // keeps its meaning: a line break in the area, Enter in an entry.
    let c = on(&doc, KeyInput::Kitty, 2);
    let shifted = KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    assert_eq!(c.decode_key(&shifted), None);
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        c.decode_key(&enter),
        Some(DocumentKey::Edit(TextEdit::Insert("\n".into())))
    );
    let c = on(&doc, KeyInput::Kitty, 0);
    assert_eq!(c.decode_key(&enter), Some(DocumentKey::Activate));
}

/// MK-07c-1: Primary+Enter acts from anywhere on the screen, a text entry
/// and the text area included, and Enter alone keeps its own meaning: a
/// line break in the area, nothing in an entry on a screen not marked OK.
#[test]
fn primary_enter_sends_from_every_field_and_enter_keeps_its_meaning() {
    let doc = compose(true);
    for tabs in 0..5 {
        let mut c = on(&doc, KeyInput::Kitty, tabs);
        let sent = c.handle(&doc, DocumentKey::Shortcut(SEND)).unwrap();
        assert_eq!(sent, select("send"), "{tabs}");
    }
    let mut c = on(&doc, KeyInput::Kitty, 0);
    assert_eq!(c.focused_entry(), Some("to"));
    assert_eq!(
        c.handle(&doc, DocumentKey::Activate).unwrap(),
        Outcome::Continue
    );
    let mut c = on(&doc, KeyInput::Kitty, 2);
    match c.handle(&doc, DocumentKey::Activate).unwrap() {
        Outcome::Entry(intent) => {
            assert_eq!(intent.widget, "body");
            assert_eq!(intent.edit, TextEdit::Insert("\n".into()));
        }
        other => panic!("{other:?}"),
    }
}

/// MK-07c-6: a bound Primary+Enter whose action is disabled stays
/// consumed: it gives nothing, never a line break in the text area nor
/// Enter in a text entry.
#[test]
fn a_disabled_actions_primary_enter_is_consumed() {
    let doc = compose(false);
    for tabs in 0..4 {
        let mut c = on(&doc, KeyInput::Kitty, tabs);
        let given = c.handle(&doc, DocumentKey::Shortcut(SEND)).unwrap();
        assert_eq!(given, Outcome::Continue, "{tabs}");
        // Nothing was sent: no edit is in flight, so the next key acts.
        assert_eq!(c.edits_in_flight, 0, "{tabs}");
    }
}

/// MK-07c-6, MK-16a: the disabled action's key is still bound, so that the
/// decoder takes it as the shortcut in the text area and the entries,
/// never as a line break or Enter.
#[cfg(feature = "crossterm")]
#[test]
fn a_disabled_actions_ctrl_enter_is_decoded_as_the_shortcut() {
    let doc = compose(false);
    for tabs in 0..4 {
        let c = on(&doc, KeyInput::Kitty, tabs);
        let key = c.decode_key(&ctrl_enter());
        assert_eq!(key, Some(DocumentKey::Shortcut(SEND)), "{tabs}");
    }
    // A screen that binds nothing to it gives nothing for it either, as
    // before MK-07c.
    let c = on(&unbound(true), KeyInput::Kitty, 2);
    assert_eq!(c.decode_key(&ctrl_enter()), None);
}

/// MK-07c-2: a document marked OK after the shortcut, which validation
/// refuses, still never binds Primary+Enter: OK wins, and no hint is drawn.
#[test]
fn ok_keeps_primary_enter_whatever_the_order() {
    let doc = compose(true).with_ok();
    assert!(doc.validate().is_err());
    for tabs in 0..5 {
        let mut c = on(&doc, KeyInput::Kitty, tabs);
        assert_eq!(
            c.handle(&doc, DocumentKey::Shortcut(SEND)).unwrap(),
            Outcome::Continue,
            "{tabs}"
        );
        #[cfg(feature = "crossterm")]
        assert_eq!(c.decode_key(&ctrl_enter()), None, "{tabs}");
    }
    let mut c = on(&doc, KeyInput::Kitty, 0);
    let text = draw(&mut c, &doc);
    assert!(!text.contains("[Ctrl+Enter]"), "{text}");
}

/// MK-07c-3, MK-03: only on a drawn frame, and held while an edit is in
/// flight, then given on the host's answer.
#[test]
fn primary_enter_waits_for_a_frame_and_behind_an_edit() {
    let doc = compose(true);
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    assert_eq!(
        c.handle(&doc, DocumentKey::Shortcut(SEND)).unwrap(),
        Outcome::Continue
    );
    draw(&mut c, &doc);
    let typed = c
        .handle(&doc, DocumentKey::Edit(TextEdit::Insert("x".into())))
        .unwrap();
    assert!(matches!(typed, Outcome::Entry(_)), "{typed:?}");
    assert_eq!(
        c.handle(&doc, DocumentKey::Shortcut(SEND)).unwrap(),
        Outcome::Continue
    );
    assert_eq!(c.held_key(), Some(&DocumentKey::Shortcut(SEND)));
    let answer = compose(true).with_revision(2);
    draw(&mut c, &answer);
    assert_eq!(c.release(&answer).unwrap(), select("send"));
}
