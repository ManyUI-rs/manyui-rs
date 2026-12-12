//! Interactive paged document with synthetic public data.
//!
//! Run with `cargo run -p manyui-tui --features crossterm --example paged_document`.
//! The selected intent is printed after the terminal is restored; nothing is executed.
use manyui_core::{Choice, Document, Interaction, Labels, Widget};
use manyui_tui::{decode_key, DocumentController, Outcome};
use ratatui::{
    crossterm::event::{self, Event},
    widgets::{Paragraph, Wrap},
};
use std::process::ExitCode;

fn document() -> Document {
    let mut children: Vec<Widget> = (1..=40)
        .map(|index| Widget::Text {
            id: format!("line-{index}"),
            text: format!("Synthetic public information line {index}"),
        })
        .collect();
    for (id, label, enabled) in [
        ("back", "Back", true),
        ("unavailable", "Unavailable action", false),
        ("continue", "Continue", true),
    ] {
        children.push(Widget::Choice(Choice {
            id: id.into(),
            label: label.into(),
            enabled,
        }));
    }
    Document::new(
        "example-1".into(),
        "Paged document (Up/Down, PgUp/PgDn or Space/b, Enter, Esc)".into(),
        Widget::Group {
            id: "root".into(),
            label: "Details".into(),
            children,
        },
    )
    .expect("valid example document")
}

fn main() -> ExitCode {
    let document = document();
    let mut controller = DocumentController::new(&document);
    let labels = Labels::english();
    let mut terminal = ratatui::init();
    let outcome = loop {
        let drawn = terminal.draw(|frame| {
            let area = frame.area();
            if let Err(error) = controller.render(frame, area, &document, &labels) {
                // Visible refusal instead of a partial document.
                frame.render_widget(
                    Paragraph::new(format!("Cannot display: {error:?}")).wrap(Wrap { trim: false }),
                    area,
                );
            }
        });
        if let Err(error) = drawn {
            break Err(error);
        }
        match event::read() {
            Ok(Event::Key(key)) => {
                let Some(key) = decode_key(&key) else {
                    continue;
                };
                match controller.handle(&document, key) {
                    Ok(Outcome::Continue) => {}
                    Ok(outcome) => break Ok(outcome),
                    Err(stale) => unreachable!("single document: {stale:?}"),
                }
            }
            Ok(_) => {}
            Err(error) => break Err(error),
        }
    };
    ratatui::restore();
    match outcome {
        Ok(Outcome::Select(event)) => {
            match Interaction::new(document.choice_screen()).and_then(|mut i| i.select(&event)) {
                Ok(intent) => {
                    println!("Selected intent: {} (not executed)", intent.choice_id);
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("Selection rejected: {error:?}");
                    ExitCode::from(2)
                }
            }
        }
        Ok(Outcome::Cancel) => {
            println!("Cancelled");
            ExitCode::from(1)
        }
        Ok(Outcome::Interrupt) => ExitCode::from(130),
        Ok(Outcome::Continue) => unreachable!(),
        // This document has no tree or table; other outcomes cannot occur.
        Ok(other) => {
            eprintln!("Unexpected outcome: {other:?}");
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("Terminal error: {error}");
            ExitCode::FAILURE
        }
    }
}
