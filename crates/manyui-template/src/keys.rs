// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The keys of `manyui-document/1` a template writes, with their kinds,
//! from which a parameter's type is inferred (TP-04, TP-10).
//!
//! The names and meanings are those of `manyui-json`'s wire shapes, and so
//! are the bounds of integers and the names an enumerated text takes, so
//! that a value `manyui-json` would refuse is refused by name, at load or
//! when filling (TP-11). `id`, `type`, `in` and the marks are handled by
//! the loader itself.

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

/// What a text must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextRule {
    /// Any text: `manyui-core` checks it.
    Any,
    /// One of these names, such as a status's tone.
    OneOf(&'static [&'static str]),
    /// The name of an instrument kind of `manyui-core`.
    InstrumentKind,
    /// A BCP 47 tag, by syntax only, as `Document::with_lang` checks it.
    Lang,
}

impl TextRule {
    pub(crate) fn allows(self, text: &str) -> bool {
        match self {
            Self::Any => true,
            Self::OneOf(names) => names.contains(&text),
            Self::InstrumentKind => manyui_core::InstrumentKind::from_name(text).is_some(),
            Self::Lang => lang(text),
        }
    }
}

/// Subtags of 1 to 8 ASCII letters or digits, the first of letters, at
/// most `MAX_LANG_BYTES` in all.
fn lang(text: &str) -> bool {
    let subtag = |tag: &str, first: bool| {
        (1..=8).contains(&tag.len())
            && tag.bytes().all(|byte| {
                if first {
                    byte.is_ascii_alphabetic()
                } else {
                    byte.is_ascii_alphanumeric()
                }
            })
    };
    text.len() <= manyui_core::MAX_LANG_BYTES
        && text
            .split('-')
            .enumerate()
            .all(|(index, tag)| subtag(tag, index == 0))
}

/// What a value given for a parameter is checked against when filling,
/// besides its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    None,
    Text(TextRule),
    Max(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A JSON string.
    Text(TextRule),
    /// A JSON integer, from 0 to `max`.
    Integer { max: u64 },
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

const fn one_of(names: &'static [&'static str]) -> Kind {
    Kind::Text(TextRule::OneOf(names))
}

impl Kind {
    /// What a parameter at a key of this kind is checked against.
    pub(crate) fn check(self) -> Check {
        match self {
            Self::Text(rule) => Check::Text(rule),
            Self::Integer { max } => Check::Max(max),
            Self::Boolean | Self::Children | Self::Structured { .. } => Check::None,
        }
    }

    /// Whether a scalar written in the template fits this kind; any value
    /// fits a structured one, which `manyui-json` checks.
    pub(crate) fn fits(self, value: &toml::Value) -> bool {
        match self {
            Self::Text(rule) => value.as_str().is_some_and(|text| rule.allows(text)),
            Self::Integer { max } => value
                .as_integer()
                .and_then(|number| u64::try_from(number).ok())
                .is_some_and(|number| number <= max),
            Self::Boolean => value.as_bool().is_some(),
            Self::Children | Self::Structured { .. } => true,
        }
    }
}

/// The integers of `manyui-document/1`: what a JavaScript number holds
/// exactly, a `u32` or a `u8`.
const SAFE: u64 = manyui_json::MAX_SAFE_INTEGER;
const U32: u64 = u32::MAX as u64;
const U8: u64 = u8::MAX as u64;

const TEXT: Kind = Kind::Text(TextRule::Any);
const SAFE_INTEGER: Kind = Kind::Integer { max: SAFE };
const U32_INTEGER: Kind = Kind::Integer { max: U32 };
const BOOLEAN: Kind = Kind::Boolean;

const DIR: Kind = one_of(&["ltr", "rtl"]);
const CHECK_STATE: Kind = one_of(&["passed", "failed", "skipped", "pending"]);
const STEP_STATE: Kind = one_of(&["started", "done", "failed"]);
const STATUS_TONE: Kind = one_of(&["neutral", "positive", "caution", "critical"]);
const SHADING: Kind = one_of(&["flat", "cushion"]);
const REPEAT: Kind = one_of(&["first", "second"]);
const ALIGN: Kind = one_of(&["start", "end"]);
const SORT_DIRECTION: Kind = one_of(&["ascending", "descending"]);
const COLUMNS: Kind = structured("columns", Shape::Array);
const WINDOW: Kind = structured("window", Shape::Object);

