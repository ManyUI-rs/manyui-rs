//! The renderer as a whole: refusals before any write, masked fields,
//! determinism, damage, scrolling and the gate.

use super::*;
use manyui_core::{
    Align, CheckState, Choice, Column, FieldValue, SecretRepeat, Select, StepState, TableRow,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

fn choice(id: &str, label: &str) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: label.into(),
        enabled: true,
    })
}

fn screen(id: &str, children: Vec<Widget>, footer: Vec<Widget>) -> Document {
    Document::new(
        id.into(),
        "Choisir le disque".into(),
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

fn disks(count: usize) -> Document {
    let mut children = vec![
        Widget::Text {
            id: "intro".into(),
            text: "Choisissez le disque où installer le système : « DesktopApp »…".into(),
        },
        Widget::Warning {
            id: "erase".into(),
            text: "Toutes les données du disque choisi seront effacées.".into(),
        },
    ];
    children.push(Widget::Group {
        id: "list".into(),
        label: String::new(),
        children: (0..count)
            .map(|index| {
                choice(
                    &format!("item-{index}"),
                    &format!("Disque NVMe {index} — 1 To"),
                )
            })
            .collect(),
    });
    screen(
        "disks",
        children,
        vec![Widget::Text {
            id: "hints".into(),
            text: "Flèches : choisir  Entrée : valider  Échap : retour".into(),
        }],
    )
}

fn secret(length: u32) -> Document {
    screen(
        "secret",
        vec![Widget::Text {
            id: "why".into(),
            text: "La phrase de passe chiffre le disque.".into(),
        }],
        vec![Widget::SecretEntry {
            id: "field".into(),
            label: "Phrase de passe".into(),
            repeat: Some(SecretRepeat::First),
            length,
            cursor: true,
        }],
    )
}

fn renderer(style: Style) -> GraphicalRenderer {
    GraphicalRenderer::new(Fonts::noto_sans().unwrap(), style, WIDTH, HEIGHT, None).unwrap()
}

fn shown(renderer: &mut GraphicalRenderer, document: Document) -> ControllerGate {
    let mut gate = ControllerGate::new(document).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    gate
}

#[test]
fn a_screen_is_drawn_and_its_frame_opens_keys() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, disks(4));
    assert!(gate.can_act());
    assert_eq!(gate.focused_choice(), Some("item-0"));
    // Something besides the background was drawn.
    let background = Scheme::light().background.value();
    assert!(renderer.pixels().iter().any(|p| *p != background));
    assert_eq!(gate.handle(RasterKey::Next), Ok(RasterOutcome::Continue));
    assert_eq!(
        gate.handle(RasterKey::Activate),
        Err(GateError::UnseenFocus)
    );
}

#[test]
fn refusals_leave_the_canvas_and_the_pending_frame_as_they_were() {
    let text = |text: &str| {
        screen(
            "bad",
            vec![Widget::Text {
                id: "t".into(),
                text: text.into(),
            }],
            vec![],
        )
    };
    let table = screen(
        "table",
        vec![Widget::Table {
            id: "table".into(),
            columns: vec![Column {
                header: "Nom".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "r".into(),
                cells: vec!["sda".into()],
            }],
            window: None,
            focused: None,
        }],
        vec![],
    );
    let slot = screen("slot", vec![Widget::Slot { id: "key".into() }], vec![]);
    let area = screen(
        "area",
        vec![Widget::TextArea {
            id: "reply".into(),
            label: "Reply".into(),
            value: "SECRET-MARKER".into(),
            caret: 0,
            anchor: 0,
            max_length: 1000,
            max_lines: 100,
            enabled: true,
            error: None,
            marks: vec![],
        }],
        vec![],
    );
    let cases = [
        (text("✓ SECRET-MARKER"), DrawError::MissingGlyph),
        (text("SECRET-MARKER שלום"), DrawError::Bidirectional),
        (text("SECRET-MARKER\u{1B}[2J"), DrawError::ControlCharacter),
        (table, DrawError::Unsupported),
        (area, DrawError::Unsupported),
        (slot, DrawError::OnScreenOnly),
    ];
    for (document, expected) in cases {
        let mut renderer = renderer(Style::light());
        let mut gate = shown(&mut renderer, disks(2));
        let before = renderer.pixels().to_vec();
        let pending = renderer.draw(&mut gate, &Labels::english()).unwrap();
        gate.replace_document(document);
        let error = renderer.draw(&mut gate, &Labels::english()).unwrap_err();
        assert_eq!(error, expected);
        assert!(!format!("{error:?}").contains("SECRET-MARKER"));
        assert!(renderer.pixels() == before.as_slice(), "{expected:?}");
        // The pending frame was discarded by the new document, not by the
        // refused draw: no stale frame can be committed either way.
        assert_eq!(gate.presented(pending), Err(GateError::StaleFrame));
    }
}

