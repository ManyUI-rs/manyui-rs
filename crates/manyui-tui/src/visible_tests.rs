// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Only the rows a page shows are laid out (MUI-026): what a frame formats
//! does not grow with the rows a tree or table holds, and every frame is
//! the one drawn when every row was formatted, cell for cell.
use crate::{
    paging::{render_document_paged_hints, Drawn, RegionState},
    present::{DEFER, LAID_OUT},
    DocumentController, Focus, KeyInput, MissingGlyphs, Presentation, RenderError, Theme,
};
use manyui_core::{
    Align, Column, Direction, Document, Icon, Labels, RegionRole, TableRow, TreeRow, Widget, Window,
};
use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

/// Names that wrap, join, cut, escape and reorder, one per row in turn.
const NAMES: [&str; 16] = [
    "notes.txt",
    "a-very-long-file-name-that-is-cut-to-fit.tar.gz",
    "résumé été.pdf",
    "照片文档目录",
    "\u{301}starts with a combining mark",
    "\u{0600}12 prepended",
    "ملف عربي.txt",
    "thumbs 👍🏽 up",
    "family 👨\u{200d}👩\u{200d}👧",
    "two\nlines",
    "tab\there",
    "less < than",
    "no\u{a0}break",
    "heart \u{2764}\u{fe0f}",
    "control \u{7}",
    "end with mark e\u{301}",
];

fn column(header: &str, align: Align) -> Column {
    Column {
        header: header.into(),
        align,
    }
}

fn cells(n: u64) -> Vec<String> {
    vec![
        format!("{} {n}", NAMES[n as usize % NAMES.len()]),
        format!("{} KiB", n * 37 % 9999),
        format!("{}.{}", n % 97, n % 7),
    ]
}

/// A table holding `held` rows from `first` of 100,000.
fn table(id: &str, first: u64, held: u64) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![
            column("Name", Align::Start),
            column("Size", Align::End),
            column("Share", Align::Decimal('.')),
        ],
        sort: None,
        rows: (first..first + held)
            .map(|n| TableRow {
                id: format!("r{n}"),
                cells: cells(n),
            })
            .collect(),
        window: Some(Window {
            offset: first,
            total: 100_000,
        }),
        focused: None,
    }
}

/// A windowed tree, expanded down to depth 20, under two ancestors.
fn tree(first: u64, held: u64) -> Widget {
    let mut depth = 3;
    let rows = (first..first + held)
        .map(|n| {
            let row = TreeRow {
                id: format!("r{n}"),
                depth,
                expandable: n % 5 != 4,
                expanded: n % 5 != 4,
                cells: cells(n),
            };
            depth = if n % 5 == 4 || depth >= 20 {
                3
            } else {
                depth + 1
            };
            row
        })
        .collect();
    Widget::Tree {
        id: "t".into(),
        columns: vec![
            column("Name", Align::Start),
            column("Size", Align::End),
            column("Share", Align::Decimal('.')),
        ],
        rows,
        window: Some(Window {
            offset: first,
            total: 100_000,
        }),
        ancestors: vec!["home".into(), "alice".into(), "photos".into()],
        focused: None,
    }
}

fn screen(content: Widget) -> Document {
    Document::new(
        "s".into(),
        "Files".into(),
        Widget::Group {
            id: "root".into(),
            label: "Folder".into(),
            children: vec![
                Widget::Text {
                    id: "intro".into(),
                    text: "Some text above the rows, long enough to wrap on a narrow page.".into(),
                },
                content,
            ],
        },
    )
    .unwrap()
}

