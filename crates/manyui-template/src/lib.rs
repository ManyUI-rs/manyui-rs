// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Document templates in TOML (MUI-066): a screen's structure, written once
//! in a file a person can read and review, filled at run time into an
//! ordinary `manyui-document/1` document.
//!
//! [`Template::load`] parses and checks a template once; [`Template::fill`]
//! fills it many times without parsing again (TP-31). Each fill goes through
//! [`manyui_json::decode`], so that a filled template is checked as any
//! document is, by `manyui-core` (TP-20): a template is never a way around a
//! check.
//!
//! # Format
//!
//! `format = "manyui-template/1"`, on the first line that is neither blank
//! nor a comment, then the document-level keys of
//! `manyui-document/1` (`screen_id`, `title`, `ok`, `back`, `dir`, `lang`,
//! `actions`, `literal`, `requires_full_view`, `initial_focus`), with the
//! same names and meanings. `initial_focus` (MUI-075 IF-10) may be a
//! parameter, a text naming a widget, or absent: where the person came
//! from is run-time state, and the filled document is checked as any is. The widget tree is flat: each widget is a `[[widget]]` table
//! naming its group with `in`, depth first, each group's children
//! contiguous; exactly one has no `in`, the root. Footer widgets are
//! `[[footer]]` tables, without `in`, and hold no group. Column marks are
//! written on their tree or table (`literal_columns = [0]`,
//! `untrusted_columns = [1]`).
//!
//! ```
//! use manyui_template::{Template, Values};
//!
//! let template = Template::embedded(r#"
//! format = "manyui-template/1"
//! screen_id = "about"
//! title = "About"
//!
//! [[widget]]
//! type = "group"
//! id = "main"
//! label = ""
//!
//! [[widget]]
//! in = "main"
//! type = "text"
//! id = "version"
//! text = { param = "version" }
//! "#)?;
//! let document = template.fill(&Values::new().text("version", "1.2.0"))?;
//! assert_eq!(document.screen_id(), "about");
//! # Ok::<(), manyui_template::TemplateError>(())
//! ```
//!
//! # Parameters
//!
//! Where a value changes at run time, the template writes
//! `{ param = "name" }` (TP-10). Its type is that of the key it stands for
//! ([`ParamType`]); a name used at several places has one type and one
//! value. A `[[widget]]` table holding only `in` and `param` is a whole
//! widget; a group's `children = { param = "…" }` is a list of widgets,
//! built in code, and goes at one place only, as a whole widget does.
//! Inside a structured value written in the template, a parameter may
//! stand only at a column's `header` and `align` (`columns[].header`,
//! `columns[].align`), a window's `offset` and `total`, a sort's `column`
//! and `direction`, a field value's `known` and a filter option's `label`;
//! elsewhere, at any depth, the whole value is the parameter. A link's
//! target in particular is never assembled from parts, so that no text
//! from data becomes a route or a URL on its own.
//!
//! An integer, written or given, is within the bound its key has in
//! `manyui-document/1` (2^53 − 1, `u32` or `u8`), and an enumerated text,
//! such as `dir`, `align`, a tone or a state, is one of its names, so that
//! a value `manyui-json` would refuse is refused by parameter name
//! ([`TemplateError::ParameterValue`]).
//!
//! `id`, `type`, `in`, the marks (`literal`, `untrusted`, `literal_columns`,
//! `untrusted_columns`) and `actions` are never parameters: IDs from data
//! never mark a widget or turn a choice into an action. Nor is
//! `requires_full_view` (MUI-072, FV-03), written only as `true`, so that
//! no value filled at run time lets a screen that must be seen whole be
//! paged. A text entry's
//! `value` and `caret` and a secret entry's `length` are always parameters
//! (TP-10b, TP-21). `slot` is refused, and so is `revision`, which
//! [`Values::revision`] sets (TP-23); neither is a parameter's name.
//! `{ message = "…" }` is reserved for message catalogues (TP-13), not
//! supported in this version.
//!
//! [`Values`] gives every parameter, by name; filling refuses a missing,
//! unknown or mistyped one by name, never quoting a value (TP-11). Values
//! are inserted as data, never read as template (TP-12). The IDs of widgets
//! a parameter brings may not reuse the template's or another parameter's
//! (TP-10a). The result is an ordinary [`Document`], which the host may
//! still mark (TP-20a).
//!
//! # Values from TOML
//!
//! [`Values::from_toml`] reads the values from a TOML table, one key per
//! parameter, by the type the template gives each (TP-15): a string as a
//! text, an integer as an integer, a boolean as a boolean, and a widget,
//! a list of widgets or a structured member in the same shape in JSON.
//! A table holding exactly `absent = true` is always the absent marker,
//! for a parameter whose key may be absent, and refused for any other.
//! It refuses what [`Template::fill`] refuses, by parameter name, and
//! what TOML has and `manyui-document/1` lacks (a datetime, a float where
//! the key takes none); a `revision` key is refused, since the host sets
//! it with [`Values::revision`].
//!
//! ```toml
//! title = "Installation disk"
//! disks = [{ id = "sda", cells = ["Disk A", "512 GB"] }]
//! focused = { absent = true }
//! ```
//!
//! # Where templates come from
//!
//! Templates come from the product's own read-only data, never from a
//! directory the user can write, a document or an intent (TP-22). Screens
//! on the trust path, such as erase or install confirmations, are embedded
//! at build time and loaded with [`Template::embedded`], which takes only
//! `&'static str`:
//!
//! ```compile_fail
//! fn screen(path: &str) {
//!     let source = std::fs::read_to_string(path).unwrap();
//!     // A run-time string is not `&'static str`: this does not compile.
//!     let _ = manyui_template::Template::embedded(&source);
//! }
//! ```

