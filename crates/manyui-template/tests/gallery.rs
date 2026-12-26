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
//! The values are read with [`Values::from_toml`] (TP-15), as the
//! playground reads them: `{ absent = true }` stands for an absent value.

use std::fs;
use std::path::{Path, PathBuf};

use manyui_template::{Template, TemplateError, Values};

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
            let values = Values::from_toml(&template, &source)
                .unwrap_or_else(|error| panic!("{sample}: {error}"));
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
        "format = \"manyui-template/1\"\nscreen_id = \"s\"\ntitle = { param = \"title\" }\n\n\
         [[widget]]\ntype = \"group\"\nid = \"main\"\nlabel = \"\"\n",
    )
    .expect("loads");
    let missing = |name: &str| TemplateError::MissingParameter {
        name: name.to_owned(),
    };
    assert_eq!(
        Values::from_toml(&template, "").unwrap_err(),
        missing("title")
    );
    assert_eq!(
        Values::from_toml(&template, "title = \"T\"\nother = 1\n").unwrap_err(),
        TemplateError::UnknownParameter {
            name: "other".to_owned()
        }
    );
    let given = Values::from_toml(&template, "title = \"T\"\n").expect("reads");
    let _filled = template.fill(&given).expect("filled");
}
