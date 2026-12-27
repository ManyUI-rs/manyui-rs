// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Golden frames of FileManager's file list and folder tree in the TUI
//! (MUI-071): a table of files and a tree of folders, wide and narrow,
//! focused, left to right and right to left, with the default presentation
//! and the console profile. Each golden holds the frame's rows, then the
//! cells drawn in reverse video, row by row.
//!
//! The goldens of the documents without icons, presentations or new
//! alignments were written before MUI-071 and must never move (GV-12).
//!
//! `MANYUI_TUI_UPDATE_GOLDENS=1 cargo test -p manyui-tui --test view_goldens`
//! writes them; a change that moves them is re-goldened in a reviewed
//! commit.

use std::path::PathBuf;

use manyui_core::{Align, Column, Direction, Document, Labels, TableRow, TreeRow, Widget};
use manyui_tui::{DocumentController, Presentation, Theme};
use ratatui::{
    backend::TestBackend,
    buffer::{Buffer, Cell},
    style::Modifier,
    Terminal,
};

/// A file of the list: item ID, name, size and kind.
type File = (&'static str, &'static str, &'static str, &'static str);

const FILES: [File; 6] = [
    ("docs", "Documents", "", "folder"),
    ("notes", "notes.txt", "4.2 KB", "text"),
    ("photo", "photo.png", "12.75 MB", "image"),
    ("run", "run.sh", "640 B", "program"),
    ("latest", "latest", "1 GB", "link"),
    ("report", "report.pdf.exe", "310.4 KB", "program"),
];

/// The same files with right-to-left names (Hebrew).
const HEBREW_FILES: [File; 6] = [
    ("docs", "מסמכים", "", "תיקייה"),
    ("notes", "הערות.txt", "4.2 KB", "טקסט"),
    ("photo", "תמונה.png", "12.75 MB", "תמונה"),
    ("run", "הפעלה.sh", "640 B", "תוכנית"),
    ("latest", "אחרון", "1 GB", "קישור"),
    ("report", "דוח.pdf.exe", "310.4 KB", "תוכנית"),
];

fn column(header: &str, align: Align) -> Column {
    Column {
        header: header.into(),
        align,
    }
}

/// The file list, its size column aligned as `size`, focused on `focused`.
fn files_table(files: &[File], size: Align, focused: Option<&str>) -> Widget {
    files_aligned(files, size, Align::Start, focused)
}

/// The file list, its size and kind columns aligned as given.
fn files_aligned(files: &[File], size: Align, kind: Align, focused: Option<&str>) -> Widget {
    Widget::Table {
        id: "files".into(),
        columns: vec![
            column("Name", Align::Start),
            column("Size", size),
            column("Kind", kind),
        ],
        sort: None,
        rows: files
            .iter()
            .map(|(id, name, size, kind)| TableRow {
                id: (*id).into(),
                cells: vec![(*name).into(), (*size).into(), (*kind).into()],
            })
            .collect(),
        window: None,
        focused: focused.map(Into::into),
    }
}

/// The folder tree: home expanded, Music collapsed.
fn folders_tree(focused: Option<&str>) -> Widget {
    let row = |id: &str, depth, expandable, expanded, items: &str| TreeRow {
        id: id.into(),
        depth,
        expandable,
        expanded,
        cells: vec![id.into(), items.into()],
    };
    Widget::Tree {
        id: "folders".into(),
        columns: vec![column("Name", Align::Start), column("Items", Align::End)],
        rows: vec![
            row("home", 0, true, true, "4"),
            row("Documents", 1, false, false, "12"),
            row("Music", 1, true, false, "250"),
            row("latest", 1, false, false, ""),
            row("usb", 0, false, false, "3"),
        ],
        window: None,
        ancestors: Vec::new(),
        focused: focused.map(Into::into),
    }
}

fn screen(widget: Widget, dir: Direction) -> Document {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children: vec![widget],
    };
    Document::new("browser".into(), "Home".into(), root)
        .unwrap()
        .with_dir(dir)
}

