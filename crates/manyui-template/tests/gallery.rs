// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! MUI-067, the playground's gallery (PG-20, PG-21): every template in
//! `tests/fixtures/gallery` loads, and fills with its sample values.
//!
//! The layout of the directory:
//!
//! - `<name>.toml` is a template. A `# description:` line among the
//!   comments before `format` gives its one-sentence description.
//! - `<name>.values.toml` holds its sample values, a TOML table with one
//!   key per parameter, no more and no fewer.
//! - `<name>.<variant>.values.toml`, optional, holds other sample values
//!   for the same template, with a `# description:` line of its own.
//!
//! A value is converted by the type of its parameter
//! ([`Template::parameters`]): a TOML string fills a text, an integer an
//! integer, a boolean a boolean; for a widget, a list of widgets or a
//! structured member, any TOML value becomes the JSON value of the same
//! shape (TOML has no null, and its dates have no place in a document).
//! The inline table `{ absent = true }` stands for an absent value, of an
//! optional text, integer or member.

use std::collections::BTreeSet;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use manyui_template::{ParamType, Template, Values};
use serde_json::Value as Json;

const GALLERY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/gallery");
const VALUES: &str = ".values.toml";

/// The names of the gallery's files, sorted.
fn gallery_files() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(GALLERY)
        .unwrap_or_else(|error| panic!("{GALLERY}: {error}"))
        .map(|entry| {
            let entry = entry.unwrap_or_else(|error| panic!("{GALLERY}: {error}"));
            entry
                .file_name()
                .into_string()
                .unwrap_or_else(|name| panic!("{name:?}: not UTF-8"))
        })
        .collect();
    names.sort();
    names
}

fn read(name: &str) -> String {
    let path: PathBuf = Path::new(GALLERY).join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The templates' stems: `<name>` of each `<name>.toml` that is not a
/// values file.
fn templates(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|name| name.ends_with(".toml") && !name.ends_with(VALUES))
        .map(|name| name.trim_end_matches(".toml").to_owned())
        .collect()
}

/// Whether the comments at the head of `source`, before its first key,
/// hold a non-empty `# description:` line.
fn has_description(source: &str) -> bool {
    source
        .lines()
        .map(str::trim)
        .take_while(|line| line.is_empty() || line.starts_with('#'))
        .any(|line| {
            line.strip_prefix("# description:")
                .is_some_and(|text| !text.trim().is_empty())
        })
}

/// A TOML value as the JSON value of the same shape.
fn to_json(value: &toml::Value, file: &str, name: &str) -> Json {
    match value {
        toml::Value::String(text) => Json::String(text.clone()),
        toml::Value::Integer(number) => Json::from(*number),
        toml::Value::Float(number) => serde_json::Number::from_f64(*number)
            .map(Json::Number)
            .unwrap_or_else(|| panic!("{file}: `{name}` holds {number}, not a JSON number")),
        toml::Value::Boolean(flag) => Json::Bool(*flag),
        toml::Value::Array(items) => {
            Json::Array(items.iter().map(|item| to_json(item, file, name)).collect())
        }
        toml::Value::Table(table) => Json::Object(
            table
                .iter()
                .map(|(key, item)| (key.clone(), to_json(item, file, name)))
                .collect(),
        ),
        toml::Value::Datetime(_) => {
            panic!("{file}: `{name}` holds a date, which has no JSON shape")
        }
    }
}

/// Whether `value` is the absent marker, `{ absent = true }`.
fn is_absent(value: &toml::Value) -> bool {
    value.as_table().is_some_and(|table| {
        table.len() == 1 && table.get("absent").and_then(toml::Value::as_bool) == Some(true)
    })
}

