// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! A text area in the terminal (MUI-059 TA-51, TA-21, TA-30, TA-60 to
//! TA-64): typing, Enter, Tab, wrapping, the visual moves bound to the
//! frame drawn, paste, the height share and the full view.
use super::*;
use manyui_core::{Choice, Widget};
use ratatui::{backend::TestBackend, layout::Position, Terminal};

fn area(id: &str, value: &str, caret: u32) -> Widget {
    Widget::TextArea {
        id: id.into(),
        label: "Message".into(),
        value: value.into(),
        caret,
        anchor: caret,
        max_length: 10_000,
        max_lines: 1000,
        enabled: true,
        error: None,
        marks: Vec::new(),
    }
}

fn choice(id: &str) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled: true,
    })
}

fn screen(revision: u64, children: Vec<Widget>) -> Document {
    Document::new(
        "reply".into(),
        "Reply".into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children,
        },
    )
    .unwrap()
    .with_revision(revision)
}

/// Draw `doc` on a terminal of this size: the rows drawn, right-trimmed,
/// and the cursor.
fn drawn(
    c: &mut DocumentController,
    doc: &Document,
    width: u16,
    height: u16,
) -> Result<(Vec<String>, Position), RenderError> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut result = Ok(());
    terminal
        .draw(|frame| {
            result = c
                .render(frame, frame.area(), doc, &Labels::english())
                .map(|_| ());
        })
        .unwrap();
    result?;
    let buffer = terminal.backend().buffer().clone();
    let rows = (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect();
    Ok((rows, terminal.get_cursor_position().unwrap()))
}

fn insert(text: &str) -> DocumentKey {
    DocumentKey::Edit(TextEdit::Insert(text.into()))
}

/// The edit an outcome sends to `body` on `revision`, if it is one.
fn sent(outcome: Result<Outcome, StaleScreen>, revision: u64) -> Option<TextEdit> {
    match outcome {
        Ok(Outcome::Entry(intent)) => {
            assert_eq!(intent.screen_id, "reply");
            assert_eq!(intent.widget, "body");
            assert_eq!(intent.revision, Some(revision));
            Some(intent.edit)
        }
        Ok(Outcome::Continue) => None,
        other => panic!("{other:?}"),
    }
}

fn to(n: u32) -> Option<TextEdit> {
    Some(TextEdit::Caret(CaretMove::To(n)))
}

/// A long first line, wrapped at 15 columns in a terminal 20 wide, then a
/// short one: rows `[0, 15)`, `[15, 30)`, `[30, 33)` and `[34, 45)`.
const WRAPPED: &str = "one two three four five six seven\nsecond line";

fn wrapped(revision: u64, caret: u32) -> Document {
    screen(revision, vec![area("body", WRAPPED, caret), choice("send")])
}

