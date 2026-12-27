// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Golden output of FileManager's file list and folder tree in line mode
//! (MUI-071): a table of files and a tree of folders, unnumbered, then
//! numbered and focused, left to right and right to left (in visual order,
//! right-aligned to 60 columns).
//!
//! The goldens of the documents without icons, presentations or new
//! alignments were written before MUI-071 and must never move (GV-12).
//!
//! `MANYUI_CLI_UPDATE_GOLDENS=1 cargo test -p manyui-cli --test view_goldens`
//! writes them; a change that moves them is re-goldened in a reviewed
//! commit.

use std::path::PathBuf;

use manyui_cli::{render_document_lines, LineOptions};
use manyui_core::{Align, Column, Direction, Document, Labels, TableRow, TreeRow, Widget};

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

/// The file list, its size column aligned as `size`.
fn files_table(files: &[File], size: Align) -> Widget {
    files_aligned(files, size, Align::Start)
}

/// The file list, its size and kind columns aligned as given.
fn files_aligned(files: &[File], size: Align, kind: Align) -> Widget {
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
        focused: None,
    }
}

/// The folder tree: home expanded, Music collapsed.
fn folders_tree() -> Widget {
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
        focused: None,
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

/// The documents written before MUI-071, by golden name, with the row
/// focused in the numbered output.
fn plain_documents() -> Vec<(&'static str, Document, &'static str)> {
    vec![
        (
            "files",
            screen(files_table(&FILES, Align::End), Direction::Ltr),
            "run",
        ),
        (
            "files-rtl",
            screen(files_table(&HEBREW_FILES, Align::End), Direction::Rtl),
            "run",
        ),
        ("folders", screen(folders_tree(), Direction::Ltr), "Music"),
    ]
}

/// `document` printed unnumbered, then numbered with `focused` marked, as a
/// golden's text.
fn golden(document: &Document, focused: &str) -> String {
    let labels = Labels::english();
    let header = concat!(
        "# SPDX-FileCopyrightText: 2026 ManyUI-rs contributors\n",
        "# SPDX-",
        "License-Identifier: MIT\n",
    );
    let plain = LineOptions {
        columns: Some(60),
        ..LineOptions::default()
    };
    let numbered = LineOptions {
        numbered: true,
        focused_choice: Some(focused),
        ..plain
    };
    let mut text = String::from(header);
    text.push_str(&render_document_lines(document, &labels, &plain).unwrap());
    text.push_str("-- numbered --\n");
    text.push_str(&render_document_lines(document, &labels, &numbered).unwrap());
    text
}

/// Each document, as golden name and text.
fn outputs(documents: &[(&str, Document, &str)]) -> Vec<(String, String)> {
    documents
        .iter()
        .map(|(name, document, focused)| (format!("{name}.txt"), golden(document, focused)))
        .collect()
}

fn check(outputs: Vec<(String, String)>) {
    let update = std::env::var_os("MANYUI_CLI_UPDATE_GOLDENS").is_some();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/views");
    if update {
        std::fs::create_dir_all(&directory).unwrap();
    }
    let mut failures = Vec::new();
    for (name, text) in outputs {
        let path = directory.join(name);
        if update {
            std::fs::write(&path, text).unwrap();
        } else if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            failures.push(path.display().to_string());
        }
    }
    assert!(
        failures.is_empty(),
        "differs from its golden, or missing (MANYUI_CLI_UPDATE_GOLDENS=1 writes them): \
         {failures:#?}"
    );
}

/// GV-12: these goldens were written before MUI-071.
#[test]
fn documents_without_icons_match_their_goldens() {
    check(outputs(&plain_documents()));
}

/// MUI-071 §7: sizes on their decimal point, kinds centred.
fn aligned_documents() -> Vec<(&'static str, Document, &'static str)> {
    let decimal = Align::Decimal('.');
    vec![
        (
            "files-aligned",
            screen(
                files_aligned(&FILES, decimal, Align::Center),
                Direction::Ltr,
            ),
            "run",
        ),
        (
            "files-aligned-rtl",
            screen(
                files_aligned(&HEBREW_FILES, decimal, Align::Center),
                Direction::Rtl,
            ),
            "run",
        ),
    ]
}

/// GV-31, GV-33: centred and decimal columns, by character count.
#[test]
fn aligned_columns_match_their_goldens() {
    check(outputs(&aligned_documents()));
}

/// GV-32: a number column is printed as an end-aligned one.
#[test]
fn a_number_column_prints_as_an_end_aligned_one() {
    let end = screen(files_table(&FILES, Align::End), Direction::Ltr);
    let number = screen(files_table(&FILES, Align::Number), Direction::Ltr);
    assert_eq!(
        outputs(&[("files", number, "run")]),
        outputs(&[("files", end, "run")])
    );
}