/// The documents compared: a table, a tree with icons, untrusted and
/// literal columns, right to left, and regions, stacked or side by side.
fn documents(held: u64) -> Vec<Document> {
    let icons: Vec<(String, Icon)> = (0..held)
        .filter(|n| n % 3 != 2)
        .map(|n| {
            (
                format!("r{n}"),
                if n % 3 == 0 { Icon::Folder } else { Icon::Link },
            )
        })
        .collect();
    let icons: Vec<(&str, Icon)> = icons
        .iter()
        .map(|(id, icon)| (id.as_str(), *icon))
        .collect();
    let files = Widget::Group {
        id: "files".into(),
        label: "Files".into(),
        children: vec![table("t", 0, held)],
    };
    let regions = Document::new(
        "s".into(),
        "Files".into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: vec![
                Widget::Group {
                    id: "places".into(),
                    label: "Places".into(),
                    children: vec![table("p", 0, 3)],
                },
                files,
            ],
        },
    )
    .unwrap()
    .with_regions(&[
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
    ])
    .unwrap();
    vec![
        screen(table("t", 0, held)),
        screen(table("t", 99_000, held)),
        screen(tree(0, held)).with_icons("t", &icons).unwrap(),
        screen(table("t", 0, held))
            .with_untrusted_column("t", 0)
            .unwrap()
            .with_literal_column("t", 1)
            .unwrap(),
        screen(table("t", 0, held)).with_dir(Direction::Rtl),
        regions,
    ]
}

fn presentations() -> Vec<Presentation<'static>> {
    let labels = Labels::english();
    let console = Presentation::console(labels, Theme::plain());
    vec![
        Presentation::new(labels),
        console,
        Presentation {
            missing_glyphs: MissingGlyphs::Escape,
            ..console
        },
        Presentation {
            missing_glyphs: MissingGlyphs::Refuse,
            ..console
        },
        Presentation {
            terminal_bidi: true,
            ..Presentation::new(labels)
        },
    ]
}

/// What a frame gives and draws.
type Frame = (Result<Drawn, RenderError>, Buffer, Option<(u16, u16)>);

fn draw(
    document: &Document,
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    offset: usize,
    size: (u16, u16),
    defer: bool,
) -> Frame {
    DEFER.with(|cell| cell.set(defer));
    let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
    let mut result = Err(RenderError::AreaTooSmall);
    terminal
        .draw(|frame| {
            result = render_document_paged_hints(
                frame,
                frame.area(),
                document,
                focus,
                offset,
                presentation,
                KeyInput::default(),
                RegionState::default(),
            );
        })
        .unwrap();
    let cursor = terminal
        .get_cursor_position()
        .ok()
        .map(|position| (position.x, position.y));
    DEFER.with(|cell| cell.set(true));
    (result, terminal.backend().buffer().clone(), cursor)
}

#[test]
fn every_frame_is_the_one_drawn_with_every_row_formatted() {
    let held = 70;
    let mut compared = 0;
    let mut deferred_rows = 0;
    for document in documents(held) {
        for presentation in presentations() {
            for item in [None, Some("r0"), Some("r33"), Some("r69"), Some("r99001")] {
                let focus = item.map(|item| Focus::Item { widget: "t", item });
                for offset in [0, 45, 10_000] {
                    for size in [(24, 9), (44, 14), (90, 24), (130, 40)] {
                        LAID_OUT.with(|count| count.set(0));
                        let deferred = draw(&document, &presentation, focus, offset, size, true);
                        deferred_rows +=
                            held as usize - LAID_OUT.with(std::cell::Cell::get).min(held as usize);
                        let whole = draw(&document, &presentation, focus, offset, size, false);
                        assert!(
                            deferred == whole,
                            "{size:?}, offset {offset}, focus {item:?}, {:?}\n{:?}\n{:?}",
                            presentation.missing_glyphs,
                            deferred.1,
                            whole.1
                        );
                        compared += 1;
                    }
                }
            }
        }
    }
    assert_eq!(compared, 6 * 5 * 5 * 3 * 4);
    // Deferring happened: the comparison is not vacuous.
    assert!(deferred_rows > compared * 10, "{deferred_rows}");
}