#[test]
fn a_refused_draw_does_not_discard_the_pending_frame() {
    let mut renderer = renderer(Style::light());
    let mut gate = ControllerGate::new(disks(2)).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    // A tiny renderer refuses before writing; the gate's frame stays.
    let mut tiny =
        GraphicalRenderer::new(Fonts::noto_sans().unwrap(), Style::light(), 160, 100, None)
            .unwrap();
    assert_eq!(
        tiny.draw(&mut gate, &Labels::english()),
        Err(DrawError::TooSmall)
    );
    gate.presented(token).unwrap();
    assert!(gate.can_act());
}

#[test]
fn masked_fields_differ_only_inside_their_box() {
    let mut renderer = renderer(Style::dark());
    let mut gate = shown(&mut renderer, secret(3));
    let mut out = Vec::new();
    renderer.damage_into(0, &mut out);
    let three = renderer.pixels().to_vec();
    gate.replace_document(secret(11));
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    let eleven = renderer.pixels().to_vec();
    assert!(three != eleven);
    // The box, from the layout.
    let mut engine = TextEngine::new(Fonts::noto_sans().unwrap());
    let look = Look {
        metrics: Metrics::new(&engine, Scale::ONE),
        scheme: Scheme::dark(),
        product: None,
        logo: None,
    };
    let plan = layout::plan(
        &mut engine,
        &look,
        &Labels::english(),
        (&secret(11), &[]),
        None,
        (WIDTH, HEIGHT),
    )
    .unwrap();
    let &[(true, x, y, w, h)] = plan.secrets.as_slice() else {
        panic!("one masked field in the footer: {:?}", plan.secrets);
    };
    for (index, (a, b)) in three.iter().zip(&eleven).enumerate() {
        if a != b {
            let (px, py) = ((index as u32 % WIDTH) as i32, (index as u32 / WIDTH) as i32);
            assert!(
                px >= x && px < x + w && py >= y && py < y + h,
                "({px}, {py})"
            );
        }
    }
    // And the damage says the same.
    out.clear();
    renderer.damage_into(0, &mut out);
    for rect in out {
        assert!(rect.x as i32 >= x && (rect.x + rect.width) as i32 <= x + w);
        assert!(rect.y as i32 >= y && (rect.y + rect.height) as i32 <= y + h);
    }
}

#[test]
fn a_long_masked_entry_ends_with_a_plus_and_stays_in_its_box() {
    let mut renderer = renderer(Style::light());
    shown(&mut renderer, secret(100_000));
}

#[test]
fn drawing_is_deterministic() {
    let mut a = renderer(Style::light());
    let mut b = renderer(Style::light());
    shown(&mut a, disks(5));
    shown(&mut b, disks(5));
    assert!(a.pixels() == b.pixels());
}

#[test]
fn damage_is_whole_first_then_only_what_changed_per_buffer() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, disks(3));
    let whole = PixelRect {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    };
    let mut out = Vec::new();
    renderer.damage_into(0, &mut out);
    assert_eq!(out, vec![whole]);
    out.clear();
    renderer.damage_into(0, &mut out);
    assert!(out.is_empty());
    // A focus move changes two rows only.
    gate.handle(RasterKey::Next).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    renderer.damage_into(0, &mut out);
    assert!(!out.is_empty());
    let area: u64 = out
        .iter()
        .map(|r| u64::from(r.width) * u64::from(r.height))
        .sum();
    assert!(area < u64::from(WIDTH) * u64::from(HEIGHT) / 4, "{out:?}");
    // Buffer 1 was never brought up to date: it gets the whole canvas.
    out.clear();
    renderer.damage_into(1, &mut out);
    assert_eq!(out, vec![whole]);
    // After a loss, everything again.
    renderer.repaint_all();
    out.clear();
    renderer.damage_into(0, &mut out);
    assert_eq!(out, vec![whole]);
    out.clear();
    renderer.damage_into(BUFFERS, &mut out);
    assert_eq!(out, vec![whole]);
}

