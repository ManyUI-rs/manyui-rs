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

/// The icons of the files and folders, by item ID (MUI-071 GV-01).
const ICONS: [(&str, manyui_core::Icon); 10] = [
    ("docs", manyui_core::Icon::Folder),
    ("notes", manyui_core::Icon::Text),
    ("photo", manyui_core::Icon::Image),
    ("run", manyui_core::Icon::Executable),
    ("latest", manyui_core::Icon::Link),
    ("report", manyui_core::Icon::Executable),
    ("home", manyui_core::Icon::Home),
    ("Documents", manyui_core::Icon::Folder),
    ("Music", manyui_core::Icon::Folder),
    ("usb", manyui_core::Icon::Removable),
];

/// `document` with the icons of its widget `widget`'s rows: those of
/// [`ICONS`] it holds.
fn with_icons(document: Document, widget: &str) -> Document {
    let held: Vec<(&str, manyui_core::Icon)> = ICONS
        .iter()
        .copied()
        .filter(|(item, icon)| document.clone().with_icon(widget, item, *icon).is_ok())
        .collect();
    document.with_icons(widget, &held).unwrap()
}

/// MUI-071 GV-11: the files and folders with their icons.
fn icon_documents() -> Vec<(&'static str, Document)> {
    vec![
        (
            "files-icons",
            with_icons(
                screen(files_table(&FILES, Align::End, Some("run")), Direction::Ltr),
                "files",
            ),
        ),
        (
            "files-icons-rtl",
            with_icons(
                screen(
                    files_table(&HEBREW_FILES, Align::End, Some("run")),
                    Direction::Rtl,
                ),
                "files",
            ),
        ),
        (
            "folders-icons",
            with_icons(
                screen(folders_tree(Some("Music")), Direction::Ltr),
                "folders",
            ),
        ),
    ]
}

/// GV-11: `/` before a folder, `@` before a link, a space otherwise,
/// counted in the name's width and kept by its cut.
#[test]
fn icon_markers_match_their_goldens() {
    check(frames(&icon_documents()));
}

/// GV-11a: rows carrying `Executable`, `Folder` and `Link` icons, focused
/// or not, draw distinct lines, and the icon marker never shares a
/// character or a column with the focus marker. Selected rows join this
/// test with MUI-069's mark column (MS-32a), which no renderer draws yet.
#[test]
fn an_executable_row_is_unambiguous() {
    use manyui_core::Icon;
    let rows: [(&str, Icon); 3] = [
        ("exe", Icon::Executable),
        ("dir", Icon::Folder),
        ("lnk", Icon::Link),
    ];
    let files: Vec<File> = rows
        .iter()
        .map(|(id, _)| (*id, "report", "1 KB", "program"))
        .collect();
    let mut frames = Vec::new();
    for focused in rows.iter().map(|(id, _)| *id) {
        let document = screen(
            files_table(&files, Align::End, Some(focused)),
            Direction::Ltr,
        )
        .with_icons("files", &rows)
        .unwrap();
        for console in [false, true] {
            let text = golden(&document, 40, 8, console);
            let lines: Vec<&str> = text.lines().collect();
            // The three rows, after the licence header, the border and the
            // column headers.
            let drawn = &lines[4..7];
            for (index, (id, icon)) in rows.iter().enumerate() {
                let line = drawn[index];
                let marker = if console { "> " } else { "" };
                let blank = if console { "  " } else { "" };
                let lead = if *id == focused { marker } else { blank };
                let expected = format!("│{lead}{}) {} report", index + 1, icon.text_marker());
                assert!(line.starts_with(&expected), "{line:?} {expected:?}");
                assert!(!line.contains('*'), "{line:?}");
            }
            // The focus is drawn: by `> ` with the console profile, in
            // reverse video otherwise, on the focused row only.
            let reversed: Vec<&str> = text
                .split("-- reversed --\n")
                .nth(1)
                .unwrap()
                .lines()
                .collect();
            assert_eq!(reversed.len(), 1, "{text}");
            let position = rows.iter().position(|(id, _)| *id == focused).unwrap() + 1;
            assert!(reversed[0].contains(&format!("{position}) ")), "{text}");
            // Without their numbers, the rows still differ: by their
            // marker alone.
            let unnumbered: std::collections::HashSet<String> = drawn
                .iter()
                .map(|line| line.split_once(") ").unwrap().1.to_owned())
                .collect();
            assert_eq!(unnumbered.len(), rows.len(), "{text}");
            let profile = if console { "console" } else { "default" };
            frames.push((format!("unambiguous-{focused}-{profile}-40x8.txt"), text));
        }
    }
    check(frames);
}

/// GV-26, GV-40: a table presented as a grid is drawn as its table, its
/// icon markers and every column kept, never refused.
#[test]
fn a_grid_is_drawn_as_its_table() {
    for (name, document) in icon_documents()
        .into_iter()
        .chain(plain_documents())
        .filter(|(name, _)| name.starts_with("files"))
    {
        for detail in [None, Some(2)] {
            let grid = document
                .clone()
                .with_presentation("files", manyui_core::Presentation::Grid { detail })
                .unwrap();
            assert_eq!(
                frames(&[(name, grid)]),
                frames(&[(name, document.clone())]),
                "{name}"
            );
        }
    }
}

/// A chain of folders seven levels deep, each a folder when `icons`, the
/// deepest focused.
fn deep_folders(icons: bool) -> Document {
    let rows: Vec<TreeRow> = (0..=6)
        .map(|depth| TreeRow {
            id: format!("folder{depth}"),
            depth,
            expandable: depth < 6,
            expanded: depth < 6,
            cells: vec![format!("folder{depth}"), "12".into()],
        })
        .collect();
    let marks: Vec<(String, manyui_core::Icon)> = rows
        .iter()
        .map(|row| (row.id.clone(), manyui_core::Icon::Folder))
        .collect();
    let tree = Widget::Tree {
        id: "folders".into(),
        columns: vec![column("Name", Align::Start), column("Items", Align::End)],
        rows,
        window: None,
        ancestors: Vec::new(),
        focused: Some("folder6".into()),
    };
    let document = screen(tree, Direction::Ltr);
    if !icons {
        return document;
    }
    let marks: Vec<(&str, manyui_core::Icon)> = marks
        .iter()
        .map(|(item, icon)| (item.as_str(), *icon))
        .collect();
    document.with_icons("folders", &marks).unwrap()
}

/// GV-11, Installer's review: in a narrow frame, a deep tree with icons
/// indents fewer levels and shows the deeper rows' depth, so that every
/// name stays readable beside its marker; without icons, as before.
#[test]
fn deep_trees_match_their_goldens() {
    check(frames(&[
        ("folders-deep", deep_folders(false)),
        ("folders-deep-icons", deep_folders(true)),
    ]));
}