/// A table of FileManager's shape, `held` rows, the focus in the middle.
fn files(held: u64) -> Document {
    let rows = (0..held)
        .map(|n| TableRow {
            id: format!("r{n}"),
            cells: vec![
                format!("file-{n:05}-some-longer-name.txt"),
                format!("{} KiB", n * 37 % 9999),
                "2026-12-28 16:45".into(),
            ],
        })
        .collect();
    Document::new(
        "files".into(),
        "Files".into(),
        Widget::Table {
            id: "t".into(),
            columns: vec![
                column("Name", Align::Start),
                column("Size", Align::End),
                column("Modified", Align::Start),
            ],
            sort: None,
            rows,
            window: Some(Window {
                offset: 0,
                total: 100_000,
            }),
            focused: Some(format!("r{}", held / 2)),
        },
    )
    .unwrap()
    .with_revision(1)
}

/// The rows laid out by one frame of `document`, 120 × 40, through the
/// controller, with deferring or without.
fn laid_out(document: &Document, defer: bool) -> usize {
    DEFER.with(|cell| cell.set(defer));
    LAID_OUT.with(|count| count.set(0));
    let mut c = DocumentController::new(document);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| {
            c.render(frame, frame.area(), document, &Labels::english())
                .unwrap();
        })
        .unwrap();
    DEFER.with(|cell| cell.set(true));
    LAID_OUT.with(std::cell::Cell::get)
}

#[test]
fn the_rows_laid_out_do_not_grow_with_the_rows_held() {
    // 38 lines inside the frame: the header, the window's range and the
    // rows between them.
    let counts: Vec<usize> = [256, 1024, 4096]
        .into_iter()
        .map(|held| laid_out(&files(held), true))
        .collect();
    assert!(counts.iter().all(|&count| count == counts[0]), "{counts:?}");
    assert!(counts[0] <= 38, "{counts:?}");
    // Every row held, without deferring, as before.
    assert_eq!(laid_out(&files(4096), false), 4096);
}

/// A small xorshift generator: the same frames on every run, without a
/// dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}

/// Pieces of cells: printable ASCII first, then what joins, reorders,
/// widens, escapes or goes missing.
const BITS: [&str; 46] = [
    "a",
    "Z",
    "0",
    "7",
    ".",
    ",",
    "-",
    "/",
    " ",
    "  ",
    "<",
    "~",
    "é",
    "e\u{301}",
    "\u{301}",
    "\u{200d}",
    "\u{200b}",
    "\u{200c}",
    "\u{0600}",
    "\u{06dd}",
    "\u{110bd}",
    "م",
    "ل",
    "א",
    "照",
    "片",
    "👍",
    "🏽",
    "👨\u{200d}👩",
    "🇫",
    "🇷",
    "\u{fe0f}",
    "❤",
    "\u{2066}",
    "\u{2069}",
    "\u{202e}",
    "\u{200f}",
    "\u{a0}",
    "\u{ad}",
    "\u{fffd}",
    "क्",
    "ष",
    "ิ",
    "ᄀ",
    "ᅡ",
    "\u{3000}",
];

/// Up to `max` pieces, a third of the time printable ASCII only.
fn random_text(r: &mut Rng, max: usize) -> String {
    let ascii = r.below(3) == 0;
    let pieces = if ascii { 12 } else { BITS.len() };
    (0..r.below(max + 1))
        .map(|_| BITS[r.below(pieces)])
        .collect()
}