/// The documents written before MUI-071, by golden name.
fn plain_documents() -> Vec<(&'static str, Document)> {
    vec![
        (
            "files",
            screen(files_table(&FILES, Align::End, None), Direction::Ltr),
        ),
        (
            "files-focused",
            screen(files_table(&FILES, Align::End, Some("run")), Direction::Ltr),
        ),
        (
            "files-rtl",
            screen(
                files_table(&HEBREW_FILES, Align::End, Some("run")),
                Direction::Rtl,
            ),
        ),
        (
            "folders",
            screen(folders_tree(Some("Music")), Direction::Ltr),
        ),
    ]
}

/// `document` drawn at `width` × `height`, as a golden's text.
fn golden(document: &Document, width: u16, height: u16, console: bool) -> String {
    let labels = Labels::english();
    let presentation = if console {
        Presentation::console(labels, Theme::plain())
    } else {
        Presentation::new(labels)
    };
    let mut controller = DocumentController::new(document);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| {
            controller
                .render_with(frame, frame.area(), document, &presentation)
                .unwrap();
        })
        .unwrap();
    let buffer: &Buffer = terminal.backend().buffer();
    let header = concat!(
        "# SPDX-FileCopyrightText: 2026 ManyUI-rs contributors\n",
        "# SPDX-",
        "License-Identifier: MIT\n",
    );
    let mut text = String::from(header);
    for y in 0..height {
        text.extend(cells(buffer, y).map(|cell| cell.symbol()));
        text.push('\n');
    }
    text.push_str("-- reversed --\n");
    for y in 0..height {
        let reversed: String = cells(buffer, y)
            .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
            .map(|cell| cell.symbol())
            .collect();
        if !reversed.is_empty() {
            text.push_str(&format!("{y}: {reversed}\n"));
        }
    }
    text
}

/// The cells of the row `y` of `buffer`.
fn cells(buffer: &Buffer, y: u16) -> impl Iterator<Item = &Cell> {
    (0..buffer.area.width).map(move |x| &buffer[(x, y)])
}

/// Each document at each size and presentation, as golden name and text.
fn frames(documents: &[(&str, Document)]) -> Vec<(String, String)> {
    let mut frames = Vec::new();
    for (name, document) in documents {
        for (width, height) in [(60, 12), (26, 12)] {
            for (profile, console) in [("default", false), ("console", true)] {
                frames.push((
                    format!("{name}-{profile}-{width}x{height}.txt"),
                    golden(document, width, height, console),
                ));
            }
        }
    }
    frames
}

fn check(frames: Vec<(String, String)>) {
    let update = std::env::var_os("MANYUI_TUI_UPDATE_GOLDENS").is_some();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/views");
    if update {
        std::fs::create_dir_all(&directory).unwrap();
    }
    let mut failures = Vec::new();
    for (name, text) in frames {
        let path = directory.join(name);
        if update {
            std::fs::write(&path, text).unwrap();
        } else if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            failures.push(path.display().to_string());
        }
    }
    assert!(
        failures.is_empty(),
        "differs from its golden, or missing (MANYUI_TUI_UPDATE_GOLDENS=1 writes them): \
         {failures:#?}"
    );
}

/// GV-12: these goldens were written before MUI-071.
#[test]
fn documents_without_icons_match_their_goldens() {
    check(frames(&plain_documents()));
}

/// MUI-071 §7: sizes on their decimal point, kinds centred.
fn aligned_documents() -> Vec<(&'static str, Document)> {
    let decimal = Align::Decimal('.');
    vec![
        (
            "files-aligned",
            screen(
                files_aligned(&FILES, decimal, Align::Center, Some("run")),
                Direction::Ltr,
            ),
        ),
        (
            "files-aligned-rtl",
            screen(
                files_aligned(&HEBREW_FILES, decimal, Align::Center, Some("run")),
                Direction::Rtl,
            ),
        ),
    ]
}

/// GV-31, GV-33: centred and decimal columns, cut and dropped as
/// start-aligned and end-aligned ones.
#[test]
fn aligned_columns_match_their_goldens() {
    check(frames(&aligned_documents()));
}

/// GV-32: a number column is drawn as an end-aligned one.
#[test]
fn a_number_column_draws_as_an_end_aligned_one() {
    let end = screen(files_table(&FILES, Align::End, Some("run")), Direction::Ltr);
    let number = screen(
        files_table(&FILES, Align::Number, Some("run")),
        Direction::Ltr,
    );
    assert_eq!(frames(&[("files", number)]), frames(&[("files", end)]));
}
