// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The row a person's `need` asked for (MUI-026, MUI-027): once the
//! revision answering it goes there and a frame shows it, `release` gives
//! its select, once, so that the host knows where the focus is without
//! waiting for the next key; never when the host's `focused` decided, nor
//! once the person has moved on or left the table.
use super::*;
use manyui_core::{Align, Choice, Column, ItemAction, TableRow, Window};
use ratatui::{backend::TestBackend, Terminal};

const TOTAL: u64 = 1000;

/// The screen `files` at `revision`, its table holding `count` rows from
/// `first` of `TOTAL`, with the host's `focused`, and a choice.
fn window(revision: u64, first: u64, count: u64, focused: Option<&str>) -> Document {
    let rows = (first..first + count)
        .map(|n| TableRow {
            id: format!("r{n}"),
            cells: vec![format!("file {n}")],
        })
        .collect();
    Document::new(
        "files".into(),
        "Files".into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: vec![
                Widget::Table {
                    id: "t".into(),
                    columns: vec![Column {
                        header: "Name".into(),
                        align: Align::Start,
                    }],
                    sort: None,
                    rows,
                    window: Some(Window {
                        offset: first,
                        total: TOTAL,
                    }),
                    focused: focused.map(Into::into),
                },
                Widget::Choice(Choice {
                    id: "back".into(),
                    label: "Back".into(),
                    enabled: true,
                }),
            ],
        },
    )
    .unwrap()
    .with_revision(revision)
}

fn terminal() -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(40, 12)).unwrap()
}

fn draw(terminal: &mut Terminal<TestBackend>, c: &mut DocumentController, doc: &Document) {
    terminal
        .draw(|frame| {
            c.render(frame, frame.area(), doc, &Labels::english())
                .unwrap();
        })
        .unwrap();
}

fn action(outcome: Result<Outcome, StaleScreen>) -> Option<ItemAction> {
    match outcome {
        Ok(Outcome::Intent(intent)) => Some(intent.action),
        _ => None,
    }
}

fn select(row: &str) -> Option<ItemAction> {
    Some(ItemAction::Select(row.into()))
}

/// A controller on the first 256 rows, drawn, that pressed End: it asked
/// for the last block and kept the focus on `r0`.
fn after_end(terminal: &mut Terminal<TestBackend>) -> DocumentController {
    let doc = window(1, 0, 256, None);
    let mut c = DocumentController::new(&doc);
    draw(terminal, &mut c, &doc);
    assert_eq!(
        action(c.handle(&doc, DocumentKey::Bottom)),
        Some(ItemAction::Need {
            first: 744,
            count: 256
        })
    );
    assert_eq!(c.focused_item(), Some(("t", "r0")));
    c
}

#[test]
fn end_tells_the_row_reached_once_a_frame_shows_it() {
    let mut terminal = terminal();
    let mut c = after_end(&mut terminal);
    let answer = window(2, 744, 256, None);
    // Followed, not drawn yet: nothing is told.
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    assert_eq!(c.focused_item(), Some(("t", "r999")));
    draw(&mut terminal, &mut c, &answer);
    let told = c.release(&answer);
    assert_eq!(
        told,
        Ok(Outcome::Intent(ItemIntent {
            screen_id: "files".into(),
            revision: Some(2),
            widget: "t".into(),
            action: ItemAction::Select("r999".into()),
        }))
    );
    // Once.
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    // A later revision keeps the row by ID, and tells nothing again.
    let later = window(3, 744, 256, None);
    draw(&mut terminal, &mut c, &later);
    assert_eq!(c.release(&later), Ok(Outcome::Continue));
    assert_eq!(c.focused_item(), Some(("t", "r999")));
}

#[test]
fn page_down_across_the_window_tells_the_row_reached() {
    let mut terminal = terminal();
    let doc = window(1, 0, 256, None);
    let mut c = DocumentController::new(&doc);
    draw(&mut terminal, &mut c, &doc);
    let page = c.page().unwrap().visible_content_rows as u64;
    assert!(page > 1);
    // Page Down through the rows held, each move a select, then past them.
    let mut row = 0;
    let need = loop {
        match action(c.handle(&doc, DocumentKey::PageDown)) {
            Some(ItemAction::Select(item)) => {
                row += page;
                assert_eq!(item, format!("r{row}"));
                draw(&mut terminal, &mut c, &doc);
            }
            other => break other,
        }
    };
    let target = row + page;
    assert!(target > 255);
    assert_eq!(
        need,
        Some(ItemAction::Need {
            first: target - 128,
            count: 256
        })
    );
    assert_eq!(c.focused_item(), Some(("t", format!("r{row}").as_str())));
    // The host answers with its own block, which holds the target.
    let answer = window(2, 200, 256, None);
    draw(&mut terminal, &mut c, &answer);
    let reached = format!("r{target}");
    assert_eq!(c.focused_item(), Some(("t", reached.as_str())));
    assert_eq!(action(c.release(&answer)), select(&reached));
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
}

#[test]
fn a_revision_without_the_row_tells_nothing_until_one_holds_it() {
    let mut terminal = terminal();
    let mut c = after_end(&mut terminal);
    // A scan's revision, answering something else: still waiting.
    let other = window(2, 0, 256, None);
    draw(&mut terminal, &mut c, &other);
    assert_eq!(c.release(&other), Ok(Outcome::Continue));
    assert_eq!(c.focused_item(), Some(("t", "r0")));
    let answer = window(3, 744, 256, None);
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(action(c.release(&answer)), select("r999"));
}