#[test]
fn typing_in_a_text_area_gives_entry_intents() {
    let doc = screen(3, vec![area("body", "ab", 2), choice("send")]).with_ok();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_entry(), Some("body"));
    assert_eq!(c.focused_area(), Some("body"));
    for (key, edit) in [
        (insert("c"), TextEdit::Insert("c".into())),
        (insert("a\nb"), TextEdit::Insert("a\nb".into())),
        (DocumentKey::Edit(TextEdit::Backspace), TextEdit::Backspace),
        (DocumentKey::Edit(TextEdit::Delete), TextEdit::Delete),
        (DocumentKey::Left, TextEdit::Caret(CaretMove::Left)),
        (DocumentKey::Right, TextEdit::Caret(CaretMove::Right)),
        (
            DocumentKey::Edit(TextEdit::Caret(CaretMove::Home)),
            TextEdit::Caret(CaretMove::Home),
        ),
        (
            DocumentKey::Edit(TextEdit::Caret(CaretMove::To(1))),
            TextEdit::Caret(CaretMove::To(1)),
        ),
        // Enter is a line break, even on a screen marked OK (TA-22, TA-10a).
        (DocumentKey::Activate, TextEdit::Insert("\n".into())),
    ] {
        assert_eq!(sent(c.handle(&doc, key), 3), Some(edit));
    }
    // What the document refuses is not sent: a CR, a form feed, the
    // edits of stage 2 (TA-60), and a caret off the value.
    for key in [
        insert("a\rb"),
        insert("\u{C}"),
        insert("\u{2028}"),
        insert(""),
        DocumentKey::Edit(TextEdit::Undo),
        DocumentKey::Edit(TextEdit::Redo),
        DocumentKey::Edit(TextEdit::Caret(CaretMove::ExtendLeft)),
        DocumentKey::Edit(TextEdit::Caret(CaretMove::ExtendTo(1))),
        DocumentKey::Edit(TextEdit::Caret(CaretMove::SelectAll)),
        DocumentKey::Edit(TextEdit::Caret(CaretMove::To(9))),
        DocumentKey::SortNext,
        DocumentKey::Back,
    ] {
        assert_eq!(
            c.handle(&doc, key.clone()),
            Ok(Outcome::Continue),
            "{key:?}"
        );
    }
    // Before a frame has drawn the area, the keys computed from it give
    // nothing (TA-21), with no edit in flight.
    let mut c = DocumentController::new(&doc);
    for key in [
        DocumentKey::Previous,
        DocumentKey::Next,
        DocumentKey::PageUp,
        DocumentKey::PageDown,
        DocumentKey::Top,
        DocumentKey::Bottom,
    ] {
        assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
        assert_eq!(c.held_key(), None);
    }
    assert_eq!(c.focused_area(), Some("body"));
    // Ctrl+C and Escape are never trapped.
    assert_eq!(c.handle(&doc, DocumentKey::Cancel), Ok(Outcome::Cancel));
    assert_eq!(
        c.handle(&doc, DocumentKey::Interrupt),
        Ok(Outcome::Interrupt)
    );
}

#[test]
fn tab_leaves_a_text_area_and_reaches_ok() {
    let doc = screen(1, vec![area("body", "ab", 2), choice("send")]).with_ok();
    let mut c = DocumentController::new(&doc);
    drawn(&mut c, &doc, 40, 12).unwrap();
    assert_eq!(c.focused_area(), Some("body"));
    assert_eq!(c.handle(&doc, DocumentKey::NextZone), Ok(Outcome::Continue));
    assert_eq!(c.focused_area(), None);
    assert_eq!(c.focused_entry(), None);
    assert_eq!(c.focused_choice(), Some("send"));
    drawn(&mut c, &doc, 40, 12).unwrap();
    // Out of the area, Enter is the screen's again (TA-23).
    assert_eq!(
        c.handle(&doc, DocumentKey::Activate),
        Ok(Outcome::Select(Select {
            screen_id: "reply".into(),
            choice_id: "send".into(),
        }))
    );
    assert_eq!(
        c.handle(&doc, DocumentKey::PreviousZone),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_area(), Some("body"));
}

