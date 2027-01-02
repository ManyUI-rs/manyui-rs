//! Write a sample French screen as a binary PPM image, to look at.
//!
//! cargo run -p manyui-cells --example snapshot -- out.ppm [width height]

use manyui_cells::{CellFont, CellRenderer, ControllerGate, Palette, PublicImage, TerminusSize};
use manyui_core::{Choice, Document, FieldValue, IconLabels, Labels, StatusTone, Widget};
use manyui_tui::{Presentation, Theme};
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("output path");
    let width: u32 = args.next().map_or(1024, |w| w.parse().expect("width"));
    let height: u32 = args.next().map_or(768, |h| h.parse().expect("height"));
    let labels = Labels {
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
    let doc = Document::new(
        "disk".into(),
        "Installation de DesktopApp".into(),
        Widget::Group {
            id: "root".into(),
            label: "Étape 2 sur 5 — choix du disque".into(),
            children: vec![
                Widget::Text {
                    id: "intro".into(),
                    text: "Choisissez le disque où installer « DesktopApp » : à, â, ç, é, è, ê, ë, î, ï, ô, ù, û, ü, ÿ, œ, æ, €…".into(),
                },
                Widget::Field {
                    id: "disk".into(),
                    label: "Disque".into(),
                    value: FieldValue::Known("NVMe 1 To — ŒUVRE-42 (Łódź, Ğ, Ž)".into()),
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
                Widget::Choice(Choice { id: "go".into(), label: "Installer".into(), enabled: true }),
                Widget::Choice(Choice { id: "back".into(), label: "Retour".into(), enabled: true }),
            ],
        },
    )
    .expect("document");
    let font = CellFont::terminus(TerminusSize::for_display(width, height));
    let mut renderer = CellRenderer::new(font, Palette::vga(), width, height).expect("renderer");
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    let mut image = PublicImage::new(width, height, 1 << 24).expect("image");
    let presentation =
        Presentation::console(labels, Theme::from_tokens("#0f766e", "#ffffff", "#b45309"));
    let presentation = if std::env::var_os("MANYUI_CELLS_UNICODE").is_some() {
        Presentation::new(labels)
    } else {
        presentation
    };
    // Written to a file, never presented: the frame is not acknowledged.
    drop(
        renderer
            .draw(&mut gate, &presentation, &mut image)
            .expect("draw"),
    );
    let mut out = std::fs::File::create(path).expect("create");
    write!(out, "P6\n{width} {height}\n255\n").expect("header");
    let bytes: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    out.write_all(&bytes).expect("pixels");
}
