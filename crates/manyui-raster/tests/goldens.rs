//! Golden images: installer-like screens at the reference display (1280 ×
//! 800, virtio-gpu's default mode under QEMU) in light and dark, and at
//! 1024 × 768 and 1920 × 1080 in light, and two screens with a narrow
//! no-break space before the colon (MUI-049). Pixels are compared exactly.
//!
//! The schemes are the built-in light and dark ones: they are not any
//! product's look, which comes from its brand style.
//!
//! `MANYUI_RASTER_UPDATE_GOLDENS=1 cargo test -p manyui-raster --test goldens`
//! rewrites them; a dependency bump that changes them is re-goldened in a
//! reviewed commit with before and after images.

use std::path::PathBuf;

use manyui_core::{
    CheckState, Choice, Document, FieldValue, IconLabels, Labels, SecretRepeat, StepState, Widget,
};
use manyui_raster::{ControllerGate, Fonts, GraphicalRenderer, Style};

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

/// French typography: a narrow no-break space before the colon (MUI-049).
const FRENCH_NNBSP: Labels<'static> = Labels {
    separator: "\u{202F}: ",
    ..FRENCH
};

fn text(id: &str, text: &str) -> Widget {
    Widget::Text {
        id: id.into(),
        text: text.into(),
    }
}

fn choice(id: &str, label: &str, enabled: bool) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: label.into(),
        enabled,
    })
}

fn hints(text: &str) -> Widget {
    Widget::Text {
        id: "hints".into(),
        text: text.into(),
    }
}

fn document(id: &str, title: &str, children: Vec<Widget>, footer: Vec<Widget>) -> Document {
    Document::new(
        id.into(),
        title.into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children,
        },
    )
    .unwrap()
    .with_footer(footer)
    .unwrap()
}

fn list(items: &[(&str, bool)]) -> Widget {
    Widget::Group {
        id: "list".into(),
        label: String::new(),
        children: items
            .iter()
            .enumerate()
            .map(|(index, (label, enabled))| choice(&format!("item-{index}"), label, *enabled))
            .collect(),
    }
}

fn screens() -> Vec<(&'static str, Document)> {
    vec![
        (
            "language",
            document(
                "language",
                "Langue",
                vec![
                    text("l0", "Choisissez la langue de l’installation."),
                    list(&[
                        ("Français", true),
                        ("English", true),
                        ("Deutsch", true),
                        ("Español", true),
                        ("Italiano", true),
                        ("Português", true),
                    ]),
                ],
                vec![hints("Flèches : choisir  Entrée : valider  Échap : retour")],
            ),
        ),
        (
            // Two options are a list, as six are: never two buttons
            // (MUI-051, the owner, 2026-12-20).
            "language-two",
            document(
                "language",
                "Langue",
                vec![
                    text("l0", "Choisissez la langue de l’installation."),
                    list(&[("Français", true), ("English", true)]),
                ],
                vec![hints("Flèches : choisir  Entrée : valider  Échap : retour")],
            ),
        ),
        (
            "disk",
            document(
                "disk",
                "Disque",
                vec![
                    text("l0", "Choisissez le disque où installer le système."),
                    Widget::Warning {
                        id: "l1".into(),
                        text: "Toutes les données du disque choisi seront effacées.".into(),
                    },
                    list(&[
                        ("nvme0n1 — Samsung 980, 1 To", true),
                        ("sda — Clé USB, 32 Go - support d’installation", false),
                        ("sdb — WD Blue, 2 To", true),
                        ("sdc — Crucial MX500, 500 Go", true),
                    ]),
                ],
                vec![hints("Flèches : choisir  Entrée : valider  Échap : retour")],
            ),
        ),
        (
            "plan",
            document(
                "plan",
                "Vérifier le plan",
                vec![
                    Widget::Field {
                        id: "f0".into(),
                        label: "Disque".into(),
                        value: FieldValue::Known("nvme0n1 — Samsung 980, 1 To".into()),
                    },
                    Widget::Field {
                        id: "f1".into(),
                        label: "Chiffrement".into(),
                        value: FieldValue::Known("LUKS2, phrase de passe".into()),
                    },
                    Widget::Field {
                        id: "f2".into(),
                        label: "Nom de la machine".into(),
                        value: FieldValue::NotProvided,
                    },
                    Widget::Check {
                        id: "c0".into(),
                        label: "Démarrage sécurisé".into(),
                        state: CheckState::Passed,
                    },
                    Widget::Check {
                        id: "c1".into(),
                        label: "Alimentation secteur".into(),
                        state: CheckState::Failed,
                    },
                    Widget::Warning {
                        id: "w".into(),
                        text: "nvme0n1 sera entièrement effacé.".into(),
                    },
                    choice("back", "Retour", true),
                    choice("go", "Installer", true),
                ],
                vec![hints("Tab : changer  Entrée : valider  Échap : retour")],
            )
            .with_action("back")
            .unwrap()
            .with_action("go")
            .unwrap(),
        ),
        (
            "running",
            document(
                "running",
                "Installation en cours",
                vec![
                    Widget::Step {
                        id: "s0".into(),
                        label: "Partitionner le disque".into(),
                        state: StepState::Done,
                    },
                    Widget::Step {
                        id: "s1".into(),
                        label: "Chiffrer la partition".into(),
                        state: StepState::Done,
                    },
                    Widget::Step {
                        id: "s2".into(),
                        label: "Copier le système".into(),
                        state: StepState::Started,
                    },
                    Widget::Progress {
                        id: "p".into(),
                        label: "Copie des fichiers".into(),
                        done: 1843,
                        total: Some(4096),
                        unit: Some("Mio".into()),
                    },
                    Widget::Elapsed {
                        id: "e".into(),
                        label: "Temps écoulé".into(),
                        seconds: 154,
                        running: true,
                        frame: 1,
                    },
                ],
                vec![Widget::Warning {
                    id: "pinned".into(),
                    text: "N’éteignez pas l’ordinateur.".into(),
                }],
            ),
        ),
        (
            "passphrase",
            document(
                "passphrase",
                "Phrase de passe",
                vec![
                    text(
                        "l0",
                        "La phrase de passe déverrouille le disque à chaque démarrage. \
                         Personne ne pourra la retrouver si elle est perdue.",
                    ),
                    Widget::Muted {
                        id: "l1".into(),
                        text: "Au moins 12 caractères ; les espaces comptent.".into(),
                    },
                ],
                vec![
                    Widget::SecretEntry {
                        id: "field".into(),
                        label: "Phrase de passe".into(),
                        repeat: Some(SecretRepeat::First),
                        length: 14,
                        cursor: true,
                    },
                    hints("Entrée : valider  Échap : retour"),
                ],
            ),
        ),
    ]
}