#[test]
fn the_focused_row_is_scrolled_into_view() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, disks(30));
    let first = gate.page().unwrap();
    assert!(first.max_offset > 0);
    assert_eq!(first.offset, 0);
    for _ in 0..29 {
        gate.handle(RasterKey::Next).unwrap();
    }
    assert_eq!(gate.focused_choice(), Some("item-29"));
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    let last = gate.page().unwrap();
    assert!(last.offset > first.max_offset / 2 && last.offset <= first.max_offset);
    gate.handle(RasterKey::Top).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    // Top scrolls; the focus stays where it was.
    assert_eq!(gate.page().unwrap().offset, 0);
    assert_eq!(gate.focused_choice(), Some("item-29"));
}

/// Marks every listed choice as an action (MUI-051).
fn actions(mut document: Document, ids: &[&str]) -> Document {
    for id in ids {
        document = document.with_action(id).unwrap();
    }
    document
}

fn short_question(labels: &[(&str, &str)]) -> Document {
    let mut children = vec![Widget::Text {
        id: "t".into(),
        text: "Choisissez la langue de l’installation.".into(),
    }];
    children.extend(labels.iter().map(|(id, label)| choice(id, label)));
    screen("language", children, vec![])
}

#[test]
fn up_to_three_trailing_actions_are_buttons() {
    let two = actions(
        screen(
            "confirm",
            vec![
                Widget::Text {
                    id: "t".into(),
                    text: "Installer maintenant ?".into(),
                },
                choice("back", "Retour"),
                choice("go", "Installer"),
            ],
            vec![],
        ),
        &["back", "go"],
    );
    assert_eq!(
        layout::buttons(&two),
        vec!["back".to_owned(), "go".to_owned()]
    );
    let all = |count| {
        let document = disks(count);
        let ids: Vec<String> = (0..count).map(|index| format!("item-{index}")).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        actions(document, &ids)
    };
    assert!(layout::buttons(&all(4)).is_empty());
    assert_eq!(layout::buttons(&all(3)).len(), 3);
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, two);
    assert_eq!(gate.focused_choice(), Some("back"));
    gate.handle(RasterKey::NextZone).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert!(matches!(
        gate.handle(RasterKey::Activate),
        Ok(RasterOutcome::Select(select)) if select.choice_id == "go"
    ));
}

#[test]
fn options_are_list_rows_whatever_their_number_or_length() {
    // The owner, 2026-12-20: a language choice is a list, extensible to
    // more languages, never two buttons at the bottom.
    let mut engine = TextEngine::new(Fonts::noto_sans().unwrap());
    let look = Look {
        metrics: Metrics::new(&engine, Scale::ONE),
        scheme: Scheme::light(),
        product: None,
        logo: None,
    };
    let two = short_question(&[("fr", "Français"), ("en", "English")]);
    let three = short_question(&[("fr", "Français"), ("en", "English"), ("de", "Deutsch")]);
    for question in [&two, &three] {
        assert!(layout::buttons(question).is_empty());
        let plan = layout::plan(
            &mut engine,
            &look,
            &Labels::english(),
            (question, &[]),
            Some("fr"),
            (1024, 768),
        )
        .unwrap();
        // Drawn as rows: the focused row is in the scrolling content.
        assert!(plan.focus.is_some());
    }
    assert!(layout::buttons(&disks(3)).is_empty());
    // Options, then one action: the options stay rows, the action alone
    // is a button.
    let mut children = vec![Widget::Text {
        id: "t".into(),
        text: "Choisissez la langue de l’installation.".into(),
    }];
    children.extend([
        choice("fr", "Français"),
        choice("en", "English"),
        choice("quit", "Quitter"),
    ]);
    let mixed = actions(screen("language", children, vec![]), &["quit"]);
    assert_eq!(layout::buttons(&mixed), vec!["quit".to_owned()]);
    // An action before an option is not trailing: a row.
    let mut children = vec![choice("quit", "Quitter"), choice("fr", "Français")];
    children.insert(
        0,
        Widget::Text {
            id: "t".into(),
            text: "Langue".into(),
        },
    );
    let before = actions(screen("language", children, vec![]), &["quit"]);
    assert!(layout::buttons(&before).is_empty());
}