use std::collections::{BTreeMap, HashSet};

use manyui_core::Document;
use serde_json::Value as Json;

mod error;
mod keys;
mod load;
mod values;

pub use error::{Place, TemplateError};

use keys::{Check, Shape};
use load::{ParamInfo, Seg};

/// The format's version, the value of its `format` key (TP-01).
pub const FORMAT: &str = "manyui-template/1";

/// The largest template file, in bytes (TP-20b).
pub const MAX_TEMPLATE_BYTES: usize = 262_144;

/// The most `[[widget]]` and `[[footer]]` tables a template holds (TP-20b).
pub const MAX_TEMPLATE_WIDGETS: usize = 1024;

/// How deep a value written in a template nests, counting its key's value.
pub const MAX_VALUE_DEPTH: usize = 16;

/// How deep a structured parameter's value nests, counting the value.
pub const MAX_PARAMETER_DEPTH: usize = 128;

/// The longest parameter name, in bytes.
pub const MAX_NAME_BYTES: usize = 64;

/// The type of a parameter, inferred from the key it stands for (TP-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParamType {
    /// A required text, such as a title or a label: [`Values::text`].
    Text,
    /// An optional text, such as a table's `focused`, a text entry's
    /// `error` or the screen's `lang`: [`Values::text`] or
    /// [`Values::absent`].
    OptionalText,
    /// A required integer, such as a caret or a secret entry's length:
    /// [`Values::integer`].
    Integer,
    /// An optional integer, a progress's `total`: [`Values::integer`] or
    /// [`Values::absent`].
    OptionalInteger,
    /// A boolean, such as a choice's `enabled`: [`Values::boolean`]. For
    /// the screen's `ok` and `back`, `false` leaves them out.
    Boolean,
    /// A whole widget, in `manyui-document/1` shape (a JSON object):
    /// [`Values::json`].
    Widget,
    /// A group's children, a list of widgets in `manyui-document/1` shape
    /// (a JSON array of objects), which may be empty: [`Values::json`].
    Widgets,
    /// Any other member, in `manyui-document/1` shape: [`Values::json`].
    /// `member` names it, such as `table.rows`, `tree.rows`, `columns`,
    /// `window`, `sort`, `ancestors`, `tiles`, `traits` or `field.value`.
    /// An optional member, such as `window`, may be [`Values::absent`].
    Structured { member: &'static str },
}

