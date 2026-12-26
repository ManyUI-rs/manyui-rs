// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! MUI-066, section 4: templates loaded, refused and filled.

use manyui_core::{Align, Choice, Column, Document, TableRow, Widget};
use manyui_template::{
    ParamType, Place, Template, TemplateError, Values, MAX_TEMPLATE_BYTES, MAX_TEMPLATE_WIDGETS,
};
use serde_json::json;

const DISK: &str = include_str!("fixtures/disk.toml");
const NODES: &str = include_str!("fixtures/nodes.toml");
const NODES_WITH_STATE: &str = include_str!("fixtures/nodes-with-state.toml");

/// The document-level keys every small template here starts with; more
/// document-level keys go before the first table.
fn minimal(body: &str) -> String {
    format!("format = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = \"T\"\n{body}")
}

fn group(parent: Option<&str>, id: &str) -> String {
    let parent = parent
        .map(|parent| format!("in = \"{parent}\"\n"))
        .unwrap_or_default();
    format!("\n[[widget]]\n{parent}type = \"group\"\nid = \"{id}\"\nlabel = \"\"\n")
}

fn text(parent: &str, id: &str) -> String {
    format!("\n[[widget]]\nin = \"{parent}\"\ntype = \"text\"\nid = \"{id}\"\ntext = \"\"\n")
}

fn root() -> String {
    group(None, "main")
}

fn refused(source: &str) -> TemplateError {
    Template::load(source).expect_err("the template should be refused")
}

fn widget(id: &str) -> Place {
    Place::Widget(id.to_owned())
}

fn children(document: &Document) -> &[Widget] {
    match document.root() {
        Widget::Group { children, .. } => children,
        other => panic!("the root is not a group: {other:?}"),
    }
}

/// The IDs of a widget and its descendants, in preorder.
fn preorder<'a>(widget: &'a Widget, ids: &mut Vec<&'a str>) {
    match widget {
        Widget::Group { id, children, .. } => {
            ids.push(id);
            for child in children {
                preorder(child, ids);
            }
        }
        Widget::Text { id, .. } => ids.push(id),
        other => panic!("unexpected {other:?}"),
    }
}

fn disk_values_but(skip: &str) -> Values {
    let mut values = Values::new().revision(3);
    if skip != "title" {
        values = values.text("title", "Installation disk");
    }
    if skip != "disks" {
        values = values.json(
            "disks",
            json!([
                { "id": "sda", "cells": ["Disk A", "512 GB"] },
                { "id": "sdb", "cells": ["Disk B", "1 TB"] },
            ]),
        );
    }
    if skip != "notice" {
        values = values.json(
            "notice",
            json!({
                "type": "muted",
                "id": "notice",
                "text": "Disks smaller than 64 GB are not listed.",
            }),
        );
    }
    if skip != "can_continue" {
        values = values.boolean("can_continue", true);
    }
    if skip != "erase_warning" {
        values = values.text(
            "erase_warning",
            "Everything on the chosen disk will be erased.",
        );
    }
    values
}

fn disk_values() -> Values {
    disk_values_but("")
}

const DISK_JSON: &str = r#"{
  "version": "manyui-document/1",
  "screen_id": "disk",
  "title": "Installation disk",
  "revision": 3,
  "root": {
    "type": "group", "id": "main", "label": "",
    "children": [
      { "type": "text", "id": "intro", "text": "Choose the disk to install on." },
      {
        "type": "table", "id": "disks",
        "columns": [
          { "header": "Model", "align": "start" },
          { "header": "Size", "align": "end" }
        ],
        "rows": [
          { "id": "sda", "cells": ["Disk A", "512 GB"] },
          { "id": "sdb", "cells": ["Disk B", "1 TB"] }
        ]
      },
      { "type": "muted", "id": "notice", "text": "Disks smaller than 64 GB are not listed." },
      { "type": "choice", "id": "continue", "label": "Continue", "enabled": true }
    ]
  },
  "footer": [
    { "type": "warning", "id": "erase", "text": "Everything on the chosen disk will be erased." }
  ],
  "ok": true,
  "back": true,
  "literal_columns": [{ "widget": "disks", "column": 0 }]
}"#;

fn disk_in_code() -> Document {
    let rows = vec![
        TableRow {
            id: "sda".to_owned(),
            cells: vec!["Disk A".to_owned(), "512 GB".to_owned()],
        },
        TableRow {
            id: "sdb".to_owned(),
            cells: vec!["Disk B".to_owned(), "1 TB".to_owned()],
        },
    ];
    Document::new(
        "disk".to_owned(),
        "Installation disk".to_owned(),
        Widget::Group {
            id: "main".to_owned(),
            label: String::new(),
            children: vec![
                Widget::Text {
                    id: "intro".to_owned(),
                    text: "Choose the disk to install on.".to_owned(),
                },
                Widget::Table {
                    id: "disks".to_owned(),
                    columns: vec![
                        Column {
                            header: "Model".to_owned(),
                            align: Align::Start,
                        },
                        Column {
                            header: "Size".to_owned(),
                            align: Align::End,
                        },
                    ],
                    sort: None,
                    rows,
                    window: None,
                    focused: None,
                },
                Widget::Muted {
                    id: "notice".to_owned(),
                    text: "Disks smaller than 64 GB are not listed.".to_owned(),
                },
                Widget::Choice(Choice {
                    id: "continue".to_owned(),
                    label: "Continue".to_owned(),
                    enabled: true,
                }),
            ],
        },
    )
    .unwrap()
    .with_footer(vec![Widget::Warning {
        id: "erase".to_owned(),
        text: "Everything on the chosen disk will be erased.".to_owned(),
    }])
    .unwrap()
    .with_revision(3)
    .with_ok()
    .with_back()
    .with_literal_column("disks", 0)
    .unwrap()
}

// The examples.

#[test]
fn the_disk_example_fills_into_the_same_document() {
    let template = Template::embedded(DISK).unwrap();
    assert!(template.is_embedded());
    let filled = template.fill(&disk_values()).unwrap();
    let decoded = manyui_json::decode(DISK_JSON).unwrap();
    assert_eq!(filled, decoded);
    let built = disk_in_code();
    assert_eq!(filled, built);
    assert_eq!(
        manyui_json::encode(&filled).unwrap(),
        manyui_json::encode(&built).unwrap()
    );
}

#[test]
fn the_disk_screen_keeps_its_marks_buttons_and_footer() {
    let filled = Template::embedded(DISK)
        .unwrap()
        .fill(&disk_values())
        .unwrap();
    assert!(filled.has_ok());
    assert!(filled.has_back());
    assert!(filled.is_literal_column("disks", 0));
    assert_eq!(filled.literal_columns(), &[("disks".to_owned(), 0)]);
    assert!(matches!(
        filled.footer(),
        [Widget::Warning { id, .. }] if id == "erase"
    ));
    // The host may still add marks in code (TP-20a).
    let marked = filled.with_literal("notice").unwrap();
    assert!(marked.is_literal("notice"));
    assert!(marked.is_literal_column("disks", 0));
}