#[cfg(feature = "crossterm")]
#[test]
fn keys_decode_for_a_text_area() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    let doc = screen(1, vec![area("body", "ab", 2), choice("send")]);
    let c = DocumentController::new(&doc);
    let key = |code, modifiers| c.decode_key(&KeyEvent::new(code, modifiers));
    let (none, shift, ctrl) = (
        KeyModifiers::NONE,
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
    );
    assert_eq!(key(KeyCode::Enter, none), Some(insert("\n")));
    // Ctrl+Enter reported as such gives nothing, and so does Enter with
    // another modifier: none of them changes meaning when Ctrl+Enter
    // becomes OK or an action's key (TA-23, MK-07c, TA-60).
    for modifiers in [ctrl, shift, KeyModifiers::ALT, ctrl | shift] {
        assert_eq!(key(KeyCode::Enter, modifiers), None, "{modifiers:?}");
    }
    // Without the kitty protocol, Ctrl+J is the line feed a terminal sends
    // for Ctrl+Enter: a line break. With it, a real Ctrl+J: nothing.
    for (input, expected) in [
        (KeyInput::Legacy, Some(insert("\n"))),
        (KeyInput::LegacyScreen, Some(insert("\n"))),
        (KeyInput::LegacyXterm, Some(insert("\n"))),
        (KeyInput::Kitty, None),
    ] {
        let c = DocumentController::new(&doc).with_key_input(input);
        let ctrl_j = KeyEvent::new(KeyCode::Char('j'), ctrl);
        assert_eq!(c.decode_key(&ctrl_j), expected, "{input:?}");
        let enter = KeyEvent::new(KeyCode::Enter, none);
        assert_eq!(c.decode_key(&enter), Some(insert("\n")), "{input:?}");
        assert_eq!(
            c.decode_key(&KeyEvent::new(KeyCode::Enter, ctrl)),
            None,
            "{input:?}"
        );
    }
    let mut repeated = KeyEvent::new(KeyCode::Enter, none);
    repeated.kind = KeyEventKind::Repeat;
    assert_eq!(c.decode_key(&repeated), Some(insert("\n")));
    assert_eq!(key(KeyCode::Char('x'), none), Some(insert("x")));
    assert_eq!(key(KeyCode::Tab, none), Some(DocumentKey::NextZone));
    assert_eq!(
        key(KeyCode::BackTab, shift),
        Some(DocumentKey::PreviousZone)
    );
    assert_eq!(key(KeyCode::Up, none), Some(DocumentKey::Previous));
    assert_eq!(key(KeyCode::Down, none), Some(DocumentKey::Next));
    assert_eq!(key(KeyCode::PageUp, none), Some(DocumentKey::PageUp));
    assert_eq!(key(KeyCode::PageDown, none), Some(DocumentKey::PageDown));
    assert_eq!(key(KeyCode::Home, none), Some(DocumentKey::Top));
    assert_eq!(key(KeyCode::End, none), Some(DocumentKey::Bottom));
    assert_eq!(
        key(KeyCode::Home, ctrl),
        Some(DocumentKey::Edit(TextEdit::Caret(CaretMove::Home)))
    );
    assert_eq!(
        key(KeyCode::End, ctrl),
        Some(DocumentKey::Edit(TextEdit::Caret(CaretMove::End)))
    );
    assert_eq!(key(KeyCode::Esc, none), Some(DocumentKey::Cancel));
    assert_eq!(key(KeyCode::Char('c'), ctrl), Some(DocumentKey::Interrupt));
    // The keys of stage 2 give nothing (TA-60).
    for (code, modifiers) in [
        (KeyCode::Left, shift),
        (KeyCode::Right, shift),
        (KeyCode::Up, shift),
        (KeyCode::Down, shift),
        (KeyCode::Home, shift),
        (KeyCode::End, shift),
        (KeyCode::Char('a'), ctrl),
        (KeyCode::Char('z'), ctrl),
        (KeyCode::Char('y'), ctrl),
        (KeyCode::Char('Z'), ctrl | shift),
        (KeyCode::Char('x'), ctrl),
    ] {
        assert_eq!(key(code, modifiers), None, "{code:?} {modifiers:?}");
    }
}

#[test]
fn a_text_area_wraps_at_clusters_with_the_cursor_at_the_caret() {
    let doc = wrapped(1, 9);
    let mut c = DocumentController::new(&doc);
    let (rows, cursor) = drawn(&mut c, &doc, 20, 12).unwrap();
    assert_eq!(
        rows[1..6],
        [
            "│Message:          │",
            "│  one two three f │",
            "│  our five six se │",
            "│  ven             │",
            "│  second line     │",
        ]
    );
    // The area takes the rest of the body (TA-61): eight rows, then Send.
    assert_eq!(rows[10], "│SEND (send)       │");
    assert_eq!(cursor, Position { x: 12, y: 2 });
    // At a soft break, the caret is at the start of the next row.
    let doc = wrapped(2, 15);
    let (_, cursor) = drawn(&mut c, &doc, 20, 12).unwrap();
    assert_eq!(cursor, Position { x: 3, y: 3 });
    // At the end of a hard line, after its last cell.
    let doc = wrapped(3, 33);
    let (_, cursor) = drawn(&mut c, &doc, 20, 12).unwrap();
    assert_eq!(cursor, Position { x: 6, y: 4 });
    // A cluster is never cut, and wide ones take two cells: fifteen
    // cells fit, the last column kept for the caret.
    let value =
        "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}\u{4E2D}\u{6587}\u{4E2D}\u{6587}x";
    let doc = screen(4, vec![area("body", value, 0), choice("send")]);
    let (rows, _) = drawn(&mut c, &doc, 20, 12).unwrap();
    assert_eq!(
        rows[2..4],
        [
            "│  e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}\u{4E2D} \u{6587} \u{4E2D} \u{6587}  │",
            "│  x               │",
        ]
    );
}

