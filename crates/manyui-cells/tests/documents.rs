//! Whole documents through manyui-tui's layout onto a public image.

use manyui_cells::{
    CellFont, CellIssue, CellRenderer, DrawError, Palette, PublicImage, PublicPixels, Rgb,
    TerminusSize,
};
use manyui_core::{Choice, Document, FieldValue, Labels, StatusTone, Widget};
use manyui_tui::{DocumentController, Presentation, Theme};

const FRENCH: Labels<'static> = Labels {
    unknown: "inconnu",
    not_provided: "absent",
    passed: "réussi",
    failed: "échoué",
    skipped: "ignoré",
    pending: "en attente",
    unavailable: "indisponible",
    warning: "Attention",
    caution: "à surveiller",
    critical: "critique",
    untrusted: "non vérifié",
};

/// QEMU's default VGA mode.
const WIDTH: u32 = 1024;
const HEIGHT: u32 = 768;

fn document(extra: Vec<Widget>) -> Document {
    let mut children = vec![
        Widget::Text {
            id: "intro".into(),
            text: "Choisissez le disque où installer le système : « DesktopApp »…".into(),
        },
        Widget::Field {
            id: "disk".into(),
            label: "Disque".into(),
            value: FieldValue::Known("NVMe 1 To — numéro ŒÆ-42".into()),
        },
        Widget::Status {
            id: "tpm".into(),
            label: "Puce de sécurité".into(),
            value: "vérifiée".into(),
            tone: StatusTone::Caution,
        },
        Widget::Warning {
            id: "erase".into(),
            text: "Toutes les données seront effacées.".into(),
        },
        Widget::Choice(Choice {
            id: "go".into(),
            label: "Installer".into(),
            enabled: true,
        }),
        Widget::Choice(Choice {
            id: "back".into(),
            label: "Retour".into(),
            enabled: true,
        }),
    ];
    children.extend(extra);
    Document::new(
        "disk".into(),
        "Installation de DesktopApp".into(),
        Widget::Group {
            id: "root".into(),
            label: "Étape 2 sur 5".into(),
            children,
        },
    )
    .unwrap()
}

fn renderer() -> CellRenderer {
    let size = TerminusSize::for_display(WIDTH, HEIGHT);
    CellRenderer::new(CellFont::terminus(size), Palette::vga(), WIDTH, HEIGHT).unwrap()
}

fn image() -> PublicImage {
    PublicImage::new(WIDTH, HEIGHT, (WIDTH * HEIGHT) as usize).unwrap()
}

fn presentations() -> [Presentation<'static>; 3] {
    [
        Presentation::new(FRENCH),
        Presentation::console(FRENCH, Theme::plain()),
        Presentation::console(FRENCH, Theme::from_tokens("#0f766e", "#ffffff", "#b45309")),
    ]
}

#[test]
fn draws_a_french_screen_in_every_presentation() {
    for presentation in presentations() {
        let mut renderer = renderer();
        assert_eq!(renderer.grid(), (85, 32));
        let doc = document(Vec::new());
        let controller = DocumentController::new(&doc);
        let mut target = image();
        drop(
            renderer
                .draw_document(&controller, &doc, &presentation, &mut target)
                .unwrap(),
        );
        let ink = target.pixels().iter().filter(|p| **p != 0).count();
        assert!(ink > 1000, "only {ink} lit pixels");
    }
}

#[test]
fn draws_at_every_embedded_size() {
    for size in TerminusSize::ALL {
        let mut renderer =
            CellRenderer::new(CellFont::terminus(size), Palette::vga(), WIDTH, HEIGHT).unwrap();
        let doc = document(Vec::new());
        let controller = DocumentController::new(&doc);
        let mut target = image();
        let presentation = Presentation::new(FRENCH);
        let result = renderer.draw_document(&controller, &doc, &presentation, &mut target);
        // 16 × 32 gives 64 × 24 cells here: this document still fits.
        assert!(result.is_ok(), "{size:?}: {result:?}");
    }
}