#[test]
fn the_disk_example_lists_its_parameters() {
    let template = Template::embedded(DISK).unwrap();
    let parameters: Vec<(&str, ParamType)> = template.parameters().collect();
    assert_eq!(
        parameters,
        vec![
            ("can_continue", ParamType::Boolean),
            (
                "disks",
                ParamType::Structured {
                    member: "table.rows"
                }
            ),
            ("erase_warning", ParamType::Text),
            ("notice", ParamType::Widget),
            ("title", ParamType::Text),
        ]
    );
}

#[test]
fn one_load_fills_many_times() {
    let template = Template::load(DISK).unwrap();
    assert!(!template.is_embedded());
    let first = template.fill(&disk_values()).unwrap();
    let second = template
        .fill(&disk_values_but("can_continue").boolean("can_continue", false))
        .unwrap();
    let third = template.fill(&disk_values()).unwrap();
    assert_eq!(first, third);
    assert!(matches!(
        &children(&second)[3],
        Widget::Choice(Choice { enabled: false, .. })
    ));
    assert!(matches!(
        &children(&first)[3],
        Widget::Choice(Choice { enabled: true, .. })
    ));
}

#[test]
fn the_node_list_loads_and_fills_without_states() {
    let template = Template::embedded(NODES).unwrap();
    let parameters: Vec<(&str, ParamType)> = template.parameters().collect();
    assert_eq!(
        parameters,
        vec![
            ("details", ParamType::Widgets),
            ("focused", ParamType::OptionalText),
            ("next", ParamType::Boolean),
            (
                "nodes",
                ParamType::Structured {
                    member: "table.rows"
                }
            ),
            ("previous", ParamType::Boolean),
            ("role", ParamType::OptionalText),
            ("screen_id", ParamType::Text),
            ("window", ParamType::Structured { member: "window" }),
        ]
    );
    let values = Values::new()
        .text("screen_id", "nodes-1")
        .text("role", "all")
        .json(
            "nodes",
            json!([
                { "id": "node-a", "cells": ["node-a", "zone=a", "Ready"] },
                { "id": "node-b", "cells": ["node-b", "zone=b", "Ready"] },
            ]),
        )
        .json("window", json!({ "offset": 0, "total": 2 }))
        .text("focused", "node-a")
        .boolean("previous", false)
        .boolean("next", false)
        .json("details", json!([]));
    let filled = template.fill(&values).unwrap();
    assert_eq!(filled.screen_id(), "nodes-1");
    assert!(filled.is_literal_column("nodes", 0));
    assert_eq!(filled.untrusted_columns(), &[("nodes".to_owned(), 1)]);
    assert!(filled.is_action("refresh"));
    assert!(filled.has_back());
    assert!(!filled.has_ok());
    assert!(matches!(
        &children(&filled)[3],
        Widget::Group { id, children, .. } if id == "details" && children.is_empty()
    ));
}

#[test]
fn the_node_list_with_states_waits_for_mui_062() {
    // `state` is not a key of manyui-document/1 yet.
    assert_eq!(
        refused(NODES_WITH_STATE),
        TemplateError::UnknownKey {
            place: widget("nodes"),
            key: "state".to_owned(),
        }
    );
}

#[test]
#[ignore = "needs MUI-062's widget states, which manyui-document/1 does not have yet"]
fn the_node_list_with_states_loads() {
    let template = Template::embedded(NODES_WITH_STATE).unwrap();
    assert!(template.parameters().any(|(name, _)| name == "state"));
}

// Structure (TP-01 to TP-04).

#[test]
fn the_format_is_required() {
    let missing = "screen_id = \"s\"\ntitle = \"T\"\n".to_owned() + &root();
    assert_eq!(refused(&missing), TemplateError::Format);
    let other = minimal(&root()).replace("manyui-template/1", "manyui-template/2");
    assert_eq!(refused(&other), TemplateError::Format);
    let document = minimal(&root()).replace("manyui-template/1", "manyui-document/1");
    assert_eq!(refused(&document), TemplateError::Format);
    let parameter = minimal(&root()).replace("\"manyui-template/1\"", "{ param = \"f\" }");
    assert_eq!(refused(&parameter), TemplateError::Format);
}

