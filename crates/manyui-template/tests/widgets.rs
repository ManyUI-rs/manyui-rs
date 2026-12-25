// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! MUI-066, section 4: each widget type of a template, filled, gives the
//! same document as built in code, with the same `manyui-document/1` JSON.

use manyui_core::{
    Align, CheckState, Choice, Column, Direction, Document, FieldValue, SecretRepeat, Sort,
    SortDirection, StatusTone, StepState, TableRow, TreeRow, Widget,
};
use manyui_template::{Template, Values};
use serde_json::json;

const WIDGETS: &str = include_str!("fixtures/widgets.toml");

fn column(header: &str, align: Align) -> Column {
    Column {
        header: header.to_owned(),
        align,
    }
}

fn values() -> Values {
    Values::new()
        .text("lang", "en")
        .text("intro", "Check the disk before installing.")
        .text("model", "Disk \u{202e}A")
        .text("smart", "passed")
        .text("network", "Up")
        .integer("done", 3)
        .text("direction", "descending")
        .json(
            "disks",
            json!([
                { "id": "sdb", "cells": ["Disk B", "1 TB"] },
                { "id": "sda", "cells": ["Disk A", "512 GB"] },
            ]),
        )
        .text("focused", "sda")
        .json(
            "files",
            json!([
                { "id": "/", "depth": 0, "expandable": true, "expanded": true, "cells": ["/"] },
                { "id": "/home", "depth": 1, "expandable": false, "expanded": false, "cells": ["home"] },
            ]),
        )
        .text("host", "node-1")
        .integer("caret", 6)
        .absent("host_error")
        .integer("length", 4)
        .boolean("can_continue", false)
        .revision(9)
}

fn in_code() -> Document {
    let facts = Widget::Group {
        id: "facts".to_owned(),
        label: "Facts".to_owned(),
        children: vec![
            Widget::Field {
                id: "model".to_owned(),
                label: "Model".to_owned(),
                value: FieldValue::Known("Disk \u{202e}A".to_owned()),
            },
            Widget::Field {
                id: "serial".to_owned(),
                label: "Serial".to_owned(),
                value: FieldValue::Unknown,
            },
            Widget::Check {
                id: "smart".to_owned(),
                label: "SMART".to_owned(),
                state: CheckState::Passed,
            },
            Widget::Status {
                id: "network".to_owned(),
                label: "Network".to_owned(),
                value: "Up".to_owned(),
                tone: StatusTone::Positive,
            },
        ],
    };
    let disks = Widget::Table {
        id: "disks".to_owned(),
        columns: vec![column("Model", Align::Start), column("Size", Align::End)],
        sort: Some(Sort {
            column: 1,
            direction: SortDirection::Descending,
        }),
        rows: vec![
            TableRow {
                id: "sdb".to_owned(),
                cells: vec!["Disk B".to_owned(), "1 TB".to_owned()],
            },
            TableRow {
                id: "sda".to_owned(),
                cells: vec!["Disk A".to_owned(), "512 GB".to_owned()],
            },
        ],
        window: None,
        focused: Some("sda".to_owned()),
    };
    let files = Widget::Tree {
        id: "files".to_owned(),
        columns: vec![column("Name", Align::Start)],
        rows: vec![
            TreeRow {
                id: "/".to_owned(),
                depth: 0,
                expandable: true,
                expanded: true,
                cells: vec!["/".to_owned()],
            },
            TreeRow {
                id: "/home".to_owned(),
                depth: 1,
                expandable: false,
                expanded: false,
                cells: vec!["home".to_owned()],
            },
        ],
        window: None,
        ancestors: Vec::new(),
        focused: None,
    };
    let root = Widget::Group {
        id: "main".to_owned(),
        label: String::new(),
        children: vec![
            Widget::Text {
                id: "intro".to_owned(),
                text: "Check the disk before installing.".to_owned(),
            },
            Widget::Muted {
                id: "hint".to_owned(),
                text: "Tab moves between fields.".to_owned(),
            },
            facts,
            Widget::Step {
                id: "partition".to_owned(),
                label: "Partitioning".to_owned(),
                state: StepState::Done,
            },
            Widget::Progress {
                id: "copy".to_owned(),
                label: "Copying".to_owned(),
                done: 3,
                total: Some(10),
                unit: Some("files".to_owned()),
            },
            disks,
            files,
            Widget::TextEntry {
                id: "host".to_owned(),
                label: "Host name".to_owned(),
                value: "node-1".to_owned(),
                caret: 6,
                max_length: 64,
                enabled: true,
                error: None,
            },
            Widget::SecretEntry {
                id: "passphrase".to_owned(),
                label: "Passphrase".to_owned(),
                repeat: Some(SecretRepeat::First),
                length: 4,
                cursor: true,
            },
            Widget::Choice(Choice {
                id: "continue".to_owned(),
                label: "Continue".to_owned(),
                enabled: false,
            }),
        ],
    };
    Document::new("widgets".to_owned(), "Widgets".to_owned(), root)
        .unwrap()
        .with_footer(vec![Widget::Warning {
            id: "erase".to_owned(),
            text: "Everything on the disk will be erased.".to_owned(),
        }])
        .unwrap()
        .with_revision(9)
        .with_untrusted_column("files", 0)
        .unwrap()
        .with_dir(Direction::Ltr)
        .with_lang("en")
        .unwrap()
        .with_literal("model")
        .unwrap()
        .with_literal_column("disks", 0)
        .unwrap()
}

#[test]
fn every_widget_type_fills_as_built_in_code() {
    let template = Template::embedded(WIDGETS).unwrap();
    let filled = template.fill(&values()).unwrap();
    let built = in_code();
    assert_eq!(filled, built);
    assert_eq!(
        manyui_json::encode(&filled).unwrap(),
        manyui_json::encode(&built).unwrap()
    );
}

#[test]
fn a_text_entry_error_is_a_parameter_that_may_be_absent() {
    let template = Template::embedded(WIDGETS).unwrap();
    let values = Values::new()
        .text("lang", "en")
        .text("intro", "")
        .text("model", "")
        .text("smart", "failed")
        .text("network", "")
        .integer("done", 0)
        .text("direction", "ascending")
        .json("disks", json!([]))
        .absent("focused")
        .json("files", json!([]))
        .text("host", "")
        .integer("caret", 0)
        .text("host_error", "A host name is required.")
        .integer("length", 0)
        .boolean("can_continue", true);
    let filled = template.fill(&values).unwrap();
    let Widget::Group { children, .. } = filled.root() else {
        panic!("the root is a group");
    };
    assert!(children.iter().any(|widget| matches!(
        widget,
        Widget::TextEntry { error: Some(error), .. } if error == "A host name is required."
    )));
}