#[test]
fn a_revision_before_the_frame_keeps_the_row_to_tell() {
    let mut terminal = terminal();
    let mut c = after_end(&mut terminal);
    let answer = window(2, 744, 256, None);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    // The next revision arrives before any frame of the answer.
    let next = window(3, 744, 256, None);
    assert_eq!(c.release(&next), Ok(Outcome::Continue));
    draw(&mut terminal, &mut c, &next);
    assert_eq!(action(c.release(&next)), select("r999"));
}

#[test]
fn the_host_focus_is_never_told_back() {
    // The host's `focused` moved the focus elsewhere in its answer.
    let mut terminal = terminal();
    let mut c = after_end(&mut terminal);
    let elsewhere = window(2, 744, 256, Some("r800"));
    draw(&mut terminal, &mut c, &elsewhere);
    assert_eq!(c.focused_item(), Some(("t", "r800")));
    assert_eq!(c.release(&elsewhere), Ok(Outcome::Continue));

    // The host's `focused` already names the row reached.
    let mut c = after_end(&mut terminal);
    let named = window(2, 744, 256, Some("r999"));
    draw(&mut terminal, &mut c, &named);
    assert_eq!(c.focused_item(), Some(("t", "r999")));
    assert_eq!(c.release(&named), Ok(Outcome::Continue));

    // A later revision's `focused` names the row, before the frame.
    let mut c = after_end(&mut terminal);
    let answer = window(2, 744, 256, None);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    let named = window(3, 744, 256, Some("r999"));
    draw(&mut terminal, &mut c, &named);
    assert_eq!(c.release(&named), Ok(Outcome::Continue));

    // The host focuses a choice after its answer.
    let mut c = after_end(&mut terminal);
    let answer = window(2, 744, 256, None);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    c.set_focused_choice(&answer, Some("back")).unwrap();
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
}

#[test]
fn the_person_moving_on_is_not_told_the_row_reached() {
    // A key before the frame: their own select tells the host.
    let mut terminal = terminal();
    let mut c = after_end(&mut terminal);
    let answer = window(2, 744, 256, None);
    assert_eq!(
        action(c.handle(&answer, DocumentKey::Previous)),
        select("r998")
    );
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // End, Up, Down: back on the row reached, which their own select
    // told; nothing more.
    let mut c = after_end(&mut terminal);
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(
        action(c.handle(&answer, DocumentKey::Previous)),
        select("r998")
    );
    assert_eq!(action(c.handle(&answer, DocumentKey::Next)), select("r999"));
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // Another need before the answer to the first.
    let mut c = after_end(&mut terminal);
    let first = window(1, 0, 256, None);
    assert!(matches!(
        action(c.handle(&first, DocumentKey::Bottom)),
        Some(ItemAction::Need { .. })
    ));
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(action(c.release(&answer)), select("r999"));

    // End answered, then Home asks for rows: no move, so the row reached
    // is still told.
    let mut c = after_end(&mut terminal);
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(
        action(c.handle(&answer, DocumentKey::Top)),
        Some(ItemAction::Need {
            first: 0,
            count: 256
        })
    );
    assert_eq!(c.focused_item(), Some(("t", "r999")));
    assert_eq!(action(c.release(&answer)), select("r999"));
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // A key after the frame, before the release.
    let mut c = after_end(&mut terminal);
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(
        action(c.handle(&answer, DocumentKey::Previous)),
        select("r998")
    );
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // Left the table for the choices.
    let mut c = after_end(&mut terminal);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    assert_eq!(
        c.handle(&answer, DocumentKey::NextZone),
        Ok(Outcome::Continue)
    );
    assert_eq!(c.focused_choice(), Some("back"));
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // Asked, left the table, then the answer arrived.
    let mut c = after_end(&mut terminal);
    let first = window(1, 0, 256, None);
    c.handle(&first, DocumentKey::NextZone).unwrap();
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    c.handle(&answer, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_item(), Some(("t", "r999")));
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // Left it and came back before the frame: not told either.
    let mut c = after_end(&mut terminal);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));
    c.handle(&answer, DocumentKey::NextZone).unwrap();
    c.handle(&answer, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_item(), Some(("t", "r999")));
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(c.release(&answer), Ok(Outcome::Continue));

    // A scroll key moves no focus: the row is still told.
    let mut c = after_end(&mut terminal);
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(
        c.handle(&answer, DocumentKey::LineUp),
        Ok(Outcome::Continue)
    );
    draw(&mut terminal, &mut c, &answer);
    assert_eq!(action(c.release(&answer)), select("r999"));
}

#[test]
fn a_revision_without_a_need_tells_nothing() {
    let mut terminal = terminal();
    let doc = window(1, 0, 256, None);
    let mut c = DocumentController::new(&doc);
    draw(&mut terminal, &mut c, &doc);
    assert_eq!(action(c.handle(&doc, DocumentKey::Next)), select("r1"));
    // The host moves its window by itself: focus by ID, then position.
    for (revision, first) in [(2, 0), (3, 100), (4, 0)] {
        let moved = window(revision, first, 256, None);
        draw(&mut terminal, &mut c, &moved);
        assert_eq!(c.release(&moved), Ok(Outcome::Continue));
    }
}
