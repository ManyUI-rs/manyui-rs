// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! TP-15: `Values::from_toml` reads each parameter by its type, refuses
//! by name what `fill` refuses, and refuses what TOML has and
//! `manyui-document/1` lacks.

use manyui_template::{ParamType, Place, Template, TemplateError, Values, MAX_TEMPLATE_BYTES};
use serde_json::json;

/// One parameter of each type: `title` text, `lang` and `focused`
/// optional texts, `done` integer, `total` optional integer, `enabled`
/// boolean, `rows` a required member, `window` an optional one, `extra`
/// a list of widgets, `note` a whole widget, `level` an instrument's
/// traits, which take floats.
const TEMPLATE: &str = r#"
format = "manyui-template/1"
screen_id = "s"
title = { param = "title" }
lang = { param = "lang" }

[[widget]]
type = "group"
id = "main"
label = ""

[[widget]]
in = "main"
type = "table"
id = "items"
columns = [{ header = "Name", align = "start" }]
rows = { param = "rows" }
window = { param = "window" }
focused = { param = "focused" }

[[widget]]
in = "main"
type = "progress"
id = "copy"
label = "Copying"
done = { param = "done" }
total = { param = "total" }

[[widget]]
in = "main"
type = "choice"
id = "go"
label = "Go"
enabled = { param = "enabled" }

[[widget]]
in = "main"
type = "group"
id = "extra"
label = ""
children = { param = "extra" }

[[widget]]
in = "main"
param = "note"

[[widget]]
in = "main"
type = "instrument"
id = "level"
kind = "gauge"
name = "Level"
text = { param = "level_text" }
traits = { param = "level" }
"#;

/// Valid values, by key, in TOML.
const VALID: &[(&str, &str)] = &[
    ("title", "\"Copy\""),
    ("lang", "{ absent = true }"),
    ("rows", "[{ id = \"a\", cells = [\"A\"] }]"),
    ("window", "{ absent = true }"),
    ("focused", "\"a\""),
    ("done", "3"),
    ("total", "{ absent = true }"),
    ("enabled", "true"),
    ("extra", "[]"),
    (
        "note",
        "{ type = \"text\", id = \"note\", text = \"Hello\" }",
    ),
    ("level_text", "\"4.2 bar\""),
    ("level", "{ value = 4.2, max = 10 }"),
];

fn template() -> Template {
    Template::load(TEMPLATE).expect("the template loads")
}

/// The valid values with `key` given `value` instead, or left out when
/// `value` is `None`, and nothing else changed.
fn toml_with(key: &str, value: Option<&str>) -> String {
    let mut source = String::new();
    for (name, valid) in VALID {
        let value = if *name == key { value } else { Some(*valid) };
        if let Some(value) = value {
            source += &format!("{name} = {value}\n");
        }
    }
    source
}

fn valid_toml() -> String {
    toml_with("", None)
}

type Give = Box<dyn Fn(Values) -> Values>;

fn give(f: impl Fn(Values) -> Values + 'static) -> Give {
    Box::new(f)
}

/// The same values as `valid_toml`, built in code, but `skip`.
fn built_without(skip: &str) -> Values {
    let parts: [(&str, Give); 12] = [
        ("title", give(|v| v.text("title", "Copy"))),
        ("lang", give(|v| v.absent("lang"))),
        (
            "rows",
            give(|v| v.json("rows", json!([{ "id": "a", "cells": ["A"] }]))),
        ),
        ("window", give(|v| v.absent("window"))),
        ("focused", give(|v| v.text("focused", "a"))),
        ("done", give(|v| v.integer("done", 3))),
        ("total", give(|v| v.absent("total"))),
        ("enabled", give(|v| v.boolean("enabled", true))),
        ("extra", give(|v| v.json("extra", json!([])))),
        (
            "note",
            give(|v| {
                v.json(
                    "note",
                    json!({ "type": "text", "id": "note", "text": "Hello" }),
                )
            }),
        ),
        ("level_text", give(|v| v.text("level_text", "4.2 bar"))),
        (
            "level",
            give(|v| v.json("level", json!({ "value": 4.2, "max": 10 }))),
        ),
    ];
    parts
        .into_iter()
        .filter(|(name, _)| *name != skip)
        .fold(Values::new(), |values, (_, add)| add(values))
}

fn read_error(source: &str) -> TemplateError {
    Values::from_toml(&template(), source).expect_err("the values should be refused")
}

fn wrong_type(name: &str, expected: ParamType) -> TemplateError {
    TemplateError::ParameterType {
        name: name.to_owned(),
        expected,
    }
}

const TABLE_ROWS: ParamType = ParamType::Structured {
    member: "table.rows",
};

#[test]
fn values_read_from_toml_fill_as_the_same_values_built_in_code() {
    let template = template();
    let read = Values::from_toml(&template, &valid_toml()).expect("the values are read");
    let filled = template.fill(&read).expect("filled from TOML");
    let built = template.fill(&built_without("")).expect("filled from code");
    assert_eq!(filled, built);
}