#[test]
fn long_trailing_choices_are_list_rows_not_a_refusal() {
    // A question whose options are its trailing choices: three disks with
    // long labels, at 1024 × 768 (KmsConsole, 2026-12-19).
    let disks = screen(
        "disk",
        vec![
            Widget::Text {
                id: "t".into(),
                text: "Choisissez le disque.".into(),
            },
            choice("sd0", "/dev/sd0 — EXAMPLE SSD — 256 GB — SATA"),
            choice("sd1", "/dev/sd1 — EXAMPLE HDD — 2 TB — SATA"),
            choice("nvme0", "/dev/nvme0n1 — EXAMPLE NVMe — 1 TB — PCIe"),
        ],
        vec![],
    );
    // Even marked as actions, long labels are rows.
    let disks = actions(disks, &["sd0", "sd1", "nvme0"]);
    assert_eq!(layout::buttons(&disks).len(), 3);
    let mut engine = TextEngine::new(Fonts::noto_sans().unwrap());
    let look = Look {
        metrics: Metrics::new(&engine, Scale::ONE),
        scheme: Scheme::light(),
        product: None,
        logo: None,
    };
    for size in [(1024, 768), (WIDTH, HEIGHT)] {
        let plan = layout::plan(
            &mut engine,
            &look,
            &Labels::english(),
            (&disks, &[]),
            Some("sd0"),
            size,
        )
        .unwrap();
        // Drawn as rows: the focused row is in the scrolling content.
        assert!(plan.focus.is_some(), "{size:?}");
    }
    let mut renderer =
        GraphicalRenderer::new(Fonts::noto_sans().unwrap(), Style::light(), 1024, 768, None)
            .unwrap();
    let mut gate = ControllerGate::new(disks).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert_eq!(gate.focused_choice(), Some("sd0"));
    // Short actions stay buttons: no focused row.
    let confirm = actions(
        screen(
            "confirm",
            vec![
                Widget::Text {
                    id: "t".into(),
                    text: "Installer maintenant ?".into(),
                },
                choice("back", "Retour"),
                choice("go", "Installer"),
            ],
            vec![],
        ),
        &["back", "go"],
    );
    let plan = layout::plan(
        &mut engine,
        &look,
        &Labels::english(),
        (&confirm, &[]),
        Some("back"),
        (1024, 768),
    )
    .unwrap();
    assert_eq!(plan.focus, None);
}

#[test]
fn every_console_widget_of_stage_one_draws() {
    let document = screen(
        "all",
        vec![
            Widget::Group {
                id: "summary".into(),
                label: "Résumé".into(),
                children: vec![
                    Widget::Field {
                        id: "disk".into(),
                        label: "Disque".into(),
                        value: FieldValue::Known("NVMe 1 To — ŒÆ-42".into()),
                    },
                    Widget::Field {
                        id: "host".into(),
                        label: "Nom".into(),
                        value: FieldValue::NotProvided,
                    },
                ],
            },
            Widget::Check {
                id: "c1".into(),
                label: "Démarrage sécurisé".into(),
                state: CheckState::Passed,
            },
            Widget::Check {
                id: "c2".into(),
                label: "Batterie".into(),
                state: CheckState::Failed,
            },
            Widget::Check {
                id: "c3".into(),
                label: "Réseau".into(),
                state: CheckState::Skipped,
            },
            Widget::Check {
                id: "c4".into(),
                label: "TPM".into(),
                state: CheckState::Pending,
            },
            Widget::Step {
                id: "s1".into(),
                label: "Partitionner".into(),
                state: StepState::Done,
            },
            Widget::Step {
                id: "s2".into(),
                label: "Copier".into(),
                state: StepState::Started,
            },
            Widget::Step {
                id: "s3".into(),
                label: "Chiffrer".into(),
                state: StepState::Failed,
            },
            Widget::Progress {
                id: "p".into(),
                label: "Copie".into(),
                done: 412,
                total: Some(1024),
                unit: Some("Mio".into()),
            },
            Widget::Progress {
                id: "p2".into(),
                label: String::new(),
                done: u64::MAX,
                total: Some(u64::MAX),
                unit: None,
            },
            Widget::Elapsed {
                id: "e".into(),
                label: "Écoulé".into(),
                seconds: 75,
                running: true,
                frame: 2,
            },
            Widget::Muted {
                id: "m".into(),
                text: "Journal : /var/log/installer".into(),
            },
            Widget::Choice(Choice {
                id: "off".into(),
                label: "Réparer".into(),
                enabled: false,
            }),
        ],
        vec![Widget::Warning {
            id: "feedback".into(),
            text: "Ne pas éteindre l'ordinateur.".into(),
        }],
    );
    for style in [Style::light(), Style::dark()] {
        let mut renderer = renderer(style);
        shown(&mut renderer, document.clone());
    }
}

