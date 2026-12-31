// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The initial focus in `manyui-document/1` (MUI-075 IF-09, IF-30).
use super::*;
use manyui_core::{RegionRole, SplitHint};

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

fn table(id: &str, rows: &[&str]) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: rows
            .iter()
            .map(|row| TableRow {
                id: (*row).into(),
                cells: vec![(*row).into()],
            })
            .collect(),
        window: None,
        focused: rows.first().map(|row| (*row).into()),
    }
}

/// FileManager's browser (MUI-075 §1): the places and the files, a path
/// bar and a disabled choice.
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
    let open = Widget::Choice(Choice {
        id: "open".into(),
        label: "Open".into(),
        enabled: false,
    });
    let root = group(
        "root",
        "",
        vec![
            group("bar", "Location", vec![path]),
            group(
                "places",
                "Places",
                vec![table("place-list", &["home", "server"])],
            ),
            group("files", "Files", vec![table("file-list", &["a1"]), open]),
        ],
    );
    let roles = [
        ("bar", RegionRole::Toolbar),
        ("places", RegionRole::Navigation),
        ("files", RegionRole::Main),
    ];
    Document::new("browser-2".into(), "Home".into(), root)
        .unwrap()
        .with_revision(1)
        .with_regions(&roles)
        .unwrap()
}

fn marked() -> Document {
    let places = SplitHint {
        cells: Some(24),
        ..SplitHint::default()
    };
    browser()
        .with_split_hint("places", places)
        .unwrap()
        .with_initial_focus("place-list")
        .unwrap()
}

/// IF-09: a top-level `"initial_focus"` at the end, read back to the same
/// document and written back to the same bytes, matching the schema.
#[test]
fn the_mark_round_trips_and_matches_the_schema() {
    let document = marked();
    let json = encode(&document).unwrap();
    assert!(
        json.ends_with(
            r#""splits":{"places":{"cells":24,"collapsed":false}},"initial_focus":"place-list"}"#
        ),
        "{json}"
    );
    let decoded = decode(&json).unwrap();
    assert_eq!(decoded, document);
    assert_eq!(decoded.initial_focus(), Some("place-list"));
    assert_eq!(encode(&decoded).unwrap(), json);
    let value: Value = serde_json::from_str(&json).unwrap();
    assert!(schema_errors(&value).is_empty(), "{json}");
    // On a screen without regions, on a text entry, and on a choice.
    let root = group(
        "root",
        "",
        vec![
            Widget::Choice(Choice {
                id: "back".into(),
                label: "Back".into(),
                enabled: true,
            }),
            Widget::Choice(Choice {
                id: "erase".into(),
                label: "Erase".into(),
                enabled: true,
            }),
        ],
    );
    let question = Document::new("erase".into(), "Erase?".into(), root)
        .unwrap()
        .with_initial_focus("back")
        .unwrap();
    for document in [question, browser().with_initial_focus("path").unwrap()] {
        let json = encode(&document).unwrap();
        assert_eq!(decode(&json).unwrap(), document);
        assert_eq!(encode(&decode(&json).unwrap()).unwrap(), json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert!(schema_errors(&value).is_empty(), "{json}");
    }
}

/// IF-02: a document without the mark encodes byte-identically: no new
/// member.
#[test]
fn a_document_without_the_mark_has_no_new_member() {
    let plain = Document::new(
        "s".into(),
        "Disks".into(),
        Widget::Text {
            id: "t".into(),
            text: "Ready".into(),
        },
    )
    .unwrap();
    assert_eq!(
        encode(&plain).unwrap(),
        r#"{"version":"manyui-document/1","screen_id":"s","title":"Disks","root":{"type":"text","id":"t","text":"Ready"}}"#
    );
    for document in [browser(), everything(), console(), secret_screen()] {
        let json = encode(&document).unwrap();
        assert!(!json.contains("initial_focus"), "{json}");
        assert_eq!(decode(&json).unwrap().initial_focus(), None);
    }
}

/// IF-09: an empty string or a non-string, `null` included, is refused by
/// shape, by the decoder and by the schema.
#[test]
fn an_empty_or_non_string_mark_is_refused_by_shape() {
    let plain: Value = serde_json::from_str(&encode(&browser()).unwrap()).unwrap();
    for mark in [
        json!(""),
        json!(null),
        json!(5),
        json!(["place-list"]),
        json!({"widget": "place-list"}),
    ] {
        let mut value = plain.clone();
        value["initial_focus"] = mark;
        assert_eq!(refused(&value).code(), "json.shape", "{value}");
        assert!(!schema_errors(&value).is_empty(), "{value}");
    }
}

/// IF-04, IF-05, IF-06a: the core's refusals, by code and widget ID.
#[test]
fn an_invalid_mark_is_refused_with_its_code() {
    let mut cases: Vec<(Value, &str, String)> = Vec::new();
    for id in ["nowhere", "places", "root"] {
        let mut value: Value = serde_json::from_str(&encode(&marked()).unwrap()).unwrap();
        value["initial_focus"] = json!(id);
        cases.push((value, "initial-focus.widget", id.to_owned()));
    }
    let mut value: Value = serde_json::from_str(&encode(&marked()).unwrap()).unwrap();
    value["initial_focus"] = json!("open");
    cases.push((value, "initial-focus.disabled", "open".to_owned()));
    // The person collapsed the places (LR-31).
    let mut value: Value = serde_json::from_str(&encode(&marked()).unwrap()).unwrap();
    value["splits"]["places"]["collapsed"] = json!(true);
    cases.push((value, "initial-focus.collapsed", "place-list".to_owned()));
    // A secret entry, in the footer here, is no zone yet (MUI-073).
    let mut value: Value = serde_json::from_str(&encode(&secret_screen()).unwrap()).unwrap();
    value["initial_focus"] = json!("field");
    cases.push((value, "initial-focus.widget", "field".to_owned()));
    for (value, code, widget) in cases {
        // Well formed by the schema, invalid as a document.
        assert!(schema_errors(&value).is_empty(), "{value}");
        let error = refused(&value);
        assert_eq!(
            (error.code(), error.widget_id()),
            (code, Some(widget.as_str())),
            "{value}"
        );
    }
}

/// The mark is applied once every widget, region and split hint is in
/// place: written before them, it is read the same.
#[test]
fn the_mark_is_read_wherever_it_is_written() {
    let json = encode(&marked()).unwrap();
    let moved = json
        .replace(r#","initial_focus":"place-list""#, "")
        .replacen(
            r#""version":"manyui-document/1","#,
            r#""initial_focus":"place-list","version":"manyui-document/1","#,
            1,
        );
    assert_ne!(moved, json);
    assert_eq!(decode(&moved).unwrap(), marked());
}

/// The schema lists the new codes.
#[test]
fn the_schema_lists_the_codes() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let description = schema["description"].as_str().unwrap();
    for code in [
        "initial-focus.widget",
        "initial-focus.disabled",
        "initial-focus.collapsed",
        "initial-focus.invalid",
    ] {
        assert!(description.contains(code), "{code}");
    }
    assert_eq!(schema["properties"]["initial_focus"]["type"], "string");
}
