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

use manyui_core::{Choice, Document, Widget};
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

// The PackML example (`packml.toml`): a supervisory mock-up whose host, a
// PLC, enables exactly the commands the PackML state model allows in the
// state shown. The playground's simulated PLC follows the same table.

/// The commands the PackML state model (ISA-TR88.00.02) allows in `state`,
/// in the example's order. `Manual`, the example's simplest restriction of
/// a unit mode, allows no Start.
fn packml_allows(state: &str, mode: &str) -> Vec<&'static str> {
    let from = |states: &[&str]| states.contains(&state);
    let mut allowed = Vec::new();
    if from(&["Stopped", "Complete"]) {
        allowed.push("reset");
    }
    if state == "Idle" && mode != "Manual" {
        allowed.push("start");
    }
    if !from(&["Stopped", "Stopping", "Aborting", "Aborted", "Clearing"]) {
        allowed.push("stop");
    }
    if state == "Execute" {
        allowed.push("hold");
    }
    if state == "Held" {
        allowed.push("unhold");
    }
    if state == "Execute" {
        allowed.push("suspend");
    }
    if state == "Suspended" {
        allowed.push("unsuspend");
    }
    if !from(&["Aborting", "Aborted"]) {
        allowed.push("abort");
    }
    if state == "Aborted" {
        allowed.push("clear");
    }
    allowed
}

/// Every widget of the body, depth first.
fn widgets(document: &Document) -> Vec<&Widget> {
    fn walk<'a>(widget: &'a Widget, out: &mut Vec<&'a Widget>) {
        out.push(widget);
        if let Widget::Group { children, .. } = widget {
            for child in children {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(document.root(), &mut out);
    out
}

/// The value of the status `id`.
fn status<'a>(document: &'a Document, id: &str) -> &'a str {
    widgets(document)
        .into_iter()
        .find_map(|widget| match widget {
            Widget::Status {
                id: found, value, ..
            } if found == id => Some(value.as_str()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no status `{id}`"))
}

/// The choices of the group `group`: their IDs, and whether each is
/// enabled.
fn choices<'a>(document: &'a Document, group: &str) -> Vec<(&'a str, bool)> {
    let Some(Widget::Group { children, .. }) = widgets(document)
        .into_iter()
        .find(|widget| matches!(widget, Widget::Group { id, .. } if id == group))
    else {
        panic!("no group `{group}`");
    };
    children
        .iter()
        .filter_map(|child| match child {
            Widget::Choice(choice) => Some((choice.id.as_str(), choice.enabled)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_packml_example_enables_exactly_the_commands_its_state_allows() {
    const COMMANDS: [&str; 9] = [
        "reset",
        "start",
        "stop",
        "hold",
        "unhold",
        "suspend",
        "unsuspend",
        "abort",
        "clear",
    ];
    let template = Template::load(&read("packml.toml")).expect("packml.toml loads");
    let samples: Vec<String> = gallery_files()
        .into_iter()
        .filter(|name| name.starts_with("packml.") && name.ends_with(VALUES))
        .collect();
    let mut states = Vec::new();
    for sample in &samples {
        let values = Values::from_toml(&template, &read(sample))
            .unwrap_or_else(|error| panic!("{sample}: {error}"));
        let document = template
            .fill(&values)
            .unwrap_or_else(|error| panic!("{sample}: {error}"));
        let state = status(&document, "state");
        let mode = status(&document, "mode");
        states.push(state.to_owned());

        let commands = choices(&document, "commands");
        let ids: Vec<&str> = commands.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids, COMMANDS,
            "{sample}: the nine PackML commands, in order"
        );
        for id in COMMANDS {
            assert!(document.is_action(id), "{sample}: `{id}` is an action");
        }
        let enabled: Vec<&str> = commands
            .iter()
            .filter(|(_, enabled)| *enabled)
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(
            enabled,
            packml_allows(state, mode),
            "{sample}: the commands enabled in {state}"
        );

        // The unit mode changes only where no batch is under way, and
        // never to the mode it already is.
        let changes = ["Idle", "Stopped", "Aborted", "Complete"].contains(&state);
        for (id, enabled) in choices(&document, "unit-mode") {
            let target = id.strip_prefix("mode-").expect("a mode choice");
            let current = target.eq_ignore_ascii_case(mode);
            assert_eq!(
                enabled,
                changes && !current,
                "{sample}: `{id}` in {state}, mode {mode}"
            );
        }

        // The order a screen opening unscrolled needs: the state and the
        // stack light first, then the setpoint, the first text entry,
        // which the graphical renderer focuses first and scrolls into
        // view, before the gauge and every choice; the commands before
        // the mode switches, so that the first enabled choice, which a
        // list draws as its cursor, is a command whenever one is enabled.
        let order = widgets(&document);
        let at = |id: &str| order.iter().position(|widget| widget.id() == id);
        let entry = order
            .iter()
            .find(|widget| matches!(widget, Widget::TextEntry { .. }));
        let entry = entry.map(|widget| widget.id());
        assert_eq!(entry, Some("setpoint"), "{sample}: the first entry");
        assert!(at("state") < at("lamp"), "{sample}: the state first");
        assert!(at("lamp") < at("setpoint"), "{sample}: then the setpoint");
        assert!(at("setpoint") < at("speed"), "{sample}: before the gauge");

        // Every choice is an action, the mode switches too, each saying
        // the mode it switches to: the first choice of a list of options
        // may be drawn as selected (the graphical renderer's cursor, a
        // filled radio mark), which under the current mode would read as
        // the mode (MUI-051).
        let all: Vec<&Choice> = order
            .iter()
            .filter_map(|widget| match widget {
                Widget::Choice(choice) => Some(choice),
                _ => None,
            })
            .collect();
        for choice in &all {
            let id = choice.id.as_str();
            assert!(document.is_action(id), "{sample}: `{id}` is an action");
            assert!(at("setpoint") < at(id), "{sample}: `{id}` too early");
            let Some(target) = id.strip_prefix("mode-") else {
                continue;
            };
            let to = choice.label.strip_prefix("Switch to ");
            assert!(
                to.is_some_and(|to| to.eq_ignore_ascii_case(target)),
                "{sample}: `{id}` says the mode it switches to"
            );
        }
        let cursor = all.iter().find(|choice| choice.enabled);
        if let Some(command) = enabled.first() {
            let cursor = cursor.map(|choice| choice.id.as_str());
            assert_eq!(cursor, Some(*command), "{sample}: the cursor on a command");
        }

        // A supervisory mock-up: no emergency stop among its choices, and
        // a footer that says where the real one is.
        for widget in widgets(&document) {
            if let Widget::Choice(choice) = widget {
                let label = choice.label.to_lowercase();
                assert!(
                    !label.contains("emergency") && !label.contains("e-stop"),
                    "{sample}: `{}` looks like an emergency stop",
                    choice.id
                );
            }
        }
        let safety = document.footer().iter().any(
            |widget| matches!(widget, Widget::Muted { text, .. } if text.contains("hard-wired")),
        );
        assert!(
            safety,
            "{sample}: the footer says that the emergency stop is hard-wired"
        );
    }
    states.sort();
    assert_eq!(
        states,
        ["Aborted", "Execute", "Held", "Idle"],
        "the main values and its three variants"
    );
}
