// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! MUI-075 IF-10: a template's top-level `initial_focus`, a literal or a
//! parameter, checked by the core once filled.

use manyui_template::{Template, TemplateError, Values};

/// A question with Back and Erase, its initial focus `initial_focus`
/// written as given.
fn question(initial_focus: &str) -> String {
    format!(
        "format = \"manyui-template/1\"\nscreen_id = \"erase\"\ntitle = \"Erase?\"\n\
         initial_focus = {initial_focus}\n\n\
         [[widget]]\ntype = \"group\"\nid = \"main\"\nlabel = \"\"\n\n\
         [[widget]]\nin = \"main\"\ntype = \"choice\"\nid = \"back\"\nlabel = \"Back\"\nenabled = true\n\n\
         [[widget]]\nin = \"main\"\ntype = \"choice\"\nid = \"erase\"\nlabel = \"Erase\"\nenabled = true\n\n\
         [[widget]]\nin = \"main\"\ntype = \"choice\"\nid = \"later\"\nlabel = \"Later\"\nenabled = false\n"
    )
}

#[test]
fn a_literal_initial_focus_is_filled_in() {
    let template = Template::load(&question("\"back\"")).unwrap();
    let document = template.fill(&Values::new()).unwrap();
    assert_eq!(document.initial_focus(), Some("back"));
}

#[test]
fn the_initial_focus_may_be_a_parameter_or_absent() {
    let template = Template::load(&question("{ param = \"focus\" }")).unwrap();
    let document = template.fill(&Values::new().text("focus", "back")).unwrap();
    assert_eq!(document.initial_focus(), Some("back"));
    let document = template.fill(&Values::new().absent("focus")).unwrap();
    assert_eq!(document.initial_focus(), None);
}

/// The filled document is checked by the core: a disabled choice, or an ID
/// naming nothing, is refused with the codes of `manyui-document/1`.
#[test]
fn an_invalid_initial_focus_is_refused_once_filled() {
    let template = Template::load(&question("{ param = \"focus\" }")).unwrap();
    for (id, code) in [
        ("later", "initial-focus.disabled"),
        ("nowhere", "initial-focus.widget"),
        ("main", "initial-focus.widget"),
    ] {
        let error = template.fill(&Values::new().text("focus", id)).unwrap_err();
        match error {
            TemplateError::Document(error) => assert_eq!(error.code(), code, "{id}"),
            other => panic!("{id}: {other:?}"),
        }
    }
    let literal = Template::load(&question("\"later\"")).unwrap();
    assert!(matches!(
        literal.fill(&Values::new()),
        Err(TemplateError::Document(_))
    ));
}
