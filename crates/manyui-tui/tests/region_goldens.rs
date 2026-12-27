// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Golden frames of layout regions in the TUI (MUI-070, step 3):
//! FileManager's screen, a path bar, places, files and a preview with the
//! footer as status, at 80 × 24 (one region at a time, before and after F6
//! reaches the places, and with the preview shown read-only), at 79 × 24
//! (stacked) and at 120 × 40 (side by side), left to
//! right and right to left; and the same screen without regions, which
//! draws as before. Each golden holds the frame's rows, then the cells drawn in
//! reverse video, row by row.
//!
//! `MANYUI_TUI_UPDATE_GOLDENS=1 cargo test -p manyui-tui --test region_goldens`
//! writes them; a change that moves them is re-goldened in a reviewed
//! commit.

use std::path::PathBuf;

use manyui_core::{Align, Column, Direction, Document, Labels, RegionRole, TableRow, Widget};
use manyui_tui::{DocumentController, DocumentKey};
use ratatui::{
    backend::TestBackend,
    buffer::{Buffer, Cell},
    style::Modifier,
    Terminal,
};

/// The texts of one screen, in one language.
struct Texts {
    title: &'static str,
    location: &'static str,
    path: &'static str,
    places: &'static str,
    files: &'static str,
    preview: &'static str,
    name: &'static str,
    details: &'static str,
    status: &'static str,
}

const ENGLISH: Texts = Texts {
    title: "Home",
    location: "Location",
    path: "Path",
    places: "Places",
    files: "Files",
    preview: "Preview",
    name: "Name",
    details: "notes.txt: 4 KiB",
    status: "3 files",
};

const ARABIC: Texts = Texts {
    title: "المنزل",
    location: "الموقع",
    path: "المسار",
    places: "الأماكن",
    files: "الملفات",
    preview: "معاينة",
    name: "الاسم",
    details: "notes.txt: ٤ ك.ب",
    status: "٣ ملفات",
};

fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
    Widget::Group {
        id: id.into(),
        label: label.into(),
        children,
    }
}

fn table(id: &str, header: &str, rows: &[&str]) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![Column {
            header: header.into(),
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

/// FileManager's screen in `texts`, its regions marked when `marked`.
fn browser(texts: &Texts, dir: Direction, marked: bool) -> Document {
    let path = Widget::TextEntry {
        id: "path".into(),
        label: texts.path.into(),
        value: "/home/user".into(),
        caret: 10,
        max_length: 1024,
        enabled: true,
        error: None,
    };
    let details = Widget::Text {
        id: "details".into(),
        text: texts.details.into(),
    };
    let status = Widget::Text {
        id: "status".into(),
        text: texts.status.into(),
    };
    let root = group(
        "root",
        "",
        vec![
            group("bar", texts.location, vec![path]),
            group(
                "places",
                texts.places,
                vec![table("place-list", texts.name, &["home", "music", "usb"])],
            ),
            group(
                "files",
                texts.files,
                vec![table(
                    "file-list",
                    texts.name,
                    &["notes.txt", "photo.png", "report.pdf"],
                )],
            ),
            group("preview", texts.preview, vec![details]),
        ],
    );
    let document = Document::new("browser".into(), texts.title.into(), root)
        .unwrap()
        .with_footer(vec![status])
        .unwrap()
        .with_dir(dir);
    if !marked {
        return document;
    }
    let roles = [
        ("bar", RegionRole::Toolbar),
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
        ("preview", RegionRole::Aside),
    ];
    document.with_regions(&roles).unwrap()
}

/// `document` drawn at `width` × `height` after `keys`, as a golden's text.
fn golden(document: &Document, width: u16, height: u16, keys: &[DocumentKey]) -> String {
    let labels = Labels::english();
    let mut controller = DocumentController::new(document);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut draw = |controller: &mut DocumentController| {
        terminal
            .draw(|frame| {
                controller
                    .render(frame, frame.area(), document, &labels)
                    .unwrap();
            })
            .unwrap();
    };
    draw(&mut controller);
    // Each key on a frame drawn, as a terminal's loop gives them.
    for key in keys {
        controller.handle(document, key.clone()).unwrap();
        draw(&mut controller);
    }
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

#[test]
fn region_frames_match_their_goldens() {
    let update = std::env::var_os("MANYUI_TUI_UPDATE_GOLDENS").is_some();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/regions");
    if update {
        std::fs::create_dir_all(&directory).unwrap();
    }
    let f6 = DocumentKey::NextRegion;
    // One at a time, F6 shows the preview read-only first, since the
    // region bar names it (LR-18), then the path bar, then the places;
    // side by side, the preview is drawn, so F6 skips it.
    let preview = [f6.clone()];
    let places = [f6.clone(), f6.clone(), f6.clone()];
    let beside_places = [f6.clone(), f6];
    let none: &[DocumentKey] = &[];
    let mut failures = Vec::new();
    for (direction, texts, dir) in [
        ("ltr", &ENGLISH, Direction::Ltr),
        ("rtl", &ARABIC, Direction::Rtl),
    ] {
        let marked = browser(texts, dir, true);
        let plain = browser(texts, dir, false);
        let cases = [
            ("one-at-a-time", &marked, 80, 24, none),
            ("one-at-a-time-places", &marked, 80, 24, &places[..]),
            ("one-at-a-time-preview", &marked, 80, 24, &preview[..]),
            ("side-by-side", &marked, 120, 40, none),
            ("side-by-side-places", &marked, 120, 40, &beside_places[..]),
            ("stacked", &marked, 79, 24, none),
            ("without-regions", &plain, 80, 24, none),
            ("without-regions", &plain, 120, 40, none),
        ];
        for (name, document, width, height, keys) in cases {
            let text = golden(document, width, height, keys);
            let path = directory.join(format!("{name}-{direction}-{width}x{height}.txt"));
            if update {
                std::fs::write(&path, text).unwrap();
            } else if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                failures.push(path.display().to_string());
            }
        }
    }
    assert!(
        failures.is_empty(),
        "differs from its golden, or missing (MANYUI_TUI_UPDATE_GOLDENS=1 writes them): \
         {failures:#?}"
    );
}
