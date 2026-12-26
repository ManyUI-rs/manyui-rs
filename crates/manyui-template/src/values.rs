// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Values read from a TOML table, by the type the template gives each
//! parameter (TP-15).

use serde_json::{Map, Value as Json};
use toml::Value as Toml;

use crate::load::{parse, sorted, ParamInfo};
use crate::{
    check, Given, ParamType, Template, TemplateError, Values, MAX_PARAMETER_DEPTH,
    MAX_TEMPLATE_BYTES,
};

/// The members of `manyui-document/1` whose values hold floats: an
/// instrument's traits and ranges, a drawing's strokes. Whole widgets and
/// lists of widgets may hold them too.
const FLOAT_MEMBERS: [&str; 3] = ["ranges", "strokes", "traits"];

impl Values {
    /// Read the values of `template`'s parameters from a TOML table, one
    /// key per parameter (TP-15), as the playground's Values pane and the
    /// gallery's tests do.
    ///
    /// Each value is read by the type [`Template::parameters`] gives its
    /// parameter: a string as a text ([`Values::text`]), an integer from
    /// 0 as an integer ([`Values::integer`]), a boolean as a boolean
    /// ([`Values::boolean`]), and any value, table or array, of a widget,
    /// list of widgets or structured member in the same shape in JSON
    /// ([`Values::json`]). A string is inserted as data, never read as
    /// template: `"{ param = \"x\" }"` stays that text (TP-12).
    ///
    /// A table holding exactly one key, `absent = true`, is always the
    /// absent marker ([`Values::absent`]), never data, whatever the
    /// parameter's type. It fills a parameter whose key may be absent
    /// ([`ParamType::OptionalText`], [`ParamType::OptionalInteger`], or an
    /// optional structured member such as a collection's `window`); for
    /// any other it is refused, so that no value mimics it silently.
    /// Inside a value, where nothing may be absent, it is refused too.
    ///
    /// The refusals name the parameter, never the value (TP-11), and are
    /// those of [`Template::fill`]: a name the template does not have
    /// ([`TemplateError::UnknownParameter`]), a missing parameter
    /// ([`TemplateError::MissingParameter`]), and a value of the wrong
    /// type or shape, or the marker where the key may not be absent
    /// ([`TemplateError::ParameterType`]). What TOML has and
    /// `manyui-document/1` lacks is a wrong type too: a datetime, a
    /// negative integer for an integer parameter, a float where the key
    /// takes none (anywhere but an instrument's traits and ranges, a
    /// drawing's strokes, and the widgets of a widget parameter), and a
    /// float that is not finite. A
    /// value nested deeper than [`crate::MAX_PARAMETER_DEPTH`] is
    /// [`TemplateError::ParameterTooDeep`]. Keys are read in sorted order,
    /// whatever the `toml` crate's features, so the first error is the
    /// same in every build. Bounds on integers and enumerated names are
    /// checked by [`Template::fill`], by parameter name
    /// ([`TemplateError::ParameterValue`]).
    ///
    /// The source is bounded as a template is, by
    /// [`crate::MAX_TEMPLATE_BYTES`] ([`TemplateError::ValuesTooLarge`]),
    /// and a syntax error has its line and column
    /// ([`TemplateError::Syntax`]). A `revision` key is refused
    /// ([`TemplateError::ValuesRevision`]): the host sets the revision
    /// (TP-23), by calling [`Values::revision`] on the result. No
    /// parameter is called `revision`.
    ///
    /// Values come from the host's data, never from a document or an
    /// intent (TP-22).
    ///
    /// ```
    /// use manyui_template::{Template, Values};
    ///
    /// let template = Template::load(r#"
    /// format = "manyui-template/1"
    /// screen_id = "about"
    /// title = "About"
    ///
    /// [[widget]]
    /// type = "group"
    /// id = "main"
    /// label = ""
    ///
    /// [[widget]]
    /// in = "main"
    /// type = "text"
    /// id = "version"
    /// text = { param = "version" }
    /// "#)?;
    /// let values = Values::from_toml(&template, "version = \"1.2.0\"\n")?;
    /// let document = template.fill(&values.revision(1))?;
    /// assert_eq!(document.screen_id(), "about");
    /// # Ok::<(), manyui_template::TemplateError>(())
    /// ```
    pub fn from_toml(template: &Template, source: &str) -> Result<Values, TemplateError> {
        if source.len() > MAX_TEMPLATE_BYTES {
            return Err(TemplateError::ValuesTooLarge);
        }
        let table = parse(source)?;
        let params = &template.loaded.params;
        for (key, _) in sorted(&table) {
            if key == "revision" {
                return Err(TemplateError::ValuesRevision);
            }
            if !params.contains_key(key.as_str()) {
                return Err(TemplateError::UnknownParameter { name: key.clone() });
            }
        }
        let mut values = Values::new();
        for (name, info) in params {
            let Some(value) = table.get(name.as_str()) else {
                return Err(TemplateError::MissingParameter { name: name.clone() });
            };
            let given = read(name, info, value)?;
            // The same check as filling, so that both refuse alike.
            check(name, info, &given)?;
            values.given.insert(name.clone(), given);
        }
        Ok(values)
    }
}