#[test]
fn toml_syntax_errors_have_a_position() {
    match refused("format = \"manyui-template/1\"\ntitle = = 1\n") {
        TemplateError::Syntax {
            position: Some((line, _)),
            ..
        } => assert_eq!(line, 2),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn unknown_keys_are_refused() {
    assert_eq!(
        refused(&minimal(&format!("colour = \"red\"\n{}", root()))),
        TemplateError::UnknownKey {
            place: Place::Document,
            key: "colour".to_owned(),
        }
    );
    assert_eq!(
        refused(&minimal(&format!("{}colour = 1\n", root()))),
        TemplateError::UnknownKey {
            place: widget("main"),
            key: "colour".to_owned(),
        }
    );
    // Column marks are written on their tree or table (TP-04).
    assert_eq!(
        refused(&minimal(&format!(
            "literal_columns = [{{ widget = \"t\", column = 0 }}]\n{}",
            root()
        ))),
        TemplateError::UnknownKey {
            place: Place::Document,
            key: "literal_columns".to_owned(),
        }
    );
    assert_eq!(
        refused(&minimal(&format!("{}literal_columns = [0]\n", root()))),
        TemplateError::UnknownKey {
            place: widget("main"),
            key: "literal_columns".to_owned(),
        }
    );
    assert_eq!(
        refused(&minimal("\n[[widget]]\ntype = \"button\"\nid = \"b\"\n")),
        TemplateError::UnknownType {
            place: widget("b"),
            name: "button".to_owned(),
        }
    );
}

#[test]
fn missing_and_wrongly_typed_keys_are_refused() {
    assert_eq!(
        refused("format = \"manyui-template/1\"\nscreen_id = \"s\"\n"),
        TemplateError::MissingKey {
            place: Place::Document,
            key: "title".to_owned(),
        }
    );
    assert_eq!(
        refused(&minimal("\n[[widget]]\ntype = \"group\"\nid = \"main\"\n")),
        TemplateError::MissingKey {
            place: widget("main"),
            key: "label".to_owned(),
        }
    );
    assert_eq!(
        refused(&minimal("\n[[widget]]\ntype = \"group\"\nlabel = \"\"\n")),
        TemplateError::MissingKey {
            place: Place::WidgetTable(1),
            key: "id".to_owned(),
        }
    );
    assert_eq!(
        refused(&minimal(
            "\n[[widget]]\ntype = \"group\"\nid = \"main\"\nlabel = 3\n"
        )),
        TemplateError::WrongType {
            place: widget("main"),
            key: "label".to_owned(),
        }
    );
}

#[test]
fn a_repeated_id_is_refused() {
    let source = minimal(&format!(
        "{}{}{}",
        root(),
        text("main", "a"),
        text("main", "a")
    ));
    assert_eq!(
        refused(&source),
        TemplateError::DuplicateId { id: "a".to_owned() }
    );
    let footer = minimal(&format!(
        "{}\n[[footer]]\ntype = \"muted\"\nid = \"main\"\ntext = \"\"\n",
        root()
    ));
    assert_eq!(
        refused(&footer),
        TemplateError::DuplicateId {
            id: "main".to_owned()
        }
    );
}

#[test]
fn an_unknown_or_later_group_is_refused() {
    let unknown = minimal(&format!("{}{}", root(), text("nowhere", "a")));
    assert_eq!(
        refused(&unknown),
        TemplateError::UnknownGroup {
            place: widget("a"),
            group: "nowhere".to_owned(),
        }
    );
    let later = minimal(&format!(
        "{}{}{}",
        root(),
        text("later", "a"),
        group(Some("main"), "later")
    ));
    assert_eq!(
        refused(&later),
        TemplateError::UnknownGroup {
            place: widget("a"),
            group: "later".to_owned(),
        }
    );
    // A group in itself: the only cycle a flat list can write.
    let itself = minimal(&format!("{}{}", root(), group(Some("g"), "g")));
    assert_eq!(
        refused(&itself),
        TemplateError::UnknownGroup {
            place: widget("g"),
            group: "g".to_owned(),
        }
    );
    let not_a_group = minimal(&format!(
        "{}{}{}",
        root(),
        text("main", "a"),
        text("a", "b")
    ));
    assert_eq!(
        refused(&not_a_group),
        TemplateError::UnknownGroup {
            place: widget("b"),
            group: "a".to_owned(),
        }
    );
}

#[test]
fn a_reopened_group_is_refused() {
    let source = minimal(&format!(
        "{}{}{}{}{}",
        root(),
        group(Some("main"), "g"),
        text("g", "a"),
        text("main", "b"),
        text("g", "c")
    ));
    assert_eq!(
        refused(&source),
        TemplateError::GroupReopened {
            place: widget("c"),
            group: "g".to_owned(),
        }
    );
}

#[test]
fn groups_nest_depth_first_in_file_order() {
    let source = minimal(&format!(
        "{}{}{}{}{}{}",
        root(),
        group(Some("main"), "g"),
        group(Some("g"), "h"),
        text("h", "a"),
        text("g", "b"),
        text("main", "c")
    ));
    let document = Template::load(&source)
        .unwrap()
        .fill(&Values::new())
        .unwrap();
    let mut ids = Vec::new();
    preorder(document.root(), &mut ids);
    assert_eq!(ids, ["main", "g", "h", "a", "b", "c"]);
    match &children(&document)[0] {
        Widget::Group { children, .. } => {
            assert_eq!(children.len(), 2);
            assert!(matches!(&children[0], Widget::Group { id, .. } if id == "h"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn exactly_one_root() {
    let second = minimal(&format!("{}{}", root(), group(None, "other")));
    assert_eq!(
        refused(&second),
        TemplateError::SecondRoot {
            place: widget("other"),
        }
    );
    assert_eq!(refused(&minimal("")), TemplateError::NoRoot);
}

#[test]
fn the_footer_is_flat() {
    let with_in = minimal(&format!(
        "{}\n[[footer]]\nin = \"main\"\ntype = \"text\"\nid = \"f\"\ntext = \"\"\n",
        root()
    ));
    assert_eq!(
        refused(&with_in),
        TemplateError::FooterIn { place: widget("f") }
    );
    let group = minimal(&format!(
        "{}\n[[footer]]\ntype = \"group\"\nid = \"f\"\nlabel = \"\"\n",
        root()
    ));
    assert_eq!(
        refused(&group),
        TemplateError::GroupInFooter { place: widget("f") }
    );
}

#[test]
fn a_footer_widget_can_be_a_parameter() {
    let source = minimal(&format!("{}\n[[footer]]\nparam = \"hint\"\n", root()));
    let document = Template::load(&source)
        .unwrap()
        .fill(&Values::new().json(
            "hint",
            json!({ "type": "muted", "id": "hint", "text": "Enter to continue" }),
        ))
        .unwrap();
    assert!(matches!(
        document.footer(),
        [Widget::Muted { id, .. }] if id == "hint"
    ));
}

// Parameters (TP-10 to TP-14).

#[test]
fn structure_is_never_a_parameter() {
    let id = minimal("\n[[widget]]\ntype = \"group\"\nid = { param = \"id\" }\nlabel = \"\"\n");
    assert_eq!(
        refused(&id),
        TemplateError::StructureParameter {
            place: Place::WidgetTable(1),
            key: "id".to_owned(),
        }
    );
    let kind = minimal("\n[[widget]]\ntype = { param = \"t\" }\nid = \"main\"\nlabel = \"\"\n");
    assert_eq!(
        refused(&kind),
        TemplateError::StructureParameter {
            place: widget("main"),
            key: "type".to_owned(),
        }
    );
    let parent = minimal(&format!(
        "{}\n[[widget]]\nin = {{ param = \"g\" }}\ntype = \"text\"\nid = \"a\"\ntext = \"\"\n",
        root()
    ));
    assert_eq!(
        refused(&parent),
        TemplateError::StructureParameter {
            place: widget("a"),
            key: "in".to_owned(),
        }
    );
    // An item ID inside a value is structure too.
    let option = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"filter\"\nid = \"f\"\napplies_to = \"t\"\nlabel = \"\"\noptions = [{{ id = {{ param = \"o\" }}, label = \"O\" }}]\n",
        root()
    ));
    assert_eq!(
        refused(&option),
        TemplateError::StructureParameter {
            place: widget("f"),
            key: "id".to_owned(),
        }
    );
}

#[test]
fn a_mark_is_never_a_parameter() {
    for mark in ["literal", "untrusted"] {
        let source = minimal(&format!("{mark} = {{ param = \"m\" }}\n{}", root()));
        assert_eq!(
            refused(&source),
            TemplateError::MarkParameter {
                place: Place::Document,
                key: mark.to_owned(),
            }
        );
    }
    for mark in ["literal_columns", "untrusted_columns"] {
        let source = minimal(&format!(
            "{}\n[[widget]]\nin = \"main\"\ntype = \"table\"\nid = \"t\"\ncolumns = []\nrows = []\n{mark} = {{ param = \"m\" }}\n",
            root()
        ));
        assert_eq!(
            refused(&source),
            TemplateError::MarkParameter {
                place: widget("t"),
                key: mark.to_owned(),
            }
        );
    }
}

#[test]
fn marks_set_by_the_template_stay_after_filling() {
    let source = minimal(&format!(
        "literal = [\"a\"]\nactions = [\"go\"]\n{}\n[[widget]]\nin = \"main\"\ntype = \"text\"\nid = \"a\"\ntext = {{ param = \"a\" }}\n\n[[widget]]\nin = \"main\"\ntype = \"choice\"\nid = \"go\"\nlabel = \"Go\"\nenabled = true\n",
        root()
    ));
    let document = Template::load(&source)
        .unwrap()
        .fill(&Values::new().text("a", "\u{202e}gnp.exe"))
        .unwrap();
    assert!(document.is_literal("a"));
    assert!(document.is_action("go"));
}

#[test]
fn slots_and_private_views_are_refused() {
    for kind in ["slot", "private_view"] {
        let source = minimal(&format!(
            "{}\n[[widget]]\nin = \"main\"\ntype = \"{kind}\"\nid = \"s\"\n",
            root()
        ));
        assert_eq!(
            refused(&source),
            TemplateError::OnScreenOnly { place: widget("s") }
        );
    }
    let named_slot = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\nparam = \"slot\"\n",
        root()
    ));
    assert_eq!(
        refused(&named_slot),
        TemplateError::ParameterName {
            place: Place::WidgetTable(2),
            key: "param".to_owned(),
        }
    );
}

#[test]
fn host_owned_values_must_be_parameters() {
    let entry = |value: &str, caret: &str| {
        minimal(&format!(
            "{}\n[[widget]]\nin = \"main\"\ntype = \"text_entry\"\nid = \"e\"\nlabel = \"Name\"\nvalue = {value}\ncaret = {caret}\nmax_length = 64\nenabled = true\n",
            root()
        ))
    };
    assert_eq!(
        refused(&entry("\"typed\"", "{ param = \"caret\" }")),
        TemplateError::MustBeParameter {
            place: widget("e"),
            key: "value".to_owned(),
        }
    );
    assert_eq!(
        refused(&entry("{ param = \"value\" }", "0")),
        TemplateError::MustBeParameter {
            place: widget("e"),
            key: "caret".to_owned(),
        }
    );
    let template =
        Template::load(&entry("{ param = \"value\" }", "{ param = \"caret\" }")).unwrap();
    let document = template
        .fill(&Values::new().text("value", "Ada").integer("caret", 3))
        .unwrap();
    assert!(matches!(
        &children(&document)[0],
        Widget::TextEntry { value, caret: 3, .. } if value == "Ada"
    ));

    let secret = |length: &str, extra: &str| {
        minimal(&format!(
            "{}\n[[widget]]\nin = \"main\"\ntype = \"secret_entry\"\nid = \"p\"\nlabel = \"Passphrase\"\nlength = {length}\ncursor = true\n{extra}",
            root()
        ))
    };
    assert_eq!(
        refused(&secret("4", "")),
        TemplateError::MustBeParameter {
            place: widget("p"),
            key: "length".to_owned(),
        }
    );
    // A secret entry holds no character, ever (TP-21).
    assert_eq!(
        refused(&secret("{ param = \"length\" }", "value = \"hunter2\"\n")),
        TemplateError::UnknownKey {
            place: widget("p"),
            key: "value".to_owned(),
        }
    );
    assert!(Template::load(&secret("{ param = \"length\" }", "")).is_ok());
}

#[test]
fn revision_is_never_in_a_template() {
    let source = minimal(&format!("revision = 3\n{}", root()));
    assert_eq!(refused(&source), TemplateError::Revision);
    let template = Template::load(&minimal(&root())).unwrap();
    assert_eq!(template.fill(&Values::new()).unwrap().revision(), None);
    assert_eq!(
        template
            .fill(&Values::new().revision(7))
            .unwrap()
            .revision(),
        Some(7)
    );
}

#[test]
fn a_name_has_one_type() {
    let source = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"choice\"\nid = \"c\"\nlabel = {{ param = \"x\" }}\nenabled = {{ param = \"x\" }}\n",
        root()
    ));
    assert_eq!(
        refused(&source),
        TemplateError::ParameterTypes {
            name: "x".to_owned()
        }
    );
    // A tree's rows are not a table's.
    let rows = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"table\"\nid = \"t\"\ncolumns = []\nrows = {{ param = \"rows\" }}\n\n[[widget]]\nin = \"main\"\ntype = \"tree\"\nid = \"r\"\ncolumns = []\nrows = {{ param = \"rows\" }}\n",
        root()
    ));
    assert_eq!(
        refused(&rows),
        TemplateError::ParameterTypes {
            name: "rows".to_owned()
        }
    );
}

