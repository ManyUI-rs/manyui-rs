// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The keys of `manyui-document/1` a template writes, with their kinds,
//! from which a parameter's type is inferred (TP-04, TP-10).
//!
//! The names and meanings are those of `manyui-json`'s wire shapes. `id`,
//! `type`, `in` and the marks are handled by the loader itself.

use crate::ParamType;

/// The JSON shape a structured value must have, checked when filling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Array,
    Object,
    /// Any value but `null`, such as a field's value (`"unknown"` or
    /// `{"known": …}`).
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A JSON string.
    Text,
    /// A JSON integer, never negative.
    Integer,
    /// A JSON boolean.
    Boolean,
    /// A group's children: a list of widgets, only ever a parameter, since
    /// the template's own children come from the flat list.
    Children,
    /// Any other member, named as `member` so that two members of different
    /// shapes never share a parameter (a tree's rows are not a table's).
    Structured { member: &'static str, shape: Shape },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Key {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    /// Required in `manyui-document/1`: a template must write it.
    pub(crate) required: bool,
    /// Only a parameter: the host owns the value (TP-10b, TP-21).
    pub(crate) param_only: bool,
}

const fn req(name: &'static str, kind: Kind) -> Key {
    Key {
        name,
        kind,
        required: true,
        param_only: false,
    }
}

const fn opt(name: &'static str, kind: Kind) -> Key {
    Key {
        name,
        kind,
        required: false,
        param_only: false,
    }
}

const fn host(name: &'static str, kind: Kind) -> Key {
    Key {
        name,
        kind,
        required: true,
        param_only: true,
    }
}

const fn structured(member: &'static str, shape: Shape) -> Kind {
    Kind::Structured { member, shape }
}

const TEXT: Kind = Kind::Text;
const INTEGER: Kind = Kind::Integer;
const BOOLEAN: Kind = Kind::Boolean;
const COLUMNS: Kind = structured("columns", Shape::Array);
const WINDOW: Kind = structured("window", Shape::Object);

/// The document-level keys a template writes as such. `format`, `literal`,
/// `widget` and `footer` are the loader's own; `revision` is refused.
pub(crate) const DOCUMENT: &[Key] = &[
    req("screen_id", TEXT),
    req("title", TEXT),
    opt("ok", BOOLEAN),
    opt("back", BOOLEAN),
    opt("dir", TEXT),
    opt("lang", TEXT),
    opt("actions", structured("actions", Shape::Array)),
];