impl std::fmt::Display for ParamType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text => f.write_str("a text"),
            Self::OptionalText => f.write_str("a text or nothing"),
            Self::Integer => f.write_str("an integer"),
            Self::OptionalInteger => f.write_str("an integer or nothing"),
            Self::Boolean => f.write_str("a boolean"),
            Self::Widget => f.write_str("a widget"),
            Self::Widgets => f.write_str("a list of widgets"),
            Self::Structured { member } => write!(f, "a value of `{member}`"),
        }
    }
}

/// A template, loaded and checked once, filled many times (TP-31).
#[derive(Clone, Debug)]
pub struct Template {
    loaded: load::Loaded,
    embedded: bool,
}

impl Template {
    /// Load and check a template from the product's own read-only data,
    /// such as a file installed where the user running the program cannot
    /// write; never from a directory the user can write, a document or an
    /// intent (TP-22). A screen on the trust path uses
    /// [`Template::embedded`].
    pub fn load(source: &str) -> Result<Self, TemplateError> {
        Ok(Self {
            loaded: load::load(source)?,
            embedded: false,
        })
    }

    /// Load and check a template embedded at build time, with
    /// `include_str!`: the entry point for screens on the trust path, which
    /// takes only `&'static str` (TP-22).
    ///
    /// The type guards against mistakes, not against a determined caller:
    /// `String::leak` or `Box::leak` turns run-time data into
    /// `&'static str`. A review rule backs it: nothing leaked is ever given
    /// to `embedded`, and [`Template::is_embedded`] alone is no proof that
    /// a screen was embedded.
    pub fn embedded(source: &'static str) -> Result<Self, TemplateError> {
        Ok(Self {
            loaded: load::load(source)?,
            embedded: true,
        })
    }

    /// Whether the template was loaded with [`Template::embedded`].
    pub fn is_embedded(&self) -> bool {
        self.embedded
    }