/// The document-level keys a template writes as such. `format`, the marks
/// `literal` and `actions`, `widget` and `footer` are the loader's own;
/// `revision` is refused.
pub(crate) const DOCUMENT: &[Key] = &[
    req("screen_id", TEXT),
    req("title", TEXT),
    opt("ok", BOOLEAN),
    opt("back", BOOLEAN),
    opt("dir", DIR),
    opt("lang", Kind::Text(TextRule::Lang)),
    // The focus zone a new screen starts in (MUI-075 IF-10): a literal, or
    // a parameter, since where the person came from is run-time state; the
    // filled document is checked by the core like any other.
    opt("initial_focus", TEXT),
];

const GROUP: &[Key] = &[req("label", TEXT), opt("children", Kind::Children)];
const TEXTUAL: &[Key] = &[req("text", TEXT)];
const FIELD: &[Key] = &[
    req("label", TEXT),
    req("value", structured("field.value", Shape::Any)),
];
const CHECK: &[Key] = &[req("label", TEXT), req("state", CHECK_STATE)];
const STEP: &[Key] = &[req("label", TEXT), req("state", STEP_STATE)];
const CHOICE: &[Key] = &[req("label", TEXT), req("enabled", BOOLEAN)];
const PROGRESS: &[Key] = &[
    req("label", TEXT),
    req("done", SAFE_INTEGER),
    opt("total", SAFE_INTEGER),
    opt("unit", TEXT),
];
const ELAPSED: &[Key] = &[
    req("label", TEXT),
    req("seconds", SAFE_INTEGER),
    req("running", BOOLEAN),
    req("frame", Kind::Integer { max: U8 }),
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
    opt("shading", SHADING),
    opt("fallback", TEXT),
];
const LINK: &[Key] = &[
    req("label", TEXT),
    req("target", structured("link.target", Shape::Object)),
];
const STATUS: &[Key] = &[
    req("label", TEXT),
    req("value", TEXT),
    req("tone", STATUS_TONE),
];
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
    opt("repeat", REPEAT),
    host("length", U32_INTEGER),
    req("cursor", BOOLEAN),
];
const TEXT_ENTRY: &[Key] = &[
    req("label", TEXT),
    host("value", TEXT),
    host("caret", U32_INTEGER),
    req("max_length", U32_INTEGER),
    req("enabled", BOOLEAN),
    opt("error", TEXT),
];
const DRAWING: &[Key] = &[
    req("name", TEXT),
    req("text", TEXT),
    req("strokes", structured("strokes", Shape::Array)),
];
const INSTRUMENT: &[Key] = &[
    req("kind", Kind::Text(TextRule::InstrumentKind)),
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
        "check" => CHECK,
        "step" => STEP,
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

/// The kind of a place inside a structured value written in the template,
/// where a parameter may stand, by its path from the member: such as
/// `columns[].header` or `window.total`. `None` where this version takes
/// none, at any depth: the whole value is then the parameter. A link's
/// target is never assembled from parts, so that no text from data
/// becomes a route or URL on its own.
pub(crate) fn nested_kind(path: &str) -> Option<Kind> {
    Some(match path {
        "columns[].header" | "field.value.known" | "filter.options[].label" => TEXT,
        "columns[].align" => ALIGN,
        "sort.direction" => SORT_DIRECTION,
        "sort.column" => U32_INTEGER,
        "window.offset" | "window.total" => SAFE_INTEGER,
        _ => return None,
    })
}

/// The parameter type a key of this kind gives, its shape, and whether it
/// may be filled as absent.
pub(crate) fn param_info(kind: Kind, required: bool) -> (ParamType, Shape, bool) {
    match kind {
        Kind::Text(_) if required => (ParamType::Text, Shape::Any, false),
        Kind::Text(_) => (ParamType::OptionalText, Shape::Any, true),
        Kind::Integer { .. } if required => (ParamType::Integer, Shape::Any, false),
        Kind::Integer { .. } => (ParamType::OptionalInteger, Shape::Any, true),
        Kind::Boolean => (ParamType::Boolean, Shape::Any, false),
        Kind::Children => (ParamType::Widgets, Shape::Array, false),
        Kind::Structured { member, shape } => (ParamType::Structured { member }, shape, !required),
    }
}
