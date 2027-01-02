use super::*;
use manyui_core::CollectionProblem;
use serde_json::{json, Value};

/// Every widget kind but the slot, collections included.
fn everything() -> Document {
    let tree = Widget::Tree {
        id: "tree".into(),
        columns: vec![
            Column {
                header: "Name".into(),
                align: Align::Start,
            },
            Column {
                header: "Size".into(),
                align: Align::End,
            },
        ],
        rows: vec![
            TreeRow {
                id: "/home".into(),
                depth: 1,
                expandable: true,
                expanded: true,
                cells: vec!["home".into(), "2 GiB".into()],
            },
            TreeRow {
                id: "/home/a.bin".into(),
                depth: 2,
                expandable: false,
                expanded: false,
                cells: vec!["a.bin".into(), "1 GiB".into()],
            },
        ],
        window: Some(Window {
            offset: 0,
            total: 2,
        }),
        ancestors: vec!["/".into()],
        focused: Some("/home/a.bin".into()),
    };
    let tiles = Widget::Tiles {
        id: "map".into(),
        equivalent: "tree".into(),
        tiles: vec![
            Tile {
                id: "/home".into(),
                x: 0,
                y: 0,
                w: 10_000,
                h: 10_000,
                tone: Tone::Neutral,
                depth: 0,
                frame: true,
                label: Some("home".into()),
                detail: Some("2 GiB".into()),
            },
            Tile {
                id: "/home/a.bin".into(),
                x: 0,
                y: 1_000,
                w: 5_000,
                h: 9_000,
                tone: Tone::Category(6),
                depth: 1,
                frame: false,
                label: Some("a.bin".into()),
                detail: None,
            },
        ],
        selected: Some("/home/a.bin".into()),
        shading: Shading::Cushion,
        fallback: "Treemap not shown; the same entries are listed below".into(),
    };
    let table = Widget::Table {
        id: "table".into(),
        columns: vec![Column {
            header: "Disk".into(),
            align: Align::Start,
        }],
        sort: Some(Sort {
            column: 0,
            direction: SortDirection::Descending,
        }),
        rows: vec![TableRow {
            id: "sda".into(),
            cells: vec!["sda".into()],
        }],
        window: None,
        focused: None,
    };
    let root = Widget::Group {
        id: "root".into(),
        label: "Space".into(),
        children: vec![
            Widget::Text {
                id: "t".into(),
                text: "Pick a disk".into(),
            },
            Widget::Muted {
                id: "m".into(),
                text: "examples".into(),
            },
            Widget::Warning {
                id: "w".into(),
                text: "erased".into(),
            },
            Widget::Field {
                id: "f1".into(),
                label: "Model".into(),
                value: FieldValue::Known("X".into()),
            },
            Widget::Field {
                id: "f2".into(),
                label: "Serial".into(),
                value: FieldValue::Unknown,
            },
            Widget::Field {
                id: "f3".into(),
                label: "Owner".into(),
                value: FieldValue::NotProvided,
            },
            Widget::Check {
                id: "c".into(),
                label: "UEFI".into(),
                state: CheckState::Pending,
            },
            Widget::Choice(Choice {
                id: "ok".into(),
                label: "Continue".into(),
                enabled: true,
            }),
            Widget::Progress {
                id: "p".into(),
                label: "Copied".into(),
                done: 3,
                total: Some(MAX_SAFE_INTEGER),
                unit: Some("paths".into()),
            },
            Widget::Step {
                id: "s".into(),
                label: "Format".into(),
                state: StepState::Done,
            },
            Widget::Elapsed {
                id: "e".into(),
                label: "Elapsed".into(),
                seconds: 61,
                running: true,
                frame: 2,
            },
            tiles,
            tree,
            table,
        ],
    };
    Document::new("space-1".into(), "Disk space".into(), root)
        .unwrap()
        .with_footer(vec![Widget::Muted {
            id: "hint".into(),
            text: "Tab: next zone".into(),
        }])
        .unwrap()
        .with_revision(7)
}

fn validator() -> jsonschema::Validator {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    jsonschema::draft202012::new(&schema).unwrap()
}

#[test]
fn every_widget_round_trips_and_matches_the_schema() {
    let document = everything();
    let json = encode(&document).unwrap();
    assert_eq!(decode(&json).unwrap(), document);
    assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
    let value: Value = serde_json::from_str(&json).unwrap();
    let validator = validator();
    let errors: Vec<String> = validator
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn the_wire_form_is_stable() {
    let json = json!({
        "version": "manyui-document/1",
        "screen_id": "s",
        "title": "Space",
        "root": {
            "type": "group", "id": "g", "label": "",
            "children": [
                {"type": "field", "id": "f", "label": "Model", "value": {"known": "X"}},
                {"type": "field", "id": "u", "label": "Serial", "value": "not_provided"},
                {"type": "tiles", "id": "map", "equivalent": "t",
                 "tiles": [{"id": "a", "x": 0, "y": 0, "w": 10000, "h": 10000,
                            "tone": {"category": 2}, "depth": 0, "frame": false, "label": "a"}]},
                {"type": "table", "id": "t",
                 "columns": [{"header": "Name", "align": "start"}],
                 "sort": {"column": 0, "direction": "ascending"},
                 "rows": [{"id": "a", "cells": ["a"]}]}
            ]
        }
    })
    .to_string();
    let document = decode(&json).unwrap();
    let Widget::Group { children, .. } = document.root() else {
        panic!("a group");
    };
    assert!(matches!(
        &children[2],
        Widget::Tiles { tiles, shading: Shading::Flat, fallback, .. }
            if tiles[0].tone == Tone::Category(2) && fallback.is_empty()
    ));
    // Written back in the same form: members in schema order, defaults
    // left out.
    let back: Value = serde_json::from_str(&encode(&document).unwrap()).unwrap();
    assert_eq!(back, serde_json::from_str::<Value>(&json).unwrap());
}

fn refused(json: &Value) -> JsonError {
    decode(&json.to_string()).unwrap_err()
}

fn document_with(root: Value) -> Value {
    json!({"version": "manyui-document/1", "screen_id": "s", "title": "T", "root": root})
}

#[test]
fn malformed_json_is_refused_with_a_position_and_no_text() {
    let error = decode("{\"version\": \"manyui-document/1\",\n \"title\": secret}").unwrap_err();
    assert_eq!(error.code(), "json.syntax");
    assert_eq!(error.position().map(|(line, _)| line), Some(2));
    assert!(!error.to_string().contains("secret"));
    // A misspelt member is refused, not dropped.
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    value["root"]["txet"] = json!("x");
    let error = refused(&value);
    assert_eq!(error.code(), "json.shape");
    assert!(!validator().is_valid(&value));
    // An unknown widget type, a tone beyond a byte.
    let error = refused(&document_with(json!({"type": "video", "id": "v"})));
    assert_eq!(error.code(), "json.shape");
    assert!(!error.to_string().contains("video"));
}

#[test]
fn another_version_is_named_as_such() {
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    for version in [json!("manyui-document/2"), json!(1), Value::Null] {
        value["version"] = version.clone();
        let error = refused(&value);
        assert_eq!(
            error.code(),
            if version.is_number() {
                "json.shape"
            } else {
                "version"
            }
        );
    }
    value.as_object_mut().unwrap().remove("version");
    assert_eq!(refused(&value).code(), "version");
}

#[test]
fn on_screen_only_content_is_refused_both_ways() {
    let error = refused(&document_with(
        json!({"type": "slot", "id": "recovery-key"}),
    ));
    assert_eq!(error.code(), "on-screen-only");
    assert_eq!(error.widget_id(), Some("recovery-key"));
    assert!(!validator().is_valid(&document_with(json!({"type": "slot", "id": "k"}))));
    let document = Document::new("s".into(), "T".into(), Widget::Slot { id: "k".into() }).unwrap();
    assert_eq!(encode(&document).unwrap_err().code(), "on-screen-only");
}

#[test]
fn integers_stay_exact_in_javascript() {
    let value = document_with(json!({
        "type": "progress", "id": "p", "label": "Copied", "done": MAX_SAFE_INTEGER + 1
    }));
    let error = refused(&value);
    assert_eq!(error.code(), "unsafe-integer");
    assert_eq!(error.widget_id(), Some("p"));
    assert!(!validator().is_valid(&value));
    let document = Document::new(
        "s".into(),
        "T".into(),
        Widget::Elapsed {
            id: "e".into(),
            label: "Elapsed".into(),
            seconds: u64::MAX,
            running: false,
            frame: 0,
        },
    )
    .unwrap();
    assert_eq!(encode(&document).unwrap_err().code(), "unsafe-integer");
}

#[test]
fn groups_nest_within_the_limit() {
    let nest = |levels: usize| {
        let mut widget = json!({"type": "text", "id": "leaf", "text": "x"});
        for level in 0..levels {
            widget = json!({"type": "group", "id": format!("g{level}"), "label": "", "children": [widget]});
        }
        document_with(widget)
    };
    assert!(decode(&nest(GROUP_DEPTH).to_string()).is_ok());
    let error = refused(&nest(GROUP_DEPTH + 1));
    assert_eq!(error.code(), "too-deep");
    // Far deeper: refused by the depth scan, before anything parses it.
    assert_eq!(refused(&nest(200)).code(), "json.depth");
}

#[test]
fn validation_errors_name_the_widget_and_item() {
    let table = |rows: Value| {
        document_with(json!({
            "type": "table", "id": "t",
            "columns": [{"header": "Name", "align": "start"}],
            "rows": rows
        }))
    };
    let error = refused(&table(json!([
        {"id": "a", "cells": ["a"]},
        {"id": "a", "cells": ["again"]}
    ])));
    assert_eq!(error.code(), "collection.duplicate-item-id");
    assert_eq!(error.widget_id(), Some("t"));
    assert_eq!(error.item_id(), Some("a"));
    // Well-formed by the schema, invalid as a document.
    let tiles = document_with(json!({
        "type": "tiles", "id": "map", "equivalent": "missing", "tiles": []
    }));
    assert!(validator().is_valid(&tiles));
    let error = refused(&tiles);
    assert_eq!(error.code(), "collection.equivalent");
    assert_eq!(error.item_id(), None);
    let error = refused(&json!({
        "version": "manyui-document/1", "screen_id": "", "title": "T",
        "root": {"type": "text", "id": "t", "text": "x"}
    }));
    assert_eq!(error.code(), "empty-screen-id");
    assert_eq!(
        JsonError::from(DocumentError::InvalidCollection {
            widget: "w".into(),
            item: String::new(),
            problem: CollectionProblem::Tone,
        })
        .code(),
        "collection.tone"
    );
}

#[test]
fn a_footer_refuses_choices() {
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    value["footer"] = json!([{"type": "choice", "id": "c", "label": "Go", "enabled": true}]);
    assert_eq!(refused(&value).code(), "choice-in-footer");
}

/// The console widgets (MUI-046), and an untrusted column.
fn console() -> Document {
    let table = Widget::Table {
        id: "events".into(),
        columns: vec![
            Column {
                header: "Kind".into(),
                align: Align::Start,
            },
            Column {
                header: "Message".into(),
                align: Align::Start,
            },
        ],
        sort: None,
        rows: vec![TableRow {
            id: "e1".into(),
            cells: vec!["Drain".into(), "worker said \u{1B}[2J".into()],
        }],
        window: None,
        focused: None,
    };
    let root = Widget::Group {
        id: "page".into(),
        label: "Node n1".into(),
        children: vec![
            Widget::Link {
                id: "back".into(),
                label: "Nodes".into(),
                target: LinkTarget::Route("nodes".into()),
            },
            Widget::Link {
                id: "docs".into(),
                label: "Documentation".into(),
                target: LinkTarget::External("https://example.org/docs?a=1#b".into()),
            },
            Widget::Status {
                id: "phase".into(),
                label: "Phase".into(),
                value: "Draining".into(),
                tone: StatusTone::Caution,
            },
            Widget::Filter {
                id: "kind".into(),
                applies_to: "events".into(),
                label: "Kind".into(),
                options: vec![
                    FilterOption {
                        id: "drain".into(),
                        label: "Drain".into(),
                    },
                    FilterOption {
                        id: "power".into(),
                        label: "Power".into(),
                    },
                ],
                selected: Some("drain".into()),
            },
            Widget::Filter {
                id: "size".into(),
                applies_to: "events".into(),
                label: "Per page".into(),
                options: vec![FilterOption {
                    id: "50".into(),
                    label: "50".into(),
                }],
                selected: None,
            },
            table,
            Widget::Pager {
                id: "pages".into(),
                applies_to: "events".into(),
                label: "Events 51 to 100".into(),
                previous: true,
                next: false,
            },
            Widget::Untrusted {
                id: "log".into(),
                label: "Run log".into(),
                lines: vec!["\u{1B}]0;owned\u{7}".into(), "<ESC>".into()],
            },
        ],
    };
    Document::new("node-n1".into(), "Node".into(), root)
        .unwrap()
        .with_footer(vec![Widget::Status {
            id: "conn".into(),
            label: "Stream".into(),
            value: "live".into(),
            tone: StatusTone::Positive,
        }])
        .unwrap()
        .with_untrusted_column("events", 1)
        .unwrap()
}

#[test]
fn console_widgets_round_trip_and_match_the_schema() {
    let document = console();
    let json = encode(&document).unwrap();
    assert_eq!(decode(&json).unwrap(), document);
    let value: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        value["untrusted_columns"],
        json!([{"widget": "events", "column": 1}])
    );
    assert_eq!(
        value["root"]["children"][0]["target"],
        json!({"route": "nodes"})
    );
    let errors: Vec<String> = validator()
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

fn secret_screen() -> Document {
    Document::new(
        "secret".into(),
        "Disk encryption".into(),
        Widget::Text {
            id: "intro".into(),
            text: "Choose a passphrase.".into(),
        },
    )
    .unwrap()
    .with_footer(vec![
        Widget::SecretEntry {
            id: "field".into(),
            label: "Passphrase".into(),
            repeat: Some(SecretRepeat::First),
            length: 4,
            cursor: true,
        },
        Widget::SecretEntry {
            id: "other".into(),
            label: String::new(),
            repeat: None,
            length: u32::MAX,
            cursor: false,
        },
    ])
    .unwrap()
}

#[test]
fn a_secret_entry_round_trips_as_a_count_and_matches_the_schema() {
    let document = secret_screen();
    let json = encode(&document).unwrap();
    assert_eq!(decode(&json).unwrap(), document);
    let value: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        value["footer"][0],
        json!({"type": "secret_entry", "id": "field", "label": "Passphrase",
               "repeat": "first", "length": 4, "cursor": true})
    );
    assert_eq!(
        value["footer"][1],
        json!({"type": "secret_entry", "id": "other", "label": "",
               "length": 4_294_967_295_u64, "cursor": false}),
        "no repeat member without a repeat"
    );
    let errors: Vec<String> = validator()
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn a_secret_entry_never_takes_characters() {
    for extra in [
        json!({"text": "hunter2"}),
        json!({"value": "hunter2"}),
        json!({"shown": "*******"}),
    ] {
        let mut widget = json!({"type": "secret_entry", "id": "field", "label": "Passphrase",
                                "length": 7, "cursor": false});
        widget
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let value = document_with(widget);
        assert!(!validator().is_valid(&value));
        let error = refused(&value);
        assert!(!format!("{error:?}").contains("hunter2"));
    }
    for bad in [json!(-1), json!(4_294_967_296_u64), json!(1.5), json!("4")] {
        let value = document_with(json!({"type": "secret_entry", "id": "field",
                                         "label": "", "length": bad, "cursor": false}));
        assert!(!validator().is_valid(&value), "{bad}");
        let _ = refused(&value);
    }
}

#[test]
fn a_document_without_console_widgets_has_no_new_member() {
    let json = encode(&everything()).unwrap();
    assert!(!json.contains("untrusted"), "{json}");
}

#[test]
fn console_widgets_are_refused_when_invalid() {
    let link =
        |url: &str| json!({"type": "link", "id": "l", "label": "L", "target": {"external": url}});
    for url in [
        "https://good.example@evil.example/",
        "javascript:alert(1)",
        "https://",
        "https://exa mple.org",
        "https://exämple.org",
        "https://a.example/\\b",
    ] {
        assert_eq!(refused(&document_with(link(url))).code(), "link", "{url}");
    }
    let route = json!({"type": "link", "id": "l", "label": "L", "target": {"route": "a\u{202E}b"}});
    assert_eq!(refused(&document_with(route)).code(), "link");
    let pager = json!({"type": "pager", "id": "p", "applies_to": "nothing", "label": "1", "previous": false, "next": true});
    let error = refused(&document_with(pager));
    assert_eq!(
        (error.code(), error.widget_id()),
        ("control.applies-to", Some("p"))
    );
    let table = json!({"type": "table", "id": "t", "columns": [], "rows": []});
    let filter = |options: Value, selected: Value| {
        let mut filter = json!({"type": "filter", "id": "f", "applies_to": "t", "label": "F", "options": options});
        if !selected.is_null() {
            filter["selected"] = selected;
        }
        document_with(
            json!({"type": "group", "id": "g", "label": "", "children": [table.clone(), filter]}),
        )
    };
    let twice = json!([{"id": "a", "label": "A"}, {"id": "a", "label": "B"}]);
    assert_eq!(
        refused(&filter(twice, Value::Null)).code(),
        "control.option-id"
    );
    let one = json!([{"id": "a", "label": "A"}]);
    assert_eq!(
        refused(&filter(one.clone(), json!("b"))).code(),
        "control.selection"
    );
    assert!(decode(&filter(one, json!("a")).to_string()).is_ok());
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    value["footer"] =
        json!([{"type": "untrusted", "id": "u", "label": "Note", "lines": ["Enter to confirm"]}]);
    assert_eq!(refused(&value).code(), "untrusted-in-footer");
    value["footer"] = json!([{"type": "link", "id": "l", "label": "L", "target": {"route": "x"}}]);
    assert_eq!(refused(&value).code(), "control-in-footer");
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    value["untrusted_columns"] = json!([{"widget": "t", "column": 0}]);
    assert_eq!(refused(&value).code(), "untrusted-column");
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    value["actions"] = json!(["t"]);
    assert_eq!(refused(&value).code(), "action");
    let choice = json!({"type": "choice", "id": "c", "label": "C", "enabled": true});
    let mut value = document_with(choice);
    value["actions"] = json!(["c", "c"]);
    assert_eq!(refused(&value).code(), "action");
    value["actions"] = json!(["c"]);
    assert!(decode(&value.to_string()).is_ok());
}

#[test]
fn ok_and_back_round_trip_and_are_absent_when_not_set() {
    let root = Widget::Text {
        id: "t".into(),
        text: "Text".into(),
    };
    let plain = Document::new("s".into(), "T".into(), root).unwrap();
    let json = encode(&plain).unwrap();
    assert!(!json.contains("\"ok\"") && !json.contains("\"back\""));
    let both = plain.clone().with_ok().with_back();
    let json = encode(&both).unwrap();
    assert_eq!(decode(&json).unwrap(), both);
    let value: Value = serde_json::from_str(&json).unwrap();
    assert_eq!((&value["ok"], &value["back"]), (&json!(true), &json!(true)));
    let errors: Vec<String> = validator()
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let ok = plain.with_ok();
    assert_eq!(decode(&encode(&ok).unwrap()).unwrap(), ok);
    let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
    value["back"] = json!(false);
    assert_eq!(refused(&value).code(), "json.shape");
}

#[test]
fn actions_round_trip_and_are_absent_when_there_are_none() {
    let choice = |id: &str| {
        Widget::Choice(Choice {
            id: id.into(),
            label: id.into(),
            enabled: true,
        })
    };
    let root = Widget::Group {
        id: "body".into(),
        label: String::new(),
        children: vec![choice("fr"), choice("en"), choice("back")],
    };
    let plain = Document::new("language".into(), "Langue".into(), root).unwrap();
    let json = encode(&plain).unwrap();
    assert!(!json.contains("actions"));
    let marked = plain.with_action("back").unwrap();
    let json = encode(&marked).unwrap();
    assert_eq!(decode(&json).unwrap(), marked);
    let value: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["actions"], json!(["back"]));
    let errors: Vec<String> = validator()
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn the_schema_follows_the_core_limits() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(
        defs["tone"]["oneOf"][1]["properties"]["category"]["maximum"],
        json!(manyui_core::TONE_CATEGORIES - 1)
    );
    assert_eq!(
        defs["widget"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|widget| widget["properties"]["type"]["const"] == "tiles")
            .unwrap()["properties"]["tiles"]["maxItems"],
        json!(manyui_core::MAX_TILES)
    );
    assert_eq!(defs["safe"]["maximum"], json!(MAX_SAFE_INTEGER));
    assert_eq!(schema["properties"]["version"]["const"], json!(VERSION));
}