    /// The template's parameters and their types, by name.
    pub fn parameters(&self) -> impl Iterator<Item = (&str, ParamType)> + '_ {
        self.loaded
            .params
            .iter()
            .map(|(name, info)| (name.as_str(), info.ty))
    }

    /// Fill every parameter and return the document, checked by
    /// `manyui-json` and `manyui-core` (TP-11, TP-20). Neither the TOML
    /// parser nor the structural checks run again.
    pub fn fill(&self, values: &Values) -> Result<Document, TemplateError> {
        let loaded = &self.loaded;
        if let Some(name) = &values.repeated {
            return Err(TemplateError::RepeatedParameter { name: name.clone() });
        }
        if values.revision_repeated {
            return Err(TemplateError::RepeatedRevision);
        }
        if values
            .revision
            .is_some_and(|revision| revision > manyui_json::MAX_SAFE_INTEGER)
        {
            return Err(TemplateError::RevisionTooLarge);
        }
        if let Some(name) = values
            .given
            .keys()
            .find(|name| !loaded.params.contains_key(name.as_str()))
        {
            return Err(TemplateError::UnknownParameter { name: name.clone() });
        }
        for (name, info) in &loaded.params {
            let Some(given) = values.given.get(name) else {
                return Err(TemplateError::MissingParameter { name: name.clone() });
            };
            check(name, info, given)?;
        }

        let mut document = loaded.base.clone();
        // Widget IDs so far: the template's, then each parameter's (TP-10a).
        let mut ids: HashSet<&str> = loaded.ids.iter().map(String::as_str).collect();
        for placement in &loaded.placements {
            let (Some(info), Some(given)) = (
                loaded.params.get(&placement.name),
                values.given.get(&placement.name),
            ) else {
                continue;
            };
            // Within what the key takes, so that `manyui-json` never
            // refuses a value without naming the parameter (TP-11).
            let fits = match (placement.check, given) {
                (Check::Text(rule), Given::Text(text)) => rule.allows(text),
                (Check::Max(max), Given::Integer(number)) => *number <= max,
                _ => true,
            };
            if !fits {
                return Err(TemplateError::ParameterValue {
                    name: placement.name.clone(),
                    key: placement.key.clone(),
                });
            }
            if matches!(info.ty, ParamType::Widget | ParamType::Widgets) {
                if let Given::Json(value) = given {
                    for id in widget_ids(value) {
                        if !ids.insert(id) {
                            return Err(TemplateError::ParameterId {
                                name: placement.name.clone(),
                            });
                        }
                    }
                }
            }
            // As data: a string stays a string, whatever it holds (TP-12).
            let value = match given {
                Given::Text(text) => Some(Json::String(text.clone())),
                Given::Integer(number) => Some(Json::from(*number)),
                Given::Boolean(false) if placement.omit_false => None,
                Given::Boolean(flag) => Some(Json::Bool(*flag)),
                Given::Json(Json::Null) | Given::Absent => None,
                Given::Json(value) => Some(value.clone()),
            };
            set(&mut document, &placement.path, value);
        }
        if let (Some(revision), Some(object)) = (values.revision, document.as_object_mut()) {
            object.insert("revision".to_owned(), Json::from(revision));
        }
        manyui_json::decode(&document.to_string()).map_err(TemplateError::Document)
    }
}

/// A value given for a parameter.
#[derive(Clone)]
enum Given {
    Text(String),
    Integer(u64),
    Boolean(bool),
    Json(Json),
    Absent,
}

/// The values a host fills a template with, by parameter name, and the
/// document's revision.
///
/// `Debug` names the parameters given, never their values (MUI-010).
#[derive(Clone, Default)]
pub struct Values {
    given: BTreeMap<String, Given>,
    repeated: Option<String>,
    revision: Option<u64>,
    revision_repeated: bool,
}

impl Values {
    pub fn new() -> Self {
        Self::default()
    }

    fn give(mut self, name: &str, value: Given) -> Self {
        if self.given.insert(name.to_owned(), value).is_some() && self.repeated.is_none() {
            self.repeated = Some(name.to_owned());
        }
        self
    }

    /// A text, for [`ParamType::Text`] and [`ParamType::OptionalText`].
    /// It is inserted as it is: never read as template (TP-12).
    pub fn text(self, name: &str, text: impl Into<String>) -> Self {
        self.give(name, Given::Text(text.into()))
    }

    /// An integer, for [`ParamType::Integer`] and
    /// [`ParamType::OptionalInteger`].
    pub fn integer(self, name: &str, value: u64) -> Self {
        self.give(name, Given::Integer(value))
    }

    /// A boolean, for [`ParamType::Boolean`].
    pub fn boolean(self, name: &str, value: bool) -> Self {
        self.give(name, Given::Boolean(value))
    }

    /// A value in `manyui-document/1` shape, for [`ParamType::Widget`],
    /// [`ParamType::Widgets`] and [`ParamType::Structured`]. `null` is
    /// [`Values::absent`].
    pub fn json(self, name: &str, value: Json) -> Self {
        self.give(name, Given::Json(value))
    }

    /// Nothing, for an optional parameter: the key is left out of the
    /// document, which is always the host's explicit choice (TP-11).
    pub fn absent(self, name: &str) -> Self {
        self.give(name, Given::Absent)
    }