#[test]
fn up_and_down_cross_wrapped_rows_at_the_column_kept() {
    let mut c = DocumentController::new(&wrapped(1, 9));
    let mut revision = 1;
    let mut caret = 9;
    // Each move is applied by the host as a new revision, then drawn.
    let mut press = |c: &mut DocumentController, key: DocumentKey| {
        let doc = wrapped(revision, caret);
        drawn(c, &doc, 20, 12).unwrap();
        let edit = sent(c.handle(&doc, key), revision);
        if let Some(TextEdit::Caret(CaretMove::To(n))) = edit {
            caret = n;
            revision += 1;
        }
        edit
    };
    // Up on the first row goes to the start of the value, keeping the
    // column for the next vertical move.
    assert_eq!(press(&mut c, DocumentKey::Previous), to(0));
    assert_eq!(press(&mut c, DocumentKey::Previous), None);
    // Down, Down to a shorter row, then Down again at the column kept.
    assert_eq!(press(&mut c, DocumentKey::Next), to(24));
    assert_eq!(press(&mut c, DocumentKey::Next), to(33));
    assert_eq!(press(&mut c, DocumentKey::Next), to(43));
    // Down on the last row goes to the end of the value.
    assert_eq!(press(&mut c, DocumentKey::Next), to(45));
    assert_eq!(press(&mut c, DocumentKey::Next), None);
    assert_eq!(press(&mut c, DocumentKey::Previous), to(33));
    assert_eq!(press(&mut c, DocumentKey::Previous), to(24));
    // Home and End go to the ends of the visual row; End on a soft row
    // stops before its last cluster, which the next row would draw.
    assert_eq!(press(&mut c, DocumentKey::Bottom), to(29));
    assert_eq!(press(&mut c, DocumentKey::Top), to(15));
    // Home at the start of the row moves nothing: nothing is sent.
    assert_eq!(press(&mut c, DocumentKey::Top), None);
    // The column is the caret's again after Home.
    assert_eq!(press(&mut c, DocumentKey::Previous), to(0));
    // Page Down moves as many rows as the area shows, eight here.
    assert_eq!(press(&mut c, DocumentKey::PageDown), to(34));
    assert_eq!(press(&mut c, DocumentKey::PageUp), to(0));
}

/// Thirty lines `line 0` to `line 29`, the caret at the start of `line`.
fn long(revision: u64, line: u32) -> Document {
    let value: Vec<String> = (0..30).map(|n| format!("line {n}")).collect();
    let caret: u32 = value
        .iter()
        .take(line as usize)
        .map(|l| l.chars().count() as u32 + 1)
        .sum();
    screen(
        revision,
        vec![area("body", &value.join("\n"), caret), choice("send")],
    )
}

#[test]
fn a_text_area_scrolls_to_keep_the_caret_in_view() {
    // Inside the border: the label, six rows of area, then Send.
    let first = |rows: &[String]| {
        rows[2]
            .trim_start_matches("│  ")
            .trim_end_matches(' ')
            .to_owned()
    };
    let mut c = DocumentController::new(&long(1, 29));
    let (rows, cursor) = drawn(&mut c, &long(1, 29), 30, 10).unwrap();
    assert!(first(&rows).starts_with("line 24"), "{rows:#?}");
    assert_eq!(rows[7], "│  line 29                   │");
    assert_eq!(rows[8], "│SEND (send)                 │");
    assert_eq!(cursor, Position { x: 3, y: 7 });
    let (rows, cursor) = drawn(&mut c, &long(2, 0), 30, 10).unwrap();
    assert!(first(&rows).starts_with("line 0"));
    assert_eq!(cursor, Position { x: 3, y: 2 });
    // Down to line 5: one line of margin below the caret, so the area
    // scrolls by one.
    let (rows, cursor) = drawn(&mut c, &long(3, 5), 30, 10).unwrap();
    assert!(first(&rows).starts_with("line 1"));
    assert_eq!(cursor, Position { x: 3, y: 6 });
    let (rows, _) = drawn(&mut c, &long(4, 7), 30, 10).unwrap();
    assert!(first(&rows).starts_with("line 3"));
    // A new revision keeps the position while the caret stays in view
    // (TA-62), with its margin above too.
    let (rows, cursor) = drawn(&mut c, &long(5, 5), 30, 10).unwrap();
    assert!(first(&rows).starts_with("line 3"));
    assert_eq!(cursor, Position { x: 3, y: 4 });
    let (rows, cursor) = drawn(&mut c, &long(6, 3), 30, 10).unwrap();
    assert!(first(&rows).starts_with("line 2"));
    assert_eq!(cursor, Position { x: 3, y: 3 });
    // Three rows high, there is no margin.
    let mut c = DocumentController::new(&long(1, 2));
    let (rows, cursor) = drawn(&mut c, &long(1, 2), 30, 7).unwrap();
    assert!(first(&rows).starts_with("line 0"));
    assert_eq!(cursor, Position { x: 3, y: 4 });
}