#[test]
fn a_name_used_twice_with_one_type_shares_its_value() {
    let source = format!(
        "format = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = {{ param = \"name\" }}\n{}\n[[widget]]\nin = \"main\"\ntype = \"text\"\nid = \"a\"\ntext = {{ param = \"name\" }}\n",
        root()
    );
    let template = Template::load(&source).unwrap();
    assert_eq!(template.parameters().count(), 1);
    let document = template.fill(&Values::new().text("name", "Ada")).unwrap();
    assert_eq!(document.title(), "Ada");
    assert!(matches!(&children(&document)[0], Widget::Text { text, .. } if text == "Ada"));
}

#[test]
fn parameters_inside_a_written_value() {
    let source = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"table\"\nid = \"t\"\ncolumns = [{{ header = {{ param = \"header\" }}, align = \"start\" }}]\nrows = []\nwindow = {{ offset = 0, total = {{ param = \"total\" }} }}\n\n[[widget]]\nin = \"main\"\ntype = \"field\"\nid = \"size\"\nlabel = \"Size\"\nvalue = {{ known = {{ param = \"size\" }} }}\n",
        root()
    ));
    let template = Template::load(&source).unwrap();
    let parameters: Vec<(&str, ParamType)> = template.parameters().collect();
    assert_eq!(
        parameters,
        vec![
            ("header", ParamType::Text),
            ("size", ParamType::Text),
            ("total", ParamType::Integer),
        ]
    );
    let document = template
        .fill(
            &Values::new()
                .text("header", "Name")
                .text("size", "512 GB")
                .integer("total", 0),
        )
        .unwrap();
    assert!(matches!(
        &children(&document)[0],
        Widget::Table { columns, window: Some(window), .. }
            if columns[0].header == "Name" && window.total == 0
    ));
    // Not as an element of a list.
    let element = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"tree\"\nid = \"t\"\ncolumns = []\nrows = []\nancestors = [{{ param = \"a\" }}]\n",
        root()
    ));
    assert_eq!(
        refused(&element),
        TemplateError::NestedParameter {
            place: widget("t"),
            key: "ancestors[0]".to_owned(),
        }
    );
    let malformed = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"text\"\nid = \"a\"\ntext = {{ param = \"t\", default = \"x\" }}\n",
        root()
    ));
    assert_eq!(
        refused(&malformed),
        TemplateError::ParameterName {
            place: widget("a"),
            key: "text".to_owned(),
        }
    );
}