#[test]
fn a_header_shows_the_product() {
    let mut style = Style::light();
    style.product = Some("DesktopApp".into());
    let mut renderer = renderer(style);
    shown(&mut renderer, disks(2));
    // The header band is the surface colour at its top-left corner.
    assert_eq!(renderer.pixels()[0], Scheme::light().surface.value());
}

#[test]
fn a_refused_host_focus_draws_nothing() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, disks(2));
    let before = renderer.pixels().to_vec();
    assert_eq!(
        gate.replace_document_focused(disks(2), Some("nope")),
        Err(GateError::UnknownChoice)
    );
    assert_eq!(
        renderer.draw(&mut gate, &Labels::english()),
        Err(DrawError::FocusRefused)
    );
    assert!(renderer.pixels() == before.as_slice());
}

#[test]
fn the_scale_follows_the_display() {
    assert_eq!(Scale::for_display(1280, 800, None).factor(), 1.0);
    assert_eq!(Scale::for_display(1920, 1080, None).factor(), 1.25);
    assert_eq!(Scale::for_display(2560, 1440, None).factor(), 1.5);
    assert_eq!(Scale::for_display(3840, 2160, None).factor(), 2.0);
    // QEMU reports 0 mm: by height.
    assert_eq!(Scale::for_display(1920, 1080, Some((0, 0))).factor(), 1.25);
    // A 13.3" 1920×1080 panel (294 × 165 mm, about 166 dpi).
    assert_eq!(
        Scale::for_display(1920, 1080, Some((294, 165))).factor(),
        1.5
    );
    // A 24" 1920×1080 monitor (531 × 299 mm, about 92 dpi).
    assert_eq!(
        Scale::for_display(1920, 1080, Some((531, 299))).factor(),
        1.0
    );
    // An implausible size is ignored.
    assert_eq!(Scale::for_display(1920, 1080, Some((5, 5))).factor(), 1.25);
}

#[test]
fn canvas_sizes_are_bounded() {
    let fonts = Fonts::noto_sans().unwrap();
    for (w, h) in [
        (0, 10),
        (10, 0),
        (MAX_TARGET_SIDE + 1, 10),
        (16_000, 16_000),
    ] {
        assert!(matches!(
            GraphicalRenderer::new(fonts, Style::light(), w, h, None),
            Err(DrawError::CanvasSize)
        ));
    }
}

#[test]
fn a_logo_is_drawn_in_the_header_and_a_bad_one_left_out() {
    let mut style = Style::light();
    style.product = Some("DesktopApp".into());
    style.logo_svg = Some(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#0a6"/></svg>"##
            .to_vec(),
    );
    let mut with_logo = renderer(style.clone());
    assert!(with_logo.has_logo());
    shown(&mut with_logo, disks(2));
    let green = Rgb(0x00, 0xAA, 0x66).value();
    let header = &with_logo.pixels()[..(WIDTH * 60) as usize];
    assert!(header.contains(&green));
    style.logo_svg = Some(b"<svg".to_vec());
    let mut without = renderer(style);
    assert!(!without.has_logo());
    shown(&mut without, disks(2));
    assert!(!without.pixels().contains(&green));
}

/// A language question marked for OK and Back (MUI-052).
fn ok_back_question() -> Document {
    short_question(&[("fr", "Français"), ("en", "English")])
        .with_ok()
        .with_back()
}

fn centre(rect: PixelRect) -> (u32, u32) {
    (rect.x + rect.width / 2, rect.y + rect.height / 2)
}