#[test]
fn refuses_on_screen_only_slots_before_layout() {
    let mut renderer = renderer();
    let doc = document(vec![Widget::Group {
        id: "nested".into(),
        label: String::new(),
        children: vec![Widget::Slot {
            id: "recovery".into(),
        }],
    }]);
    let controller = DocumentController::new(&doc);
    let mut target = image();
    let before = target.clone();
    assert_eq!(
        renderer
            .draw_document(&controller, &doc, &Presentation::new(FRENCH), &mut target)
            .err(),
        Some(DrawError::OnScreenOnly)
    );
    assert_eq!(target, before);
}

#[test]
fn refuses_slots_in_the_footer() {
    let mut renderer = renderer();
    let doc = document(Vec::new())
        .with_footer(vec![Widget::Slot { id: "pin".into() }])
        .unwrap();
    let controller = DocumentController::new(&doc);
    let mut target = image();
    assert_eq!(
        renderer
            .draw_document(&controller, &doc, &Presentation::new(FRENCH), &mut target)
            .err(),
        Some(DrawError::OnScreenOnly)
    );
}

#[test]
fn refuses_the_whole_screen_for_a_decomposed_accent_without_echoing_it() {
    let marker = "Cafe\u{301}-confidentiel";
    let mut renderer = renderer();
    let doc = document(vec![Widget::Text {
        id: "name".into(),
        text: marker.into(),
    }]);
    let controller = DocumentController::new(&doc);
    let mut target = image();
    let before = target.clone();
    let error = renderer
        .draw_document(&controller, &doc, &Presentation::new(FRENCH), &mut target)
        .unwrap_err();
    assert!(matches!(
        error,
        DrawError::Cell {
            issue: CellIssue::Sequence,
            ..
        }
    ));
    assert_eq!(target, before);
    let shown = format!("{error:?} {error:?}");
    assert!(!shown.contains("Caf") && !shown.contains("confidentiel"));
}

#[test]
fn refuses_characters_without_a_glyph() {
    let mut renderer = renderer();
    let doc = document(vec![Widget::Text {
        id: "name".into(),
        // One Devanagari letter: one scalar, one cell, no Terminus glyph.
        text: "\u{928}".into(),
    }]);
    let controller = DocumentController::new(&doc);
    let mut target = image();
    let error = renderer
        .draw_document(&controller, &doc, &Presentation::new(FRENCH), &mut target)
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
}

#[test]
fn refuses_a_target_of_another_size() {
    let mut renderer = renderer();
    let doc = document(Vec::new());
    let controller = DocumentController::new(&doc);
    let mut target = PublicImage::new(800, 600, 1 << 20).unwrap();
    assert_eq!(
        renderer
            .draw_document(&controller, &doc, &Presentation::new(FRENCH), &mut target)
            .err(),
        Some(DrawError::TargetResized)
    );
}

#[test]
fn refuses_targets_smaller_than_a_cell() {
    let font = || CellFont::terminus(TerminusSize::Cell8x16);
    assert!(matches!(
        CellRenderer::new(font(), Palette::vga(), 7, 100),
        Err(DrawError::GridSize)
    ));
    assert!(matches!(
        CellRenderer::new(font(), Palette::vga(), 100, 15),
        Err(DrawError::GridSize)
    ));
}

/// A target that refuses every rectangle.
struct Broken;

impl PublicPixels for Broken {
    fn size(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }
    fn fill_rect(
        &mut self,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: Rgb,
    ) -> Result<(), manyui_cells::TargetError> {
        Err(manyui_cells::TargetError)
    }
}

#[test]
fn reports_a_refusing_target() {
    let mut renderer = renderer();
    let doc = document(Vec::new());
    let controller = DocumentController::new(&doc);
    assert_eq!(
        renderer
            .draw_document(&controller, &doc, &Presentation::new(FRENCH), &mut Broken)
            .err(),
        Some(DrawError::Target)
    );
}

#[test]
fn bounds_the_target_before_allocating() {
    let font = || CellFont::terminus(TerminusSize::Cell8x16);
    let refused = |w, h| {
        matches!(
            CellRenderer::new(font(), Palette::vga(), w, h),
            Err(DrawError::GridSize)
        )
    };
    assert!(refused(manyui_cells::MAX_TARGET_SIDE + 1, 64));
    assert!(refused(64, manyui_cells::MAX_TARGET_SIDE + 1));
    assert!(refused(7_681, 4_320));
    assert!(refused(u32::MAX, u32::MAX));
    assert!(CellRenderer::new(font(), Palette::vga(), 7_680, 4_320).is_ok());
}
