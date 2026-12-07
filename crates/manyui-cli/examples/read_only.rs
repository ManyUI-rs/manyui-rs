use manyui_core::{Choice, Screen};

fn main() {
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
    print!("{}", manyui_cli::render(&screen));
}