/// One value, by its parameter's type.
fn read(name: &str, info: &ParamInfo, value: &Toml) -> Result<Given, TemplateError> {
    let wrong = || TemplateError::ParameterType {
        name: name.to_owned(),
        expected: info.ty,
    };
    if is_absent_marker(value) {
        // `check` refuses it where the key may not be absent.
        return Ok(Given::Absent);
    }
    match info.ty {
        ParamType::Text | ParamType::OptionalText => match value {
            Toml::String(text) => Ok(Given::Text(text.clone())),
            _ => Err(wrong()),
        },
        ParamType::Integer | ParamType::OptionalInteger => value
            .as_integer()
            .and_then(|number| u64::try_from(number).ok())
            .map(Given::Integer)
            .ok_or_else(wrong),
        ParamType::Boolean => value.as_bool().map(Given::Boolean).ok_or_else(wrong),
        ParamType::Widget | ParamType::Widgets | ParamType::Structured { .. } => {
            if too_deep(value, MAX_PARAMETER_DEPTH) {
                return Err(TemplateError::ParameterTooDeep {
                    name: name.to_owned(),
                });
            }
            let floats = match info.ty {
                ParamType::Structured { member } => FLOAT_MEMBERS.contains(&member),
                _ => true,
            };
            to_json(value, floats).map(Given::Json).ok_or_else(wrong)
        }
    }
}

/// Whether `value` is a table holding exactly one key, `absent = true`.
fn is_absent_marker(value: &Toml) -> bool {
    value.as_table().is_some_and(|table| {
        table.len() == 1 && matches!(table.get("absent"), Some(Toml::Boolean(true)))
    })
}

/// Whether a value nests deeper than `limit`, counting the value, without
/// recursion.
fn too_deep(value: &Toml, limit: usize) -> bool {
    let mut pending = vec![(value, 1_usize)];
    while let Some((value, depth)) = pending.pop() {
        if depth > limit {
            return true;
        }
        match value {
            Toml::Array(items) => pending.extend(items.iter().map(|item| (item, depth + 1))),
            Toml::Table(table) => pending.extend(table.values().map(|item| (item, depth + 1))),
            _ => {}
        }
    }
    false
}

/// A TOML value in the same shape in JSON, its tables' keys in sorted
/// order; `None` for what `manyui-document/1` has no place for: a
/// datetime, a float that is not finite, or any float unless `floats`,
/// and for the absent marker inside a value, which is never data. Its
/// depth is bounded before (`too_deep`).
fn to_json(value: &Toml, floats: bool) -> Option<Json> {
    Some(match value {
        Toml::String(text) => Json::String(text.clone()),
        Toml::Integer(number) => Json::from(*number),
        Toml::Float(number) if floats => Json::Number(serde_json::Number::from_f64(*number)?),
        Toml::Float(_) | Toml::Datetime(_) => return None,
        Toml::Boolean(flag) => Json::Bool(*flag),
        Toml::Array(items) => Json::Array(
            items
                .iter()
                .map(|item| to_json(item, floats))
                .collect::<Option<_>>()?,
        ),
        Toml::Table(_) if is_absent_marker(value) => return None,
        Toml::Table(table) => {
            let mut object = Map::new();
            for (key, item) in sorted(table) {
                object.insert(key.clone(), to_json(item, floats)?);
            }
            Json::Object(object)
        }
    })
}