#[test]
fn the_host_sets_the_revision_after_reading() {
    let template = template();
    let values = Values::from_toml(&template, &valid_toml()).expect("read");
    let document = template.fill(&values.revision(7)).expect("filled");
    assert_eq!(document.revision(), Some(7));
}

#[test]
fn a_revision_key_is_refused_by_name() {
    let source = format!("{}revision = 3\n", valid_toml());
    assert_eq!(read_error(&source), TemplateError::ValuesRevision);
}

#[test]
fn the_source_is_bounded_as_a_template_is() {
    let source = format!("# {}\n", "x".repeat(MAX_TEMPLATE_BYTES));
    assert_eq!(read_error(&source), TemplateError::ValuesTooLarge);
}

#[test]
fn a_syntax_error_has_its_line_and_column() {
    let source = "title = \"Copy\"\ndone = = 3\n";
    match read_error(source) {
        TemplateError::Syntax {
            position: Some((line, _)),
            ..
        } => assert_eq!(line, 2),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unknown_name_is_refused_first_in_key_order() {
    let source = format!("{}zz = 1\naa = 2\n", valid_toml());
    assert_eq!(
        read_error(&source),
        TemplateError::UnknownParameter {
            name: "aa".to_owned()
        }
    );
}

#[test]
fn a_missing_parameter_is_refused_by_name() {
    assert_eq!(
        read_error(&toml_with("done", None)),
        TemplateError::MissingParameter {
            name: "done".to_owned()
        }
    );
}

#[test]
fn a_wrong_type_is_refused_by_name() {
    for (key, value, expected) in [
        ("title", "1", ParamType::Text),
        ("focused", "true", ParamType::OptionalText),
        ("done", "\"3\"", ParamType::Integer),
        ("done", "-1", ParamType::Integer),
        ("total", "\"ten\"", ParamType::OptionalInteger),
        ("enabled", "\"yes\"", ParamType::Boolean),
        ("rows", "\"a\"", TABLE_ROWS),
        ("note", "[]", ParamType::Widget),
        ("extra", "{ type = \"text\" }", ParamType::Widgets),
    ] {
        assert_eq!(
            read_error(&toml_with(key, Some(value))),
            wrong_type(key, expected),
            "{key} = {value}"
        );
    }
}

#[test]
fn refusals_never_quote_the_value() {
    let error = read_error(&toml_with("done", Some("\"secret-value-42\"")));
    assert!(!error.to_string().contains("secret-value-42"));
    assert!(!format!("{error:?}").contains("secret-value-42"));
}

#[test]
fn from_toml_refuses_what_fill_refuses_alike() {
    let template = template();
    // An unknown name.
    let unknown_toml = read_error(&format!("{}colour = \"red\"\n", valid_toml()));
    let unknown_fill = template
        .fill(&built_without("").text("colour", "red"))
        .expect_err("fill refuses it");
    assert_eq!(unknown_toml, unknown_fill);
    // A missing parameter.
    let missing_toml = read_error(&toml_with("done", None));
    let missing_fill = template
        .fill(&built_without("done"))
        .expect_err("fill refuses it");
    assert_eq!(missing_toml, missing_fill);
    // A wrong type.
    let wrong_toml = read_error(&toml_with("done", Some("\"3\"")));
    let wrong_fill = template
        .fill(&built_without("done").text("done", "3"))
        .expect_err("fill refuses it");
    assert_eq!(wrong_toml, wrong_fill);
    // Nothing for a required parameter.
    let absent_toml = read_error(&toml_with("title", Some("{ absent = true }")));
    let absent_fill = template
        .fill(&built_without("title").absent("title"))
        .expect_err("fill refuses it");
    assert_eq!(absent_toml, absent_fill);
}

#[test]
fn the_absent_marker_fills_only_a_key_that_may_be_absent() {
    // `lang`, `window`, `total` are absent in the valid values; `focused`
    // may be too.
    let template = template();
    let values = Values::from_toml(&template, &toml_with("focused", Some("{ absent = true }")))
        .expect("an optional text may be absent");
    let _filled = template.fill(&values).expect("filled");
    // Always the marker, never data, whatever the type: refused where the
    // key may not be absent, a structured member or a widget included.
    for (key, expected) in [
        ("title", ParamType::Text),
        ("done", ParamType::Integer),
        ("enabled", ParamType::Boolean),
        ("rows", TABLE_ROWS),
        ("level", ParamType::Structured { member: "traits" }),
        ("note", ParamType::Widget),
        ("extra", ParamType::Widgets),
    ] {
        assert_eq!(
            read_error(&toml_with(key, Some("{ absent = true }"))),
            wrong_type(key, expected),
            "{key}"
        );
    }
}

#[test]
fn the_absent_marker_is_exactly_one_key() {
    let template = template();
    // Another table is data, which the document then checks and refuses.
    for (key, value) in [
        ("window", "{ absent = true, offset = 0 }"),
        ("window", "{ absent = false }"),
        ("note", "{ absent = \"true\" }"),
    ] {
        let values = Values::from_toml(&template, &toml_with(key, Some(value)))
            .unwrap_or_else(|error| panic!("{key} = {value}: {error}"));
        let refused = template.fill(&values).expect_err("the document refuses it");
        assert!(
            matches!(refused, TemplateError::Document(_)),
            "{key} = {value}: {refused:?}"
        );
    }
    // Inside a value, where nothing may be absent, the marker is refused.
    assert_eq!(
        read_error(&toml_with("rows", Some("[{ absent = true }]"))),
        wrong_type("rows", TABLE_ROWS)
    );
}

#[test]
fn toml_only_values_are_refused_by_name() {
    for (key, value, expected) in [
        ("focused", "2027-01-09", ParamType::OptionalText),
        ("done", "1979-05-27T07:32:00Z", ParamType::Integer),
        ("rows", "[{ id = \"a\", cells = [2027-01-09] }]", TABLE_ROWS),
        ("done", "3.0", ParamType::Integer),
        ("title", "1.5", ParamType::Text),
        (
            "window",
            "{ offset = 0.0, total = 1 }",
            ParamType::Structured { member: "window" },
        ),
        (
            "level",
            "{ value = nan }",
            ParamType::Structured { member: "traits" },
        ),
        (
            "level",
            "{ value = inf }",
            ParamType::Structured { member: "traits" },
        ),
    ] {
        assert_eq!(
            read_error(&toml_with(key, Some(value))),
            wrong_type(key, expected),
            "{key} = {value}"
        );
    }
}

#[test]
fn floats_are_read_where_the_key_takes_them() {
    let template = template();
    let values = Values::from_toml(&template, &toml_with("level", Some("{ value = 0.5 }")))
        .expect("traits take floats");
    let _filled = template.fill(&values).expect("filled");
    let note = "{ type = \"instrument\", id = \"note\", kind = \"gauge\", name = \"N\", \
                text = \"0.5\", traits = { value = 0.5 } }";
    let values = Values::from_toml(&template, &toml_with("note", Some(note)))
        .expect("a widget may hold floats");
    let _filled = template.fill(&values).expect("filled");
}

#[test]
fn a_string_is_data_never_template() {
    let template = template();
    let values = Values::from_toml(&template, &toml_with("title", Some("'{ param = \"x\" }'")))
        .expect("read");
    let document = template.fill(&values).expect("filled");
    assert_eq!(document.title(), "{ param = \"x\" }");
}

#[test]
fn a_value_nested_too_deep_is_refused_by_name() {
    // The parser refuses more than 80 dotted keys, or 80 nested inline
    // tables, as a syntax error, but counts the two apart: half the depth
    // of each nests past the crate's own limit.
    let half = manyui_template::MAX_PARAMETER_DEPTH / 2;
    let path: Vec<String> = (0..half).map(|index| format!("k{index}")).collect();
    let mut source = toml_with("level", None);
    source += &format!(
        "level.{} = {}1{}\n",
        path.join("."),
        "{ a = ".repeat(half),
        " }".repeat(half)
    );
    assert_eq!(
        read_error(&source),
        TemplateError::ParameterTooDeep {
            name: "level".to_owned()
        }
    );
}

#[test]
fn no_parameter_is_called_revision() {
    // So a values table's `revision` key is never a parameter: the name is
    // refused where the template writes it, as `slot` is.
    let source = "format = \"manyui-template/1\"\nscreen_id = \"s\"\n\
                  title = { param = \"revision\" }\n\n\
                  [[widget]]\ntype = \"group\"\nid = \"main\"\nlabel = \"\"\n";
    assert_eq!(
        Template::load(source).unwrap_err(),
        TemplateError::ParameterName {
            place: Place::Document,
            key: "title".to_owned(),
        }
    );
}

/// TP-11: a syntax error never quotes the source, in its `Display` or its
/// `Debug`, for values or for a template; a toml error's own `Display`
/// would print the offending line.
#[test]
fn a_syntax_error_never_quotes_the_source() {
    for source in [
        "title = HUNTER2SECRET\n",
        "title = \"HUNTER2SECRET\n",
        "title = \"a\\qHUNTER2SECRET\"\n",
    ] {
        let error = read_error(source);
        assert!(matches!(error, TemplateError::Syntax { .. }), "{error:?}");
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("HUNTER2SECRET"), "{shown}");
    }
    let template = "format = \"manyui-template/1\"\ntitle = HUNTER2SECRET\n";
    let error = Template::load(template).unwrap_err();
    assert!(matches!(error, TemplateError::Syntax { .. }), "{error:?}");
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains("HUNTER2SECRET"), "{shown}");
}
