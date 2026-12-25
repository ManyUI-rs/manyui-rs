// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! MUI-066, section 4: each widget type of a template, filled, gives the
//! same document as built in code, with the same `manyui-document/1` JSON.
//!
//! `widgets.toml` holds 14 types (group, text, muted, warning, field,
//! check, status, step, progress, table, tree, text entry, secret entry,
//! choice) and `more-widgets.toml` the other 8 (elapsed, tiles, link,
//! filter, pager, untrusted, drawing, instrument): every type of
//! `manyui-document/1` but the slot, which a template refuses.

use manyui_core::{
    Align, CheckState, Choice, Column, Direction, Document, FieldValue, FilterOption,
    InstrumentKind, LinkTarget, Range, RangeRole, SecretRepeat, Shading, Sort, SortDirection,
    StatusTone, StepState, Stroke, StrokePoint, TableRow, Tile, Tone, TraitValue, TreeRow, Widget,
};
use manyui_template::{Template, Values};
use serde_json::json;

const WIDGETS: &str = include_str!("fixtures/widgets.toml");
const MORE_WIDGETS: &str = include_str!("fixtures/more-widgets.toml");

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
fn common_widget_types_fill_as_built_in_code() {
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

fn more_values() -> Values {
    Values::new()
        .json(
            "items",
            json!([
                { "id": "a", "cells": ["Disk A"] },
                { "id": "b", "cells": ["Disk B"] },
            ]),
        )
        .integer("seconds", 75)
        .integer("frame", 2)
        .json(
            "tiles",
            json!([
                {
                    "id": "a", "x": 0, "y": 0, "w": 5000, "h": 10000,
                    "tone": "neutral", "depth": 0, "frame": false, "label": "Disk A",
                },
                {
                    "id": "b", "x": 5000, "y": 0, "w": 5000, "h": 10000,
                    "tone": { "category": 1 }, "depth": 0, "frame": false,
                },
            ]),
        )
        .json("help", json!({ "external": "https://example.org/help" }))
        .text("usb", "USB")
        .text("bus", "usb")
        .boolean("next", true)
        .json("lines", json!(["Disk \u{202e}A is ready", "\u{1b}[2J"]))
        .text("signature", "A signature")
        .text("level", "42 %")
}

fn more_in_code() -> Document {
    let tile = |id: &str, x: u16, tone: Tone, label: Option<&str>| Tile {
        id: id.to_owned(),
        x,
        y: 0,
        w: 5000,
        h: 10000,
        tone,
        depth: 0,
        frame: false,
        label: label.map(str::to_owned),
        detail: None,
    };
    let point = |x: f32, y: f32| StrokePoint { x, y, width: 0.5 };
    let root = Widget::Group {
        id: "main".to_owned(),
        label: String::new(),
        children: vec![
            Widget::Table {
                id: "items".to_owned(),
                columns: vec![column("Name", Align::Start)],
                sort: None,
                rows: vec![
                    TableRow {
                        id: "a".to_owned(),
                        cells: vec!["Disk A".to_owned()],
                    },
                    TableRow {
                        id: "b".to_owned(),
                        cells: vec!["Disk B".to_owned()],
                    },
                ],
                window: None,
                focused: None,
            },
            Widget::Elapsed {
                id: "clock".to_owned(),
                label: "Elapsed".to_owned(),
                seconds: 75,
                running: true,
                frame: 2,
            },
            Widget::Tiles {
                id: "map".to_owned(),
                equivalent: "items".to_owned(),
                tiles: vec![
                    tile("a", 0, Tone::Neutral, Some("Disk A")),
                    tile("b", 5000, Tone::Category(1), None),
                ],
                selected: None,
                shading: Shading::Cushion,
                fallback: "Use the list.".to_owned(),
            },
            Widget::Link {
                id: "help".to_owned(),
                label: "Help".to_owned(),
                target: LinkTarget::External("https://example.org/help".to_owned()),
            },
            Widget::Filter {
                id: "bus".to_owned(),
                applies_to: "items".to_owned(),
                label: "Bus".to_owned(),
                options: vec![
                    FilterOption {
                        id: "all".to_owned(),
                        label: "All".to_owned(),
                    },
                    FilterOption {
                        id: "usb".to_owned(),
                        label: "USB".to_owned(),
                    },
                ],
                selected: Some("usb".to_owned()),
            },
            Widget::Pager {
                id: "pages".to_owned(),
                applies_to: "items".to_owned(),
                label: "Items".to_owned(),
                previous: false,
                next: true,
            },
            Widget::Untrusted {
                id: "message".to_owned(),
                label: "Agent message".to_owned(),
                lines: vec!["Disk \u{202e}A is ready".to_owned(), "\u{1b}[2J".to_owned()],
            },
            Widget::Drawing {
                id: "signature".to_owned(),
                name: "Signature".to_owned(),
                text: "A signature".to_owned(),
                strokes: vec![Stroke {
                    points: vec![point(0.25, 0.25), point(0.75, 0.5)],
                }],
            },
            Widget::Instrument {
                id: "level".to_owned(),
                kind: InstrumentKind::Gauge,
                name: "Tank level".to_owned(),
                text: "42 %".to_owned(),
                display: None,
                ranges: vec![
                    Range {
                        from: 0.0,
                        to: 80.0,
                        role: RangeRole::Normal,
                    },
                    Range {
                        from: 80.0,
                        to: 100.0,
                        role: RangeRole::Alarm,
                    },
                ],
                traits: vec![("max".to_owned(), TraitValue::Number(100.0))],
            },
        ],
    };
    Document::new("more".to_owned(), "More widgets".to_owned(), root).unwrap()
}

#[test]
fn the_other_widget_types_fill_as_built_in_code() {
    let template = Template::embedded(MORE_WIDGETS).unwrap();
    let filled = template.fill(&more_values()).unwrap();
    let built = more_in_code();
    assert_eq!(filled, built);
    assert_eq!(
        manyui_json::encode(&filled).unwrap(),
        manyui_json::encode(&built).unwrap()
    );
}