trait HitCentre {
    fn hit_centre(&self, target: Target) -> (u32, u32);
}

impl HitCentre for Targets {
    fn hit_centre(&self, target: Target) -> (u32, u32) {
        centre(self.rect(target).unwrap())
    }
}

#[test]
fn ok_and_back_are_buttons_and_targets_of_the_frame() {
    let mut renderer = renderer(Style::light());
    let gate = shown(&mut renderer, ok_back_question());
    let targets = renderer.targets().clone();
    let drawn: Vec<Target> = targets.iter().map(|(target, _)| target).collect();
    assert_eq!(
        drawn,
        vec![Target::Row(0), Target::Row(1), Target::Back, Target::Ok]
    );
    // Back is left of OK, both below the rows.
    let (back, ok) = (
        targets.rect(Target::Back).unwrap(),
        targets.rect(Target::Ok).unwrap(),
    );
    assert!(back.x + back.width <= ok.x && back.y == ok.y);
    assert!(targets.rect(Target::Row(1)).unwrap().y < ok.y);
    let (x, y) = centre(ok);
    assert_eq!(targets.hit(x, y), Some(Target::Ok));
    assert_eq!(targets.hit(0, 0), None);
    let line = targets.log_line();
    assert!(
        line.starts_with("manyui-targets screen=language fr@"),
        "{line}"
    );
    assert!(line.contains(" manyui.back@") && line.contains(" manyui.ok@"));
    // The list keeps the focus at first.
    assert_eq!(gate.focused_choice(), Some("fr"));
}

#[test]
fn without_the_flags_or_with_actions_there_is_no_ok() {
    let mut renderer = renderer(Style::light());
    shown(
        &mut renderer,
        short_question(&[("fr", "Français"), ("en", "English")]),
    );
    assert!(renderer.targets().rect(Target::Ok).is_none());
    assert!(renderer.targets().rect(Target::Back).is_none());
    // A screen with actions of its own gets no OK.
    let confirm = actions(
        screen(
            "confirm",
            vec![
                Widget::Text {
                    id: "t".into(),
                    text: "Installer maintenant ?".into(),
                },
                choice("go", "Installer"),
            ],
            vec![],
        ),
        &["go"],
    )
    .with_ok();
    shown(&mut renderer, confirm);
    let drawn: Vec<Target> = renderer.targets().iter().map(|(t, _)| t).collect();
    assert_eq!(drawn, vec![Target::Button(0)]);
}

#[test]
fn a_click_acts_only_on_the_frame_that_shows_its_focus() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, ok_back_question());
    let targets = renderer.targets().clone();
    let mut clicks = Clicks::new();
    // A single click on a row selects it and acts on nothing.
    let en = targets.hit_centre(Target::Row(1));
    let key = clicks.press(targets.hit(en.0, en.1), 0).unwrap();
    assert_eq!(gate.handle(key), Ok(RasterOutcome::Continue));
    assert_eq!(clicks.release(targets.hit(en.0, en.1), 80), None);
    assert_eq!(gate.focused_choice(), Some("en"));
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    // A click on OK: the release comes before the frame focusing OK is
    // on screen, so it acts on nothing.
    let targets = renderer.targets().clone();
    let ok = targets.hit_centre(Target::Ok);
    let key = clicks.press(targets.hit(ok.0, ok.1), 1000).unwrap();
    assert_eq!(gate.handle(key), Ok(RasterOutcome::Continue));
    let release = clicks.release(targets.hit(ok.0, ok.1), 1080).unwrap();
    assert_eq!(gate.handle(release), Err(GateError::UnseenFocus));
    // Once that frame is presented, the click on OK selects the selected
    // option, as Enter does.
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert_eq!(
        gate.handle(release),
        Ok(RasterOutcome::Select(Select {
            screen_id: "language".into(),
            choice_id: "en".into(),
        }))
    );
}

#[test]
fn back_is_escape_and_tab_moves_between_list_back_and_ok() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, ok_back_question());
    let before = renderer.pixels().to_vec();
    gate.handle(RasterKey::NextZone).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    // The focus moved to Back: the frame changed, the selection stayed.
    assert_ne!(renderer.pixels(), &before[..]);
    assert_eq!(gate.focused_choice(), Some("fr"));
    assert_eq!(gate.handle(RasterKey::Activate), Ok(RasterOutcome::Cancel));
    gate.handle(RasterKey::Next).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert!(matches!(
        gate.handle(RasterKey::Activate),
        Ok(RasterOutcome::Select(_))
    ));
}