const GROUP: &[Key] = &[req("label", TEXT), opt("children", Kind::Children)];
const TEXTUAL: &[Key] = &[req("text", TEXT)];
const FIELD: &[Key] = &[
    req("label", TEXT),
    req("value", structured("field.value", Shape::Any)),
];
const LABEL_STATE: &[Key] = &[req("label", TEXT), req("state", TEXT)];
const CHOICE: &[Key] = &[req("label", TEXT), req("enabled", BOOLEAN)];
const PROGRESS: &[Key] = &[
    req("label", TEXT),
    req("done", INTEGER),
    opt("total", INTEGER),
    opt("unit", TEXT),
];
const ELAPSED: &[Key] = &[
    req("label", TEXT),
    req("seconds", INTEGER),
    req("running", BOOLEAN),
    req("frame", INTEGER),
];
const TREE: &[Key] = &[
    req("columns", COLUMNS),
    req("rows", structured("tree.rows", Shape::Array)),
    opt("window", WINDOW),
    opt("ancestors", structured("ancestors", Shape::Array)),
    opt("focused", TEXT),
];
const TABLE: &[Key] = &[
    req("columns", COLUMNS),
    opt("sort", structured("sort", Shape::Object)),
    req("rows", structured("table.rows", Shape::Array)),
    opt("window", WINDOW),
    opt("focused", TEXT),
];
const TILES: &[Key] = &[
    req("equivalent", TEXT),
    req("tiles", structured("tiles", Shape::Array)),
    opt("selected", TEXT),
    opt("shading", TEXT),
    opt("fallback", TEXT),
];
const LINK: &[Key] = &[
    req("label", TEXT),
    req("target", structured("link.target", Shape::Object)),
];
const STATUS: &[Key] = &[req("label", TEXT), req("value", TEXT), req("tone", TEXT)];
const FILTER: &[Key] = &[
    req("applies_to", TEXT),
    req("label", TEXT),
    req("options", structured("filter.options", Shape::Array)),
    opt("selected", TEXT),
];
const PAGER: &[Key] = &[
    req("applies_to", TEXT),
    req("label", TEXT),
    req("previous", BOOLEAN),
    req("next", BOOLEAN),
];
const UNTRUSTED: &[Key] = &[
    req("label", TEXT),
    req("lines", structured("lines", Shape::Array)),
];
const SECRET_ENTRY: &[Key] = &[
    req("label", TEXT),
    opt("repeat", TEXT),
    host("length", INTEGER),
    req("cursor", BOOLEAN),
];
const TEXT_ENTRY: &[Key] = &[
    req("label", TEXT),
    host("value", TEXT),
    host("caret", INTEGER),
    req("max_length", INTEGER),
    req("enabled", BOOLEAN),
    opt("error", TEXT),
];
const DRAWING: &[Key] = &[
    req("name", TEXT),
    req("text", TEXT),
    req("strokes", structured("strokes", Shape::Array)),
];
const INSTRUMENT: &[Key] = &[
    req("kind", TEXT),
    req("name", TEXT),
    req("text", TEXT),
    opt("display", TEXT),
    opt("ranges", structured("ranges", Shape::Array)),
    req("traits", structured("traits", Shape::Object)),
];

/// The keys of a widget type of `manyui-document/1`, but `type` and `id`;
/// `None` for a type it does not have. The slot is refused before.
pub(crate) fn widget_keys(type_name: &str) -> Option<&'static [Key]> {
    Some(match type_name {
        "group" => GROUP,
        "text" | "muted" | "warning" => TEXTUAL,
        "field" => FIELD,
        "check" | "step" => LABEL_STATE,
        "choice" => CHOICE,
        "progress" => PROGRESS,
        "elapsed" => ELAPSED,
        "tree" => TREE,
        "table" => TABLE,
        "tiles" => TILES,
        "link" => LINK,
        "status" => STATUS,
        "filter" => FILTER,
        "pager" => PAGER,
        "untrusted" => UNTRUSTED,
        "secret_entry" => SECRET_ENTRY,
        "text_entry" => TEXT_ENTRY,
        "drawing" => DRAWING,
        "instrument" => INSTRUMENT,
        _ => return None,
    })
}

/// The kind of a key inside a structured value written in the template,
/// such as a column's `header` or a field value's `known`, where a
/// parameter may stand. `None` where this version takes none: the whole
/// value is then the parameter.
pub(crate) fn nested_kind(key: &str) -> Option<Kind> {
    Some(match key {
        // Columns, a field's known value, a link's target, a sort's
        // direction, a filter option's label.
        "header" | "align" | "known" | "route" | "external" | "direction" | "label" => TEXT,
        // A window, a sort's column.
        "offset" | "total" | "column" => INTEGER,
        _ => return None,
    })
}

/// The parameter type a key of this kind gives, its shape, and whether it
/// may be filled as absent.
pub(crate) fn param_info(kind: Kind, required: bool) -> (ParamType, Shape, bool) {
    match kind {
        Kind::Text if required => (ParamType::Text, Shape::Any, false),
        Kind::Text => (ParamType::OptionalText, Shape::Any, true),
        Kind::Integer if required => (ParamType::Integer, Shape::Any, false),
        Kind::Integer => (ParamType::OptionalInteger, Shape::Any, true),
        Kind::Boolean => (ParamType::Boolean, Shape::Any, false),
        Kind::Children => (ParamType::Widgets, Shape::Array, false),
        Kind::Structured { member, shape } => {
            (ParamType::Structured { member }, shape, !required)
        }
    }
}