#[test]
fn messages_are_not_supported_yet() {
    let title = format!(
        "format = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = {{ message = \"disk.title\" }}\n{}",
        root()
    );
    assert_eq!(
        refused(&title),
        TemplateError::MessageUnsupported {
            place: Place::Document,
            key: "title".to_owned(),
        }
    );
    let label = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"choice\"\nid = \"c\"\nlabel = {{ message = \"disk.continue\" }}\nenabled = true\n",
        root()
    ));
    assert_eq!(
        refused(&label),
        TemplateError::MessageUnsupported {
            place: widget("c"),
            key: "label".to_owned(),
        }
    );
}

#[test]
fn every_parameter_is_filled_by_name() {
    let template = Template::embedded(DISK).unwrap();
    assert_eq!(
        template.fill(&disk_values_but("title")).unwrap_err(),
        TemplateError::MissingParameter {
            name: "title".to_owned()
        }
    );
    assert_eq!(
        template.fill(&disk_values_but("notice")).unwrap_err(),
        TemplateError::MissingParameter {
            name: "notice".to_owned()
        }
    );
    assert_eq!(
        template
            .fill(&disk_values().text("colour", "red"))
            .unwrap_err(),
        TemplateError::UnknownParameter {
            name: "colour".to_owned()
        }
    );
    assert_eq!(
        template
            .fill(&disk_values().text("title", "Again"))
            .unwrap_err(),
        TemplateError::RepeatedParameter {
            name: "title".to_owned()
        }
    );
    assert_eq!(
        template
            .fill(&disk_values_but("disks").json("disks", json!({ "id": "sda" })))
            .unwrap_err(),
        TemplateError::ParameterType {
            name: "disks".to_owned(),
            expected: ParamType::Structured {
                member: "table.rows"
            },
        }
    );
    assert_eq!(
        template
            .fill(&disk_values_but("title").absent("title"))
            .unwrap_err(),
        TemplateError::ParameterType {
            name: "title".to_owned(),
            expected: ParamType::Text,
        }
    );
}

#[test]
fn errors_never_quote_a_value() {
    let template = Template::embedded(DISK).unwrap();
    let values = disk_values_but("can_continue").text("can_continue", "TOPSECRET-1234");
    let error = template.fill(&values).unwrap_err();
    assert_eq!(
        error,
        TemplateError::ParameterType {
            name: "can_continue".to_owned(),
            expected: ParamType::Boolean,
        }
    );
    assert!(!error.to_string().contains("TOPSECRET"));
    assert!(!format!("{error:?}").contains("TOPSECRET"));
    assert!(!format!("{values:?}").contains("TOPSECRET"));
}

#[test]
fn optional_values_can_be_absent() {
    let source = minimal(&format!(
        "lang = {{ param = \"lang\" }}\n{}\n[[widget]]\nin = \"main\"\ntype = \"progress\"\nid = \"copy\"\nlabel = \"Copying\"\ndone = {{ param = \"done\" }}\ntotal = {{ param = \"total\" }}\n",
        root()
    ));
    let template = Template::load(&source).unwrap();
    let unknown = template
        .fill(
            &Values::new()
                .absent("lang")
                .integer("done", 3)
                .absent("total"),
        )
        .unwrap();
    assert_eq!(unknown.lang(), None);
    assert!(matches!(
        &children(&unknown)[0],
        Widget::Progress {
            done: 3,
            total: None,
            ..
        }
    ));
    let known = template
        .fill(
            &Values::new()
                .text("lang", "fr")
                .integer("done", 3)
                .integer("total", 9),
        )
        .unwrap();
    assert_eq!(known.lang(), Some("fr"));
    assert!(matches!(
        &children(&known)[0],
        Widget::Progress { total: Some(9), .. }
    ));
}

#[test]
fn ok_and_back_as_parameters() {
    let source = format!(
        "format = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = \"T\"\nok = {{ param = \"ok\" }}\nback = false\n{}",
        root()
    );
    let template = Template::load(&source).unwrap();
    let off = template.fill(&Values::new().boolean("ok", false)).unwrap();
    assert!(!off.has_ok());
    assert!(!off.has_back());
    let on = template.fill(&Values::new().boolean("ok", true)).unwrap();
    assert!(on.has_ok());
}

#[test]
fn text_from_a_parameter_stays_text() {
    let source = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"text\"\nid = \"a\"\ntext = {{ param = \"t\" }}\n",
        root()
    ));
    let template = Template::load(&source).unwrap();
    for value in [
        "{ param = \"x\" }",
        "{ message = \"disk.continue\" }",
        "x = { param = \"y\" }\n[[widget]]\ntype = \"slot\"\nid = \"s\"",
        "\u{7}\u{1b}[31mred\u{0}",
        "\u{202e}gnp.exe",
        "\"}, \"type\": \"slot\", \"x\": {\"",
    ] {
        let document = template.fill(&Values::new().text("t", value)).unwrap();
        assert!(matches!(
            &children(&document)[0],
            Widget::Text { text, .. } if text == value
        ));
    }
}

#[test]
fn widgets_from_a_parameter_reuse_no_id() {
    let template = Template::embedded(DISK).unwrap();
    let reused = disk_values_but("notice").json(
        "notice",
        json!({ "type": "muted", "id": "intro", "text": "Again" }),
    );
    assert_eq!(
        template.fill(&reused).unwrap_err(),
        TemplateError::ParameterId {
            name: "notice".to_owned()
        }
    );
    let footer_id = disk_values_but("notice").json(
        "notice",
        json!({ "type": "muted", "id": "erase", "text": "Again" }),
    );
    assert_eq!(
        template.fill(&footer_id).unwrap_err(),
        TemplateError::ParameterId {
            name: "notice".to_owned()
        }
    );

    let nodes = Template::embedded(NODES).unwrap();
    let values = |details: serde_json::Value| {
        Values::new()
            .text("screen_id", "nodes-1")
            .absent("role")
            .json("nodes", json!([]))
            .absent("window")
            .absent("focused")
            .boolean("previous", false)
            .boolean("next", false)
            .json("details", details)
    };
    let inside_a_group = json!([{
        "type": "group",
        "id": "extra",
        "label": "",
        "children": [{ "type": "text", "id": "refresh", "text": "" }],
    }]);
    assert_eq!(
        nodes.fill(&values(inside_a_group)).unwrap_err(),
        TemplateError::ParameterId {
            name: "details".to_owned()
        }
    );
    let twice = json!([
        { "type": "text", "id": "x", "text": "" },
        { "type": "text", "id": "x", "text": "" },
    ]);
    assert_eq!(
        nodes.fill(&values(twice)).unwrap_err(),
        TemplateError::ParameterId {
            name: "details".to_owned()
        }
    );
    let fine = json!([{ "type": "text", "id": "uptime", "text": "3 days" }]);
    let document = nodes.fill(&values(fine)).unwrap();
    assert!(matches!(
        &children(&document)[3],
        Widget::Group { children, .. } if children.len() == 1
    ));

    // Two parameters: the second is named.
    let two = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\nparam = \"a\"\n\n[[widget]]\nin = \"main\"\nparam = \"b\"\n",
        root()
    ));
    let same = json!({ "type": "text", "id": "x", "text": "" });
    assert_eq!(
        Template::load(&two)
            .unwrap()
            .fill(&Values::new().json("a", same.clone()).json("b", same))
            .unwrap_err(),
        TemplateError::ParameterId {
            name: "b".to_owned()
        }
    );
}