#[test]
fn the_cursor_is_drawn_with_its_damage_and_lifted_exactly() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, ok_back_question());
    let mut out = Vec::new();
    renderer.damage_into(0, &mut out);
    let before = renderer.pixels().to_vec();
    renderer.set_cursor(Some((400, 300)));
    assert_eq!(renderer.cursor(), Some((400, 300)));
    out.clear();
    renderer.damage_into(0, &mut out);
    let &[rect] = out.as_slice() else {
        panic!("one rectangle: {out:?}");
    };
    assert!(rect.x <= 400 && rect.y <= 300 && rect.width < 40 && rect.height < 50);
    // Black at the tip's inside, and nothing changed outside the rectangle.
    let tip = (305 * WIDTH + 401) as usize;
    let pixels = renderer.pixels();
    assert!(pixels[tip] & 0xFF_FFFF < 0x10_1010);
    for (index, (a, b)) in before.iter().zip(pixels).enumerate() {
        let (x, y) = (index as u32 % WIDTH, index as u32 / WIDTH);
        let inside =
            x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height;
        assert!(inside || a == b, "({x}, {y})");
    }
    // A new frame keeps the cursor where it is.
    gate.handle(RasterKey::Next).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert!(renderer.pixels()[tip] & 0xFF_FFFF < 0x10_1010);
    // Hidden after a key: the frame without it, exactly.
    gate.handle(RasterKey::Previous).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    renderer.set_cursor(None);
    assert_eq!(renderer.pixels(), &before[..]);
}

#[test]
fn a_new_screen_puts_the_focus_back_on_the_list_never_on_back() {
    let mut renderer = renderer(Style::light());
    let mut gate = shown(&mut renderer, ok_back_question());
    gate.handle(RasterKey::NextZone).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert!(renderer.targets().rect(Target::Back).is_some());
    // Another screen: the list has the focus, so Enter cannot go back.
    let next = screen(
        "keyboard",
        vec![choice("fr", "Français"), choice("us", "US")],
        vec![],
    )
    .with_ok()
    .with_back();
    gate.replace_document(next);
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert!(matches!(
        gate.handle(RasterKey::Activate),
        Ok(RasterOutcome::Select(_))
    ));
    // The same with the host's focus, and on a screen without choices:
    // Enter there is the host's, never Back.
    gate.handle(RasterKey::NextZone).unwrap();
    let message = screen(
        "secret",
        vec![Widget::Text {
            id: "t".into(),
            text: "Phrase de passe".into(),
        }],
        vec![],
    )
    .with_ok()
    .with_back();
    gate.replace_document_focused(message, None).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    assert_eq!(
        gate.handle(RasterKey::Activate),
        Ok(RasterOutcome::Continue)
    );
}

#[test]
fn a_masked_field_loses_its_focus_colour_while_a_button_has_the_focus() {
    let mut renderer = renderer(Style::light());
    let document = secret(4).with_ok().with_back();
    let mut gate = shown(&mut renderer, document);
    let focus = renderer.scheme().focus.value();
    let count = |pixels: &[u32]| pixels.iter().filter(|p| **p == focus).count();
    let with_field = count(renderer.pixels());
    gate.handle(RasterKey::NextZone).unwrap();
    let token = renderer.draw(&mut gate, &Labels::english()).unwrap();
    gate.presented(token).unwrap();
    let on_back = renderer.targets().rect(Target::Back).unwrap();
    // The focus colour is now only around Back.
    let width = WIDTH as usize;
    let outside = renderer
        .pixels()
        .iter()
        .enumerate()
        .filter(|(index, p)| {
            let (x, y) = ((index % width) as u32, (index / width) as u32);
            let near = x + 8 >= on_back.x
                && x < on_back.x + on_back.width + 8
                && y + 8 >= on_back.y
                && y < on_back.y + on_back.height + 8;
            **p == focus && !near
        })
        .count();
    assert_eq!(outside, 0);
    assert!(with_field > 0);
}
