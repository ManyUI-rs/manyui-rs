use manyui_core::{Choice, Document, Widget};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let document = Document::new(
        "example-1".into(),
        "Choose a view".into(),
        Widget::Group {
            id: "views".into(),
            label: "Available views".into(),
            children: vec![
                Widget::Text {
                    id: "help".into(),
                    text: "This example is read-only.".into(),
                },
                Widget::Choice(Choice {
                    id: "summary".into(),
                    label: "Summary".into(),
                    enabled: true,
                }),
                Widget::Choice(Choice {
                    id: "details".into(),
                    label: "Details".into(),
                    enabled: false,
                }),
            ],
        },
    )
    .map_err(|error| format!("invalid document: {error:?}"))?;
    print!(
        "{}",
        manyui_cli::render_document(&document).expect("public document")
    );
    Ok(())
}