#[test]
fn a_group_takes_children_from_one_source() {
    let source = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"group\"\nid = \"g\"\nlabel = \"\"\nchildren = {{ param = \"c\" }}\n{}",
        root(),
        text("g", "a")
    ));
    assert_eq!(
        refused(&source),
        TemplateError::ChildrenFromParameter {
            place: widget("a"),
            group: "g".to_owned(),
        }
    );
    let written =
        minimal("\n[[widget]]\ntype = \"group\"\nid = \"main\"\nlabel = \"\"\nchildren = []\n");
    assert_eq!(
        refused(&written),
        TemplateError::StaticChildren {
            place: widget("main")
        }
    );
    let mixed = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\nparam = \"w\"\ntype = \"text\"\n",
        root()
    ));
    assert_eq!(
        refused(&mixed),
        TemplateError::WidgetParameter {
            place: Place::WidgetTable(2)
        }
    );
}

// Safety (TP-20 to TP-23).

#[test]
fn the_filled_document_is_checked_by_core() {
    let template = Template::embedded(DISK).unwrap();
    let values = disk_values_but("disks").json(
        "disks",
        json!([{ "id": "sda", "cells": ["Disk A", "512 GB", "extra"] }]),
    );
    match template.fill(&values).unwrap_err() {
        TemplateError::Document(error) => {
            assert_eq!(error.code(), "collection.cell-count");
            assert_eq!(error.widget_id(), Some("disks"));
        }
        other => panic!("unexpected {other:?}"),
    }
    let slot = disk_values_but("notice").json("notice", json!({ "type": "slot", "id": "key" }));
    match template.fill(&slot).unwrap_err() {
        TemplateError::Document(error) => assert_eq!(error.code(), "on-screen-only"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_file_over_the_bounds_is_refused() {
    let large = minimal(&root()) + "#" + &"x".repeat(MAX_TEMPLATE_BYTES);
    assert_eq!(refused(&large), TemplateError::TooLarge);

    let mut many = minimal(&root());
    for index in 0..MAX_TEMPLATE_WIDGETS {
        many += &text("main", &format!("t{index}"));
    }
    assert!(many.len() <= MAX_TEMPLATE_BYTES);
    assert_eq!(refused(&many), TemplateError::TooManyWidgets);

    let depth = manyui_json::GROUP_DEPTH;
    let mut deep = minimal(&group(None, "g1"));
    for level in 2..=depth {
        deep += &group(Some(&format!("g{}", level - 1)), &format!("g{level}"));
    }
    assert!(Template::load(&deep).is_ok());
    deep += &group(Some(&format!("g{depth}")), "too-deep");
    assert_eq!(
        refused(&deep),
        TemplateError::TooDeep {
            place: widget("too-deep")
        }
    );
}

// After ClusterConsole's review.

fn in_main(table: &str) -> String {
    minimal(&format!("{}\n[[widget]]\nin = \"main\"\n{table}", root()))
}

#[test]
fn a_link_target_is_never_assembled_from_parts() {
    for key in ["route", "external"] {
        let source = in_main(&format!(
            "type = \"link\"\nid = \"l\"\nlabel = \"Docs\"\ntarget = {{ {key} = {{ param = \"r\" }} }}\n"
        ));
        assert_eq!(
            refused(&source),
            TemplateError::NestedParameter {
                place: widget("l"),
                key: format!("target.{key}"),
            }
        );
    }
    // The whole target stays a parameter.
    let whole =
        in_main("type = \"link\"\nid = \"l\"\nlabel = \"Docs\"\ntarget = { param = \"target\" }\n");
    let template = Template::load(&whole).unwrap();
    let parameters: Vec<(&str, ParamType)> = template.parameters().collect();
    assert_eq!(
        parameters,
        vec![(
            "target",
            ParamType::Structured {
                member: "link.target"
            }
        )]
    );
    let document = template
        .fill(&Values::new().json("target", json!({ "route": "/docs" })))
        .unwrap();
    assert!(matches!(
        &children(&document)[0],
        Widget::Link { target: manyui_core::LinkTarget::Route(route), .. } if route == "/docs"
    ));
}

#[test]
fn nested_parameters_depend_on_the_member_path() {
    let cases = [
        // A label, but in an instrument's traits.
        (
            "type = \"instrument\"\nid = \"w\"\nkind = \"gauge\"\nname = \"Level\"\ntext = \"50 %\"\ntraits = { label = { param = \"x\" } }\n",
            "traits.label",
        ),
        // A label, but in a tile.
        (
            "type = \"tiles\"\nid = \"w\"\nequivalent = \"t\"\ntiles = [{ id = \"a\", x = 0, y = 0, w = 10, h = 10, tone = \"neutral\", depth = 0, frame = false, label = { param = \"x\" } }]\n",
            "tiles[0].label",
        ),
        // A total, but in a tile.
        (
            "type = \"tiles\"\nid = \"w\"\nequivalent = \"t\"\ntiles = [{ id = \"a\", x = 0, y = 0, w = 10, h = 10, tone = \"neutral\", depth = 0, frame = false, total = { param = \"x\" } }]\n",
            "tiles[0].total",
        ),
        // A width, in a stroke's point: an element of a list.
        (
            "type = \"drawing\"\nid = \"w\"\nname = \"Sketch\"\ntext = \"\"\nstrokes = [{ points = [[0.5, 0.5, { param = \"x\" }]] }]\n",
            "strokes[0].points[0][2]",
        ),
        // An offset, but in a column.
        (
            "type = \"table\"\nid = \"w\"\ncolumns = [{ header = \"Name\", align = \"start\", offset = { param = \"x\" } }]\nrows = []\n",
            "columns[0].offset",
        ),
        // A header, but in a window.
        (
            "type = \"table\"\nid = \"w\"\ncolumns = []\nrows = []\nwindow = { offset = 0, header = { param = \"x\" } }\n",
            "window.header",
        ),
    ];
    for (table, key) in cases {
        assert_eq!(
            refused(&in_main(table)),
            TemplateError::NestedParameter {
                place: widget("w"),
                key: key.to_owned(),
            },
            "{key}"
        );
    }
    // The places listed take their parameter, with its type.
    let listed = in_main(
        "type = \"table\"\nid = \"w\"\ncolumns = [{ header = { param = \"header\" }, align = { param = \"align\" } }]\nsort = { column = { param = \"column\" }, direction = { param = \"direction\" } }\nrows = []\nwindow = { offset = { param = \"offset\" }, total = { param = \"total\" } }\n",
    );
    let template = Template::load(&listed).unwrap();
    let parameters: Vec<(&str, ParamType)> = template.parameters().collect();
    assert_eq!(
        parameters,
        vec![
            ("align", ParamType::Text),
            ("column", ParamType::Integer),
            ("direction", ParamType::Text),
            ("header", ParamType::Text),
            ("offset", ParamType::Integer),
            ("total", ParamType::Integer),
        ]
    );
    let document = template
        .fill(
            &Values::new()
                .text("align", "end")
                .integer("column", 0)
                .text("direction", "descending")
                .text("header", "Size")
                .integer("offset", 0)
                .integer("total", 0),
        )
        .unwrap();
    assert!(matches!(
        &children(&document)[0],
        Widget::Table { columns, sort: Some(sort), .. }
            if columns[0].align == Align::End
                && sort.direction == manyui_core::SortDirection::Descending
    ));
}

#[test]
fn a_widget_parameter_goes_at_one_place() {
    let twice = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\nparam = \"w\"\n\n[[widget]]\nin = \"main\"\nparam = \"w\"\n",
        root()
    ));
    assert_eq!(
        refused(&twice),
        TemplateError::WidgetParameterTwice {
            name: "w".to_owned()
        }
    );
    let lists = minimal(&format!(
        "{}{}{}",
        root(),
        "\n[[widget]]\nin = \"main\"\ntype = \"group\"\nid = \"a\"\nlabel = \"\"\nchildren = { param = \"more\" }\n",
        "\n[[widget]]\nin = \"main\"\ntype = \"group\"\nid = \"b\"\nlabel = \"\"\nchildren = { param = \"more\" }\n"
    ));
    assert_eq!(
        refused(&lists),
        TemplateError::WidgetParameterTwice {
            name: "more".to_owned()
        }
    );
    // A widget and a list of widgets are two types.
    let mixed = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\nparam = \"more\"\n\n[[widget]]\nin = \"main\"\ntype = \"group\"\nid = \"b\"\nlabel = \"\"\nchildren = {{ param = \"more\" }}\n",
        root()
    ));
    assert_eq!(
        refused(&mixed),
        TemplateError::ParameterTypes {
            name: "more".to_owned()
        }
    );
}