    /// The document's revision; none when not called (TP-23). Called
    /// twice, filling refuses the values ([`TemplateError::RepeatedRevision`]),
    /// as it does a revision over 2^53 − 1
    /// ([`TemplateError::RevisionTooLarge`]).
    pub fn revision(mut self, revision: u64) -> Self {
        if self.revision.is_some() {
            self.revision_repeated = true;
        }
        self.revision = Some(revision);
        self
    }
}

impl std::fmt::Debug for Values {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Values")
            .field("names", &self.given.keys().collect::<Vec<_>>())
            .field("revision", &self.revision)
            .finish()
    }
}

/// Whether a value fits a parameter, naming the parameter, never the value.
fn check(name: &str, info: &ParamInfo, given: &Given) -> Result<(), TemplateError> {
    let fits = match (info.ty, given) {
        (ParamType::Text, Given::Text(_)) => true,
        (ParamType::OptionalText, Given::Text(_) | Given::Absent) => true,
        (ParamType::Integer, Given::Integer(_)) => true,
        (ParamType::OptionalInteger, Given::Integer(_) | Given::Absent) => true,
        (ParamType::Boolean, Given::Boolean(_)) => true,
        (ParamType::Widget, Given::Json(value)) => value.is_object(),
        (ParamType::Widgets, Given::Json(Json::Array(items))) => items.iter().all(Json::is_object),
        (ParamType::Structured { .. }, Given::Absent | Given::Json(Json::Null)) => info.optional,
        (ParamType::Structured { .. }, Given::Json(value)) => match info.shape {
            Shape::Array => value.is_array(),
            Shape::Object => value.is_object(),
            Shape::Any => true,
        },
        _ => false,
    };
    if !fits {
        return Err(TemplateError::ParameterType {
            name: name.to_owned(),
            expected: info.ty,
        });
    }
    if let Given::Json(value) = given {
        if too_deep(value, MAX_PARAMETER_DEPTH) {
            return Err(TemplateError::ParameterTooDeep {
                name: name.to_owned(),
            });
        }
    }
    Ok(())
}

/// Whether a value nests deeper than `limit`, without recursion.
fn too_deep(value: &Json, limit: usize) -> bool {
    let mut pending = vec![(value, 1_usize)];
    while let Some((value, depth)) = pending.pop() {
        if depth > limit {
            return true;
        }
        match value {
            Json::Array(items) => pending.extend(items.iter().map(|item| (item, depth + 1))),
            Json::Object(members) => pending.extend(members.values().map(|item| (item, depth + 1))),
            _ => {}
        }
    }
    false
}

/// The widget IDs a widget or list of widgets holds, groups' children
/// included. A malformed widget is left to `manyui-json`.
fn widget_ids(value: &Json) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut pending: Vec<&Json> = match value {
        Json::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    while let Some(widget) = pending.pop() {
        if let Some(id) = widget.get("id").and_then(Json::as_str) {
            ids.push(id);
        }
        if widget.get("type").and_then(Json::as_str) == Some("group") {
            if let Some(children) = widget.get("children").and_then(Json::as_array) {
                pending.extend(children.iter());
            }
        }
    }
    ids
}

/// Put a value at a path of the document, or leave its key out.
fn set(document: &mut Json, path: &[Seg], value: Option<Json>) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut node = document;
    for seg in parents {
        node = match seg {
            Seg::Key(key) => match node.get_mut(key.as_str()) {
                Some(next) => next,
                None => return,
            },
            Seg::Index(index) => match node.get_mut(*index) {
                Some(next) => next,
                None => return,
            },
        };
    }
    match (last, value) {
        (Seg::Key(key), Some(value)) => {
            if let Some(object) = node.as_object_mut() {
                object.insert(key.clone(), value);
            }
        }
        (Seg::Key(key), None) => {
            if let Some(object) = node.as_object_mut() {
                object.remove(key.as_str());
            }
        }
        (Seg::Index(index), value) => {
            if let Some(slot) = node.get_mut(*index) {
                *slot = value.unwrap_or(Json::Null);
            }
        }
    }
}