#[test]
fn a_paste_is_normalised_and_split_at_clusters() {
    let doc = screen(1, vec![area("body", "", 0), choice("send")]);
    let mut c = DocumentController::new(&doc);
    // CR LF, CR, NEL and U+2028 become LF, a TAB one space, other
    // controls go.
    let keys = c.decode_paste("Hello,\r\nthe logs:\rone\u{85}two\u{2028}\u{7}three\u{1B}[2J\t!");
    assert_eq!(keys, [insert("Hello,\nthe logs:\none\ntwo\nthree[2J !")]);
    assert_eq!(
        sent(c.handle(&doc, keys[0].clone()), 1),
        Some(TextEdit::Insert(
            "Hello,\nthe logs:\none\ntwo\nthree[2J !".into()
        ))
    );
    // A long paste is cut into inserts of at most 65,536 bytes, never
    // inside a cluster, sent in order.
    let long = "e\u{301}".repeat(30_000) + "\r\n" + &"x".repeat(10);
    let keys = c.decode_paste(&long);
    assert_eq!(keys.len(), 2);
    let mut joined = String::new();
    for key in &keys {
        let DocumentKey::Edit(TextEdit::Insert(text)) = key else {
            panic!("{key:?}");
        };
        assert!(text.len() <= manyui_core::MAX_AREA_INSERT_BYTES);
        assert!(!text.starts_with('\u{301}'));
        joined.push_str(text);
        assert!(sent(c.handle(&doc, key.clone()), 1).is_some());
    }
    assert_eq!(joined, "e\u{301}".repeat(30_000) + "\n" + &"x".repeat(10));
    // Into a text entry, one insert, its line breaks as spaces.
    let entry = Widget::TextEntry {
        id: "subject".into(),
        label: "Subject".into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled: true,
        error: None,
    };
    let doc = screen(1, vec![entry, area("body", "", 0)]);
    let c = DocumentController::new(&doc);
    assert_eq!(c.focused_entry(), Some("subject"));
    assert_eq!(c.decode_paste("Re:\r\nlogs\u{7}"), [insert("Re: logs")]);
    assert_eq!(c.decode_paste(&"x".repeat(2000)), []);
    // Nothing without a field.
    let doc = screen(1, vec![choice("send")]);
    let c = DocumentController::new(&doc);
    assert_eq!(c.decode_paste("x"), []);
}

#[test]
fn a_pasted_tab_becomes_one_space_in_an_area_and_an_entry() {
    // TA-11 and MUI-048, the owner's decision of 2026-12-31: a TAB keeps
    // the words apart, and the insert sent is one the core accepts.
    let doc = screen(1, vec![area("body", "", 0), choice("send")]);
    let mut c = DocumentController::new(&doc);
    let keys = c.decode_paste("name\tsize");
    assert_eq!(keys, [insert("name size")]);
    let edit = sent(c.handle(&doc, keys[0].clone()), 1);
    assert_eq!(edit, Some(TextEdit::Insert("name size".into())));
    assert_eq!(c.decode_paste("name\t"), [insert("name ")]);
    assert_eq!(c.decode_paste("a\t\r\n\tb"), [insert("a \n b")]);

    let entry = Widget::TextEntry {
        id: "subject".into(),
        label: "Subject".into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled: true,
        error: None,
    };
    let doc = screen(1, vec![entry, area("body", "", 0)]);
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_entry(), Some("subject"));
    let keys = c.decode_paste("name\tsize");
    assert_eq!(keys, [insert("name size")]);
    let Ok(Outcome::Entry(intent)) = c.handle(&doc, keys[0].clone()) else {
        panic!("no entry intent");
    };
    assert_eq!(intent.widget, "subject");
    assert_eq!(intent.edit, TextEdit::Insert("name size".into()));
    assert_eq!(doc.check_entry_intent(&intent), Ok(()));
    assert_eq!(c.decode_paste("name\t"), [insert("name ")]);
    assert_eq!(c.decode_paste("a\t\r\n\tb"), [insert("a   b")]);
}