#[test]
fn a_whole_widget_never_goes_in_a_group_of_parameter_children() {
    let source = minimal(&format!(
        "{}\n[[widget]]\nin = \"main\"\ntype = \"group\"\nid = \"g\"\nlabel = \"\"\nchildren = {{ param = \"c\" }}\n\n[[widget]]\nin = \"g\"\nparam = \"w\"\n",
        root()
    ));
    assert_eq!(
        refused(&source),
        TemplateError::ChildrenFromParameter {
            place: Place::WidgetTable(3),
            group: "g".to_owned(),
        }
    );
}

const BOUNDED: &str = r#"format = "manyui-template/1"
screen_id = "s"
title = "T"
dir = { param = "dir" }
lang = { param = "lang" }

[[widget]]
type = "group"
id = "main"
label = ""

[[widget]]
in = "main"
type = "status"
id = "st"
label = "Network"
value = "Up"
tone = { param = "tone" }

[[widget]]
in = "main"
type = "table"
id = "t"
columns = [{ header = "Name", align = { param = "align" } }]
rows = []

[[widget]]
in = "main"
type = "progress"
id = "p"
label = "Copying"
done = { param = "done" }

[[widget]]
in = "main"
type = "elapsed"
id = "e"
label = "Time"
seconds = 0
running = false
frame = { param = "frame" }

[[widget]]
in = "main"
type = "text_entry"
id = "te"
label = "Name"
value = { param = "value" }
caret = { param = "caret" }
max_length = 64
enabled = true
"#;

fn bounded_but(skip: &str) -> Values {
    let mut values = Values::new();
    for name in ["dir", "lang", "tone", "align", "value"] {
        if name != skip {
            let text = match name {
                "dir" => "rtl",
                "lang" => "fr-CA",
                "tone" => "positive",
                "align" => "end",
                _ => "Ada",
            };
            values = values.text(name, text);
        }
    }
    for (name, number) in [("done", 5), ("frame", 3), ("caret", 3)] {
        if name != skip {
            values = values.integer(name, number);
        }
    }
    values
}

#[test]
fn values_outside_what_a_key_takes_are_refused_by_name() {
    let template = Template::load(BOUNDED).unwrap();
    let document = template.fill(&bounded_but("")).unwrap();
    assert_eq!(document.lang(), Some("fr-CA"));
    let safe = manyui_json::MAX_SAFE_INTEGER;
    let cases = [
        (bounded_but("dir").text("dir", "up"), "dir", "dir"),
        (bounded_but("lang").text("lang", "fr_CA"), "lang", "lang"),
        (bounded_but("tone").text("tone", "loud"), "tone", "tone"),
        (
            bounded_but("align").text("align", "middle"),
            "align",
            "columns[0].align",
        ),
        (
            bounded_but("done").integer("done", safe + 1),
            "done",
            "done",
        ),
        (bounded_but("frame").integer("frame", 256), "frame", "frame"),
        (
            bounded_but("caret").integer("caret", u64::from(u32::MAX) + 1),
            "caret",
            "caret",
        ),
    ];
    for (values, name, key) in cases {
        let error = template.fill(&values).unwrap_err();
        assert_eq!(
            error,
            TemplateError::ParameterValue {
                name: name.to_owned(),
                key: key.to_owned(),
            }
        );
        for quoted in ["up", "fr_CA", "loud", "middle", "256", "4294967296"] {
            assert!(!error.to_string().contains(quoted), "{error}");
        }
    }
    // At the bounds, the values pass.
    assert!(template
        .fill(&bounded_but("done").integer("done", safe))
        .is_ok());
    assert!(template
        .fill(&bounded_but("frame").integer("frame", 255))
        .is_ok());
}

