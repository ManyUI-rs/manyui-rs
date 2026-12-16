//! Focus that moved is never activatable before its frame is presented
//! (MUI-029): a CPU draw is not an acknowledgement (an AI agent's review of
//! 2f107b1).

use manyui_cells::{
    CellFont, CellIssue, CellRenderer, DrawError, Palette, PublicImage, PublicPixels, Rgb,
    TargetError, TerminusSize,
};
use manyui_core::{Align, Column, Document, ItemAction, Labels, TableRow, Widget};
use manyui_tui::{DocumentController, DocumentKey, Outcome, Presentation};

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 768;
const ROWS: usize = 60;

/// A table taller than one page; the last row's text is `last`.
fn table(last: &str) -> Document {
    let rows = (0..ROWS)
        .map(|index| TableRow {
            id: format!("row-{index}"),
            cells: vec![if index == ROWS - 1 {
                last.to_owned()
            } else {
                format!("Fichier {index}")
            }],
        })
        .collect();
    Document::new(
        "files".into(),
        "Fichiers".into(),
        Widget::Table {
            id: "table".into(),
            columns: vec![Column {
                header: "Nom".into(),
                align: Align::Start,
            }],
            sort: None,
            rows,
            window: None,
            focused: None,
        },
    )
    .unwrap()
}

fn renderer() -> CellRenderer {
    let font = CellFont::terminus(TerminusSize::for_display(WIDTH, HEIGHT));
    CellRenderer::new(font, Palette::vga(), WIDTH, HEIGHT).unwrap()
}

fn image() -> PublicImage {
    PublicImage::new(WIDTH, HEIGHT, (WIDTH * HEIGHT) as usize).unwrap()
}

fn activates(outcome: &Outcome, item: &str) -> bool {
    matches!(outcome, Outcome::Intent(intent)
        if intent.action == ItemAction::Activate(item.to_owned()))
}

/// Present the first page, then move focus to the last, off-page row.
fn presented_then_moved(doc: &Document, renderer: &mut CellRenderer) -> DocumentController {
    let presentation = Presentation::new(Labels::english());
    let host = DocumentController::new(doc);
    let first = renderer
        .draw_document(&host, doc, &presentation, &mut image())
        .unwrap();
    assert_eq!(first.page().offset, 0);
    let mut host = first.presented();
    // Focus reaching a row is host state (Select), not an activation.
    let outcome = host.handle(doc, DocumentKey::Bottom).unwrap();
    assert!(
        matches!(&outcome, Outcome::Intent(intent)
            if intent.action == ItemAction::Select("row-59".into())),
        "{outcome:?}"
    );
    assert_eq!(host.focused_item(), Some(("table", "row-59")));
    host
}

#[test]
fn without_the_gate_activation_would_follow_the_layout() {
    // The hazard: render_with alone marks the new focus as shown.
    let doc = table("Fichier 59");
    let mut host = presented_then_moved(&doc, &mut renderer());
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(85, 32)).unwrap();
    terminal
        .draw(|frame| {
            host.render_with(
                frame,
                frame.area(),
                &doc,
                &Presentation::new(Labels::english()),
            )
            .unwrap();
        })
        .unwrap();
    let outcome = host.handle(&doc, DocumentKey::Activate).unwrap();
    assert!(activates(&outcome, "row-59"), "{outcome:?}");
}

#[test]
fn an_unsupported_glyph_on_the_new_page_authorizes_nothing() {
    // One Devanagari letter: one cell wide, no Terminus glyph.
    let doc = table("\u{928}");
    let mut renderer = renderer();
    let mut host = presented_then_moved(&doc, &mut renderer);
    let mut target = image();
    let before = target.clone();
    let error = renderer
        .draw_document(
            &host,
            &doc,
            &Presentation::new(Labels::english()),
            &mut target,
        )
        .unwrap_err();
    assert!(
        matches!(
            error,
            DrawError::Cell {
                issue: CellIssue::NoGlyph,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(target, before);
    let outcome = host.handle(&doc, DocumentKey::Activate).unwrap();
    assert!(!activates(&outcome, "row-59"), "{outcome:?}");
}

/// A target that refuses every rectangle after `budget` of them.
struct Failing {
    image: PublicImage,
    budget: usize,
}

impl PublicPixels for Failing {
    fn size(&self) -> (u32, u32) {
        self.image.size()
    }
    fn fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, c: Rgb) -> Result<(), TargetError> {
        if self.budget == 0 {
            return Err(TargetError);
        }
        self.budget -= 1;
        self.image.fill_rect(x, y, w, h, c)
    }
}

#[test]
fn a_failing_target_authorizes_nothing() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut host = presented_then_moved(&doc, &mut renderer);
    let mut target = Failing {
        image: image(),
        budget: 100,
    };
    assert_eq!(
        renderer
            .draw_document(
                &host,
                &doc,
                &Presentation::new(Labels::english()),
                &mut target
            )
            .err(),
        Some(DrawError::Target)
    );
    let outcome = host.handle(&doc, DocumentKey::Activate).unwrap();
    assert!(!activates(&outcome, "row-59"), "{outcome:?}");
}

#[test]
fn a_drawn_frame_authorizes_only_once_presented() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut host = presented_then_moved(&doc, &mut renderer);
    let pending = renderer
        .draw_document(
            &host,
            &doc,
            &Presentation::new(Labels::english()),
            &mut image(),
        )
        .unwrap();
    assert!(pending.page().offset > 0, "the last row is on a later page");
    // Drawn in a CPU buffer, not yet scanned out: still not activatable.
    let outcome = host.handle(&doc, DocumentKey::Activate).unwrap();
    assert!(!activates(&outcome, "row-59"), "{outcome:?}");
    // The platform reports this frame presented: now it is.
    let mut host = pending.presented();
    let outcome = host.handle(&doc, DocumentKey::Activate).unwrap();
    assert!(activates(&outcome, "row-59"), "{outcome:?}");
}

#[test]
fn a_dropped_frame_leaves_the_host_controller_as_it_was() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut host = presented_then_moved(&doc, &mut renderer);
    drop(
        renderer
            .draw_document(
                &host,
                &doc,
                &Presentation::new(Labels::english()),
                &mut image(),
            )
            .unwrap(),
    );
    assert_eq!(host.focused_item(), Some(("table", "row-59")));
    let outcome = host.handle(&doc, DocumentKey::Activate).unwrap();
    assert!(!activates(&outcome, "row-59"), "{outcome:?}");
}