#[test]
fn two_text_areas_share_the_height_left() {
    let two = |a: &str, b: &str| screen(1, vec![area("a", a, 0), area("b", b, 0), choice("send")]);
    let doc = two("x\ny\nz\nw\nv", "1\n2\n3\n4\n5\n6");
    let mut c = DocumentController::new(&doc);
    // Twelve rows inside: two labels and Send, nine rows shared, the odd
    // one to the first area.
    let (rows, _) = drawn(&mut c, &doc, 20, 14).unwrap();
    assert_eq!(rows[1], "│Message:          │");
    assert_eq!(rows[6], "│  v               │");
    assert_eq!(rows[7], "│Message:          │");
    assert_eq!(rows[11], "│  4               │");
    assert_eq!(rows[12], "│SEND (send)       │");
    // Never more than `max_lines` rows: the other area takes the rest.
    let short = Widget::TextArea {
        id: "a".into(),
        label: "Message".into(),
        value: "x".into(),
        caret: 0,
        anchor: 0,
        max_length: 100,
        max_lines: 2,
        enabled: true,
        error: None,
        marks: Vec::new(),
    };
    let doc = screen(1, vec![short, area("b", "1", 0), choice("send")]);
    let mut c = DocumentController::new(&doc);
    let (rows, _) = drawn(&mut c, &doc, 20, 14).unwrap();
    assert_eq!(rows[4], "│Message:          │");
    assert_eq!(rows[12], "│SEND (send)       │");
    // Too little room: each keeps three rows and the page scrolls.
    let doc = two("x", "1");
    let mut c = DocumentController::new(&doc);
    let (rows, _) = drawn(&mut c, &doc, 20, 8).unwrap();
    assert_eq!(rows[1], "│Message:          │");
    assert_eq!(rows[5], "│Message:          │");
}

#[test]
fn a_full_view_draws_the_whole_value_or_refuses() {
    let full = long(1, 0).with_requires_full_view().unwrap();
    let mut c = DocumentController::new(&full);
    // Thirty lines, the label and Send: 32 rows inside the border.
    let (rows, _) = drawn(&mut c, &full, 30, 34).unwrap();
    assert_eq!(rows[2], "│  line 0                    │");
    assert_eq!(rows[31], "│  line 29                   │");
    assert_eq!(rows[32], "│SEND (send)                 │");
    assert_eq!(
        drawn(&mut c, &full, 30, 33).unwrap_err(),
        RenderError::ContentDoesNotFit
    );
    // Even with the caret at the end, nothing is scrolled away.
    let end = long(2, 29).with_requires_full_view().unwrap();
    let (rows, _) = drawn(&mut c, &end, 30, 34).unwrap();
    assert_eq!(rows[2], "│  line 0                    │");
    // `max_lines` no longer caps the height: every wrapped row is drawn.
    let capped = Widget::TextArea {
        id: "body".into(),
        label: "Message".into(),
        value: "a b c d e f g h i j k l m n o p q r s t".into(),
        caret: 0,
        anchor: 0,
        max_length: 100,
        max_lines: 1,
        enabled: true,
        error: None,
        marks: Vec::new(),
    };
    let doc = screen(1, vec![capped, choice("send")])
        .with_requires_full_view()
        .unwrap();
    let mut c = DocumentController::new(&doc);
    let (rows, _) = drawn(&mut c, &doc, 20, 7).unwrap();
    assert_eq!(rows[2], "│  a b c d e f g h │");
    assert_eq!(rows[3], "│   i j k l m n o  │");
    assert_eq!(rows[4], "│  p q r s t       │");
    assert_eq!(rows[5], "│SEND (send)       │");
    // Two areas of 15 and 3 rows in 20 rows left: both fit.
    let lines = |n: usize| vec!["x"; n].join("\n");
    let doc = screen(1, vec![area("a", &lines(15), 0), area("b", &lines(3), 0)])
        .with_requires_full_view()
        .unwrap();
    let mut c = DocumentController::new(&doc);
    assert!(drawn(&mut c, &doc, 20, 22).is_ok());
}

