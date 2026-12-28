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
use manyui_core::{
    Align, Column, Direction, Document, Icon, Labels, Presentation, TableRow, TreeRow, Widget,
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

/// The icons of the files and folders, by item ID (MUI-071 GV-01).
const ICONS: [(&str, Icon); 10] = [
    ("docs", Icon::Folder),
    ("notes", Icon::Text),
    ("photo", Icon::Image),
    ("run", Icon::Executable),
    ("latest", Icon::Link),
    ("report", Icon::Executable),
    ("home", Icon::Home),
    ("Documents", Icon::Folder),
    ("Music", Icon::Folder),
    ("usb", Icon::Removable),
];

/// `document` with the icons of its widget `widget`'s rows: those of
/// [`ICONS`] it holds.
fn with_icons(document: Document, widget: &str) -> Document {
    let held: Vec<(&str, Icon)> = ICONS
        .iter()
        .copied()
        .filter(|(item, icon)| document.clone().with_icon(widget, item, *icon).is_ok())
        .collect();
    document.with_icons(widget, &held).unwrap()
}

/// MUI-071 GV-11: the files and folders with their icons.
fn icon_documents() -> Vec<(&'static str, Document, &'static str)> {
    vec![
        (
            "files-icons",
            with_icons(
                screen(files_table(&FILES, Align::End), Direction::Ltr),
                "files",
            ),
            "run",
        ),
        (
            "files-icons-rtl",
            with_icons(
                screen(files_table(&HEBREW_FILES, Align::End), Direction::Rtl),
                "files",
            ),
            "run",
        ),
        (
            "folders-icons",
            with_icons(screen(folders_tree(), Direction::Ltr), "folders"),
            "Music",
        ),
    ]
}

/// GV-11: `/` before a folder, `@` before a link, a space otherwise.
#[test]
fn icon_markers_match_their_goldens() {
    check(outputs(&icon_documents()));
}

/// GV-11a: rows carrying `Executable`, `Folder` and `Link` icons, focused
/// or not, print distinct lines, and the icon marker never shares a
/// character or a column with the focus marker. Selected rows join this
/// test with MUI-069's `*` after the row's number (MS-33), which line mode
/// does not print yet.
#[test]
fn an_executable_row_is_unambiguous() {
    let rows: [(&str, Icon); 3] = [
        ("exe", Icon::Executable),
        ("dir", Icon::Folder),
        ("lnk", Icon::Link),
    ];
    let files: Vec<File> = rows
        .iter()
        .map(|(id, _)| (*id, "report", "1 KB", "program"))
        .collect();
    let document = screen(files_table(&files, Align::End), Direction::Ltr)
        .with_icons("files", &rows)
        .unwrap();
    let mut outputs = Vec::new();
    for focused in rows.iter().map(|(id, _)| *id) {
        let text = golden(&document, focused);
        let numbered: Vec<&str> = text
            .split("-- numbered --\n")
            .nth(1)
            .unwrap()
            .lines()
            .collect();
        // The three rows, after the title and the column headers.
        let drawn = &numbered[2..5];
        for (index, (id, icon)) in rows.iter().enumerate() {
            let lead = if *id == focused { "> " } else { "  " };
            let expected = format!("{lead}{}) {} report", index + 1, icon.text_marker());
            assert!(drawn[index].starts_with(&expected), "{text}");
            assert!(!drawn[index].contains('*'), "{text}");
        }
        let unnumbered: std::collections::HashSet<&str> = drawn
            .iter()
            .map(|line| line.split_once(") ").unwrap().1)
            .collect();
        assert_eq!(unnumbered.len(), rows.len(), "{text}");
        outputs.push((format!("unambiguous-{focused}.txt"), text));
    }
    check(outputs);
}

/// GV-26, GV-40: a table presented as a grid is printed as its table, its
/// icon markers and every column kept, never refused.
#[test]
fn a_grid_is_printed_as_its_table() {
    for (name, document, focused) in icon_documents()
        .into_iter()
        .chain(plain_documents())
        .filter(|(name, _, _)| name.starts_with("files"))
    {
        for detail in [None, Some(2)] {
            let grid = document
                .clone()
                .with_presentation("files", Presentation::Grid { detail })
                .unwrap();
            assert_eq!(
                outputs(&[(name, grid, focused)]),
                outputs(&[(name, document.clone(), focused)]),
                "{name}"
            );
        }
    }
}
