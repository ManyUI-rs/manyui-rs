//! Whole documents through manyui-tui's layout onto a public image.

use manyui_cells::{
    CellFont, CellIssue, CellRenderer, ControllerGate, DrawError, Palette, PublicImage,
    PublicPixels, Rgb, TerminusSize,
};
use manyui_core::{Choice, Document, FieldValue, IconLabels, Labels, StatusTone, Widget};
use manyui_tui::{Presentation, RenderError, Theme};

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
    masked_field: "champ masqué",
    first_of_two: "1 sur 2",
    confirmation: "confirmation",
    empty: "vide",
    character: "caractère",
    characters: "caractères",
    cleared: "tout effacé",
    // A plain colon keeps this output unchanged (MUI-049).
    separator: ": ",
    ok: "OK",
    back: "Retour",
    key_ctrl: "Ctrl",
    key_shift: "Maj",
    key_alt: "Alt",
    key_delete: "Suppr",
    key_insert: "Inser",
    key_function: "F",
    key_enter: "Entrée",
    copy: "Copier",
    cut: "Couper",
    paste: "Coller",
    menu_hints: "Entrée choisir, Échap fermer",
    menu_closed: "Menu fermé : l’écran a changé",
    regions: "Régions",
    status: "État",
    icons: IconLabels {
        folder: "dossier",
        file: "fichier",
        text: "texte",
        document: "document",
        image: "image",
        audio: "audio",
        video: "vidéo",
        archive: "archive",
        code: "code",
        executable: "exécutable",
        link: "lien",
        home: "dossier personnel",
        desktop: "bureau",
        downloads: "téléchargements",
        computer: "ordinateur",
        drive: "disque",
        removable: "disque amovible",
        network: "réseau",
        trash: "corbeille",
        unknown: "inconnu",
    },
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
        let mut gate = ControllerGate::new(doc.clone()).unwrap();
        let mut target = image();
        drop(
            renderer
                .draw(&mut gate, &presentation, &mut target)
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
        let mut gate = ControllerGate::new(doc.clone()).unwrap();
        let mut target = image();
        let presentation = Presentation::new(FRENCH);
        let result = renderer.draw(&mut gate, &presentation, &mut target);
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
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    let mut target = image();
    let before = target.clone();
    assert_eq!(
        renderer
            .draw(&mut gate, &Presentation::new(FRENCH), &mut target)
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
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    let mut target = image();
    assert_eq!(
        renderer
            .draw(&mut gate, &Presentation::new(FRENCH), &mut target)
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
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    let mut target = image();
    let before = target.clone();
    let error = renderer
        .draw(&mut gate, &Presentation::new(FRENCH), &mut target)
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
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    let mut target = image();
    let error = renderer
        .draw(&mut gate, &Presentation::new(FRENCH), &mut target)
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
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    let mut target = PublicImage::new(800, 600, 1 << 20).unwrap();
    assert_eq!(
        renderer
            .draw(&mut gate, &Presentation::new(FRENCH), &mut target)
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
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    assert_eq!(
        renderer
            .draw(&mut gate, &Presentation::new(FRENCH), &mut Broken)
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

/// MUI-047: a secret entry draws exactly as the text field Installer builds
/// today, in the TUI and in cells, wrapping and footer included.
#[test]
fn a_secret_entry_draws_exactly_as_its_text() {
    use manyui_core::{secret_entry_text, SecretRepeat};
    let cases = [
        ("Phrase secrète", Some(SecretRepeat::First), 4, true),
        ("Phrase secrète", Some(SecretRepeat::Second), 0, true),
        ("Phrase secrète", Some(SecretRepeat::Second), 12, false),
        ("Code PIN", None, 6, false),
        ("", Some(SecretRepeat::First), 3, true),
        // Longer than a row: wrapped like the text.
        ("Phrase secrète", None, 200, true),
    ];
    let screen = |field: Widget| {
        document(Vec::new())
            .with_footer(vec![
                field,
                Widget::Text {
                    id: "hints".into(),
                    text: "Entrée : valider · Échap : retour".into(),
                },
            ])
            .unwrap()
    };
    for (label, repeat, length, cursor) in cases {
        let as_text = screen(Widget::Text {
            id: "field".into(),
            text: secret_entry_text(label, repeat, length, cursor),
        });
        let as_entry = screen(Widget::SecretEntry {
            id: "field".into(),
            label: label.into(),
            repeat,
            length,
            cursor,
        });
        assert!(as_entry.has_secret_entry() && !as_text.has_secret_entry());
        for presentation in presentations() {
            for (columns, rows) in [(85, 32), (80, 24), (40, 30)] {
                let buffer = |doc: &Document| {
                    let mut terminal =
                        ratatui::Terminal::new(ratatui::backend::TestBackend::new(columns, rows))
                            .unwrap();
                    terminal
                        .draw(|frame| {
                            manyui_tui::render_document_paged_with(
                                frame,
                                frame.area(),
                                doc,
                                Some("go"),
                                0,
                                &presentation,
                            )
                            .unwrap();
                        })
                        .unwrap();
                    terminal.backend().buffer().clone()
                };
                assert_eq!(
                    buffer(&as_entry),
                    buffer(&as_text),
                    "{label:?} {repeat:?} {length} {cursor} at {columns}x{rows}"
                );
            }
            let pixels = |doc: Document| {
                let mut gate = ControllerGate::new(doc).unwrap();
                let mut target = image();
                drop(
                    renderer()
                        .draw(&mut gate, &presentation, &mut target)
                        .unwrap(),
                );
                target.pixels().to_vec()
            };
            assert!(
                pixels(as_entry.clone()) == pixels(as_text.clone()),
                "{label:?} {repeat:?} {length} {cursor}: pixels differ"
            );
        }
    }
}

/// MUI-055: cells show a drawing area's text equivalent, exactly as a text
/// holding it, and nothing of its strokes.
#[test]
fn a_drawing_draws_exactly_as_its_text_equivalent() {
    use manyui_core::{drawing_text, Stroke, StrokePoint};
    let stroke = Stroke {
        points: vec![
            StrokePoint {
                x: 0.1,
                y: 0.2,
                width: 0.3,
            },
            StrokePoint {
                x: 0.9,
                y: 0.8,
                width: 1.0,
            },
        ],
    };
    let as_text = document(vec![Widget::Text {
        id: "pad".into(),
        text: drawing_text(&FRENCH, "Zone d’essai", "2 traits, pression 0,3 à 1"),
    }]);
    let as_drawing = document(vec![Widget::Drawing {
        id: "pad".into(),
        name: "Zone d’essai".into(),
        text: "2 traits, pression 0,3 à 1".into(),
        strokes: vec![stroke; 2],
    }]);
    for presentation in presentations() {
        let pixels = |doc: Document| {
            let mut gate = ControllerGate::new(doc).unwrap();
            let mut target = image();
            drop(
                renderer()
                    .draw(&mut gate, &presentation, &mut target)
                    .unwrap(),
            );
            target.pixels().to_vec()
        };
        assert!(
            pixels(as_drawing.clone()) == pixels(as_text.clone()),
            "pixels differ"
        );
    }
}

/// MUI-056: cells show an instrument's text equivalent, exactly as a text
/// holding it, and nothing of its traits or ranges.
#[test]
fn an_instrument_draws_exactly_as_its_text_equivalent() {
    use manyui_core::{instrument_text, InstrumentKind, Range, RangeRole, TraitValue};
    let as_text = document(vec![Widget::Text {
        id: "p".into(),
        text: instrument_text(&FRENCH, "Pression d’entrée", "4,2 bar, normal"),
    }]);
    let as_instrument = document(vec![Widget::Instrument {
        id: "p".into(),
        kind: InstrumentKind::Gauge,
        name: "Pression d’entrée".into(),
        text: "4,2 bar, normal".into(),
        display: None,
        ranges: vec![Range {
            from: 8.0,
            to: 10.0,
            role: RangeRole::Alarm,
        }],
        traits: vec![
            ("value".into(), TraitValue::Number(4.2)),
            ("max".into(), TraitValue::Number(10.0)),
            ("unit".into(), TraitValue::Text("bar".into())),
        ],
    }]);
    for presentation in presentations() {
        let pixels = |doc: Document| {
            let mut gate = ControllerGate::new(doc).unwrap();
            let mut target = image();
            drop(
                renderer()
                    .draw(&mut gate, &presentation, &mut target)
                    .unwrap(),
            );
            target.pixels().to_vec()
        };
        assert!(
            pixels(as_instrument.clone()) == pixels(as_text.clone()),
            "pixels differ"
        );
    }
}

/// MUI-072: a full-view screen is drawn whole through cells, exactly as
/// without the mark, or refused with the target unchanged (FV-07, FV-13).
#[test]
fn a_full_view_screen_is_drawn_whole_or_refused_with_the_target_unchanged() {
    let disks = |count: usize| -> Vec<Widget> {
        (0..count)
            .map(|index| Widget::Warning {
                id: format!("disk-{index}"),
                text: format!("Le disque {index} sera effacé."),
            })
            .collect()
    };
    let hints = |count: usize| -> Vec<Widget> {
        (0..count)
            .map(|index| Widget::Muted {
                id: format!("hint-{index}"),
                text: format!("Échap : retour ({index})"),
            })
            .collect()
    };
    let full = |doc: Document| doc.with_requires_full_view().unwrap();
    let presentation = Presentation::new(FRENCH);
    let draw = |doc: Document| {
        let mut gate = ControllerGate::new(doc).unwrap();
        let mut target = image();
        let result = renderer()
            .draw(&mut gate, &presentation, &mut target)
            .map(drop);
        (result, target)
    };
    let refused = Err(DrawError::Render(RenderError::ContentDoesNotFit));

    // It fits: the same pixels, marked or not.
    let (plain, plain_target) = draw(document(disks(3)));
    assert_eq!(plain, Ok(()));
    let (marked, marked_target) = draw(full(document(disks(3))));
    assert_eq!(marked, Ok(()));
    assert!(marked_target == plain_target, "pixels differ");

    // Longer than the grid: refused and nothing drawn; paged without the mark.
    let (result, target) = draw(full(document(disks(40))));
    assert_eq!(result, refused);
    assert!(target == image(), "the target changed");
    assert_eq!(draw(document(disks(40))).0, Ok(()));

    // The body fits but its footer does not: refused, never cut.
    let footer = document(disks(3)).with_footer(hints(40)).unwrap();
    let (result, target) = draw(full(footer));
    assert_eq!(result, refused);
    assert!(target == image(), "the target changed");
}
