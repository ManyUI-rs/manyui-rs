// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Layout regions in the TUI before it arranges them (MUI-070, step 2):
//! the regions are drawn stacked, as their groups always were (LR-14), and
//! the first focus is `Main`'s (LR-17).
use super::*;
use manyui_core::{Align, Choice, Column, RegionRole, TableRow};
use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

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
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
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

/// LR-14: the regions are drawn stacked, in document order, each under its
/// label, exactly as the same groups without marks.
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
    let (drawn, buffer) = frame(&mut after, &marked);
    assert!(drawn.is_ok(), "{drawn:?}");
    assert_eq!((drawn, buffer.clone()), frame(&mut before, &plain));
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