#[test]
fn a_computed_move_is_held_while_an_edit_is_in_flight() {
    let mut c = DocumentController::new(&wrapped(1, 9));
    drawn(&mut c, &wrapped(1, 9), 20, 12).unwrap();
    assert_eq!(
        sent(c.handle(&wrapped(1, 9), insert("x")), 1),
        Some(TextEdit::Insert("x".into()))
    );
    // Down waits for the answer: it is computed from the frame that
    // shows it.
    assert_eq!(
        c.handle(&wrapped(1, 9), DocumentKey::Next),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.held_key(), Some(&DocumentKey::Next));
    // Enter is a line break: an edit, never held, and it drops the key
    // held before it, in key order.
    assert_eq!(
        sent(c.handle(&wrapped(1, 9), DocumentKey::Activate), 1),
        Some(TextEdit::Insert("\n".into()))
    );
    assert_eq!(c.held_key(), None);
    assert_eq!(
        c.handle(&wrapped(1, 9), DocumentKey::Next),
        Ok(Outcome::Continue)
    );
    // The first answer: one edit still in flight, nothing released.
    let second = wrapped(2, 10);
    drawn(&mut c, &second, 20, 12).unwrap();
    assert_eq!(c.release(&second), Ok(Outcome::Continue));
    assert_eq!(c.held_key(), Some(&DocumentKey::Next));
    // The last answer, drawn: Down from its own frame and revision.
    let third = wrapped(3, 9);
    drawn(&mut c, &third, 20, 12).unwrap();
    assert_eq!(sent(c.release(&third), 3), to(24));
    assert_eq!(c.held_key(), None);
    // A key held, then Tab: the focus moved, so it is dropped (MUI-048
    // §4).
    let doc = screen(1, vec![area("body", WRAPPED, 9), choice("send")]);
    let mut c = DocumentController::new(&doc);
    drawn(&mut c, &doc, 20, 12).unwrap();
    assert!(sent(c.handle(&doc, insert("x")), 1).is_some());
    assert_eq!(c.handle(&doc, DocumentKey::Next), Ok(Outcome::Continue));
    assert_eq!(c.handle(&doc, DocumentKey::NextZone), Ok(Outcome::Continue));
    assert_eq!(c.held_key(), None);
}

#[test]
fn a_computed_move_is_bound_to_the_revision_drawn() {
    let mut c = DocumentController::new(&wrapped(1, 9));
    drawn(&mut c, &wrapped(1, 9), 20, 12).unwrap();
    // A new revision not yet drawn: its layout is not known, so Down,
    // Home and End give nothing until a frame shows it.
    let second = wrapped(2, 15);
    for key in [DocumentKey::Next, DocumentKey::Top, DocumentKey::Bottom] {
        assert_eq!(c.handle(&second, key), Ok(Outcome::Continue));
    }
    // Relative edits compose and need no frame.
    assert_eq!(
        sent(c.handle(&second, DocumentKey::Right), 2),
        Some(TextEdit::Caret(CaretMove::Right))
    );
    let third = wrapped(3, 15);
    drawn(&mut c, &third, 20, 12).unwrap();
    assert_eq!(sent(c.handle(&third, DocumentKey::Next), 3), to(30));
    // Drawn at another width, the move is the new layout's.
    let mut c = DocumentController::new(&third);
    drawn(&mut c, &third, 40, 12).unwrap();
    assert_eq!(sent(c.handle(&third, DocumentKey::Next), 3), to(45));
}

#[test]
fn a_text_area_with_marks_is_refused() {
    let marked = Widget::TextArea {
        id: "body".into(),
        label: "Message".into(),
        value: "teh".into(),
        caret: 0,
        anchor: 0,
        max_length: 100,
        max_lines: 10,
        enabled: true,
        error: None,
        marks: vec![manyui_core::TextMark {
            start: 0,
            end: 3,
            kind: manyui_core::MarkKind::Spelling,
            note: None,
        }],
    };
    let doc = screen(1, vec![marked]);
    let mut c = DocumentController::new(&doc);
    assert_eq!(
        drawn(&mut c, &doc, 20, 12).unwrap_err(),
        RenderError::UnsupportedWidget
    );
}

