//! A pumping station with live instruments and a set-point form (MUI-056,
//! MUI-048): the example application of both.
//!
//! Run with `cargo run -p manyui-tui --features crossterm --example pump_station`.
//!
//! The host owns every value. Twice a second it advances a small
//! simulation and sends a new revision of the screen. The TUI draws each
//! instrument as its text equivalent; a graphical renderer draws the same
//! document natively. The set point is a text entry: what is typed comes
//! back as edits, which the host checks, applies with
//! [`manyui_core::TextEdit::apply`]
//! and answers with a new revision, refusing anything but digits. Enter
//! applies the set point; Escape or Ctrl+C leaves. Nothing is executed.
use manyui_core::{
    Choice, Document, EntryIntent, InstrumentKind, Labels, Range, RangeRole, TraitValue, Widget,
};
use manyui_tui::{DocumentController, KeyInput, KeyboardProtocol, Outcome};
use ratatui::{
    crossterm::event::{self, Event},
    widgets::{Paragraph, Wrap},
};
use std::process::ExitCode;
use std::time::Duration;

/// French labels, with the narrow no-break space before the colon.
const LABELS: Labels<'static> = Labels {
    unknown: "inconnu",
    not_provided: "non fourni",
    unavailable: "indisponible",
    warning: "Attention",
    separator: "\u{202F}: ",
    ok: "OK",
    back: "Retour",
    ..Labels::english()
};

/// How to use the screen, since the choices are one zone: Tab reaches
/// it, the arrows move within it.
const INTRO: &str = "Station de pompage, simulation. Tab\u{202F}: changer de zone\u{202F}; \
                     flèches\u{202F}: choisir\u{202F}; Échap\u{202F}: quitter.";

/// The set point's longest text: "100".
const SETPOINT_DIGITS: u32 = 3;

/// The host's state. The renderer keeps none of it.
struct Station {
    tick: u64,
    level: f64,
    pressure: f64,
    pump_on: bool,
    setpoint: f64,
    /// The set-point entry's value and caret, owned by the host.
    entry: String,
    caret: u32,
    error: Option<String>,
    revision: u64,
}

/// `value` with `decimals` decimals and a decimal comma.
fn french(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}").replace('.', ",")
}

fn number(name: &str, value: f64) -> (String, TraitValue) {
    (name.to_owned(), TraitValue::Number(value))
}

fn text(name: &str, value: &str) -> (String, TraitValue) {
    (name.to_owned(), TraitValue::Text(value.to_owned()))
}

impl Station {
    fn new() -> Self {
        Self {
            tick: 0,
            level: 42.0,
            pressure: 4.2,
            pump_on: true,
            setpoint: 70.0,
            entry: "70".to_owned(),
            caret: 2,
            error: None,
            revision: 1,
        }
    }

    /// Half a second of simulation: the pump fills towards the set point
    /// and stops above it; the outlet pressure follows the pump.
    fn advance(&mut self) {
        self.tick += 1;
        let wave = (self.tick as f64 / 3.0).sin();
        if self.level < self.setpoint - 2.0 {
            self.pump_on = true;
        } else if self.level > self.setpoint + 2.0 {
            self.pump_on = false;
        }
        let flow = if self.pump_on { 1.5 } else { -0.8 };
        self.level = (self.level + flow).clamp(0.0, 100.0);
        let base = if self.pump_on { 6.0 } else { 1.0 };
        self.pressure = (base + 0.4 * wave).clamp(0.0, 10.0);
        self.revision += 1;
    }

    /// Apply an edit of the set-point entry, as the host decides: digits
    /// only, at most three. Every edit is answered with a new revision,
    /// even when it is refused, so that a key held behind it is released.
    fn edit(&mut self, document: &Document, intent: &EntryIntent) {
        if document.check_entry_intent(intent).is_ok() {
            let applied = intent.edit.apply(&self.entry, self.caret, SETPOINT_DIGITS);
            if !applied.value.chars().all(|c| c.is_ascii_digit()) {
                self.error = Some("Chiffres de 0 à 9 seulement.".to_owned());
            } else {
                self.error = applied
                    .clipped
                    .then(|| "Trois chiffres au plus.".to_owned());
                self.entry = applied.value;
                self.caret = applied.caret;
            }
        }
        self.revision += 1;
    }

    /// Apply the typed set point, or say why it is refused.
    fn apply(&mut self) {
        match self.entry.parse::<u8>() {
            Ok(value) if value <= 100 => {
                self.setpoint = f64::from(value);
                self.error = None;
            }
            _ => self.error = Some("Une consigne entre 0 et 100 %.".to_owned()),
        }
        self.revision += 1;
    }

