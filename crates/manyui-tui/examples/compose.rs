//! A new message: two text entries and a text area (MUI-048, MUI-059):
//! the example application of the text area.
//!
//! Run with `cargo run -p manyui-tui --features crossterm --example compose`.
//!
//! The host owns every value. What is typed comes back as edits, which the
//! host checks, applies with [`manyui_core::TextEdit::apply`] in the
//! entries and [`manyui_core::TextEdit::apply_area`] in the message, and
//! answers with a new revision. In the message, Enter inserts a line
//! break, Up, Down, Home and End move by the rows drawn, and a paste comes
//! as the terminal's bracketed paste, its line breaks made LF. Tab leaves
//! the message for Send. The screen is not marked OK, so that Enter in
//! the subject sends nothing (MUI-059 §5.4). Escape or Ctrl+C leaves.
//! Nothing is sent.
use manyui_core::{Choice, Document, EntryIntent, Labels, Widget};
use manyui_tui::{DocumentController, KeyInput, KeyboardProtocol, Outcome};
use ratatui::{
    crossterm::{
        event::{DisableBracketedPaste, EnableBracketedPaste, Event},
        execute,
    },
    widgets::{Paragraph, Wrap},
};
use std::io::stdout;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

const ENTRY_LENGTH: u32 = 200;
const BODY_LENGTH: u32 = 20_000;
const BODY_LINES: u32 = 1_000;

/// A text entry's value and caret, owned by the host.
#[derive(Default)]
struct Field {
    value: String,
    caret: u32,
}

/// The host's state. The renderer keeps none of it.
struct Message {
    to: Field,
    subject: Field,
    /// The message's value, shared with each revision, and its caret.
    body: Arc<str>,
    caret: u32,
    error: Option<String>,
    revision: u64,
}

impl Message {
    fn new() -> Self {
        let body: Arc<str> = "Hello,\n\nThe logs are attached.\n".into();
        Self {
            to: Field::default(),
            subject: Field {
                value: "Re: install logs".into(),
                caret: 16,
            },
            caret: body.chars().count() as u32,
            body,
            error: None,
            revision: 1,
        }
    }

    /// Apply an edit, as the host decides. Every edit is answered with a
    /// new revision, even when it is refused, so that a key held behind it
    /// is released.
    fn edit(&mut self, document: &Document, intent: &EntryIntent) {
        if document.check_entry_intent(intent).is_ok() {
            match intent.widget.as_str() {
                "body" => {
                    let applied = intent.edit.apply_area(
                        &self.body,
                        self.caret,
                        self.caret,
                        BODY_LENGTH,
                        BODY_LINES,
                    );
                    self.error = applied
                        .clipped
                        .then(|| "The message is limited to 20,000 characters.".into());
                    self.body = applied.value;
                    self.caret = applied.caret;
                }
                widget => {
                    let field = if widget == "to" {
                        &mut self.to
                    } else {
                        &mut self.subject
                    };
                    let applied = intent.edit.apply(&field.value, field.caret, ENTRY_LENGTH);
                    field.value = applied.value;
                    field.caret = applied.caret;
                }
            }
        }
        self.revision += 1;
    }

    fn document(&self) -> Document {
        let entry = |id: &str, label: &str, field: &Field| Widget::TextEntry {
            id: id.into(),
            label: label.into(),
            value: field.value.clone(),
            caret: field.caret,
            max_length: ENTRY_LENGTH,
            enabled: true,
            error: None,
        };
        let children = vec![
            entry("to", "To", &self.to),
            entry("subject", "Subject", &self.subject),
            Widget::TextArea {
                id: "body".into(),
                label: "Message".into(),
                value: Arc::clone(&self.body),
                caret: self.caret,
                anchor: self.caret,
                max_length: BODY_LENGTH,
                max_lines: BODY_LINES,
                enabled: true,
                error: self.error.clone(),
                marks: Vec::new(),
            },
            Widget::Choice(Choice {
                id: "send".into(),
                label: "Send".into(),
                enabled: !self.to.value.is_empty(),
            }),
            Widget::Choice(Choice {
                id: "discard".into(),
                label: "Discard".into(),
                enabled: true,
            }),
        ];
        Document::new(
            "compose".into(),
            "New message".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children,
            },
        )
        .expect("valid example document")
        .with_revision(self.revision)
        .with_initial_focus("body")
        .expect("the message is an enabled field")
    }
}

/// What the host does with one outcome; `Some` ends the program.
fn act(message: &mut Message, document: &Document, outcome: Outcome) -> Option<ExitCode> {
    match outcome {
        Outcome::Entry(intent) => message.edit(document, &intent),
        Outcome::Select(_) | Outcome::Cancel => return Some(ExitCode::SUCCESS),
        Outcome::Interrupt => return Some(ExitCode::from(130)),
        _ => {}
    }
    None
}

fn main() -> ExitCode {
    let mut message = Message::new();
    let mut document = message.document();
    let mut terminal = ratatui::init();
    // A paste arrives whole, never as typed keys (MUI-059 TA-30).
    let _ = execute!(stdout(), EnableBracketedPaste);
    let mut keys = KeyboardProtocol::enter(KeyInput::from_env());
    let mut controller = DocumentController::new(&document).with_key_input(keys.input());
    let code = 'run: loop {
        let drawn = terminal.draw(|frame| {
            let area = frame.area();
            if let Err(error) = controller.render(frame, area, &document, &Labels::english()) {
                // A visible refusal instead of a partial document.
                frame.render_widget(
                    Paragraph::new(format!("Cannot display: {error:?}")).wrap(Wrap { trim: false }),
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
            if let Some(code) = act(&mut message, &document, outcome) {
                break code;
            }
        }
        let pressed = match keys.read_event(Duration::from_secs(60)) {
            Ok(Some(Event::Key(key))) => controller.decode_key(&key).into_iter().collect(),
            Ok(Some(Event::Paste(text))) => controller.decode_paste(&text),
            Ok(_) => Vec::new(),
            Err(error) => {
                eprintln!("Terminal error: {error}");
                break ExitCode::FAILURE;
            }
        };
        // A paste's inserts go in order, each composing with the last.
        for key in pressed {
            match controller.handle(&document, key) {
                Ok(outcome) => {
                    if let Some(code) = act(&mut message, &document, outcome) {
                        break 'run code;
                    }
                }
                Err(stale) => unreachable!("one screen: {stale:?}"),
            }
        }
        document = message.document();
    };
    // Pop the protocol before leaving the alternate screen.
    drop(keys);
    let _ = execute!(stdout(), DisableBracketedPaste);
    ratatui::restore();
    code
}