const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
<rect x="2" y="2" width="44" height="44" rx="10" fill="#2f5d62"/>
<circle cx="24" cy="24" r="11" fill="none" stroke="#e8f1f0" stroke-width="5"/>
</svg>"##;

fn png_bytes(renderer: &GraphicalRenderer) -> (u32, u32, Vec<u8>) {
    let (width, height) = renderer.size();
    let rgb = renderer
        .pixels()
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    (width, height, rgb)
}

fn write_png(path: &PathBuf, width: u32, height: u32, rgb: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(rgb).unwrap();
}

fn read_png(path: &PathBuf) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    if info.color_type != png::ColorType::Rgb || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buffer.truncate(info.buffer_size());
    Some((info.width, info.height, buffer))
}

#[test]
fn screens_match_their_golden_images() {
    let update = std::env::var_os("MANYUI_RASTER_UPDATE_GOLDENS").is_some();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/goldens");
    if update {
        std::fs::create_dir_all(&directory).unwrap();
    }
    let mut product = Style::light();
    product.product = Some("DesktopApp".into());
    let mut dark = Style::dark();
    dark.product = Some("DesktopApp".into());
    // A neutral test logo, not any product's.
    let mut logo = product.clone();
    logo.logo_svg = Some(LOGO.as_bytes().to_vec());
    let all: &[&str] = &[];
    let cases = [
        ("light", product.clone(), 1280, 800, all, FRENCH),
        ("dark", dark, 1280, 800, all, FRENCH),
        ("light", product.clone(), 1024, 768, all, FRENCH),
        ("light", product.clone(), 1920, 1080, all, FRENCH),
        ("logo-light", logo, 1280, 800, &["plan"], FRENCH),
        // The screens with a check and an elapsed time, whose labels meet
        // their values.
        (
            "nnbsp-light",
            product,
            1280,
            800,
            &["plan", "running"],
            FRENCH_NNBSP,
        ),
    ];
    let mut failures = Vec::new();
    for (scheme, style, width, height, only, labels) in cases {
        for (name, screen) in screens() {
            if !only.is_empty() && !only.contains(&name) {
                continue;
            }
            let mut renderer = GraphicalRenderer::new(
                Fonts::noto_sans().unwrap(),
                style.clone(),
                width,
                height,
                None,
            )
            .unwrap();
            let mut gate = ControllerGate::new(screen).unwrap();
            let token = renderer
                .draw(&mut gate, &labels)
                .unwrap_or_else(|error| panic!("{name} {width}x{height}: {error:?}"));
            gate.presented(token).unwrap();
            let (w, h, rgb) = png_bytes(&renderer);
            let path = directory.join(format!("{name}-{scheme}-{width}x{height}.png"));
            if update {
                write_png(&path, w, h, &rgb);
            } else if read_png(&path) != Some((w, h, rgb)) {
                failures.push(path.display().to_string());
            }
        }
    }
    assert!(
        failures.is_empty(),
        "differs from its golden: {failures:#?}"
    );
}