#[test]
fn written_values_are_checked_at_load() {
    let cases = [
        (
            "type = \"text_entry\"\nid = \"w\"\nlabel = \"Name\"\nvalue = { param = \"v\" }\ncaret = { param = \"c\" }\nmax_length = 4294967296\nenabled = true\n",
            "max_length",
        ),
        (
            "type = \"status\"\nid = \"w\"\nlabel = \"Network\"\nvalue = \"Up\"\ntone = \"loud\"\n",
            "tone",
        ),
        (
            "type = \"elapsed\"\nid = \"w\"\nlabel = \"Time\"\nseconds = 0\nrunning = false\nframe = 256\n",
            "frame",
        ),
        (
            "type = \"progress\"\nid = \"w\"\nlabel = \"Copying\"\ndone = 9007199254740992\n",
            "done",
        ),
        (
            "type = \"table\"\nid = \"w\"\ncolumns = [{ header = \"Name\", align = \"middle\" }]\nrows = []\n",
            "columns[0].align",
        ),
        (
            "type = \"table\"\nid = \"w\"\ncolumns = []\nrows = []\nwindow = { offset = 0, total = 9007199254740992 }\n",
            "window.total",
        ),
        (
            "type = \"table\"\nid = \"w\"\ncolumns = []\nrows = []\nsort = { column = 4294967296, direction = \"ascending\" }\n",
            "sort.column",
        ),
        (
            "type = \"table\"\nid = \"w\"\ncolumns = []\nrows = []\nwindow = { offset = 0.5, total = 1 }\n",
            "window.offset",
        ),
    ];
    for (table, key) in cases {
        assert_eq!(
            refused(&in_main(table)),
            TemplateError::WrongType {
                place: widget("w"),
                key: key.to_owned(),
            },
            "{key}"
        );
    }
    assert_eq!(
        refused(&minimal(&format!("dir = \"up\"\n{}", root()))),
        TemplateError::WrongType {
            place: Place::Document,
            key: "dir".to_owned(),
        }
    );
    assert!(Template::load(&in_main(
        "type = \"elapsed\"\nid = \"w\"\nlabel = \"Time\"\nseconds = 9007199254740991\nrunning = false\nframe = 255\n"
    ))
    .is_ok());
}

#[test]
fn column_marks_are_never_on_the_footer() {
    let table = minimal(&format!(
        "{}\n[[footer]]\ntype = \"table\"\nid = \"t\"\ncolumns = []\nrows = []\nliteral_columns = [0]\n",
        root()
    ));
    assert_eq!(
        refused(&table),
        TemplateError::NotInFooter {
            place: widget("t"),
            name: "table".to_owned(),
        }
    );
    let text = minimal(&format!(
        "{}\n[[footer]]\ntype = \"warning\"\nid = \"f\"\ntext = \"\"\nuntrusted_columns = [0]\n",
        root()
    ));
    assert_eq!(
        refused(&text),
        TemplateError::UnknownKey {
            place: widget("f"),
            key: "untrusted_columns".to_owned(),
        }
    );
    let choice = minimal(&format!(
        "{}\n[[footer]]\ntype = \"choice\"\nid = \"c\"\nlabel = \"Go\"\nenabled = true\n",
        root()
    ));
    assert_eq!(
        refused(&choice),
        TemplateError::NotInFooter {
            place: widget("c"),
            name: "choice".to_owned(),
        }
    );
}

#[test]
fn actions_are_written_in_the_template() {
    let source = minimal(&format!("actions = {{ param = \"a\" }}\n{}", root()));
    assert_eq!(
        refused(&source),
        TemplateError::MarkParameter {
            place: Place::Document,
            key: "actions".to_owned(),
        }
    );
    let element = minimal(&format!("actions = [{{ param = \"a\" }}]\n{}", root()));
    assert_eq!(
        refused(&element),
        TemplateError::WrongType {
            place: Place::Document,
            key: "actions".to_owned(),
        }
    );
}

#[test]
fn the_format_comes_first() {
    let later = format!(
        "screen_id = \"s\"\nformat = \"manyui-template/1\"\ntitle = \"T\"\n{}",
        root()
    );
    assert_eq!(refused(&later), TemplateError::Format);
    let after_comments = format!(
        "# SPDX-License-Identifier: MIT\n\n   # A comment.\n\tformat=\"manyui-template/1\"\nscreen_id = \"s\"\ntitle = \"T\"\n{}",
        root()
    );
    assert!(Template::load(&after_comments).is_ok());
    let lookalike = format!(
        "formats = 1\nformat = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = \"T\"\n{}",
        root()
    );
    assert_eq!(refused(&lookalike), TemplateError::Format);
    // `format` is a bare key, which the message says.
    for quoted in ["\"format\"", "'format'"] {
        let source = format!(
            "{quoted} = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = \"T\"\n{}",
            root()
        );
        let error = refused(&source);
        assert_eq!(error, TemplateError::Format);
        assert!(error.to_string().contains("bare key"), "{error}");
    }
}

#[test]
fn the_revision_is_given_once() {
    let template = Template::load(&minimal(&root())).unwrap();
    assert_eq!(
        template
            .fill(&Values::new().revision(1).revision(2))
            .unwrap_err(),
        TemplateError::RepeatedRevision
    );
}

#[test]
fn the_revision_fits_a_document() {
    let template = Template::load(&minimal(&root())).unwrap();
    let safe = manyui_json::MAX_SAFE_INTEGER;
    assert_eq!(
        template
            .fill(&Values::new().revision(safe))
            .unwrap()
            .revision(),
        Some(safe)
    );
    assert_eq!(
        template
            .fill(&Values::new().revision(safe + 1))
            .unwrap_err(),
        TemplateError::RevisionTooLarge
    );
}

// Full view (MUI-072, FV-03).

#[test]
fn requires_full_view_is_written_in_the_template() {
    let marked = minimal(&format!("requires_full_view = true\n{}", root()));
    let document = Template::load(&marked)
        .unwrap()
        .fill(&Values::new())
        .unwrap();
    assert!(document.requires_full_view());
    let plain = Template::load(&minimal(&root()))
        .unwrap()
        .fill(&Values::new())
        .unwrap();
    assert!(!plain.requires_full_view());
}

#[test]
fn requires_full_view_is_never_a_parameter() {
    let source = minimal(&format!(
        "requires_full_view = {{ param = \"full\" }}\n{}",
        root()
    ));
    assert_eq!(
        refused(&source),
        TemplateError::MarkParameter {
            place: Place::Document,
            key: "requires_full_view".to_owned(),
        }
    );
    // Only `true`: absent is the only way not to set it.
    for value in ["false", "\"true\"", "1", "{ message = \"full\" }"] {
        let source = minimal(&format!("requires_full_view = {value}\n{}", root()));
        assert_eq!(
            refused(&source),
            TemplateError::WrongType {
                place: Place::Document,
                key: "requires_full_view".to_owned(),
            },
            "{value}"
        );
    }
}

#[test]
fn a_full_view_screen_with_a_windowed_table_is_refused_when_filled() {
    let source = minimal(&format!(
        "requires_full_view = true\n{}\n[[widget]]\nin = \"main\"\ntype = \"table\"\nid = \"t\"\ncolumns = []\nrows = []\nwindow = {{ offset = 0, total = {{ param = \"total\" }} }}\n",
        root()
    ));
    let template = Template::load(&source).unwrap();
    let whole = Values::new().integer("total", 0);
    assert!(template.fill(&whole).unwrap().requires_full_view());
    let windowed = Values::new().integer("total", 3);
    match template.fill(&windowed).unwrap_err() {
        TemplateError::Document(error) => {
            assert_eq!(error.code(), "full-view.window");
            assert_eq!(error.widget_id(), Some("t"));
        }
        other => panic!("unexpected {other:?}"),
    }
}