/// A table or tree of up to 24 rows and 4 columns of every alignment,
/// sometimes with controls, right to left, untrusted, literal or with an
/// icon; `None` when the document is refused.
fn random_document(r: &mut Rng) -> Option<Document> {
    let columns = 1 + r.below(4);
    let held = 1 + r.below(24);
    let aligns = [
        Align::Start,
        Align::End,
        Align::Center,
        Align::Number,
        Align::Decimal('.'),
    ];
    let header: Vec<Column> = (0..columns)
        .map(|_| {
            let align = aligns[r.below(aligns.len())];
            column(&random_text(r, 5), align)
        })
        .collect();
    let control = r.below(8) == 0;
    let cells = |r: &mut Rng| -> Vec<String> {
        (0..columns)
            .map(|_| {
                let mut text = random_text(r, 14);
                if control && r.below(9) == 0 {
                    text.push(['\n', '\t', '\u{7}'][r.below(3)]);
                }
                text
            })
            .collect()
    };
    let window = Some(Window {
        offset: [0, 95, 99_000][r.below(3)],
        total: 100_000,
    });
    let widget = if r.below(2) == 0 {
        Widget::Table {
            id: "t".into(),
            columns: header,
            sort: None,
            rows: (0..held)
                .map(|n| TableRow {
                    id: format!("r{n}"),
                    cells: cells(r),
                })
                .collect(),
            window,
            focused: None,
        }
    } else {
        let mut depth = 0;
        let rows = (0..held)
            .map(|n| {
                let row_depth = depth;
                let expanded = r.below(3) > 0;
                depth = if expanded {
                    depth + 1
                } else {
                    r.below(depth + 1)
                };
                TreeRow {
                    id: format!("r{n}"),
                    depth: row_depth,
                    expandable: expanded,
                    expanded,
                    cells: cells(r),
                }
            })
            .collect();
        Widget::Tree {
            id: "t".into(),
            columns: header,
            rows,
            window,
            ancestors: vec![random_text(r, 6)],
            focused: None,
        }
    };
    let root = Widget::Group {
        id: "root".into(),
        label: random_text(r, 4),
        children: vec![widget],
    };
    let mut document = Document::new("s".into(), "F".into(), root).ok()?;
    if r.below(3) == 0 {
        document = document.with_dir(Direction::Rtl);
    }
    if r.below(3) == 0 {
        document = document.with_untrusted_column("t", 0).ok()?;
    }
    if columns > 1 && r.below(3) == 0 {
        document = document.with_literal_column("t", 1).ok()?;
    }
    if r.below(3) == 0 {
        document = document.with_icons("t", &[("r0", Icon::Folder)]).ok()?;
    }
    Some(document)
}

/// Installer's random comparison, shortened and with fixed seeds: random
/// documents, presentations, sizes, offsets and focuses, each frame drawn
/// with and without deferring, compared with its result and cursor.
#[test]
fn random_frames_are_the_ones_drawn_with_every_row_formatted() {
    let presentations = presentations();
    let (mut frames, mut deferring, mut errors) = (0, 0, 0);
    for seed in 1..=4u64 {
        let mut r = Rng(0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(7919));
        let mut documents = 0;
        while documents < 250 {
            let Some(document) = random_document(&mut r) else {
                continue;
            };
            documents += 1;
            let presentation = &presentations[r.below(presentations.len())];
            for _ in 0..3 {
                let item = format!("r{}", r.below(26));
                let focus = (r.below(2) == 0).then_some(Focus::Item {
                    widget: "t",
                    item: &item,
                });
                let size = (6 + r.below(90) as u16, 5 + r.below(22) as u16);
                let offset = r.below(30);
                LAID_OUT.with(|count| count.set(0));
                let deferred = draw(&document, presentation, focus, offset, size, true);
                let some = LAID_OUT.with(std::cell::Cell::get);
                LAID_OUT.with(|count| count.set(0));
                let whole = draw(&document, presentation, focus, offset, size, false);
                let all = LAID_OUT.with(std::cell::Cell::get);
                assert!(
                    deferred == whole,
                    "seed {seed}, {size:?}, offset {offset}, focus {focus:?}, {:?}\n{document:?}",
                    presentation.missing_glyphs,
                );
                frames += 1;
                deferring += usize::from(some < all);
                errors += usize::from(whole.0.is_err());
            }
        }
    }
    assert_eq!(frames, 3000);
    // Not vacuous: many frames defer rows, and some are refused alike.
    assert!(deferring > 1000, "{deferring}");
    assert!(errors > 0, "{errors}");
}