mod events {
    use super::*;
    use manyui_core::{ItemAction, ItemIntent, Select};

    fn item(action: ItemAction) -> Event {
        Event::Item(ItemIntent {
            screen_id: "s".into(),
            revision: Some(3),
            widget: "map".into(),
            action,
        })
    }

    #[test]
    fn every_event_round_trips_and_matches_the_schema() {
        let schema: Value = serde_json::from_str(INTENT_SCHEMA).unwrap();
        let validator = jsonschema::draft202012::new(&schema).unwrap();
        let events = [
            Event::Choice(Select {
                screen_id: "s".into(),
                choice_id: "ok".into(),
            }),
            item(ItemAction::Select("/home".into())),
            item(ItemAction::Activate("/home".into())),
            item(ItemAction::Toggle("/home".into())),
            item(ItemAction::Parent("/home".into())),
            item(ItemAction::Sort {
                column: 2,
                direction: SortDirection::Descending,
            }),
            item(ItemAction::Need {
                first: 900,
                count: 100,
            }),
            item(ItemAction::Back),
            item(ItemAction::Follow),
            item(ItemAction::Filter("drain".into())),
            item(ItemAction::Page(manyui_core::PageStep::Previous)),
            item(ItemAction::Page(manyui_core::PageStep::Next)),
            Event::Item(ItemIntent {
                screen_id: "s".into(),
                revision: None,
                widget: "t".into(),
                action: ItemAction::Back,
            }),
        ];
        for event in events {
            let json = encode_event(&event).unwrap();
            assert_eq!(decode_event(&json).unwrap(), event, "{json}");
            let value: Value = serde_json::from_str(&json).unwrap();
            let errors: Vec<String> = validator
                .iter_errors(&value)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{json}: {errors:#?}");
        }
    }

    #[test]
    fn the_wire_form_is_stable() {
        assert_eq!(
            encode_event(&item(ItemAction::Activate("/home".into()))).unwrap(),
            r#"{"type":"item","version":"manyui-intent/1","screen_id":"s","revision":3,"widget":"map","action":{"type":"activate","item":"/home"}}"#
        );
        assert_eq!(
            encode_event(&Event::Choice(Select {
                screen_id: "s".into(),
                choice_id: "ok".into()
            }))
            .unwrap(),
            r#"{"type":"choice","version":"manyui-intent/1","screen_id":"s","choice":"ok"}"#
        );
    }

    #[test]
    fn malformed_events_are_refused() {
        assert_eq!(decode_event("{}").unwrap_err().code(), "version");
        let unknown = r#"{"type":"item","version":"manyui-intent/1","screen_id":"s","widget":"m","action":{"type":"delete","item":"x"}}"#;
        assert_eq!(decode_event(unknown).unwrap_err().code(), "json.shape");
        let extra = r#"{"type":"choice","version":"manyui-intent/1","screen_id":"s","choice":"ok","force":true}"#;
        assert_eq!(decode_event(extra).unwrap_err().code(), "json.shape");
        assert_eq!(
            encode_event(&item(ItemAction::Need {
                first: u64::MAX,
                count: 1
            }))
            .unwrap_err()
            .code(),
            "unsafe-integer"
        );
    }
}

mod drawing {
    use super::*;
    use manyui_core::{Stroke, StrokePoint, MAX_DRAWING_POINTS, MAX_STROKES};

    fn pad() -> Document {
        let point = |x, y, width| StrokePoint { x, y, width };
        Document::new(
            "pen".into(),
            "Tablet".into(),
            Widget::Drawing {
                id: "pad".into(),
                name: "Test area".into(),
                text: "2 strokes, pressure 0.1 to 1".into(),
                strokes: vec![
                    Stroke {
                        points: vec![point(0.0, 0.0, 0.1), point(0.25, 0.5, 1.0)],
                    },
                    Stroke {
                        points: vec![point(1.0, 1.0, 0.333_333_34)],
                    },
                ],
            },
        )
        .unwrap()
    }

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    #[test]
    fn a_drawing_round_trips_and_matches_the_schema() {
        let document = pad();
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["root"],
            json!({"type": "drawing", "id": "pad", "name": "Test area",
                   "text": "2 strokes, pressure 0.1 to 1",
                   "strokes": [{"points": [[0.0, 0.0, 0.1], [0.25, 0.5, 1.0]]},
                               {"points": [[1.0, 1.0, 0.33333334]]}]})
        );
        let errors = schema_errors(&value);
        assert!(errors.is_empty(), "{errors:#?}");
    }

    #[test]
    fn a_document_without_a_drawing_has_no_new_member() {
        let json = encode(&everything()).unwrap();
        assert!(!json.contains("drawing") && !json.contains("strokes"));
    }

    fn area(strokes: Value) -> Value {
        document_with(json!({"type": "drawing", "id": "pad", "name": "Pad",
                             "text": "x", "strokes": strokes}))
    }

    #[test]
    fn invalid_drawings_are_refused_by_code_and_schema() {
        for (strokes, code) in [
            (json!([{"points": [[1.5, 0, 0]]}]), "drawing.point"),
            (json!([{"points": [[0, -1, 0]]}]), "drawing.point"),
            (json!([{"points": [[0, 0, 1e40]]}]), "drawing.point"),
            // Out of range as f64, though f32 would round them into range.
            (
                json!([{"points": [[1.000_000_000_1, 0, 0]]}]),
                "drawing.point",
            ),
            (json!([{"points": [[0, -1e-50, 0]]}]), "drawing.point"),
            (json!([{"points": []}]), "drawing.empty-stroke"),
        ] {
            let value = area(strokes);
            assert!(!validator().is_valid(&value), "{value}");
            let error = refused(&value);
            assert_eq!((error.code(), error.widget_id()), (code, Some("pad")));
        }
        for shape in [
            json!([{"points": [[0, 0]]}]),
            json!([{"points": [[0, 0, 0, 0]]}]),
            json!([{"points": [["0", 0, 0]]}]),
            json!([{"points": [[0, 0, 0]], "colour": "red"}]),
        ] {
            let value = area(shape);
            assert!(!validator().is_valid(&value), "{value}");
            assert_eq!(refused(&value).code(), "json.shape");
        }
        let unnamed = document_with(json!({"type": "drawing", "id": "pad", "name": "",
                                           "text": "x", "strokes": []}));
        assert!(!validator().is_valid(&unnamed));
        assert_eq!(refused(&unnamed).code(), "drawing.name");
        let mut footer = document_with(json!({"type": "text", "id": "t", "text": "x"}));
        footer["footer"] = json!([{"type": "drawing", "id": "pad", "name": "P",
                                   "text": "x", "strokes": []}]);
        assert_eq!(refused(&footer).code(), "drawing-in-footer");
    }

    #[test]
    fn the_schema_follows_the_drawing_limits() {
        let schema: Value = serde_json::from_str(SCHEMA).unwrap();
        let drawing = schema["$defs"]["widget"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|widget| widget["properties"]["type"]["const"] == "drawing")
            .unwrap();
        assert_eq!(
            drawing["properties"]["strokes"]["maxItems"],
            json!(MAX_STROKES)
        );
        assert_eq!(
            schema["$defs"]["stroke"]["properties"]["points"]["maxItems"],
            json!(MAX_DRAWING_POINTS)
        );
        let too_many = area(json!(vec![json!({"points": [[0, 0, 0]]}); MAX_STROKES + 1]));
        assert_eq!(refused(&too_many).code(), "drawing.too-many-strokes");
    }
}

mod instrument {
    use super::*;
    use manyui_core::{
        InstrumentKind, NonFinite, Range, RangeRole, TraitValue, MAX_INSTRUMENT_RANGES,
        MAX_INSTRUMENT_TRAITS,
    };

    fn plant() -> Document {
        let gauge = Widget::Instrument {
            id: "p".into(),
            kind: InstrumentKind::Gauge,
            name: "Inlet pressure".into(),
            text: "Sensor fault".into(),
            display: Some("Fault".into()),
            ranges: vec![
                Range {
                    from: 0.0,
                    to: 8.0,
                    role: RangeRole::Normal,
                },
                Range {
                    from: 8.0,
                    to: 10.0,
                    role: RangeRole::Alarm,
                },
            ],
            // Not in alphabetical order: the order is kept both ways.
            traits: vec![
                ("value".into(), TraitValue::NonFinite(NonFinite::Nan)),
                ("unit".into(), TraitValue::Text("bar".into())),
                ("max".into(), TraitValue::Number(10.0)),
                ("hihi".into(), TraitValue::Null),
                ("mode".into(), TraitValue::Text("indicator".into())),
                ("animate".into(), TraitValue::Bool(false)),
            ],
        };
        let bars = Widget::Instrument {
            id: "bars".into(),
            kind: InstrumentKind::Bargraph,
            name: "Cells".into(),
            text: "3 cells, 1 below range".into(),
            display: Some("Cell 3 below range".into()),
            ranges: Vec::new(),
            traits: vec![
                (
                    "value".into(),
                    TraitValue::Array(vec![
                        TraitValue::Number(1.5),
                        TraitValue::Number(-0.25),
                        TraitValue::NonFinite(NonFinite::NegInf),
                    ]),
                ),
                (
                    "bars".into(),
                    TraitValue::Array(vec![
                        TraitValue::Text("nan".into()),
                        TraitValue::Text("B".into()),
                        TraitValue::Text("C".into()),
                    ]),
                ),
            ],
        };
        Document::new(
            "plant".into(),
            "Plant".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![gauge, bars],
            },
        )
        .unwrap()
    }

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    #[test]
    fn an_instrument_round_trips_in_order_and_matches_the_schema() {
        let document = plant();
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        assert!(
            json.contains(
                r#"{"type":"instrument","id":"p","kind":"gauge","name":"Inlet pressure","text":"Sensor fault","display":"Fault","ranges":[{"from":0,"to":8,"role":"normal"},{"from":8,"to":10,"role":"alarm"}],"traits":{"value":"nan","unit":"bar","max":10,"hihi":null,"mode":"indicator","animate":false}}"#
            ),
            "{json}"
        );
        // "nan" is a number only where the contract takes one: bar names
        // stay text.
        assert!(
            json.contains(r#""traits":{"value":[1.5,-0.25,"-inf"],"bars":["nan","B","C"]}"#),
            "{json}"
        );
        let value: Value = serde_json::from_str(&json).unwrap();
        let errors = schema_errors(&value);
        assert!(errors.is_empty(), "{errors:#?}");
    }

    #[test]
    fn a_document_without_an_instrument_has_no_new_member() {
        let json = encode(&everything()).unwrap();
        assert!(!json.contains("instrument") && !json.contains("traits"));
    }

    fn gauge(traits: Value) -> Value {
        document_with(json!({"type": "instrument", "id": "p", "kind": "gauge",
                             "name": "Pressure", "text": "4.2 bar", "traits": traits}))
    }

    fn code_and_trait(value: &Value) -> (&'static str, Option<String>) {
        let error = refused(value);
        assert_eq!(error.widget_id(), Some("p"));
        (error.code(), error.trait_name().map(str::to_owned))
    }

    #[test]
    fn invalid_traits_are_refused_by_code_and_name() {
        for (traits, code, name) in [
            (json!({"needle": 1}), "instrument.trait", Some("needle")),
            (
                json!({"needle_color": "red"}),
                "instrument.trait",
                Some("needle_color"),
            ),
            (json!({"_kind": "gauge"}), "instrument.trait", Some("_kind")),
            (json!({"label": "x"}), "instrument.trait", Some("label")),
            (
                json!({"alarm_level": "hi"}),
                "instrument.writer",
                Some("alarm_level"),
            ),
            (json!({"value": "4.2"}), "instrument.value", Some("value")),
            (json!({"min": "nan"}), "instrument.value", Some("min")),
            (json!({"ticks": 2.5}), "instrument.value", Some("ticks")),
            (
                json!({"value": {"x": 1}}),
                "instrument.value",
                Some("value"),
            ),
            (json!({"mode": "control"}), "instrument.mode", Some("mode")),
            (json!({"value": "inf"}), "instrument.display", None),
        ] {
            let value = gauge(traits);
            assert_eq!(
                code_and_trait(&value),
                (code, name.map(str::to_owned)),
                "{value}"
            );
        }
        // An object is refused by the schema too.
        assert!(!validator().is_valid(&gauge(json!({"value": {"x": 1}}))));
        let many: serde_json::Map<String, Value> = (0..=MAX_INSTRUMENT_TRAITS)
            .map(|index| (format!("t{index}"), Value::Null))
            .collect();
        let value = gauge(Value::Object(many));
        assert!(!validator().is_valid(&value));
        assert_eq!(code_and_trait(&value), ("instrument.too-large", None));
    }

    #[test]
    fn a_repeated_trait_is_refused_not_dropped() {
        let json = r#"{"version": "manyui-document/1", "screen_id": "s", "title": "T",
            "root": {"type": "instrument", "id": "p", "kind": "gauge", "name": "P",
                     "text": "x", "traits": {"value": 1, "value": 2}}}"#;
        let error = decode(json).unwrap_err();
        assert_eq!(
            (error.code(), error.trait_name()),
            ("instrument.trait", Some("value"))
        );
    }

    #[test]
    fn kinds_ranges_and_texts_are_checked() {
        let mut value = gauge(json!({}));
        value["root"]["kind"] = json!("sparkline");
        assert!(!validator().is_valid(&value));
        assert_eq!(code_and_trait(&value), ("instrument.kind", None));

        let mut value = gauge(json!({}));
        value["root"]["ranges"] = json!([{"from": 5, "to": 1, "role": "warning"}]);
        assert!(validator().is_valid(&value), "the order is the decoder's");
        assert_eq!(code_and_trait(&value), ("instrument.range", None));

        value["root"]["ranges"] = json!([{"from": 1, "to": 5, "role": "danger"}]);
        assert!(!validator().is_valid(&value));
        assert_eq!(refused(&value).code(), "json.shape");

        value["root"]["ranges"] = json!(vec![
            json!({"from": 0, "to": 1, "role": "normal"});
            MAX_INSTRUMENT_RANGES + 1
        ]);
        assert!(!validator().is_valid(&value));
        assert_eq!(code_and_trait(&value), ("instrument.too-large", None));

        for (member, code) in [
            ("name", "instrument.name"),
            ("text", "instrument.text"),
            ("display", "instrument.display"),
        ] {
            let mut value = gauge(json!({}));
            value["root"][member] = json!("");
            assert!(!validator().is_valid(&value), "{member}");
            assert_eq!(code_and_trait(&value), (code, None));
        }

        let mut value = gauge(json!({}));
        value["root"]["colour"] = json!("red");
        assert!(!validator().is_valid(&value));
        assert_eq!(refused(&value).code(), "json.shape");

        let mut footer = document_with(json!({"type": "text", "id": "t", "text": "x"}));
        footer["footer"] = json!([{"type": "instrument", "id": "p", "kind": "led",
                                   "name": "P", "text": "On", "traits": {}}]);
        assert_eq!(refused(&footer).code(), "instrument-in-footer");
    }

    #[test]
    fn the_schema_follows_the_instrument_limits() {
        let schema: Value = serde_json::from_str(SCHEMA).unwrap();
        let instrument = schema["$defs"]["widget"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|widget| widget["properties"]["type"]["const"] == "instrument")
            .unwrap();
        assert_eq!(
            instrument["properties"]["traits"]["maxProperties"],
            json!(MAX_INSTRUMENT_TRAITS)
        );
        assert_eq!(
            instrument["properties"]["ranges"]["maxItems"],
            json!(MAX_INSTRUMENT_RANGES)
        );
        let kinds: Vec<&str> = instrument["properties"]["kind"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kind| kind.as_str().unwrap())
            .collect();
        let expected: Vec<&str> = InstrumentKind::ALL.iter().map(|kind| kind.name()).collect();
        assert_eq!(kinds, expected);
    }
}