/// Values for `template` from the TOML table `source`, read from `file`:
/// each key given once, by its parameter's type. Panics, naming the file
/// and the parameter, on a missing, extra or ill-typed value.
fn values_from_toml(template: &Template, source: &str, file: &str) -> Values {
    let table: toml::Table =
        toml::from_str(source).unwrap_or_else(|error| panic!("{file}: {error}"));
    let declared: BTreeSet<&str> = template.parameters().map(|(name, _)| name).collect();
    let given: BTreeSet<&str> = table.keys().map(String::as_str).collect();
    let missing: Vec<&str> = declared.difference(&given).copied().collect();
    let extra: Vec<&str> = given.difference(&declared).copied().collect();
    assert!(missing.is_empty(), "{file}: no value for {missing:?}");
    assert!(
        extra.is_empty(),
        "{file}: values for no parameter: {extra:?}"
    );

    let mut values = Values::new();
    for (name, ty) in template.parameters() {
        let value = &table[name];
        if is_absent(value) {
            values = values.absent(name);
            continue;
        }
        values = match ty {
            ParamType::Text | ParamType::OptionalText => {
                let text = value
                    .as_str()
                    .unwrap_or_else(|| panic!("{file}: `{name}` is {ty}, not {value}"));
                values.text(name, text)
            }
            ParamType::Integer | ParamType::OptionalInteger => {
                let number = value
                    .as_integer()
                    .and_then(|number| u64::try_from(number).ok())
                    .unwrap_or_else(|| panic!("{file}: `{name}` is {ty}, not {value}"));
                values.integer(name, number)
            }
            ParamType::Boolean => {
                let flag = value
                    .as_bool()
                    .unwrap_or_else(|| panic!("{file}: `{name}` is {ty}, not {value}"));
                values.boolean(name, flag)
            }
            // A widget, a list of widgets, a structured member, and any
            // type a later version adds: its JSON shape.
            _ => values.json(name, to_json(value, file, name)),
        };
    }
    values
}

#[test]
fn every_gallery_template_fills_with_its_sample_values() {
    let files = gallery_files();
    let templates = templates(&files);
    assert!(
        templates.len() >= 16,
        "the gallery holds {} templates",
        templates.len()
    );
    for stem in &templates {
        let file = format!("{stem}.toml");
        let source = read(&file);
        assert!(has_description(&source), "{file}: no `# description:` line");
        let template = Template::load(&source).unwrap_or_else(|error| panic!("{file}: {error}"));

        let samples: Vec<&String> = files
            .iter()
            .filter(|name| {
                name.strip_prefix(stem.as_str())
                    .and_then(|rest| rest.strip_suffix(VALUES))
                    .is_some_and(|variant| {
                        variant.is_empty()
                            || variant
                                .strip_prefix('.')
                                .is_some_and(|v| !v.is_empty() && !v.contains('.'))
                    })
            })
            .collect();
        let main = format!("{stem}{VALUES}");
        assert!(samples.contains(&&main), "{file}: no {main}");

        for sample in samples {
            let source = read(sample);
            if *sample != main {
                assert!(
                    has_description(&source),
                    "{sample}: a variant needs a `# description:` line"
                );
            }
            let values = values_from_toml(&template, &source, sample);
            if let Err(error) = template.fill(&values) {
                panic!("{file} filled with {sample}: {error}");
            }
        }
    }
}

#[test]
fn every_gallery_file_is_a_template_or_its_values() {
    let files = gallery_files();
    let templates = templates(&files);
    for name in &files {
        let Some(head) = name.strip_suffix(VALUES) else {
            assert!(name.ends_with(".toml"), "{name}: not a TOML file");
            continue;
        };
        // `<stem>` or `<stem>.<variant>`.
        let owned = templates.iter().any(|stem| {
            head == stem
                || head
                    .strip_prefix(stem.as_str())
                    .and_then(|rest| rest.strip_prefix('.'))
                    .is_some_and(|variant| !variant.is_empty() && !variant.contains('.'))
        });
        assert!(owned, "{name}: values for no template");
    }
}

#[test]
fn the_values_reader_refuses_missing_and_extra_parameters() {
    let template = Template::load(
        "format = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = { param = \"title\" }\n\
         \n[[widget]]\ntype = \"group\"\nid = \"main\"\nlabel = \"\"\n",
    )
    .expect("loads");
    // Refused for the reason named, not for any panic.
    let reason = |source: &str, file: &str| -> String {
        let payload = catch_unwind(AssertUnwindSafe(|| {
            values_from_toml(&template, source, file);
        }))
        .expect_err("refused");
        match payload.downcast::<String>() {
            Ok(message) => *message,
            Err(payload) => payload
                .downcast::<&str>()
                .map(|message| (*message).to_owned())
                .unwrap_or_default(),
        }
    };
    assert_eq!(reason("", "missing"), "missing: no value for [\"title\"]");
    assert_eq!(
        reason("title = \"T\"\nother = 1\n", "extra"),
        "extra: values for no parameter: [\"other\"]"
    );
    let given = values_from_toml(&template, "title = \"T\"\n", "given");
    assert!(template.fill(&given).is_ok());
}
