//! Two synthetic in-memory views. These are not product adapters or protocols.
use manyui_core::{CheckState, Document, FieldValue, Labels, Widget};

fn about_fixture() -> Result<Document, manyui_core::DocumentError> {
    Document::new(
        "about-1".into(),
        "About".into(),
        Widget::Group {
            id: "about".into(),
            label: "Public metadata".into(),
            children: vec![
                Widget::Field {
                    id: "name".into(),
                    label: "Product".into(),
                    value: FieldValue::Known("Example".into()),
                },
                Widget::Field {
                    id: "revision".into(),
                    label: "Revision".into(),
                    value: FieldValue::Unknown,
                },
                Widget::Field {
                    id: "profile".into(),
                    label: "Image profile".into(),
                    value: FieldValue::NotProvided,
                },
            ],
        },
    )
}

fn checks_fixture() -> Result<Document, manyui_core::DocumentError> {
    Document::new(
        "checks-1".into(),
        "Checks".into(),
        Widget::Group {
            id: "checks".into(),
            label: "Installation checks".into(),
            children: vec![
                Widget::Check {
                    id: "boot".into(),
                    label: "Boot".into(),
                    state: CheckState::Passed,
                },
                Widget::Check {
                    id: "verification".into(),
                    label: "Verification".into(),
                    state: CheckState::Skipped,
                },
            ],
        },
    )
}

fn main() -> Result<(), String> {
    let labels = Labels::english();
    for result in [about_fixture(), checks_fixture()] {
        let document = result.map_err(|error| format!("invalid document: {error:?}"))?;
        print!(
            "{}",
            manyui_cli::render_document_with_labels(&document, &labels).expect("public document")
        );
    }
    Ok(())
}