#[test]
fn whole_instrument_numbers_are_written_as_integers() {
    // 5 and 5.0 decode alike and re-encode as 5; -0.0 keeps its sign. A
    // range bound and a trait are checked apart, each in a valid place.
    let encoded = |ranges: &str, traits: &str| {
        let json = format!(
            r#"{{"version":"manyui-document/1","screen_id":"s","title":"T","root":{{"type":"instrument","id":"p","kind":"gauge","name":"P","text":"x","ranges":[{ranges}],"traits":{{{traits}}}}}}}"#
        );
        encode(&decode(&json).unwrap()).unwrap()
    };
    let range = |from: &str| {
        let range = format!(r#"{{"from":{from},"to":9.5,"role":"warning"}}"#);
        encoded(&range, "")
    };
    let max = |number: &str| encoded("", &format!(r#""max":{number}"#));
    assert_eq!(range("5"), range("5.0"));
    assert!(
        range("5").contains(r#""from":5,"to":9.5"#),
        "{}",
        range("5")
    );
    assert!(
        range("-0.0").contains(r#""from":-0.0,"#),
        "{}",
        range("-0.0")
    );
    assert_eq!(max("5"), max("5.0"));
    assert!(max("5").contains(r#""max":5}"#), "{}", max("5"));
    assert!(max("-0.0").contains(r#""max":-0.0}"#), "{}", max("-0.0"));
    let big = max("9007199254740993");
    assert!(big.contains(r#""max":9007199254740992.0}"#), "{big}");
}

mod entry {
    use super::*;
    use manyui_core::{CaretMove, EntryIntent, TextEdit};

    fn entry(error: Option<&str>) -> Widget {
        Widget::TextEntry {
            id: "host".into(),
            label: "Host name".into(),
            value: "node-1".into(),
            caret: 6,
            max_length: 63,
            enabled: true,
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn a_text_entry_round_trips_and_matches_the_schema() {
        let intro = Widget::Text {
            id: "t".into(),
            text: "Name this machine".into(),
        };
        let body = Document::new("name".into(), "Name".into(), entry(Some("Too long")))
            .unwrap()
            .with_revision(2);
        let footer = Document::new("name".into(), "Name".into(), intro)
            .unwrap()
            .with_footer(vec![entry(None)])
            .unwrap();
        let validator = validator();
        for document in [body, footer] {
            let json = encode(&document).unwrap();
            assert_eq!(decode(&json).unwrap(), document, "{json}");
            let value: Value = serde_json::from_str(&json).unwrap();
            let errors: Vec<String> = validator
                .iter_errors(&value)
                .map(|error| error.to_string())
                .collect();
            assert!(errors.is_empty(), "{json}: {errors:#?}");
        }
    }

    #[test]
    fn the_wire_form_is_stable() {
        let document = Document::new("name".into(), "Name".into(), entry(None)).unwrap();
        let json = encode(&document).unwrap();
        assert!(
            json.contains(r#"{"type":"text_entry","id":"host","label":"Host name","value":"node-1","caret":6,"max_length":63,"enabled":true}"#),
            "{json}"
        );
    }

    #[test]
    fn invalid_entries_are_refused_with_their_code() {
        let base = json!({"type": "text_entry", "id": "host", "label": "Host name",
                          "value": "node", "caret": 4, "max_length": 63, "enabled": true});
        for (field, value, code) in [
            ("label", json!(""), "entry.label"),
            ("max_length", json!(2), "entry.too-long"),
            ("max_length", json!(0), "entry.max-length"),
            ("caret", json!(5), "entry.caret"),
            ("error", json!(""), "entry.error"),
        ] {
            let mut widget = base.clone();
            widget[field] = value;
            let error = refused(&document_with(widget));
            assert_eq!(error.code(), code, "{field}");
            assert_eq!(error.widget_id(), Some("host"), "{field}");
        }
        // A value is one line: every line break is refused (Installer's
        // review of MUI-057), one of each class.
        for value in [
            "no\nde",
            "no\rde",
            "no\u{85}de",
            "no\u{2028}de",
            "no\u{2029}de",
        ] {
            let mut widget = base.clone();
            widget["value"] = json!(value);
            widget["caret"] = json!(0);
            let error = refused(&document_with(widget));
            assert_eq!(error.code(), "entry.value", "{value:?}");
            assert_eq!(error.widget_id(), Some("host"), "{value:?}");
        }
        // Since MUI-057 a value holds any other character: controls and
        // right-to-left text are accepted, and drawn escaped and isolated.
        for value in ["no\u{7}de", "\u{5D0}\u{5D1}", "\u{627}\u{644}\u{635}"] {
            let mut widget = base.clone();
            widget["value"] = json!(value);
            widget["caret"] = json!(0);
            assert!(
                decode(&document_with(widget).to_string()).is_ok(),
                "{value:?}"
            );
        }
        let secret = json!({"type": "secret_entry", "id": "pass", "label": "Passphrase",
                            "length": 0, "cursor": true});
        let two = json!({"version": "manyui-document/1", "screen_id": "s", "title": "T",
                         "root": {"type": "text", "id": "t", "text": "Name"},
                         "footer": [base, secret]});
        assert_eq!(refused(&two).code(), "entries-in-footer");
    }

    fn event(revision: Option<u64>, edit: TextEdit) -> Event {
        Event::Entry(EntryIntent {
            screen_id: "name".into(),
            revision,
            widget: "host".into(),
            edit,
        })
    }

    #[test]
    fn every_edit_round_trips_and_matches_the_schema() {
        let schema: Value = serde_json::from_str(INTENT_SCHEMA).unwrap();
        let validator = jsonschema::draft202012::new(&schema).unwrap();
        for edit in [
            TextEdit::Insert("a".into()),
            TextEdit::Backspace,
            TextEdit::Delete,
            TextEdit::Caret(CaretMove::Left),
            TextEdit::Caret(CaretMove::Right),
            TextEdit::Caret(CaretMove::Home),
            TextEdit::Caret(CaretMove::End),
            TextEdit::Caret(CaretMove::To(3)),
        ] {
            for revision in [Some(4), None] {
                let event = event(revision, edit.clone());
                let json = encode_event(&event).unwrap();
                assert_eq!(decode_event(&json).unwrap(), event, "{json}");
                let value: Value = serde_json::from_str(&json).unwrap();
                let errors: Vec<String> = validator
                    .iter_errors(&value)
                    .map(|e| e.to_string())
                    .collect();
                assert!(errors.is_empty(), "{json}: {errors:#?}");
            }
        }
    }

    #[test]
    fn the_edit_wire_form_is_stable() {
        let forms = [
            (
                TextEdit::Insert("a".into()),
                r#"{"type":"entry","version":"manyui-intent/1","screen_id":"name","revision":4,"widget":"host","edit":{"insert":"a"}}"#,
            ),
            (
                TextEdit::Backspace,
                r#"{"type":"entry","version":"manyui-intent/1","screen_id":"name","revision":4,"widget":"host","edit":"backspace"}"#,
            ),
            (
                TextEdit::Caret(CaretMove::Left),
                r#"{"type":"entry","version":"manyui-intent/1","screen_id":"name","revision":4,"widget":"host","edit":{"caret":"left"}}"#,
            ),
            (
                TextEdit::Caret(CaretMove::To(3)),
                r#"{"type":"entry","version":"manyui-intent/1","screen_id":"name","revision":4,"widget":"host","edit":{"caret":{"to":3}}}"#,
            ),
        ];
        for (edit, json) in forms {
            assert_eq!(encode_event(&event(Some(4), edit)).unwrap(), json);
        }
        let unknown = r#"{"type":"entry","version":"manyui-intent/1","screen_id":"name","widget":"host","edit":"select_all"}"#;
        assert_eq!(decode_event(unknown).unwrap_err().code(), "json.shape");
    }
}

mod area {
    use super::*;
    use manyui_core::{
        CaretMove, EntryIntent, MarkKind, TextEdit, TextMark, MAX_AREA_BYTES, MAX_AREA_LENGTH,
        MAX_AREA_LINES,
    };

    fn area(value: &str, caret: u32, marks: Vec<TextMark>) -> Widget {
        Widget::TextArea {
            id: "body".into(),
            label: "Message".into(),
            value: value.into(),
            caret,
            anchor: caret,
            max_length: 1000,
            max_lines: 20,
            enabled: true,
            error: None,
            marks,
        }
    }

    fn base() -> Value {
        json!({"type": "text_area", "id": "body", "label": "Message", "value": "Hi\nthere",
               "caret": 2, "max_length": 1000, "max_lines": 20, "enabled": true})
    }

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    #[test]
    fn a_text_area_round_trips_and_matches_the_schema() {
        let marks = vec![
            TextMark {
                start: 0,
                end: 2,
                kind: MarkKind::Spelling,
                note: Some("Unknown word".into()),
            },
            TextMark {
                start: 3,
                end: 8,
                kind: MarkKind::Grammar,
                note: None,
            },
            TextMark {
                start: 8,
                end: 9,
                kind: MarkKind::Other,
                note: None,
            },
        ];
        let mut with_error = area("Hi\nthere!", 9, Vec::new());
        if let Widget::TextArea { error, .. } = &mut with_error {
            *error = Some("Too long".into());
        }
        for widget in [
            area("", 0, Vec::new()),
            area("Hi\n\nthere\n", 4, Vec::new()),
            area("Hi\nthere!", 9, marks),
            with_error,
        ] {
            let document = Document::new("reply".into(), "Reply".into(), widget)
                .unwrap()
                .with_revision(3);
            let json = encode(&document).unwrap();
            assert_eq!(decode(&json).unwrap(), document, "{json}");
            let value: Value = serde_json::from_str(&json).unwrap();
            let errors = schema_errors(&value);
            assert!(errors.is_empty(), "{json}: {errors:#?}");
        }
    }

    #[test]
    fn the_wire_form_is_stable_without_anchor_or_empty_marks() {
        let document = Document::new(
            "reply".into(),
            "Reply".into(),
            area("Hi\nthere", 2, Vec::new()),
        )
        .unwrap();
        let json = encode(&document).unwrap();
        assert!(
            json.contains(r#"{"type":"text_area","id":"body","label":"Message","value":"Hi\nthere","caret":2,"max_length":1000,"max_lines":20,"enabled":true}"#),
            "{json}"
        );
        let mark = TextMark {
            start: 3,
            end: 8,
            kind: MarkKind::Spelling,
            note: Some("Unknown word".into()),
        };
        let marked = Document::new(
            "reply".into(),
            "Reply".into(),
            area("Hi\nthere", 2, vec![mark]),
        )
        .unwrap();
        let json = encode(&marked).unwrap();
        assert!(
            json.contains(r#""enabled":true,"marks":[{"start":3,"end":8,"kind":"spelling","note":"Unknown word"}]}"#),
            "{json}"
        );
        // An anchor equal to the caret is read as absent, and not written.
        let mut value = base();
        value["anchor"] = json!(2);
        let decoded = decode(&document_with(value).to_string()).unwrap();
        assert!(!encode(&decoded).unwrap().contains("anchor"));
    }

    #[test]
    fn invalid_areas_are_refused_with_their_code() {
        for (field, value, code) in [
            ("label", json!(""), "area.label"),
            ("value", json!("a\rb"), "area.value"),
            ("value", json!("a\r\nb"), "area.value"),
            ("value", json!("a\u{85}b"), "area.value"),
            ("value", json!("a\u{2028}b"), "area.value"),
            ("value", json!("a\u{2029}b"), "area.value"),
            ("value", json!("a\u{B}b"), "area.value"),
            ("value", json!("a\u{C}b"), "area.value"),
            ("max_length", json!(3), "area.too-long"),
            ("max_length", json!(0), "area.max-length"),
            ("max_length", json!(MAX_AREA_LENGTH + 1), "area.max-length"),
            ("max_lines", json!(1), "area.too-many-lines"),
            ("max_lines", json!(0), "area.max-lines"),
            ("max_lines", json!(MAX_AREA_LINES + 1), "area.max-lines"),
            ("caret", json!(9), "area.caret"),
            ("anchor", json!(0), "area.selection"),
            ("error", json!(""), "area.error"),
            (
                "marks",
                json!([{"start": 2, "end": 1, "kind": "spelling"}]),
                "area.mark",
            ),
            (
                "marks",
                json!([{"start": 0, "end": 1, "kind": "other", "note": ""}]),
                "area.mark",
            ),
        ] {
            let mut widget = base();
            widget[field] = value;
            if field == "value" {
                widget["caret"] = json!(0);
            }
            let error = refused(&document_with(widget));
            assert_eq!(error.code(), code, "{field}");
            assert_eq!(error.widget_id(), Some("body"), "{field}");
        }
        for (field, value) in [
            ("marks", json!([{"start": 0, "end": 1, "kind": "typo"}])),
            ("marks", json!([{"start": 0, "end": 1}])),
            ("rows", json!(3)),
            ("max_lines", json!(null)),
        ] {
            let mut widget = base();
            widget[field] = value;
            assert_eq!(
                refused(&document_with(widget)).code(),
                "json.shape",
                "{field}"
            );
        }
        let footer = json!({"version": "manyui-document/1", "screen_id": "s", "title": "T",
                            "root": {"type": "text", "id": "t", "text": "Reply"},
                            "footer": [base()]});
        assert_eq!(refused(&footer).code(), "area-in-footer");
    }

    /// TA-12 through JSON: the longest value decodes, one more is refused;
    /// marks add three levels at most, within MAX_JSON_DEPTH.
    #[test]
    fn the_limits_and_the_depth_hold_through_json() {
        let longest = "\u{1F600}".repeat(MAX_AREA_LENGTH as usize);
        assert_eq!(longest.len(), MAX_AREA_BYTES);
        let mut widget = base();
        widget["value"] = json!(longest);
        widget["caret"] = json!(0);
        widget["max_length"] = json!(MAX_AREA_LENGTH);
        assert!(decode(&document_with(widget.clone()).to_string()).is_ok());
        widget["value"] = json!(format!("{longest}a"));
        assert_eq!(refused(&document_with(widget)).code(), "area.too-long");
        let lines = "\n".repeat(MAX_AREA_LINES as usize - 1);
        let mut widget = base();
        widget["value"] = json!(lines);
        widget["caret"] = json!(0);
        widget["max_lines"] = json!(MAX_AREA_LINES);
        widget["max_length"] = json!(MAX_AREA_LENGTH);
        assert!(decode(&document_with(widget.clone()).to_string()).is_ok());
        widget["value"] = json!(format!("{lines}\n"));
        assert_eq!(
            refused(&document_with(widget)).code(),
            "area.too-many-lines"
        );
        // An area with marks in the innermost of 32 groups.
        let mut node = base();
        node["marks"] = json!([{"start": 0, "end": 2, "kind": "spelling"}]);
        for level in (1..=GROUP_DEPTH).rev() {
            node = json!({"type": "group", "id": format!("g{level}"), "label": "", "children": [node]});
        }
        let deep = document_with(node);
        assert!(decode(&deep.to_string()).is_ok());
        assert!(check_depth(deep.to_string().as_bytes()).is_ok());
    }

    #[test]
    fn a_document_without_a_text_area_encodes_as_before() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Text {
                id: "t".into(),
                text: "x".into(),
            },
        )
        .unwrap();
        let json = encode(&document).unwrap();
        assert_eq!(
            json,
            r#"{"version":"manyui-document/1","screen_id":"s","title":"T","root":{"type":"text","id":"t","text":"x"}}"#
        );
    }

    fn event(revision: Option<u64>, edit: TextEdit) -> Event {
        Event::Entry(EntryIntent {
            screen_id: "reply".into(),
            revision,
            widget: "body".into(),
            edit,
        })
    }

    #[test]
    fn area_edits_and_the_stage_two_edits_round_trip_and_match_the_schema() {
        let schema: Value = serde_json::from_str(INTENT_SCHEMA).unwrap();
        let validator = jsonschema::draft202012::new(&schema).unwrap();
        for edit in [
            TextEdit::Insert("Hi\nthere".into()),
            TextEdit::Insert("x".repeat(65_536)),
            TextEdit::Caret(CaretMove::To(MAX_AREA_LENGTH)),
            TextEdit::Undo,
            TextEdit::Redo,
            TextEdit::Caret(CaretMove::ExtendLeft),
            TextEdit::Caret(CaretMove::ExtendRight),
            TextEdit::Caret(CaretMove::ExtendHome),
            TextEdit::Caret(CaretMove::ExtendEnd),
            TextEdit::Caret(CaretMove::ExtendTo(7)),
            TextEdit::Caret(CaretMove::SelectAll),
        ] {
            let event = event(Some(5), edit);
            let json = encode_event(&event).unwrap();
            assert_eq!(decode_event(&json).unwrap(), event, "{json}");
            let value: Value = serde_json::from_str(&json).unwrap();
            let errors: Vec<String> = validator
                .iter_errors(&value)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{json}: {errors:#?}");
        }
        let forms = [
            (TextEdit::Undo, r#""edit":"undo""#),
            (TextEdit::Redo, r#""edit":"redo""#),
            (
                TextEdit::Caret(CaretMove::ExtendLeft),
                r#""edit":{"caret":"extend_left"}"#,
            ),
            (
                TextEdit::Caret(CaretMove::SelectAll),
                r#""edit":{"caret":"select_all"}"#,
            ),
            (
                TextEdit::Caret(CaretMove::ExtendTo(3)),
                r#""edit":{"caret":{"extend_to":3}}"#,
            ),
        ];
        for (edit, form) in forms {
            let json = encode_event(&event(Some(5), edit)).unwrap();
            assert!(json.contains(form), "{json}");
        }
    }

    #[test]
    fn the_core_refuses_the_stage_two_edits_decoded() {
        let document = Document::new("reply".into(), "Reply".into(), area("Hi", 0, Vec::new()))
            .unwrap()
            .with_revision(5);
        let json = r#"{"type":"entry","version":"manyui-intent/1","screen_id":"reply","revision":5,"widget":"body","edit":"undo"}"#;
        let Event::Entry(intent) = decode_event(json).unwrap() else {
            panic!("an entry event");
        };
        assert_eq!(
            document.check_entry_intent(&intent),
            Err(manyui_core::IntentError::NotYetSupported)
        );
        let json = r#"{"type":"entry","version":"manyui-intent/1","screen_id":"reply","revision":5,"widget":"body","edit":{"insert":"a\nb"}}"#;
        let Event::Entry(intent) = decode_event(json).unwrap() else {
            panic!("an entry event");
        };
        assert_eq!(document.check_entry_intent(&intent), Ok(()));
    }
}

mod unicode_text {
    use super::*;

    fn text(id: &str, text: &str) -> Widget {
        Widget::Text {
            id: id.into(),
            text: text.into(),
        }
    }

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    #[test]
    fn a_left_to_right_document_without_new_members_encodes_as_before() {
        let document = Document::new("s".into(), "Disks".into(), text("t", "Ready")).unwrap();
        assert_eq!(
            encode(&document).unwrap(),
            r#"{"version":"manyui-document/1","screen_id":"s","title":"Disks","root":{"type":"text","id":"t","text":"Ready"}}"#
        );
        let json = encode(&everything()).unwrap();
        for member in ["\"dir\"", "\"lang\"", "\"literal\"", "\"literal_columns\""] {
            assert!(!json.contains(member), "{json}");
        }
    }

    #[test]
    fn right_to_left_entries_and_controls_are_public_text() {
        let entry = json!({"type": "text_entry", "id": "name", "label": "\u{5E9}\u{5DD}",
                           "value": "\u{645}\u{64E}\u{631}\u{62D}\u{628}\u{627}", "caret": 2,
                           "max_length": 63, "enabled": true});
        let document = decode(&document_with(entry).to_string()).unwrap();
        assert!(document.has_entry());
        let hebrew = document_with(json!({"type": "text_entry", "id": "name",
            "label": "Name", "value": "\u{5E9}\u{5DC}\u{5D5}\u{5DD}", "caret": 4,
            "max_length": 63, "enabled": true}));
        assert!(decode(&hebrew.to_string()).is_ok());
        // A text holding controls, an override and a paragraph separator.
        let value = document_with(json!({"type": "text", "id": "t",
            "text": "bell\u{7} \u{1B}[2J a\u{202E}b \u{85}\u{2029}"}));
        assert!(schema_errors(&value).is_empty());
        let document = decode(&value.to_string()).unwrap();
        let Widget::Text { text, .. } = document.root() else {
            panic!("a text");
        };
        assert_eq!(
            manyui_core::escape_controls(text),
            "bell<U+0007> <ESC>[2J a\u{202E}b <U+0085><U+2029>"
        );
        // Written back exactly.
        assert_eq!(decode(&encode(&document).unwrap()).unwrap(), document);
    }

    #[test]
    fn dir_and_lang_round_trip_and_match_the_schema() {
        let plain = Document::new("s".into(), "T".into(), text("t", "\u{5E9}\u{5DC}")).unwrap();
        for document in [
            plain.clone().with_dir(Direction::Rtl),
            plain.clone().with_dir(Direction::Ltr),
            plain.clone().with_lang("he-IL").unwrap(),
            plain
                .clone()
                .with_dir(Direction::Rtl)
                .with_lang("ar")
                .unwrap(),
        ] {
            let json = encode(&document).unwrap();
            assert_eq!(decode(&json).unwrap(), document, "{json}");
            assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
            let value: Value = serde_json::from_str(&json).unwrap();
            assert!(schema_errors(&value).is_empty(), "{json}");
        }
        let arabic = plain.with_dir(Direction::Rtl).with_lang("ar-EG").unwrap();
        let json = encode(&arabic).unwrap();
        assert!(json.ends_with(r#","dir":"rtl","lang":"ar-EG"}"#), "{json}");
    }

    #[test]
    fn an_invalid_dir_or_lang_is_refused_with_its_code() {
        for (member, given, code) in [
            ("dir", json!("auto"), "dir"),
            ("dir", json!("RTL"), "dir"),
            ("dir", json!(""), "dir"),
            ("dir", json!(1), "json.shape"),
            ("lang", json!(""), "lang"),
            ("lang", json!("ar_EG"), "lang"),
            ("lang", json!("a\u{202E}r"), "lang"),
            ("lang", json!("toolongsub"), "lang"),
            ("lang", json!(format!("en{}", "-ab".repeat(12))), "lang"),
            ("lang", json!(true), "json.shape"),
        ] {
            let mut value = document_with(json!({"type": "text", "id": "t", "text": "x"}));
            value[member] = given;
            let error = refused(&value);
            assert_eq!(error.code(), code, "{member}: {value}");
            assert!(!schema_errors(&value).is_empty(), "{member}: {value}");
        }
    }

    fn disks() -> Value {
        document_with(
            json!({"type": "group", "id": "g", "label": "", "children": [
                {"type": "field", "id": "model", "label": "Model",
                 "value": {"known": "Disk\u{202E}txt.exe"}},
                {"type": "table", "id": "disks",
                 "columns": [{"header": "Serial", "align": "start"},
                             {"header": "Size", "align": "end"}],
                 "rows": [{"id": "sda", "cells": ["S\u{2066}N1", "1 TB"]}]},
                {"type": "choice", "id": "erase", "label": "Erase", "enabled": true}
            ]}),
        )
    }

    #[test]
    fn literal_marks_round_trip_and_are_absent_when_there_are_none() {
        let mut value = disks();
        value["literal"] = json!(["model"]);
        value["literal_columns"] = json!([{"widget": "disks", "column": 0}]);
        assert!(schema_errors(&value).is_empty());
        let document = decode(&value.to_string()).unwrap();
        assert!(document.is_literal("model"));
        assert!(document.is_literal_column("disks", 0));
        assert!(!document.is_literal_column("disks", 1));
        let json = encode(&document).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), value);
        assert_eq!(decode(&json).unwrap(), document);
        let plain = decode(&disks().to_string()).unwrap();
        assert!(!encode(&plain).unwrap().contains("literal"));
    }

    #[test]
    fn a_warning_pinned_in_the_footer_may_be_marked_literal() {
        let mut value = disks();
        value["footer"] = json!([
            {"type": "warning", "id": "pinned", "text": "Erasing Disk\u{202E}txt.exe"}
        ]);
        value["literal"] = json!(["pinned"]);
        let document = decode(&value.to_string()).unwrap();
        assert!(document.is_literal("pinned"));
        let json = encode(&document).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), value);
    }

    #[test]
    fn invalid_literal_marks_are_refused_with_their_code() {
        for (member, marks, code, widget) in [
            ("literal", json!(["nothing"]), "literal", "nothing"),
            ("literal", json!(["model", "model"]), "literal", "model"),
            (
                "literal_columns",
                json!([{"widget": "disks", "column": 2}]),
                "literal-column",
                "disks",
            ),
            (
                "literal_columns",
                json!([{"widget": "model", "column": 0}]),
                "literal-column",
                "model",
            ),
            (
                "literal_columns",
                json!([{"widget": "disks", "column": 1}, {"widget": "disks", "column": 1}]),
                "literal-column",
                "disks",
            ),
        ] {
            let mut value = disks();
            value[member] = marks;
            let error = refused(&value);
            assert_eq!(
                (error.code(), error.widget_id()),
                (code, Some(widget)),
                "{value}"
            );
        }
        let mut value = disks();
        value["literal"] = json!([""]);
        assert!(!schema_errors(&value).is_empty());
        value["literal"] = json!(["model", "model"]);
        assert!(!schema_errors(&value).is_empty());
    }

    #[test]
    fn the_schema_follows_the_language_limit() {
        let schema: Value = serde_json::from_str(SCHEMA).unwrap();
        assert_eq!(
            schema["properties"]["lang"]["maxLength"],
            json!(manyui_core::MAX_LANG_BYTES)
        );
    }
}

mod full_view {
    use super::*;

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    fn erase(widgets: Vec<Value>) -> Value {
        let warning = json!({"type": "warning", "id": "w", "text": "All of sda is erased."});
        let choice = json!({"type": "choice", "id": "erase", "label": "Erase", "enabled": true});
        let mut children = vec![warning];
        children.extend(widgets);
        children.push(choice);
        document_with(json!({"type": "group", "id": "g", "label": "", "children": children}))
    }

    fn disks(window: Value) -> Value {
        let mut table = json!({"type": "table", "id": "disks",
            "columns": [{"header": "Disk", "align": "start"}],
            "rows": [{"id": "sda", "cells": ["sda"]}, {"id": "sdb", "cells": ["sdb"]}]});
        if !window.is_null() {
            table["window"] = window;
        }
        table
    }

    #[test]
    fn the_mark_round_trips_and_is_absent_when_not_set() {
        let plain = decode(&erase(vec![disks(Value::Null)]).to_string()).unwrap();
        assert!(!plain.requires_full_view());
        let json = encode(&plain).unwrap();
        assert!(!json.contains("requires_full_view"), "{json}");
        let marked = plain.with_requires_full_view().unwrap();
        let json = encode(&marked).unwrap();
        assert!(json.ends_with(r#","requires_full_view":true}"#), "{json}");
        assert_eq!(decode(&json).unwrap(), marked);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["requires_full_view"], json!(true));
        assert!(schema_errors(&value).is_empty(), "{json}");
    }

    #[test]
    fn a_document_without_the_mark_encodes_as_before() {
        let text = Widget::Text {
            id: "t".into(),
            text: "Ready".into(),
        };
        let document = Document::new("s".into(), "Disks".into(), text).unwrap();
        assert_eq!(
            encode(&document).unwrap(),
            r#"{"version":"manyui-document/1","screen_id":"s","title":"Disks","root":{"type":"text","id":"t","text":"Ready"}}"#
        );
        for document in [everything(), console(), secret_screen()] {
            assert!(!encode(&document).unwrap().contains("requires_full_view"));
        }
    }

    #[test]
    fn false_is_refused() {
        let mut value = erase(vec![disks(Value::Null)]);
        value["requires_full_view"] = json!(false);
        assert_eq!(refused(&value).code(), "json.shape");
        assert!(!schema_errors(&value).is_empty());
        value["requires_full_view"] = json!("true");
        assert_eq!(refused(&value).code(), "json.shape");
        assert!(!schema_errors(&value).is_empty());
    }

    #[test]
    fn a_windowed_collection_or_a_pager_is_refused_with_its_code() {
        // A window holding every row is allowed.
        let mut value = erase(vec![disks(json!({"offset": 0, "total": 2}))]);
        value["requires_full_view"] = json!(true);
        assert!(decode(&value.to_string()).unwrap().requires_full_view());
        let mut value = erase(vec![disks(json!({"offset": 0, "total": 3}))]);
        value["requires_full_view"] = json!(true);
        assert!(schema_errors(&value).is_empty());
        let error = refused(&value);
        assert_eq!(
            (error.code(), error.widget_id()),
            ("full-view.window", Some("disks"))
        );
        // A pager on a table holding all its rows: only the mark refuses it.
        let pager = json!({"type": "pager", "id": "pages", "applies_to": "disks",
                           "label": "1 to 2", "previous": false, "next": true});
        let mut value = erase(vec![disks(Value::Null), pager]);
        assert!(decode(&value.to_string()).is_ok());
        value["requires_full_view"] = json!(true);
        let error = refused(&value);
        assert_eq!(
            (error.code(), error.widget_id()),
            ("full-view.pager", Some("pages"))
        );
    }
}

mod commands {
    use super::*;
    use manyui_core::{
        CommandIntent, CommandName, CommandTarget, ItemAction, ItemCommand, ItemIntent, Shortcut,
        ShortcutKey, StandardCommand, StandardDecl, MAX_ITEM_COMMANDS,
    };

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    /// A file list with a treemap and a quit action, without marks.
    fn folder() -> Document {
        let table = Widget::Table {
            id: "files".into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: ["a1", "b7"]
                .into_iter()
                .map(|id| TableRow {
                    id: id.into(),
                    cells: vec![id.into()],
                })
                .collect(),
            window: None,
            focused: None,
        };
        let tiles = Widget::Tiles {
            id: "map".into(),
            equivalent: "files".into(),
            tiles: vec![Tile {
                id: "a1".into(),
                x: 0,
                y: 0,
                w: 10_000,
                h: 10_000,
                tone: Tone::Neutral,
                depth: 0,
                frame: false,
                label: None,
                detail: None,
            }],
            selected: None,
            shading: Shading::Flat,
            fallback: String::new(),
        };
        let quit = Widget::Choice(Choice {
            id: "quit".into(),
            label: "Quit".into(),
            enabled: true,
        });
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![table, tiles, quit],
        };
        Document::new("folder".into(), "Documents".into(), root)
            .unwrap()
            .with_revision(4)
            .with_action("quit")
            .unwrap()
    }

    /// The folder with every kind of mark, the tiles' commands first.
    fn marked() -> Document {
        let trash = ItemCommand {
            destructive: true,
            shortcut: Some(Shortcut::new(ShortcutKey::Delete)),
            ..ItemCommand::new("trash", "Move to the trash")
        };
        let rename = ItemCommand {
            shortcut: Some(Shortcut::new(ShortcutKey::F(2))),
            ..ItemCommand::new("rename", "Rename")
        };
        let open = ItemCommand {
            enabled: false,
            ..ItemCommand::new("open", "Open")
        };
        let copy = StandardDecl {
            command: StandardCommand::Copy,
            enabled: true,
            shortcut: Some(Shortcut::new(ShortcutKey::Insert).with_primary()),
        };
        let paste = StandardDecl {
            command: StandardCommand::Paste,
            enabled: false,
            shortcut: None,
        };
        let forward = StandardDecl {
            command: StandardCommand::Forward,
            ..paste
        };
        folder()
            .with_item_commands("map", vec![open])
            .unwrap()
            .with_item_commands("files", vec![rename, trash])
            .unwrap()
            .with_shortcut(
                "quit",
                Shortcut::new(ShortcutKey::Letter('w'))
                    .with_primary()
                    .with_shift(),
            )
            .unwrap()
            .with_standard_commands("files", vec![copy, paste, forward])
            .unwrap()
    }

    fn marked_value() -> Value {
        serde_json::from_str(&encode(&marked()).unwrap()).unwrap()
    }

    #[test]
    fn marks_round_trip_in_order_and_match_the_schema() {
        let document = marked();
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        // Members in their order, the tiles' before the table's.
        assert!(json.find(r#""map":["#).unwrap() < json.find(r#""files":["#).unwrap());
        // The new members come last, in this order.
        let at = |member: &str| json.find(member).unwrap();
        assert!(at(r#""actions":"#) < at(r#""item_commands":"#));
        assert!(at(r#""item_commands":"#) < at(r#""shortcuts":"#));
        assert!(at(r#""shortcuts":"#) < at(r#""standard_commands":"#));
        let value: Value = serde_json::from_str(&json).unwrap();
        assert!(schema_errors(&value).is_empty(), "{json}");
    }

    #[test]
    fn the_wire_form_is_stable() {
        let value = marked_value();
        assert_eq!(
            value["item_commands"],
            json!({
                "map": [{"id": "open", "label": "Open", "enabled": false, "destructive": false}],
                "files": [
                    {"id": "rename", "label": "Rename", "enabled": true, "destructive": false,
                     "shortcut": {"key": "f2"}},
                    {"id": "trash", "label": "Move to the trash", "enabled": true,
                     "destructive": true, "shortcut": {"key": "delete"}}
                ]
            })
        );
        assert_eq!(
            value["shortcuts"],
            json!({"quit": {"key": "w", "primary": true, "shift": true}})
        );
        assert_eq!(
            value["standard_commands"],
            json!({"files": [
                {"command": "copy", "enabled": true,
                 "shortcut": {"key": "insert", "primary": true}},
                {"command": "paste", "enabled": false},
                {"command": "forward", "enabled": false}
            ]})
        );
    }

    #[test]
    fn every_key_is_written_and_read_back() {
        let keys = [
            (ShortcutKey::Letter('r'), "r"),
            (ShortcutKey::Digit(0), "0"),
            (ShortcutKey::Digit(9), "9"),
            (ShortcutKey::F(1), "f1"),
            (ShortcutKey::F(12), "f12"),
            (ShortcutKey::Delete, "delete"),
            (ShortcutKey::Insert, "insert"),
        ];
        for (key, name) in keys {
            // With Alt: Shift+Insert is the clipboard's
            // (MK-10a), and Alt with a function key a console's (MK-10).
            let (shortcut, modifier) = match key {
                ShortcutKey::F(_) => (Shortcut::new(key).with_shift(), "shift"),
                _ => (Shortcut::new(key).with_alt(), "alt"),
            };
            let document = folder().with_shortcut("quit", shortcut).unwrap();
            let json = encode(&document).unwrap();
            let value: Value = serde_json::from_str(&json).unwrap();
            assert_eq!(
                value["shortcuts"],
                json!({"quit": {"key": name, modifier: true}}),
                "{json}"
            );
            assert_eq!(decode(&json).unwrap(), document);
            assert!(schema_errors(&value).is_empty(), "{json}");
        }
    }

    #[test]
    fn a_document_without_marks_encodes_as_before() {
        for document in [everything(), console(), secret_screen(), folder()] {
            let json = encode(&document).unwrap();
            for member in [
                "item_commands",
                "\"shortcuts\"",
                "standard_commands",
                "item_command_sets",
            ] {
                assert!(!json.contains(member), "{json}");
            }
            assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        }
        let text = Widget::Text {
            id: "t".into(),
            text: "Ready".into(),
        };
        let document = Document::new("s".into(), "Files".into(), text).unwrap();
        assert_eq!(
            encode(&document).unwrap(),
            r#"{"version":"manyui-document/1","screen_id":"s","title":"Files","root":{"type":"text","id":"t","text":"Ready"}}"#
        );
    }

    /// The marked folder where `a1` takes only rename, `b7` no command, and
    /// the tiles' `a1` only open, the tiles' sets last.
    fn restricted() -> Document {
        marked()
            .with_item_command_set("files", "a1", &["rename"])
            .unwrap()
            .with_item_command_set("files", "b7", &[])
            .unwrap()
            .with_item_command_set("map", "a1", &["open"])
            .unwrap()
    }

    fn restricted_value() -> Value {
        serde_json::from_str(&encode(&restricted()).unwrap()).unwrap()
    }

    #[test]
    fn command_sets_round_trip_and_match_the_schema() {
        let document = restricted();
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["item_command_sets"],
            json!({"files": {"a1": ["rename"], "b7": []}, "map": {"a1": ["open"]}})
        );
        // The empty list is written: it means that no command applies.
        assert!(json.contains(r#""b7":[]"#), "{json}");
        // The new member comes last, and the other marks are as before.
        let at = |member: &str| json.find(member).unwrap();
        assert!(at(r#""standard_commands":"#) < at(r#""item_command_sets":"#));
        assert!(json.ends_with(r#""map":{"a1":["open"]}}}"#), "{json}");
        let before: Value = serde_json::from_str(&encode(&marked()).unwrap()).unwrap();
        for member in ["item_commands", "shortcuts", "standard_commands"] {
            assert_eq!(value[member], before[member]);
        }
        assert!(schema_errors(&value).is_empty(), "{json}");
        // Without sets, the marked folder has no such member.
        assert!(!encode(&marked()).unwrap().contains("item_command_sets"));
    }

    #[test]
    fn command_sets_keep_their_order() {
        let document = marked()
            .with_item_command_set("map", "a1", &[])
            .unwrap()
            .with_item_command_set("files", "b7", &["trash", "rename"])
            .unwrap()
            .with_item_command_set("files", "a1", &[])
            .unwrap();
        let json = encode(&document).unwrap();
        let sets = &json[json.find(r#""item_command_sets":"#).unwrap()..];
        assert_eq!(
            sets,
            r#""item_command_sets":{"map":{"a1":[]},"files":{"b7":["trash","rename"],"a1":[]}}}"#
        );
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
    }

    #[test]
    fn empty_or_malformed_command_sets_are_refused_by_shape() {
        let mut cases = Vec::new();
        for sets in [
            json!({}),
            json!({"files": {}}),
            json!({"files": {"a1": null}}),
            json!({"files": {"a1": [1]}}),
            json!({"files": {"a1": "rename"}}),
            json!({"files": ["rename"]}),
            json!(["files"]),
        ] {
            let mut value = restricted_value();
            value["item_command_sets"] = sets;
            cases.push(value);
        }
        for value in cases {
            assert_eq!(refused(&value).code(), "json.shape", "{value}");
            assert!(!schema_errors(&value).is_empty(), "{value}");
        }
    }

    #[test]
    fn invalid_command_sets_are_refused_with_their_code() {
        let mut cases: Vec<(Value, &str, &str)> = Vec::new();
        let mut value = restricted_value();
        value["item_command_sets"]["quit"] = json!({"a1": []});
        cases.push((value, "command.widget", "quit"));
        let mut value = restricted_value();
        value["item_command_sets"]["files"]["c3"] = json!([]);
        cases.push((value, "command.item", "files"));
        // The tiles' command is not the table's.
        let mut value = restricted_value();
        value["item_command_sets"]["files"]["a1"] = json!(["open"]);
        cases.push((value, "command.unknown", "files"));
        let mut value = restricted_value();
        value["item_command_sets"]["map"]["a1"] = json!(["open", "open"]);
        cases.push((value, "command.set-duplicate", "map"));
        // A set without the widget's commands.
        let mut value = restricted_value();
        value["item_commands"]
            .as_object_mut()
            .unwrap()
            .remove("map");
        cases.push((value, "command.unknown", "map"));
        for (value, code, widget) in cases {
            assert_eq!(
                code_and_widget(&value),
                (code, Some(widget.to_owned())),
                "{value}"
            );
        }
        // The schema sees a command named twice, not an unknown one.
        let mut value = restricted_value();
        value["item_command_sets"]["map"]["a1"] = json!(["open", "open"]);
        assert!(!schema_errors(&value).is_empty());
        let mut value = restricted_value();
        value["item_command_sets"]["files"]["a1"] = json!(["open"]);
        assert!(schema_errors(&value).is_empty());
    }

    #[test]
    fn a_repeated_set_is_refused_not_dropped() {
        let json = encode(&restricted()).unwrap();
        for (member, extra, widget) in [
            // The same item twice in one widget.
            (r#""files":{"#, r#""b7":["rename"],"#, "files"),
            // The same widget twice.
            (r#""item_command_sets":{"#, r#""map":{"a1":[]},"#, "map"),
        ] {
            assert!(json.contains(member), "{json}");
            let repeated = json.replacen(member, &format!("{member}{extra}"), 1);
            let error = decode(&repeated).unwrap_err();
            assert_eq!(
                (error.code(), error.widget_id()),
                ("command.set-repeated", Some(widget)),
                "{repeated}"
            );
        }
    }

    #[test]
    fn empty_marks_and_false_modifiers_are_refused_by_shape() {
        let mut cases = Vec::new();
        for member in ["item_commands", "shortcuts", "standard_commands"] {
            let mut value = marked_value();
            value[member] = json!({});
            cases.push(value);
        }
        for member in ["item_commands", "standard_commands"] {
            let mut value = marked_value();
            value[member]["files"] = json!([]);
            cases.push(value);
        }
        for modifier in ["primary", "shift", "alt"] {
            let mut value = marked_value();
            value["shortcuts"]["quit"][modifier] = json!(false);
            cases.push(value);
        }
        let mut value = marked_value();
        value["item_commands"]["files"][0]["destructive"] = Value::Null;
        cases.push(value);
        let mut value = marked_value();
        value["item_commands"]["files"][0]["multiple"] = json!(true);
        cases.push(value);
        let mut value = marked_value();
        value["standard_commands"]["files"][0]["command"] = json!("print");
        cases.push(value);
        for value in cases {
            assert_eq!(refused(&value).code(), "json.shape", "{value}");
            assert!(!schema_errors(&value).is_empty(), "{value}");
        }
    }

    fn code_and_widget(value: &Value) -> (&'static str, Option<String>) {
        let error = refused(value);
        (error.code(), error.widget_id().map(str::to_owned))
    }

    #[test]
    fn invalid_marks_are_refused_with_their_code() {
        let mut cases: Vec<(Value, &str, &str)> = Vec::new();
        let command =
            |id: &str| json!({"id": id, "label": id, "enabled": true, "destructive": false});
        let mut value = marked_value();
        value["item_commands"]["quit"] = json!([command("x")]);
        cases.push((value, "command.widget", "quit"));
        let mut value = marked_value();
        value["item_commands"]["files"][1]["id"] = json!("rename");
        cases.push((value, "command.duplicate", "files"));
        let mut value = marked_value();
        value["item_commands"]["map"] = Value::Array(
            (0..=MAX_ITEM_COMMANDS)
                .map(|index| command(&format!("c{index}")))
                .collect(),
        );
        cases.push((value, "command.too-many", "map"));
        let mut value = marked_value();
        value["standard_commands"]["nowhere"] = json!([{"command": "copy", "enabled": true}]);
        cases.push((value, "standard.widget", "nowhere"));
        let mut value = marked_value();
        value["standard_commands"]["files"][1]["command"] = json!("copy");
        cases.push((value, "standard.duplicate", "files"));
        let mut value = marked_value();
        value["standard_commands"]["map"] = json!([{"command": "select_all", "enabled": true}]);
        cases.push((value, "standard.select-all", "map"));
        for (key, code) in [
            ("f13", "shortcut.key"),
            ("f0", "shortcut.key"),
            ("f01", "shortcut.key"),
            ("home", "shortcut.key"),
            ("F2", "shortcut.key"),
            (".", "shortcut.key"),
            ("é", "shortcut.key"),
            ("", "shortcut.key"),
            ("R", "shortcut.case"),
            ("f10", "shortcut.reserved"),
            ("j", "shortcut.reserved"),
        ] {
            let mut value = marked_value();
            value["item_commands"]["files"][0]["shortcut"] = json!({ "key": key });
            cases.push((value, code, "files"));
        }
        // A letter or digit alone, or with Shift, never gives a destructive
        // command (MUI-061 IA-13, condition 3).
        let bare = [
            json!({"key": "d"}),
            json!({"key": "d", "shift": true}),
            json!({"key": "3"}),
        ];
        for key in bare {
            let mut value = marked_value();
            value["item_commands"]["files"][1]["shortcut"] = key;
            cases.push((value, "shortcut.bare-destructive", "files"));
        }
        let mut value = marked_value();
        value["shortcuts"]["quit"] = json!({"key": "c", "primary": true});
        cases.push((value, "shortcut.reserved", "quit"));
        let mut value = marked_value();
        value["shortcuts"]["quit"] = json!({"key": "f2"});
        cases.push((value, "shortcut.duplicate", "quit"));
        let mut value = marked_value();
        value["standard_commands"]["files"][1]["shortcut"] = json!({"key": "delete"});
        cases.push((value, "shortcut.duplicate", "files"));
        let mut value = marked_value();
        value["shortcuts"]["files"] = json!({"key": "f5"});
        cases.push((value, "shortcut.target", "files"));
        for (value, code, widget) in cases {
            assert_eq!(
                code_and_widget(&value),
                (code, Some(widget.to_owned())),
                "{value}"
            );
        }
        // The schema refuses what it can see: another key, a reserved key
        // is only the decoder's.
        let mut value = marked_value();
        value["item_commands"]["files"][0]["shortcut"] = json!({"key": "R"});
        assert!(!schema_errors(&value).is_empty());
        let mut value = marked_value();
        value["item_commands"]["files"][0]["label"] = json!("");
        assert_eq!(
            code_and_widget(&value),
            ("command.label", Some("files".into()))
        );
        assert!(!schema_errors(&value).is_empty());
        let mut value = marked_value();
        value["item_commands"]["files"][0]["id"] = json!("");
        assert_eq!(
            code_and_widget(&value),
            ("command.id", Some("files".into()))
        );
        assert!(!schema_errors(&value).is_empty());
    }

    #[test]
    fn the_cua_clipboard_keys_are_only_their_own_standard_commands() {
        let paste_key = json!({"key": "insert", "shift": true});
        // Shift+Insert on Paste is read, written back and valid (MK-10a).
        let mut value = marked_value();
        value["standard_commands"]["files"][1]["shortcut"] = paste_key.clone();
        let document = decode(&value.to_string()).unwrap();
        let shift_insert = Shortcut::new(ShortcutKey::Insert).with_shift();
        assert_eq!(
            document
                .standard_command("files", StandardCommand::Paste)
                .and_then(|declared| declared.shortcut),
            Some(shift_insert)
        );
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert!(schema_errors(&value).is_empty(), "{value}");
        // Anywhere else it is reserved: on Copy, an item command, an action.
        let mut on_copy = marked_value();
        on_copy["standard_commands"]["files"][0]["shortcut"] = paste_key.clone();
        let mut on_command = marked_value();
        on_command["item_commands"]["files"][0]["shortcut"] = paste_key.clone();
        let mut on_action = marked_value();
        on_action["shortcuts"]["quit"] = paste_key;
        for (value, widget) in [
            (on_copy, "files"),
            (on_command, "files"),
            (on_action, "quit"),
        ] {
            assert_eq!(
                code_and_widget(&value),
                ("shortcut.reserved", Some(widget.to_owned())),
                "{value}"
            );
        }
    }

    #[test]
    fn a_repeated_member_is_refused_not_dropped() {
        let json = encode(&marked()).unwrap();
        for (member, extra, code, widget) in [
            (
                r#""item_commands":{"#,
                r#""files":[{"id":"x","label":"X","enabled":true,"destructive":false}],"#,
                "command.repeated",
                "files",
            ),
            (
                r#""shortcuts":{"#,
                r#""quit":{"key":"f9"},"#,
                "shortcut.target",
                "quit",
            ),
            (
                r#""standard_commands":{"#,
                r#""files":[{"command":"undo","enabled":true}],"#,
                "standard.repeated",
                "files",
            ),
        ] {
            assert!(json.contains(member), "{json}");
            let repeated = json.replacen(member, &format!("{member}{extra}"), 1);
            let error = decode(&repeated).unwrap_err();
            assert_eq!(
                (error.code(), error.widget_id()),
                (code, Some(widget)),
                "{repeated}"
            );
        }
    }

    #[test]
    fn a_secret_screen_refuses_every_mark() {
        let mut value: Value = serde_json::from_str(&encode(&secret_screen()).unwrap()).unwrap();
        value["root"] = json!({"type": "group", "id": "body", "label": "", "children": [
            {"type": "table", "id": "files", "columns": [{"header": "Name", "align": "start"}],
             "rows": [{"id": "a1", "cells": ["a1"]}]},
            {"type": "choice", "id": "quit", "label": "Quit", "enabled": true}
        ]});
        value["actions"] = json!(["quit"]);
        assert!(decode(&value.to_string()).is_ok());
        let mut commands = value.clone();
        commands["item_commands"] =
            json!({"files": [{"id": "x", "label": "X", "enabled": true, "destructive": false}]});
        assert_eq!(refused(&commands).code(), "command.secret-entry");
        let mut standard = value.clone();
        standard["standard_commands"] = json!({"files": [{"command": "copy", "enabled": true}]});
        assert_eq!(refused(&standard).code(), "command.secret-entry");
        let mut shortcuts = value.clone();
        shortcuts["shortcuts"] = json!({"quit": {"key": "f1"}});
        assert_eq!(refused(&shortcuts).code(), "shortcut.secret-entry");
        // Even an empty set, which names no command.
        let mut sets = value;
        sets["item_command_sets"] = json!({"files": {"a1": []}});
        assert_eq!(refused(&sets).code(), "command.secret-entry");
        for value in [commands, standard, shortcuts, sets] {
            assert!(schema_errors(&value).is_empty(), "{value}");
        }
    }

    #[test]
    fn the_schema_follows_the_command_limit() {
        let schema: Value = serde_json::from_str(SCHEMA).unwrap();
        assert_eq!(
            schema["properties"]["item_commands"]["additionalProperties"]["maxItems"],
            json!(MAX_ITEM_COMMANDS)
        );
        let sets = &schema["properties"]["item_command_sets"]["additionalProperties"];
        assert_eq!(
            sets["additionalProperties"]["maxItems"],
            json!(MAX_ITEM_COMMANDS)
        );
    }

    fn command(target: CommandTarget, command: CommandName) -> Event {
        Event::Command(CommandIntent {
            screen_id: "folder".into(),
            revision: Some(4),
            widget: "files".into(),
            target,
            command,
        })
    }

    #[test]
    fn command_events_round_trip_and_match_the_schema() {
        let schema: Value = serde_json::from_str(INTENT_SCHEMA).unwrap();
        let validator = jsonschema::draft202012::new(&schema).unwrap();
        let mut events = vec![
            command(
                CommandTarget::Item("a1".into()),
                CommandName::Host("rename".into()),
            ),
            command(
                CommandTarget::Item("a1".into()),
                CommandName::Host("standard".into()),
            ),
            command(
                CommandTarget::Widget,
                CommandName::Standard(StandardCommand::Paste),
            ),
            Event::Item(ItemIntent {
                screen_id: "folder".into(),
                revision: None,
                widget: "files".into(),
                action: ItemAction::Forward,
            }),
        ];
        for standard in [
            StandardCommand::Copy,
            StandardCommand::Cut,
            StandardCommand::Paste,
            StandardCommand::SelectAll,
            StandardCommand::Undo,
            StandardCommand::Back,
            StandardCommand::Forward,
        ] {
            events.push(command(
                CommandTarget::Item("a1".into()),
                CommandName::Standard(standard),
            ));
        }
        let mut no_revision = command(CommandTarget::Widget, CommandName::Host("x".into()));
        if let Event::Command(intent) = &mut no_revision {
            intent.revision = None;
        }
        events.push(no_revision);
        for event in events {
            let json = encode_event(&event).unwrap();
            assert_eq!(decode_event(&json).unwrap(), event, "{json}");
            let value: Value = serde_json::from_str(&json).unwrap();
            let errors: Vec<String> = validator
                .iter_errors(&value)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{json}: {errors:#?}");
        }
    }

    #[test]
    fn the_command_wire_form_is_stable() {
        assert_eq!(
            encode_event(&command(
                CommandTarget::Item("a1".into()),
                CommandName::Host("rename".into())
            ))
            .unwrap(),
            r#"{"type":"command","version":"manyui-intent/1","screen_id":"folder","revision":4,"widget":"files","target":{"item":"a1"},"command":"rename"}"#
        );
        assert_eq!(
            encode_event(&command(
                CommandTarget::Widget,
                CommandName::Standard(StandardCommand::SelectAll)
            ))
            .unwrap(),
            r#"{"type":"command","version":"manyui-intent/1","screen_id":"folder","revision":4,"widget":"files","target":"widget","command":{"standard":"select_all"}}"#
        );
        assert_eq!(
            encode_event(&Event::Item(ItemIntent {
                screen_id: "folder".into(),
                revision: Some(4),
                widget: "files".into(),
                action: ItemAction::Forward,
            }))
            .unwrap(),
            r#"{"type":"item","version":"manyui-intent/1","screen_id":"folder","revision":4,"widget":"files","action":{"type":"forward"}}"#
        );
    }

    #[test]
    fn malformed_command_events_are_refused() {
        let event = |target: &str, command: &str| {
            format!(
                r#"{{"type":"command","version":"manyui-intent/1","screen_id":"s","widget":"files","target":{target},"command":{command}}}"#
            )
        };
        for json in [
            event(r#""row""#, r#""rename""#),
            event(r#"{"item":"a1","extra":1}"#, r#""rename""#),
            event(
                r#"{"selection":{"count":3,"generation":17}}"#,
                r#""rename""#,
            ),
            event(r#""widget""#, r#"{"standard":"print"}"#),
            event(r#""widget""#, r#"{"standard":"copy","force":true}"#),
            event(r#""widget""#, "3"),
        ] {
            assert_eq!(
                decode_event(&json).unwrap_err().code(),
                "json.shape",
                "{json}"
            );
        }
        let unsafe_revision = r#"{"type":"command","version":"manyui-intent/1","screen_id":"s","revision":9007199254740992,"widget":"files","target":"widget","command":"x"}"#;
        assert_eq!(
            decode_event(unsafe_revision).unwrap_err().code(),
            "unsafe-integer"
        );
    }

    #[test]
    fn a_decoded_command_is_checked_against_the_document_shown() {
        let document = marked();
        let check = |json: &str| match decode_event(json).unwrap() {
            Event::Command(intent) => document.check_command_intent(&intent),
            other => panic!("{other:?}"),
        };
        let rename = encode_event(&command(
            CommandTarget::Item("a1".into()),
            CommandName::Host("rename".into()),
        ))
        .unwrap();
        assert_eq!(check(&rename), Ok(()));
        let copy = encode_event(&command(
            CommandTarget::Item("b7".into()),
            CommandName::Standard(StandardCommand::Copy),
        ))
        .unwrap();
        assert_eq!(check(&copy), Ok(()));
        let paste = encode_event(&command(
            CommandTarget::Widget,
            CommandName::Standard(StandardCommand::Paste),
        ))
        .unwrap();
        // Declared disabled, not undeclared.
        assert_eq!(check(&paste), Err(manyui_core::IntentError::Disabled));
        let cut = encode_event(&command(
            CommandTarget::Item("b7".into()),
            CommandName::Standard(StandardCommand::Cut),
        ))
        .unwrap();
        assert_eq!(
            check(&cut),
            Err(manyui_core::IntentError::StandardNotDeclared)
        );
    }

    #[test]
    fn a_decoded_command_outside_the_items_set_is_not_applicable() {
        let document = decode(&encode(&restricted()).unwrap()).unwrap();
        let check = |item: &str, name: &str| {
            let event = command(
                CommandTarget::Item(item.into()),
                CommandName::Host(name.into()),
            );
            match decode_event(&encode_event(&event).unwrap()).unwrap() {
                Event::Command(intent) => document.check_command_intent(&intent),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(check("a1", "rename"), Ok(()));
        assert_eq!(
            check("a1", "trash"),
            Err(manyui_core::IntentError::NotApplicable)
        );
        assert_eq!(
            check("b7", "rename"),
            Err(manyui_core::IntentError::NotApplicable)
        );
        // Without the sets, every command applies to every item.
        let document = marked();
        for item in ["a1", "b7"] {
            let intent = CommandIntent {
                screen_id: "folder".into(),
                revision: Some(4),
                widget: "files".into(),
                target: CommandTarget::Item(item.into()),
                command: CommandName::Host("trash".into()),
            };
            assert_eq!(document.check_command_intent(&intent), Ok(()));
        }
    }

    /// MUI-068 MK-07c: an action's Primary+Enter round trips as
    /// `{"key": "enter", "primary": true}` and matches the schema.
    #[test]
    fn primary_enter_round_trips_on_an_action() {
        let send = Shortcut::new(ShortcutKey::Enter).with_primary();
        let document = folder().with_shortcut("quit", send).unwrap();
        let json = encode(&document).unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["shortcuts"],
            json!({"quit": {"key": "enter", "primary": true}})
        );
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        assert!(schema_errors(&value).is_empty(), "{json}");
    }

    /// MUI-068 MK-07c-2: the decoder refuses Primary+Enter on a document
    /// marked OK whatever the order of its members, and the encoder
    /// refuses to write a document marked OK after the shortcut.
    #[test]
    fn primary_enter_is_refused_on_a_screen_marked_ok_in_either_order() {
        let send = Shortcut::new(ShortcutKey::Enter).with_primary();
        let json = encode(&folder().with_shortcut("quit", send).unwrap()).unwrap();
        let body = json.strip_prefix('{').unwrap().strip_suffix('}').unwrap();
        // `ok` before `shortcuts`, and after it.
        for json in [
            format!(r#"{{"ok":true,{body}}}"#),
            format!(r#"{{{body},"ok":true}}"#),
        ] {
            assert!(json.find(r#""ok""#).is_some(), "{json}");
            let error = decode(&json).unwrap_err();
            assert_eq!(error.code(), "shortcut.reserved", "{json}");
            assert_eq!(error.widget_id(), Some("quit"), "{json}");
        }
        let ok_after = folder().with_shortcut("quit", send).unwrap().with_ok();
        let error = encode(&ok_after).unwrap_err();
        assert_eq!(error.code(), "shortcut.reserved");
        assert_eq!(error.widget_id(), Some("quit"));
        // Another key on a screen marked OK is kept.
        let f2 = Shortcut::new(ShortcutKey::F(2));
        let ok = folder().with_shortcut("quit", f2).unwrap().with_ok();
        assert_eq!(decode(&encode(&ok).unwrap()).unwrap(), ok);
    }

    /// MUI-068 MK-07c, MK-07c-5, IA-11: Enter with other modifiers is
    /// reserved, and Primary+Enter is refused as an item command's or a
    /// standard command's key; the schema knows the name, the decoder
    /// refuses the use.
    #[test]
    fn enter_is_refused_but_as_an_actions_primary_enter() {
        let mut cases: Vec<(Value, &str, &str)> = Vec::new();
        for shortcut in [
            json!({"key": "enter"}),
            json!({"key": "enter", "shift": true}),
            json!({"key": "enter", "alt": true}),
            json!({"key": "enter", "primary": true, "shift": true}),
            json!({"key": "enter", "primary": true, "alt": true}),
        ] {
            let mut value = marked_value();
            value["shortcuts"]["quit"] = shortcut;
            cases.push((value, "shortcut.reserved", "quit"));
        }
        let mut value = marked_value();
        value["item_commands"]["files"][0]["shortcut"] = json!({"key": "enter", "primary": true});
        cases.push((value, "shortcut.key", "files"));
        let mut value = marked_value();
        value["standard_commands"]["files"][0]["shortcut"] =
            json!({"key": "enter", "primary": true});
        cases.push((value, "shortcut.key", "files"));
        for (value, code, widget) in cases {
            assert_eq!(
                code_and_widget(&value),
                (code, Some(widget.to_owned())),
                "{value}"
            );
            assert!(schema_errors(&value).is_empty(), "{value}");
        }
        // A name the schema does not know.
        let mut value = marked_value();
        value["shortcuts"]["quit"] = json!({"key": "return", "primary": true});
        assert_eq!(code_and_widget(&value).0, "shortcut.key");
        assert!(!schema_errors(&value).is_empty());
    }
}

mod focus_shortcuts {
    use super::*;
    use manyui_core::{Shortcut, ShortcutKey};

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    fn ctrl(letter: char) -> Shortcut {
        Shortcut::new(ShortcutKey::Letter(letter)).with_primary()
    }

    /// A search entry, a message area, a file table, a label and a quit
    /// action, without marks.
    fn mail() -> Document {
        let search = Widget::TextEntry {
            id: "search".into(),
            label: "Search".into(),
            value: String::new(),
            caret: 0,
            max_length: 63,
            enabled: true,
            error: None,
        };
        let message = Widget::TextArea {
            id: "message".into(),
            label: "Message".into(),
            value: "".into(),
            caret: 0,
            anchor: 0,
            max_length: 1000,
            max_lines: 10,
            enabled: true,
            error: None,
            marks: Vec::new(),
        };
        let files = Widget::Table {
            id: "files".into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "a1".into(),
                cells: vec!["a1".into()],
            }],
            window: None,
            focused: None,
        };
        let note = Widget::Text {
            id: "note".into(),
            text: "Note".into(),
        };
        let quit = Widget::Choice(Choice {
            id: "quit".into(),
            label: "Quit".into(),
            enabled: true,
        });
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![search, message, files, note, quit],
        };
        Document::new("mail".into(), "Mail".into(), root)
            .unwrap()
            .with_action("quit")
            .unwrap()
    }

    /// The mail screen with a focus shortcut on the entry, the area and
    /// the table, and an action's shortcut.
    fn marked() -> Document {
        mail()
            .with_focus_shortcut("search", ctrl('f'))
            .unwrap()
            .with_focus_shortcut(
                "message",
                Shortcut::new(ShortcutKey::Letter('m')).with_alt(),
            )
            .unwrap()
            .with_focus_shortcut("files", ctrl('l'))
            .unwrap()
            .with_shortcut("quit", ctrl('w'))
            .unwrap()
    }

    fn marked_value() -> Value {
        serde_json::from_str(&encode(&marked()).unwrap()).unwrap()
    }

    fn code_and_widget(value: &Value) -> (&'static str, Option<String>) {
        let error = refused(value);
        (error.code(), error.widget_id().map(str::to_owned))
    }

    /// MUI-061 IA-18, IA-18e: focus shortcuts round trip by widget ID, in
    /// their order, apart from the actions' shortcuts, and last.
    #[test]
    fn focus_shortcuts_round_trip_and_match_the_schema() {
        let document = marked();
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["focus_shortcuts"],
            json!({
                "search": {"key": "f", "primary": true},
                "message": {"key": "m", "alt": true},
                "files": {"key": "l", "primary": true}
            })
        );
        assert_eq!(
            value["shortcuts"],
            json!({"quit": {"key": "w", "primary": true}})
        );
        let at = |member: &str| json.find(member).unwrap();
        assert!(at(r#""shortcuts":"#) < at(r#""focus_shortcuts":"#));
        assert!(
            json.ends_with(r#""files":{"key":"l","primary":true}}}"#),
            "{json}"
        );
        assert!(schema_errors(&value).is_empty(), "{json}");
        assert_eq!(
            decode(&json).unwrap().focus_shortcut("files"),
            Some(ctrl('l'))
        );
    }

    /// MUI-061 IA-18: a screen without focus shortcuts writes no member,
    /// and an empty one is refused by shape.
    #[test]
    fn the_member_is_absent_when_there_are_none() {
        let json = encode(&mail()).unwrap();
        assert!(!json.contains("focus_shortcuts"), "{json}");
        assert_eq!(decode(&json).unwrap(), mail());
        let mut value = marked_value();
        value["focus_shortcuts"] = json!({});
        assert_eq!(refused(&value).code(), "json.shape");
        assert!(!schema_errors(&value).is_empty());
        let mut value = marked_value();
        value["focus_shortcuts"]["search"]["primary"] = json!(false);
        assert_eq!(refused(&value).code(), "json.shape");
        assert!(!schema_errors(&value).is_empty());
    }

    /// MUI-061 IA-18, IA-18a, IA-18b, MK-07c-5, IA-12: the decoder refuses
    /// what the builder refuses, with the builder's code.
    #[test]
    fn invalid_focus_shortcuts_are_refused_with_their_code() {
        let mut cases: Vec<(Value, &str, &str)> = Vec::new();
        // No such widget, a widget that takes no focus, an action.
        for widget in ["nowhere", "note", "quit", "body"] {
            let mut value = marked_value();
            value["focus_shortcuts"][widget] = json!({"key": "g", "primary": true});
            cases.push((value, "shortcut.target", widget));
        }
        // A bare letter and Shift+letter act as typing in an entry.
        for shortcut in [
            json!({"key": "m"}),
            json!({"key": "m", "shift": true}),
            json!({"key": "4"}),
            json!({"key": "f7", "shift": true}),
        ] {
            let mut value = marked_value();
            value["focus_shortcuts"]["files"] = shortcut;
            cases.push((value, "shortcut.focus-key", "files"));
        }
        // F6 moves between regions already, and a bare `g` scrolls;
        // Primary+Enter is an action's.
        for shortcut in [json!({"key": "f6", "shift": true}), json!({"key": "g"})] {
            let mut value = marked_value();
            value["focus_shortcuts"]["files"] = shortcut;
            cases.push((value, "shortcut.reserved", "files"));
        }
        let mut value = marked_value();
        value["focus_shortcuts"]["files"] = json!({"key": "enter", "primary": true});
        cases.push((value, "shortcut.key", "files"));
        // One binding across the screen.
        let mut value = marked_value();
        value["focus_shortcuts"]["files"] = json!({"key": "w", "primary": true});
        cases.push((value, "shortcut.duplicate", "files"));
        // Between two focus shortcuts, the one decoded second is named:
        // `serde_json` writes a value's members by name.
        let mut value = marked_value();
        value["focus_shortcuts"]["search"] = json!({"key": "l", "primary": true});
        cases.push((value, "shortcut.duplicate", "search"));
        for (value, code, widget) in cases {
            assert_eq!(
                code_and_widget(&value),
                (code, Some(widget.to_owned())),
                "{value}"
            );
        }
    }

    /// MUI-061 IA-18: at most one focus shortcut per widget; a repeated
    /// member is refused.
    #[test]
    fn a_widget_takes_one_focus_shortcut() {
        let json = encode(&marked()).unwrap();
        let repeated = json.replacen(
            r#""files":{"key":"l","primary":true}"#,
            r#""files":{"key":"l","primary":true},"files":{"key":"k","primary":true}"#,
            1,
        );
        assert_ne!(repeated, json);
        let error = decode(&repeated).unwrap_err();
        assert_eq!(error.code(), "shortcut.target");
        assert_eq!(error.widget_id(), Some("files"));
    }
}

mod regions {
    use super::*;
    use manyui_core::{IntentError, RegionRole, SplitHint, SplitIntent};

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
        Widget::Group {
            id: id.into(),
            label: label.into(),
            children,
        }
    }

    fn text(id: &str) -> Widget {
        Widget::Text {
            id: id.into(),
            text: id.into(),
        }
    }

    /// FileManager's screen without marks: a path bar, places, files and a
    /// preview.
    fn browser() -> Document {
        let path = Widget::TextEntry {
            id: "path".into(),
            label: "Path".into(),
            value: "/home".into(),
            caret: 5,
            max_length: 1024,
            enabled: true,
            error: None,
        };
        let files = Widget::Table {
            id: "file-list".into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "a1".into(),
                cells: vec!["a1".into()],
            }],
            window: None,
            focused: None,
        };
        let root = group(
            "root",
            "",
            vec![
                group("bar", "Location", vec![path]),
                group("places", "Places", vec![text("home")]),
                group("files", "Files", vec![files]),
                group("preview", "Preview", vec![text("details")]),
            ],
        );
        Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_revision(3)
    }

    const ROLES: [(&str, RegionRole); 4] = [
        ("bar", RegionRole::Toolbar),
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
        ("preview", RegionRole::Aside),
    ];

    fn marked() -> Document {
        let places = SplitHint {
            pixels: Some(220),
            cells: Some(24),
            collapsed: false,
        };
        let preview = SplitHint {
            collapsed: true,
            ..SplitHint::default()
        };
        browser()
            .with_regions(&ROLES)
            .unwrap()
            .with_split_hint("places", places)
            .unwrap()
            .with_split_hint("preview", preview)
            .unwrap()
    }

    fn marked_value() -> Value {
        serde_json::from_str(&encode(&marked()).unwrap()).unwrap()
    }

    /// MUI-070 LR-08: two top-level objects at the end, in the order marked.
    #[test]
    fn regions_and_splits_round_trip_and_match_the_schema() {
        let document = marked();
        let json = encode(&document).unwrap();
        let regions = r#","regions":{"bar":{"role":"toolbar"},"places":{"role":"navigation"},"#;
        let main = r#""files":{"role":"main"},"preview":{"role":"aside"}},"#;
        let splits = r#""splits":{"places":{"pixels":220,"cells":24,"collapsed":false},"#;
        let end = r#""preview":{"collapsed":true}}}"#;
        let wire = format!("{regions}{main}{splits}{end}");
        assert!(json.ends_with(&wire), "{json}");
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert!(schema_errors(&value).is_empty(), "{json}");
        // Regions without hints.
        let json = encode(&browser().with_regions(&ROLES).unwrap()).unwrap();
        assert!(!json.contains("splits"), "{json}");
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
    }

    /// LR-02: a document without regions encodes byte-identically.
    #[test]
    fn a_document_without_regions_has_no_new_member() {
        for document in [browser(), everything(), console(), secret_screen()] {
            let json = encode(&document).unwrap();
            assert!(!json.contains("\"regions\""), "{json}");
            assert!(!json.contains("\"splits\""), "{json}");
        }
    }

    #[test]
    fn empty_or_malformed_marks_are_refused_by_shape() {
        let plain: Value = serde_json::from_str(&encode(&browser()).unwrap()).unwrap();
        let cases = [
            ("regions", json!({})),
            ("splits", json!({})),
            ("regions", json!({"files": "main"})),
            ("regions", json!({"files": {"role": "sidebar"}})),
            ("regions", json!({"files": {"role": "main", "width": 1}})),
            ("splits", json!({"places": {"pixels": 220}})),
            (
                "splits",
                json!({"places": {"pixels": 65536, "collapsed": false}}),
            ),
            (
                "splits",
                json!({"places": {"cells": -1, "collapsed": false}}),
            ),
            (
                "splits",
                json!({"places": {"collapsed": false, "percent": 20}}),
            ),
        ];
        for (member, mark) in cases {
            let mut value = plain.clone();
            value[member] = mark;
            assert_eq!(refused(&value).code(), "json.shape", "{value}");
            assert!(!schema_errors(&value).is_empty(), "{value}");
        }
    }

    #[test]
    fn invalid_marks_are_refused_with_their_code() {
        let mut cases: Vec<(Value, &str, &str)> = Vec::new();
        let mut value = marked_value();
        value["regions"]["path"] = json!({"role": "aside"});
        cases.push((value, "region.place", "path"));
        let mut value = marked_value();
        value["regions"].as_object_mut().unwrap().remove("preview");
        cases.push((value, "region.main", "preview"));
        let mut value = marked_value();
        value["regions"]["preview"]["role"] = json!("navigation");
        cases.push((value, "region.duplicate", "preview"));
        let mut value = marked_value();
        value["root"]["children"][3]["label"] = json!("");
        cases.push((value, "region.label", "preview"));
        let mut value = marked_value();
        value["requires_full_view"] = json!(true);
        cases.push((value, "region.full-view", "bar"));
        let secret = json!({"type": "secret_entry", "id": "passphrase", "label": "Passphrase",
                            "length": 0, "cursor": true});
        let mut value = marked_value();
        value["root"]["children"][1]["children"] = json!([secret]);
        cases.push((value, "region.secret", "places"));
        let mut value = marked_value();
        value["splits"]["files"] = json!({"collapsed": false});
        cases.push((value, "split.region", "files"));
        for unit in ["pixels", "cells"] {
            let mut value = marked_value();
            value["splits"]["places"][unit] = json!(0);
            cases.push((value, "split.extent", "places"));
        }
        for (value, code, widget) in cases {
            let error = refused(&value);
            assert_eq!(
                (error.code(), error.widget_id()),
                (code, Some(widget)),
                "{value}"
            );
        }
    }

    #[test]
    fn a_repeated_member_is_refused_not_dropped() {
        let json = encode(&marked()).unwrap();
        for (member, extra, code, widget) in [
            (
                r#""regions":{"#,
                r#""files":{"role":"main"},"#,
                "region.repeated",
                "files",
            ),
            (
                r#""splits":{"#,
                r#""places":{"collapsed":true},"#,
                "split.repeated",
                "places",
            ),
        ] {
            assert!(json.contains(member), "{json}");
            let repeated = json.replacen(member, &format!("{member}{extra}"), 1);
            let error = decode(&repeated).unwrap_err();
            assert_eq!(
                (error.code(), error.widget_id()),
                (code, Some(widget)),
                "{repeated}"
            );
        }
    }

    /// MUI-070 LR-24: F6 and Shift+F6 move between regions on every
    /// screen; Ctrl+F6 stays the platform's.
    #[test]
    fn f6_is_reserved_on_every_screen() {
        let quit = json!({"type": "choice", "id": "quit", "label": "Quit", "enabled": true});
        let root = json!({"type": "group", "id": "g", "label": "", "children": [quit]});
        let mut value = document_with(root);
        value["actions"] = json!(["quit"]);
        for (shortcut, code) in [
            (json!({"key": "f6"}), Some("shortcut.reserved")),
            (
                json!({"key": "f6", "shift": true}),
                Some("shortcut.reserved"),
            ),
            (json!({"key": "f6", "primary": true}), None),
        ] {
            value["shortcuts"] = json!({"quit": shortcut});
            let decoded = decode(&value.to_string());
            assert_eq!(decoded.err().map(|error| error.code()), code, "{value}");
        }
    }

    fn split(revision: Option<u64>, region: &str, pixels: u16) -> Event {
        Event::Split(SplitIntent {
            screen_id: "browser".into(),
            revision,
            region: region.into(),
            pixels,
            collapsed: false,
        })
    }

    #[test]
    fn split_events_round_trip_and_match_the_schema() {
        let schema: Value = serde_json::from_str(INTENT_SCHEMA).unwrap();
        let validator = jsonschema::draft202012::new(&schema).unwrap();
        let collapsed = Event::Split(SplitIntent {
            screen_id: "browser".into(),
            revision: None,
            region: "preview".into(),
            pixels: 1,
            collapsed: true,
        });
        for event in [split(Some(3), "places", 220), collapsed] {
            let json = encode_event(&event).unwrap();
            assert_eq!(decode_event(&json).unwrap(), event, "{json}");
            let value: Value = serde_json::from_str(&json).unwrap();
            let errors: Vec<String> = validator
                .iter_errors(&value)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{json}: {errors:#?}");
        }
        assert_eq!(
            encode_event(&split(Some(3), "places", 220)).unwrap(),
            r#"{"type":"split","version":"manyui-intent/1","screen_id":"browser","revision":3,"region":"places","pixels":220,"collapsed":false}"#
        );
    }

    #[test]
    fn malformed_split_events_are_refused() {
        let event = |rest: &str| {
            format!(r#"{{"type":"split","version":"manyui-intent/1","screen_id":"s",{rest}}}"#)
        };
        for rest in [
            r#""region":"places","pixels":220"#,
            r#""region":"places","pixels":65536,"collapsed":false"#,
            r#""region":"places","pixels":-1,"collapsed":false"#,
            r#""region":"places","pixels":220,"collapsed":false,"cells":24"#,
            r#""pixels":220,"collapsed":false"#,
        ] {
            let json = event(rest);
            let code = decode_event(&json).unwrap_err().code();
            assert_eq!(code, "json.shape", "{json}");
        }
        let rest = r#""revision":9007199254740992,"region":"p","pixels":1,"collapsed":true"#;
        let code = decode_event(&event(rest)).unwrap_err().code();
        assert_eq!(code, "unsafe-integer");
    }

    /// LR-27: checked by the core against the document shown, never stale
    /// for an older revision of the same screen.
    #[test]
    fn a_decoded_split_is_checked_against_the_document_shown() {
        let document = decode(&encode(&marked()).unwrap()).unwrap();
        let check = |event: Event| {
            let json = encode_event(&event).unwrap();
            match decode_event(&json).unwrap() {
                Event::Split(intent) => document.check_split_intent(&intent),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(check(split(Some(3), "places", 220)), Ok(()));
        assert_eq!(check(split(Some(1), "preview", 220)), Ok(()));
        let main = check(split(Some(3), "files", 220));
        assert_eq!(main, Err(IntentError::UnsupportedAction));
        let zero = check(split(Some(3), "places", 0));
        assert_eq!(zero, Err(IntentError::InvalidWidth));
    }
}

/// Column alignments (MUI-071 §7, GV-35).
mod alignments {
    use super::*;

    fn table(columns: Value) -> Value {
        document_with(json!({
            "type": "table", "id": "files", "columns": columns,
            "rows": [{"id": "a", "cells": ["4.2 KB"]}]
        }))
    }

    fn column(align: Align) -> Document {
        let table = Widget::Table {
            id: "files".into(),
            columns: vec![Column {
                header: "Size".into(),
                align,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "a".into(),
                cells: vec!["4.2 KB".into()],
            }],
            window: None,
            focused: None,
        };
        Document::new("s".into(), "T".into(), table).unwrap()
    }

    /// GV-35: each alignment by name, the mark only for `decimal`; start
    /// and end as before.
    #[test]
    fn every_alignment_round_trips_and_matches_the_schema() {
        for (align, wire) in [
            (Align::Start, r#"{"header":"Size","align":"start"}"#),
            (Align::End, r#"{"header":"Size","align":"end"}"#),
            (Align::Center, r#"{"header":"Size","align":"center"}"#),
            (Align::Number, r#"{"header":"Size","align":"number"}"#),
            (
                Align::Decimal(','),
                r#"{"header":"Size","align":"decimal","decimal_mark":","}"#,
            ),
            (
                Align::Decimal('\u{66B}'),
                "{\"header\":\"Size\",\"align\":\"decimal\",\"decimal_mark\":\"\u{66B}\"}",
            ),
            (
                Align::Decimal('\u{B7}'),
                "{\"header\":\"Size\",\"align\":\"decimal\",\"decimal_mark\":\"\u{B7}\"}",
            ),
            (
                Align::Decimal('\u{2019}'),
                "{\"header\":\"Size\",\"align\":\"decimal\",\"decimal_mark\":\"\u{2019}\"}",
            ),
            (
                Align::Decimal('`'),
                r#"{"header":"Size","align":"decimal","decimal_mark":"`"}"#,
            ),
        ] {
            let document = column(align);
            let json = encode(&document).unwrap();
            assert!(json.contains(&format!("\"columns\":[{wire}]")), "{json}");
            assert_eq!(decode(&json).unwrap(), document);
            assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
            let value: Value = serde_json::from_str(&json).unwrap();
            assert!(validator().is_valid(&value), "{json}");
        }
    }

    /// GV-35: a mark missing, given to another alignment, empty or longer
    /// than one character, or one the core refuses (GV-33).
    #[test]
    fn a_wrong_mark_is_refused_with_its_code() {
        for (columns, by_schema) in [
            (json!([{"header": "S", "align": "decimal"}]), true),
            (
                json!([{"header": "S", "align": "end", "decimal_mark": "."}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": ""}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": ".."}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": "0"}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": " "}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": "\u{200F}"}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": "\u{301}"}]),
                true,
            ),
            (
                json!([{"header": "S", "align": "decimal", "decimal_mark": "\u{E000}"}]),
                true,
            ),
        ] {
            let value = table(columns);
            let error = refused(&value);
            assert_eq!(
                (error.code(), error.widget_id()),
                ("column.align", Some("files")),
                "{value}"
            );
            assert_eq!(!validator().is_valid(&value), by_schema, "{value}");
        }
        let value = table(json!([{"header": "S", "align": "middle"}]));
        assert_eq!(refused(&value).code(), "json.shape");
        assert!(!validator().is_valid(&value));
    }

    /// CR-01: a document of start and end columns encodes as before.
    #[test]
    fn start_and_end_columns_have_no_new_member() {
        for document in [everything(), console()] {
            let json = encode(&document).unwrap();
            assert!(!json.contains("decimal_mark"), "{json}");
        }
    }
}

/// Row icons and presentations (MUI-071 GV-02, GV-28).
mod views {
    use super::*;
    use manyui_core::{Icon, Presentation, TreeRow};

    fn schema_errors(value: &Value) -> Vec<String> {
        validator()
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect()
    }

    fn columns() -> Vec<Column> {
        ["Name", "Size"]
            .iter()
            .map(|header| Column {
                header: (*header).into(),
                align: Align::Start,
            })
            .collect()
    }

    /// FileManager's places and files, without marks.
    fn browser() -> Document {
        let places = Widget::Tree {
            id: "places".into(),
            columns: columns(),
            rows: vec![TreeRow {
                id: "home".into(),
                depth: 0,
                expandable: false,
                expanded: false,
                cells: vec!["home".into(), String::new()],
            }],
            window: None,
            ancestors: Vec::new(),
            focused: None,
        };
        let files = Widget::Table {
            id: "files".into(),
            columns: columns(),
            sort: None,
            rows: ["docs", "run", "latest"]
                .iter()
                .map(|id| TableRow {
                    id: (*id).into(),
                    cells: vec![(*id).into(), "1 KB".into()],
                })
                .collect(),
            window: None,
            focused: None,
        };
        let root = Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: vec![
                places,
                files,
                Widget::Text {
                    id: "status".into(),
                    text: "3 files".into(),
                },
            ],
        };
        Document::new("browser".into(), "Home".into(), root).unwrap()
    }

    fn marked(detail: Option<usize>) -> Document {
        browser()
            .with_icons(
                "files",
                &[
                    ("docs", Icon::Folder),
                    ("run", Icon::Executable),
                    ("latest", Icon::Link),
                ],
            )
            .unwrap()
            .with_icon("places", "home", Icon::Home)
            .unwrap()
            .with_presentation("files", Presentation::Grid { detail })
            .unwrap()
    }

    fn marked_value() -> Value {
        serde_json::from_str(&encode(&marked(Some(1))).unwrap()).unwrap()
    }

    /// GV-02, GV-28: two top-level objects at the end, in the order given.
    #[test]
    fn icons_and_presentations_round_trip_and_match_the_schema() {
        for (detail, presentation) in [(Some(1), r#"{"grid":{"detail":1}}"#), (None, r#""grid""#)] {
            let document = marked(detail);
            let json = encode(&document).unwrap();
            let wire = format!(
                r#","icons":{{"files":{{"docs":"folder","run":"executable","latest":"link"}},"places":{{"home":"home"}}}},"presentations":{{"files":{presentation}}}}}"#
            );
            assert!(json.ends_with(&wire), "{json}");
            assert_eq!(decode(&json).unwrap(), document);
            assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
            let value: Value = serde_json::from_str(&json).unwrap();
            assert!(schema_errors(&value).is_empty(), "{json}");
        }
        // Every name of the set.
        let mut value: Value = serde_json::from_str(&encode(&browser()).unwrap()).unwrap();
        for icon in Icon::ALL {
            value["icons"] = json!({"files": {"docs": icon.name()}});
            let decoded = decode(&value.to_string()).unwrap();
            assert_eq!(decoded.icon("files", "docs"), Some(icon));
            assert!(schema_errors(&value).is_empty(), "{value}");
        }
    }

    /// GV-28, CR-01: a document without them encodes byte-identically.
    #[test]
    fn a_document_without_icons_or_presentations_has_no_new_member() {
        for document in [browser(), everything(), console(), secret_screen()] {
            let json = encode(&document).unwrap();
            assert!(!json.contains("\"icons\""), "{json}");
            assert!(!json.contains("\"presentations\""), "{json}");
        }
    }

    #[test]
    fn empty_or_malformed_marks_are_refused_by_shape() {
        let plain: Value = serde_json::from_str(&encode(&browser()).unwrap()).unwrap();
        let cases = [
            ("icons", json!({})),
            ("icons", json!({"files": {}})),
            ("icons", json!({"files": ["docs"]})),
            ("icons", json!({"files": {"docs": 1}})),
            ("icons", json!({"files": {"docs": {"name": "folder"}}})),
            ("presentations", json!({})),
            ("presentations", json!({"files": {}})),
            ("presentations", json!({"files": {"grid": {}}})),
            ("presentations", json!({"files": {"grid": null}})),
            ("presentations", json!({"files": {"grid": {"detail": -1}}})),
            (
                "presentations",
                json!({"files": {"grid": {"detail": 1, "columns": 4}}}),
            ),
            ("presentations", json!({"files": {"cascade": {}}})),
        ];
        for (member, mark) in cases {
            let mut value = plain.clone();
            value[member] = mark;
            assert_eq!(refused(&value).code(), "json.shape", "{value}");
            assert!(!schema_errors(&value).is_empty(), "{value}");
        }
    }

    /// GV-01, GV-02, GV-20: the codes, naming the widget and the item.
    #[test]
    fn invalid_marks_are_refused_with_their_code() {
        let mut cases: Vec<(Value, &str, &str, Option<&str>)> = Vec::new();
        for (widget, item) in [("status", "docs"), ("missing", "docs"), ("files", "home")] {
            let mut value = marked_value();
            value["icons"] = json!({widget: {item: "folder"}});
            cases.push((value, "icon.item", widget, Some(item)));
        }
        let mut value = marked_value();
        value["icons"]["files"]["run"] = json!("padlock");
        cases.push((value, "icon.name", "files", Some("run")));
        let mut value = marked_value();
        value["icons"]["files"]["run"] = json!("Folder");
        cases.push((value, "icon.name", "files", Some("run")));
        for widget in ["places", "status", "root"] {
            let mut value = marked_value();
            value["presentations"] = json!({widget: "grid"});
            cases.push((value, "presentation.widget", widget, None));
        }
        let mut value = marked_value();
        value["presentations"]["files"] = json!({"grid": {"detail": 2}});
        cases.push((value, "presentation.column", "files", None));
        let mut value = marked_value();
        value["presentations"]["files"] = json!("cascade");
        cases.push((value, "presentation.name", "files", None));
        for (value, code, widget, item) in cases {
            let error = refused(&value);
            assert_eq!(
                (error.code(), error.widget_id(), error.item_id()),
                (code, Some(widget), item),
                "{value}"
            );
        }
    }

    #[test]
    fn a_repeated_member_is_refused_not_dropped() {
        let json = encode(&marked(Some(1))).unwrap();
        for (member, extra, code, widget) in [
            (
                r#""icons":{"files":{"#,
                r#""run":"file","#,
                "icon.repeated",
                "files",
            ),
            (
                r#""icons":{"#,
                r#""files":{"run":"file"},"#,
                "icon.repeated",
                "files",
            ),
            (
                r#""presentations":{"#,
                r#""files":"grid","#,
                "presentation.repeated",
                "files",
            ),
        ] {
            assert!(json.contains(member), "{json}");
            let repeated = json.replacen(member, &format!("{member}{extra}"), 1);
            let error = decode(&repeated).unwrap_err();
            assert_eq!(
                (error.code(), error.widget_id()),
                (code, Some(widget)),
                "{repeated}"
            );
        }
    }
}

#[test]
fn safe_whole_matches_fract() {
    // `is_safe_whole` replaces `fract`, which `core` lacks; it must give
    // what the old check gave, so that numbers encode to the same bytes.
    let max = MAX_SAFE_INTEGER as f64;
    let old = |v: f64| v.fract() == 0.0 && v.abs() <= max;
    let mut values = vec![
        0.0,
        -0.0,
        0.5,
        -0.5,
        1.0,
        -1.0,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        1.0 - f64::EPSILON,
        1.0 + f64::EPSILON,
        max,
        -max,
        max - 0.5,
        max + 1.0,
        -(max + 1.0),
        max + 2.0,
        i64::MAX as f64,
        i64::MIN as f64,
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -f64::NAN,
    ];
    let mut bits = 0x9E37_79B9_7F4A_7C15_u64;
    for _ in 0..100_000 {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        values.push(f64::from_bits(bits));
        values.push((bits % 20_000_000_000_000_000) as f64 / 1000.0 - 1e13);
    }
    for v in values {
        assert_eq!(is_safe_whole(v), old(v), "{v:e} ({:#x})", v.to_bits());
    }
}

mod initial_focus;
/// `fixtures/hello.json`, the canonical document integrators copy: a
/// title, a paragraph, a gauge, an option and an action (the choice drawn
/// as a button). Canonical means byte-identical to what `encode` writes,
/// with no trailing newline, so that a decode and encode round trip gives
/// back the same bytes.
mod fixture {
    use super::*;
    use manyui_core::{InstrumentKind, TraitValue};

    const HELLO: &str = include_str!("../fixtures/hello.json");

    fn hello() -> Document {
        let choice = |id: &str, label: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: label.into(),
                enabled: true,
            })
        };
        let root = Widget::Group {
            id: "main".into(),
            label: String::new(),
            children: vec![
                Widget::Text {
                    id: "intro".into(),
                    text: "A small example screen for an instrument panel.".into(),
                },
                Widget::Instrument {
                    id: "pressure".into(),
                    kind: InstrumentKind::Gauge,
                    name: "Pressure".into(),
                    text: "4.2 bar, normal".into(),
                    display: None,
                    ranges: Vec::new(),
                    traits: vec![
                        ("value".into(), TraitValue::Number(4.2)),
                        ("min".into(), TraitValue::Number(0.0)),
                        ("max".into(), TraitValue::Number(10.0)),
                        ("unit".into(), TraitValue::Text("bar".into())),
                    ],
                },
                choice("details", "Show details"),
                choice("start", "Start"),
            ],
        };
        Document::new("hello".into(), "Hello".into(), root)
            .unwrap()
            .with_action("start")
            .unwrap()
    }

    #[test]
    fn the_hello_fixture_is_what_encode_writes() {
        let document = hello();
        assert_eq!(encode(&document).unwrap(), HELLO);
        let decoded = decode(HELLO).unwrap();
        assert_eq!(decoded, document);
        assert_eq!(encode(&decoded).unwrap(), HELLO);
        let value: Value = serde_json::from_str(HELLO).unwrap();
        let errors: Vec<String> = validator()
            .iter_errors(&value)
            .map(|error| error.to_string())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
    }
}

mod depth {
    use super::*;
    use manyui_core::{CaretMove, EntryIntent, TextEdit};

    /// How deep `value` nests, each array and object one level.
    fn nesting(value: &Value) -> usize {
        match value {
            Value::Array(items) => 1 + items.iter().map(nesting).max().unwrap_or(0),
            Value::Object(members) => 1 + members.values().map(nesting).max().unwrap_or(0),
            _ => 0,
        }
    }

    /// `levels` arrays, one in the other.
    fn arrays(levels: usize) -> Value {
        (1..levels).fold(json!([]), |inner, _| json!([inner]))
    }

    /// The deepest an instance of the schema's `node` nests, each array
    /// and object one level, with the rules the schema cannot say: groups
    /// at most `groups` more deep, and the widgets of `refused` types left
    /// out. `None` when nothing valid has that shape. Panics on a shape
    /// without a bound, a recursive one included: `calls` is how deep the
    /// walk is.
    fn schema_depth(
        defs: &Value,
        node: &Value,
        groups: usize,
        refused: &[&str],
        calls: usize,
    ) -> Option<usize> {
        assert!(node.is_object(), "unbounded: {node}");
        assert!(calls < 1_000, "recursive without a bound: {node}");
        let calls = calls + 1;
        if let Some(name) = node["$ref"].as_str() {
            let name = name.trim_start_matches("#/$defs/");
            return schema_depth(defs, &defs[name], groups, refused, calls);
        }
        if let Some(alternatives) = node["oneOf"].as_array().or(node["anyOf"].as_array()) {
            return alternatives
                .iter()
                .filter_map(|node| schema_depth(defs, node, groups, refused, calls))
                .max();
        }
        let types: Vec<&str> = match &node["type"] {
            Value::String(name) => vec![name.as_str()],
            Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
            _ if node.get("const").is_some() || node.get("enum").is_some() => vec!["string"],
            _ => panic!("no type: {node}"),
        };
        types
            .into_iter()
            .filter_map(|name| match name {
                "object" => {
                    let mut groups = groups;
                    if let Some(kind) = node["properties"]["type"]["const"].as_str() {
                        if refused.contains(&kind) || (kind == "group" && groups == 0) {
                            return None;
                        }
                        groups -= usize::from(kind == "group");
                    }
                    let extra = &node["additionalProperties"];
                    assert!(!extra.is_null(), "unbounded object: {node}");
                    let inner = node["properties"]
                        .as_object()
                        .into_iter()
                        .flat_map(|members| members.values())
                        .chain(extra.is_object().then_some(extra))
                        .filter_map(|node| schema_depth(defs, node, groups, refused, calls))
                        .max();
                    Some(1 + inner.unwrap_or(0))
                }
                "array" => {
                    let items = &node["items"];
                    assert!(
                        items.is_object() || node["prefixItems"].is_array(),
                        "unbounded array: {node}"
                    );
                    let inner = node["prefixItems"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .chain(items.is_object().then_some(items))
                        .filter_map(|node| schema_depth(defs, node, groups, refused, calls))
                        .max();
                    Some(1 + inner.unwrap_or(0))
                }
                _ => Some(0),
            })
            .max()
    }

    /// The core refuses these widgets in the footer, in its groups too.
    const NOT_IN_FOOTER: &[&str] = &[
        "slot",
        "choice",
        "tree",
        "table",
        "tiles",
        "link",
        "filter",
        "pager",
        "untrusted",
        "drawing",
        "instrument",
        "text_area",
    ];

    #[test]
    fn the_schema_and_the_core_rules_give_max_json_depth() {
        let schema: Value = serde_json::from_str(SCHEMA).unwrap();
        let defs = &schema["$defs"];
        let member = |name: &str, refused: &[&str]| {
            1 + schema_depth(defs, &schema["properties"][name], GROUP_DEPTH, refused, 0).unwrap()
        };
        let members = schema["properties"].as_object().unwrap();
        let deepest = members
            .keys()
            .map(|name| match name.as_str() {
                "footer" => member(name, NOT_IN_FOOTER),
                _ => member(name, &["slot"]),
            })
            .max()
            .unwrap();
        assert_eq!(deepest, MAX_JSON_DEPTH);
        assert_eq!(member("root", &["slot"]), MAX_JSON_DEPTH);
        // A drawing makes the root that deep: without it, one level less.
        assert_eq!(member("root", &["slot", "drawing"]), MAX_JSON_DEPTH - 1);
        // An instrument: its object, `traits`, then its arrays.
        let shallow = ["slot", "drawing", "tree", "table", "tiles"];
        assert_eq!(
            member("root", &shallow),
            1 + 2 * GROUP_DEPTH + 2 + manyui_core::MAX_TRAIT_DEPTH
        );
        assert_eq!(member("footer", NOT_IN_FOOTER), MAX_JSON_DEPTH - 2);
        assert_eq!(member("item_commands", &[]), 5);
        // The schema alone would let a footer hold a drawing in 32 groups.
        assert_eq!(member("footer", &["slot"]), MAX_JSON_DEPTH + 1);

        let schema: Value = serde_json::from_str(INTENT_SCHEMA).unwrap();
        let depth = schema_depth(&schema["$defs"], &schema, 0, &[], 0);
        assert_eq!(depth, Some(MAX_INTENT_DEPTH));
    }

    #[test]
    fn a_trait_nests_at_most_max_trait_depth_arrays() {
        assert_eq!(manyui_core::MAX_TRAIT_DEPTH, 1);
        let tank = |markers: Value| {
            document_with(json!({
                "type": "instrument", "id": "tank", "kind": "tank", "name": "Tank",
                "text": "half full", "traits": {"markers": markers}
            }))
        };
        let flat = tank(json!([0.25, 0.5]));
        assert!(validator().is_valid(&flat));
        assert!(decode(&flat.to_string()).is_ok());
        // An array in an array: refused by the schema, and by the core
        // whatever the contract's type, as `instrument.value`.
        for markers in [json!([[0.25], 0.5]), arrays(MAX_JSON_DEPTH - 5)] {
            let value = tank(markers);
            assert!(nesting(&value) <= MAX_JSON_DEPTH);
            assert!(!validator().is_valid(&value));
            let error = refused(&value);
            assert_eq!(
                (error.code(), error.trait_name()),
                ("instrument.value", Some("markers"))
            );
        }
    }

    /// A drawing in the innermost of `GROUP_DEPTH` nested groups.
    fn deepest() -> Document {
        let mut widget = Widget::Drawing {
            id: "pad".into(),
            name: "Pad".into(),
            text: "1 stroke".into(),
            strokes: vec![Stroke {
                points: vec![StrokePoint {
                    x: 0.5,
                    y: 0.25,
                    width: 1.0,
                }],
            }],
        };
        for level in (1..=GROUP_DEPTH).rev() {
            widget = Widget::Group {
                id: format!("g{level}"),
                label: String::new(),
                children: vec![widget],
            };
        }
        Document::new("deep".into(), "Deep".into(), widget).unwrap()
    }

    #[test]
    fn the_deepest_valid_document_is_max_json_depth_deep_and_decodes() {
        assert_eq!(MAX_JSON_DEPTH, 70);
        let document = deepest();
        let json = encode(&document).unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(nesting(&value), MAX_JSON_DEPTH);
        assert!(validator().is_valid(&value));
        assert_eq!(check_depth(json.as_bytes()), Ok(()));
        assert_eq!(decode(&json).unwrap(), document);
        // One level deeper, a point's coordinate in an array: refused by
        // depth, before its shape.
        let deeper = json.replace("[0.5,0.25,1.0]", "[[0.5],0.25,1.0]");
        assert_ne!(deeper, json);
        let error = decode(&deeper).unwrap_err();
        assert_eq!(error.code(), "json.depth");
        assert_eq!(error.widget_id(), None);
    }

    #[test]
    fn one_level_too_deep_is_refused_in_groups_and_unknown_members() {
        // Groups alone: the innermost group's empty children one level too
        // deep, before the groups are counted (`too-deep`).
        let mut groups = json!({"type": "group", "id": "g", "label": "", "children": []});
        // 35 groups: the innermost at 2 × 35, its children at 71.
        for level in 1..MAX_JSON_DEPTH / 2 {
            groups = json!({"type": "group", "id": format!("g{level}"), "label": "", "children": [groups]});
        }
        let value = document_with(groups);
        assert_eq!(nesting(&value), MAX_JSON_DEPTH + 1);
        let error = refused(&value);
        assert_eq!(error.code(), "json.depth");
        assert_eq!(error.position().map(|(line, _)| line), Some(1));
        // The deepest root in the footer instead, one level deeper, where a
        // drawing is refused anyway (`drawing-in-footer`).
        let text = json!({"type": "text", "id": "t", "text": "x"});
        let mut value: Value = serde_json::from_str(&encode(&deepest()).unwrap()).unwrap();
        value["footer"] = json!([value["root"].take()]);
        value["root"] = text.clone();
        assert_eq!(nesting(&value), MAX_JSON_DEPTH + 1);
        assert_eq!(refused(&value).code(), "json.depth");

        // An unknown member of the document, then of a widget: refused by
        // shape within the depth, by depth beyond it.
        for levels in [MAX_JSON_DEPTH - 1, MAX_JSON_DEPTH] {
            let mut value = document_with(text.clone());
            value["extra"] = arrays(levels);
            assert_eq!(nesting(&value), levels + 1);
            let code = if levels < MAX_JSON_DEPTH {
                "json.shape"
            } else {
                "json.depth"
            };
            assert_eq!(refused(&value).code(), code);
            let mut value = document_with(text.clone());
            value["root"]["extra"] = arrays(levels - 1);
            assert_eq!(nesting(&value), levels + 1);
            assert_eq!(refused(&value).code(), code);
        }
    }

    #[test]
    fn brackets_in_strings_and_escaped_quotes_are_not_counted() {
        assert_eq!(check_depth_within(br#"["[[[{{{"]"#, 1), Ok(()));
        assert_eq!(check_depth_within(br#"["\"[[[", "]]"]"#, 1), Ok(()));
        assert_eq!(
            check_depth_within(br#"{"[": "\u005b", "\"{": "{"}"#, 1),
            Ok(())
        );
        assert_eq!(
            check_depth_within("[\"é[\\\"\", \"日本[\"]".as_bytes(), 1),
            Ok(())
        );
        // A closer too many is left to the parser.
        assert_eq!(check_depth_within(b"]]]][", 1), Ok(()));
        // An escaped backslash ends the escape: the quote closes the string.
        let error = check_depth_within(br#"["\\", []]"#, 1).unwrap_err();
        assert_eq!(
            (error.code(), error.position()),
            ("json.depth", Some((1, 8)))
        );
        let error = check_depth_within(br#"["\\\"", []]"#, 1).unwrap_err();
        assert_eq!(error.position(), Some((1, 10)));
        // Lines as serde_json counts them, a line feed in a string too.
        let error = check_depth_within(b"[\"a\nb\",\n  [1]]", 1).unwrap_err();
        assert_eq!(error.position(), Some((3, 3)));
        assert_eq!(check_depth_within(b"[[]]", 2), Ok(()));
        assert_eq!(
            check_depth_within(b"{\"a\": [{}]}", 2)
                .unwrap_err()
                .position(),
            Some((1, 8))
        );

        // A document whose texts hold far more brackets than the depth.
        let text = "[{\"]}\\".repeat(200);
        let document = Document::new(
            "s".into(),
            text.clone(),
            Widget::Text {
                id: "t".into(),
                text: format!("\\\"{text}"),
            },
        )
        .unwrap();
        let json = encode(&document).unwrap();
        assert!(json.matches('[').count() > MAX_JSON_DEPTH);
        assert_eq!(decode(&json).unwrap(), document);
    }

    #[test]
    fn a_firmware_may_check_a_lower_depth_of_its_own() {
        let json = encode(&deepest()).unwrap();
        assert_eq!(check_depth_within(json.as_bytes(), MAX_JSON_DEPTH), Ok(()));
        assert!(decode(&json).is_ok());
        // At 40 levels, the valid document is refused at its 41st: the
        // `children` array of the 20th group (2 × 20 + 1).
        let children = "\"children\":";
        let (index, _) = json.match_indices(children).nth(19).unwrap();
        let error = check_depth_within(json.as_bytes(), 40).unwrap_err();
        assert_eq!(error.code(), "json.depth");
        assert_eq!(error.position(), Some((1, index + children.len() + 1)));
        assert_eq!(json.as_bytes()[index + children.len()], b'[');
        assert_eq!(error.widget_id(), None);
        // Not clamped: 0 refuses any array or object, and more than
        // `MAX_JSON_DEPTH` lets through what `decode` still refuses.
        assert_eq!(
            check_depth_within(b"  {}", 0).unwrap_err().position(),
            Some((1, 3))
        );
        assert_eq!(check_depth_within(b"1", 0), Ok(()));
        let deeper = document_with(arrays(MAX_JSON_DEPTH));
        let deeper = deeper.to_string();
        assert_eq!(
            check_depth_within(deeper.as_bytes(), MAX_JSON_DEPTH + 1),
            Ok(())
        );
        assert_eq!(decode(&deeper).unwrap_err().code(), "json.depth");
        // The public checks are this scan at their depth.
        for input in [json.as_str(), "[[[[]]]]", "{\"a\": [[]]}"] {
            let input = input.as_bytes();
            assert_eq!(
                check_depth(input),
                check_depth_within(input, MAX_JSON_DEPTH)
            );
            assert_eq!(
                check_intent_depth(input),
                check_depth_within(input, MAX_INTENT_DEPTH)
            );
        }
    }

    #[test]
    fn very_deep_input_is_refused_quickly_without_overflow() {
        let inputs = [
            "[".repeat(10_000),
            "{\"a\":".repeat(10_000),
            format!("{}{}", "[".repeat(10_000), "]".repeat(10_000)),
        ];
        // A small stack: serde's recursion to its own limit of 128 would
        // need more in a debug build; the scan needs none.
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let start = std::time::Instant::now();
                for input in &inputs {
                    let error = decode(input).unwrap_err();
                    assert_eq!(error.code(), "json.depth");
                    assert_eq!(error.position().unwrap().0, 1);
                    let error = decode_event(input).unwrap_err();
                    assert_eq!(error.code(), "json.depth");
                    assert_eq!(
                        check_depth(input.as_bytes()),
                        Err(decode(input).unwrap_err())
                    );
                }
                assert!(start.elapsed() < std::time::Duration::from_secs(1));
            })
            .unwrap()
            .join()
            .unwrap();
        // Within a string, the same brackets are text.
        let value = document_with(json!({"type": "text", "id": "t", "text": "[".repeat(10_000)}));
        assert!(decode(&value.to_string()).is_ok());
    }

    #[test]
    fn an_event_deeper_than_max_intent_depth_is_refused() {
        assert_eq!(MAX_INTENT_DEPTH, 3);
        let event = Event::Entry(EntryIntent {
            screen_id: "s".into(),
            revision: Some(1),
            widget: "name".into(),
            edit: TextEdit::Caret(CaretMove::To(3)),
        });
        let json = encode_event(&event).unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(nesting(&value), MAX_INTENT_DEPTH);
        assert_eq!(check_intent_depth(json.as_bytes()), Ok(()));
        assert_eq!(decode_event(&json).unwrap(), event);
        // One level deeper, in the edit or in an unknown member.
        let deeper = json.replace("{\"to\":3}", "{\"to\":[3]}");
        assert_ne!(deeper, json);
        assert_eq!(decode_event(&deeper).unwrap_err().code(), "json.depth");
        for levels in [MAX_INTENT_DEPTH - 1, MAX_INTENT_DEPTH] {
            let mut value = value.clone();
            value["extra"] = arrays(levels);
            let code = if levels < MAX_INTENT_DEPTH {
                "json.shape"
            } else {
                "json.depth"
            };
            assert_eq!(decode_event(&value.to_string()).unwrap_err().code(), code);
        }
        // A document's depth is not an event's.
        let document = encode(&deepest()).unwrap();
        assert_eq!(check_depth(document.as_bytes()), Ok(()));
        assert_eq!(
            check_intent_depth(document.as_bytes()).unwrap_err().code(),
            "json.depth"
        );
    }
}