    fn document(&self) -> Document {
        let state = if self.pump_on {
            "en marche"
        } else {
            "à l’arrêt"
        };
        let alarm = if self.pressure >= 8.0 {
            ", en alarme"
        } else {
            ", normale"
        };
        let gap = self.level - self.setpoint;
        let children = vec![
            Widget::Text {
                id: "intro".into(),
                text: INTRO.into(),
            },
            Widget::Instrument {
                id: "level".into(),
                kind: InstrumentKind::Tank,
                name: "Niveau du réservoir".into(),
                text: format!(
                    "{} %, consigne {} %",
                    french(self.level, 0),
                    french(self.setpoint, 0)
                ),
                display: None,
                ranges: vec![Range {
                    from: 90.0,
                    to: 100.0,
                    role: RangeRole::Warning,
                }],
                traits: vec![
                    number("value", self.level),
                    number("max", 100.0),
                    number("step", 1.0),
                    text("unit", "%"),
                ],
            },
            Widget::Instrument {
                id: "pressure".into(),
                kind: InstrumentKind::Gauge,
                name: "Pression de refoulement".into(),
                text: format!("{} bar{alarm}", french(self.pressure, 1)),
                display: None,
                ranges: vec![Range {
                    from: 8.0,
                    to: 10.0,
                    role: RangeRole::Alarm,
                }],
                traits: vec![
                    number("value", self.pressure),
                    number("max", 10.0),
                    number("step", 0.1),
                    text("unit", "bar"),
                ],
            },
            Widget::Instrument {
                id: "pump".into(),
                kind: InstrumentKind::Led,
                name: "Pompe 1".into(),
                text: format!("Pompe {state}"),
                display: Some(if self.pump_on { "Marche" } else { "Arrêt" }.into()),
                ranges: Vec::new(),
                traits: vec![("value".to_owned(), TraitValue::Bool(self.pump_on))],
            },
            Widget::Instrument {
                id: "gap".into(),
                kind: InstrumentKind::Kpitile,
                name: "Écart à la consigne".into(),
                text: format!("{} points", french(gap, 0)),
                display: None,
                ranges: Vec::new(),
                traits: vec![
                    number("value", self.level),
                    number("target", self.setpoint),
                    text("unit", "%"),
                ],
            },
            Widget::TextEntry {
                id: "setpoint".into(),
                label: "Consigne de niveau (%)".into(),
                value: self.entry.clone(),
                caret: self.caret,
                max_length: SETPOINT_DIGITS,
                enabled: true,
                error: self.error.clone(),
            },
            Widget::Choice(Choice {
                id: "apply".into(),
                label: "Appliquer la consigne".into(),
                enabled: true,
            }),
            Widget::Choice(Choice {
                id: "quit".into(),
                label: "Quitter".into(),
                enabled: true,
            }),
        ];
        Document::new(
            "station".into(),
            "Station de pompage".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children,
            },
        )
        .expect("valid example document")
        .with_revision(self.revision)
    }
}

/// What the host does with one outcome; `Some` ends the program.
fn act(station: &mut Station, document: &Document, outcome: Outcome) -> Option<ExitCode> {
    match outcome {
        Outcome::Entry(intent) => station.edit(document, &intent),
        Outcome::Select(select) if select.choice_id == "apply" => station.apply(),
        Outcome::Select(_) | Outcome::Cancel => return Some(ExitCode::SUCCESS),
        Outcome::Interrupt => return Some(ExitCode::from(130)),
        _ => {}
    }
    None
}

fn main() -> ExitCode {
    let mut station = Station::new();
    let mut document = station.document();
    let mut terminal = ratatui::init();
    // The kitty keyboard protocol where the terminal answers its query,
    // else the legacy row of `TERM` (MUI-068 MK-15, MK-15a).
    let mut keys = KeyboardProtocol::enter(KeyInput::from_env());
    let mut controller = DocumentController::new(&document).with_key_input(keys.input());
    let code = loop {
        let drawn = terminal.draw(|frame| {
            let area = frame.area();
            if let Err(error) = controller.render(frame, area, &document, &LABELS) {
                // A visible refusal instead of a partial document.
                frame.render_widget(
                    Paragraph::new(format!("Affichage impossible : {error:?}"))
                        .wrap(Wrap { trim: false }),
                    area,
                );
            }
        });
        if let Err(error) = drawn {
            eprintln!("Terminal error: {error}");
            break ExitCode::FAILURE;
        }
        // A key held behind an edit is released once the host's answer has
        // been drawn.
        if let Ok(outcome) = controller.release(&document) {
            if let Some(code) = act(&mut station, &document, outcome) {
                break code;
            }
        }
        match event::poll(Duration::from_millis(500)) {
            Ok(true) => match event::read() {
                Ok(Event::Key(key)) => {
                    // An answer to the query that came after the wait.
                    if keys.is_late_answer(&key) {
                        continue;
                    }
                    let Some(key) = controller.decode_key(&key) else {
                        continue;
                    };
                    match controller.handle(&document, key) {
                        Ok(outcome) => {
                            if let Some(code) = act(&mut station, &document, outcome) {
                                break code;
                            }
                        }
                        Err(stale) => unreachable!("one screen: {stale:?}"),
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!("Terminal error: {error}");
                    break ExitCode::FAILURE;
                }
            },
            Ok(false) => station.advance(),
            Err(error) => {
                eprintln!("Terminal error: {error}");
                break ExitCode::FAILURE;
            }
        }
        document = station.document();
    };
    // Pop the protocol before leaving the alternate screen.
    drop(keys);
    ratatui::restore();
    code
}