#[test]
fn the_unpaged_renderer_refuses_a_text_area() {
    let doc = wrapped(1, 0);
    let mut terminal = Terminal::new(TestBackend::new(20, 12)).unwrap();
    let mut result = Ok(());
    terminal
        .draw(|frame| {
            result = crate::render_document(frame, frame.area(), &doc, None);
        })
        .unwrap();
    assert_eq!(result, Err(RenderError::UnsupportedWidget));
}

/// MailClient's reply in regions (MUI-070): folders beside the message,
/// whose area takes the rest of its own region (TA-61).
fn in_regions(revision: u64) -> Document {
    let folders = Widget::Table {
        id: "folders".into(),
        columns: vec![manyui_core::Column {
            header: "Folder".into(),
            align: manyui_core::Align::Start,
        }],
        sort: None,
        rows: ["inbox", "sent"]
            .iter()
            .map(|id| manyui_core::TableRow {
                id: (*id).into(),
                cells: vec![(*id).into()],
            })
            .collect(),
        window: None,
        focused: None,
    };
    let group = |id: &str, label: &str, children| Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    };
    Document::new(
        "reply".into(),
        "Reply".into(),
        group(
            "root",
            "",
            vec![
                group("nav", "Folders", vec![folders]),
                group(
                    "main",
                    "Reply",
                    vec![area("body", "Hello,\n\nThanks.", 0), choice("send")],
                ),
            ],
        ),
    )
    .unwrap()
    .with_revision(revision)
    .with_regions(&[
        ("nav", manyui_core::RegionRole::Navigation),
        ("main", manyui_core::RegionRole::Main),
    ])
    .unwrap()
}

#[test]
fn a_text_area_takes_the_rest_of_its_region() {
    // Side by side, one region at a time, and stacked: the area fills its
    // pane, the page or the body down to Send.
    for (width, label, send, cursor) in [
        (120, 2, 14, Position { x: 28, y: 3 }),
        (90, 2, 13, Position { x: 3, y: 3 }),
        (79, 6, 14, Position { x: 5, y: 7 }),
    ] {
        let doc = in_regions(1);
        let mut c = DocumentController::new(&doc);
        let (rows, at) = drawn(&mut c, &doc, width, 16).unwrap();
        assert!(rows[label].contains("Message:"), "{width}: {rows:#?}");
        assert!(rows[send].contains("SEND (send)"), "{width}: {rows:#?}");
        assert!(!rows[send - 1].contains("SEND"), "{width}");
        assert_eq!(at, cursor, "{width}");
        assert_eq!(c.focused_area(), Some("body"));
    }
}

/// Each row of a wrapped logical line reads in that line's direction, by
/// its first strong character (UAX #9 P2, P3), not by the row's own
/// (Installer's review): a right-to-left line whose second row starts
/// with Latin, and a left-to-right one whose second row starts with
/// Hebrew.
#[test]
fn every_row_of_a_line_reads_in_the_line_direction() {
    // Seven cells a row: 12 columns, less the border, the indent and the
    // column kept for the caret.
    for (value, first, second) in [
        (
            "\u{5D0}\u{5D1}\u{5D2} \u{5D3}\u{5D4}\u{5D5}abc \u{5D6}\u{5D7}\u{5D8}",
            "\u{5D5}\u{5D4}\u{5D3} \u{5D2}\u{5D1}\u{5D0}",
            "\u{5D8}\u{5D7}\u{5D6} abc",
        ),
        (
            "abc def\u{5D0}\u{5D1}\u{5D2} xyz",
            "abc def",
            "\u{5D2}\u{5D1}\u{5D0} xyz",
        ),
        // A line of its own keeps its own direction.
        (
            "abc\n\u{5D0}\u{5D1}\u{5D2} xyz",
            "abc",
            "xyz \u{5D2}\u{5D1}\u{5D0}",
        ),
    ] {
        let doc = screen(1, vec![area("body", value, 0), choice("ok")]);
        for focused in [true, false] {
            let mut c = DocumentController::new(&doc);
            if !focused {
                c.handle(&doc, DocumentKey::NextZone).unwrap();
            }
            let (rows, _) = drawn(&mut c, &doc, 12, 10).unwrap();
            let row = |y: usize| rows[y].trim_matches('│').trim().to_owned();
            assert_eq!((row(2), row(3)), (first.into(), second.into()), "{value:?}");
        }
    }
}
