use manyui_cli::{parse, render, Input};
use manyui_core::{Choice, Interaction, Screen};
use std::process::ExitCode;

fn main() -> ExitCode {
    let screen = Screen {
        id: "example".into(),
        title: "Choose an item".into(),
        choices: vec![
            Choice {
                id: "first".into(),
                label: "First item".into(),
                enabled: true,
            },
            Choice {
                id: "second".into(),
                label: "Second item".into(),
                enabled: false,
            },
        ],
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print!("{}", render(&screen));
        return ExitCode::SUCCESS;
    }
    match parse(&screen, &args) {
        Ok(Input::Help) => {
            print!(
                "Usage: read_only [--help | [--] CHOICE]\n{}",
                render(&screen)
            );
            ExitCode::SUCCESS
        }
        Ok(Input::Select(event)) => {
            let Ok(mut interaction) = Interaction::new(screen) else {
                return ExitCode::FAILURE;
            };
            match interaction.select(&event) {
                Ok(intent) => {
                    println!("Selected: {}", intent.choice_id);
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("Selection rejected: {error:?}");
                    ExitCode::from(2)
                }
            }
        }
        Err(error) => {
            eprintln!("Invalid arguments: {error:?}");
            ExitCode::from(2)
        }
    }
}
