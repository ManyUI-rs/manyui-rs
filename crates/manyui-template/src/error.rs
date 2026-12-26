// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Why a template was refused when loaded, or a fill refused.
//!
//! Errors name keys, widget IDs and parameter names, which come from the
//! template, never a value a host gave for a parameter (MUI-010).

use crate::ParamType;

/// Where in a template a load error was found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Place {
    /// A document-level key.
    Document,
    /// The `[[widget]]` or `[[footer]]` table with this ID.
    Widget(String),
    /// The `[[widget]]` table at this position, from 1, which has no ID of
    /// its own, such as a whole-widget parameter.
    WidgetTable(usize),
    /// The `[[footer]]` table at this position, from 1, which has no ID of
    /// its own.
    FooterTable(usize),
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Document => f.write_str("the document"),
            Self::Widget(id) => write!(f, "widget `{id}`"),
            Self::WidgetTable(index) => write!(f, "[[widget]] table {index}"),
            Self::FooterTable(index) => write!(f, "[[footer]] table {index}"),
        }
    }
}

/// Why a template was not loaded, or not filled.
///
/// The variants are stable; more may come, so a `match` needs a wildcard.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TemplateError {
    // Loading (TP-01 to TP-04, TP-10 to TP-14, TP-20b to TP-23).
    /// The file is over [`crate::MAX_TEMPLATE_BYTES`] (TP-20b).
    TooLarge,
    /// The template, or the values read by [`crate::Values::from_toml`],
    /// are not TOML. The position is the line and column, from 1, that the
    /// `toml` crate gave, when it gave one.
    Syntax {
        position: Option<(usize, usize)>,
        message: String,
    },
    /// `format = "manyui-template/1"` is missing, has another value, or is
    /// not the first line that is neither blank nor a comment, written
    /// with `format` as a bare key (not `"format"`) (TP-01).
    Format,
    /// A key `manyui-document/1` does not have there, such as a misspelt
    /// one, a secret entry's characters, or a document-level column mark
    /// (column marks are written on their tree or table, TP-04).
    UnknownKey { place: Place, key: String },
    /// A key `manyui-document/1` requires is missing.
    MissingKey { place: Place, key: String },
    /// A value written in the template has the wrong type for its key, such
    /// as a number where a text goes, or a date, or is outside what the key
    /// takes: an integer over its bound (2^53 − 1, `u32` or `u8`, as in
    /// `manyui-document/1`), or a name it does not have, such as a tone.
    WrongType { place: Place, key: String },
    /// A widget type `manyui-document/1` does not have.
    UnknownType { place: Place, name: String },
    /// A `slot`, or a private view: on-screen-only content is never in a
    /// template (TP-21).
    OnScreenOnly { place: Place },
    /// `revision` is set by the host at each fill, never in a template
    /// (TP-23).
    Revision,
    /// `id`, `type` or `in` written as a parameter: structure never comes
    /// from data (TP-10).
    StructureParameter { place: Place, key: String },
    /// A mark (`literal`, `untrusted`, `literal_columns`,
    /// `untrusted_columns`, `requires_full_view`) or `actions` written as a
    /// parameter: they are written in the template, or added in code after
    /// filling, so that IDs from data never mark a widget or turn a choice
    /// into an action, and no value turns off a full view (TP-04, TP-10,
    /// FV-03).
    MarkParameter { place: Place, key: String },
    /// A value the host owns written statically: a text entry's `value`
    /// and `caret`, a secret entry's `length` (TP-10b, TP-21).
    MustBeParameter { place: Place, key: String },
    /// A parameter where this version takes none: an element of a list, or
    /// a place inside a value that is not one of those listed in the
    /// crate's documentation, such as a link target's `route`. `key` is
    /// the path as written, such as `target.route` or `ancestors[0]`. The
    /// whole value can be the parameter instead.
    NestedParameter { place: Place, key: String },
    /// A parameter not written `{ param = "name" }`, or with a name that is
    /// empty, too long, called `slot` or `revision`, or holds other than
    /// ASCII letters, digits, `_`, `-` and `.`.
    ParameterName { place: Place, key: String },
    /// `{ message = "…" }`: message catalogues (TP-13) are not supported in
    /// this version.
    MessageUnsupported { place: Place, key: String },
    /// A whole-widget parameter's table holds keys other than `in` and
    /// `param` (TP-10).
    WidgetParameter { place: Place },
    /// A group's `children` written in the template: its children are the
    /// `[[widget]]` tables naming it in `in`, or one list-of-widgets
    /// parameter.
    StaticChildren { place: Place },
    /// Two widgets of the template have this ID (TP-02).
    DuplicateId { id: String },
    /// No `[[widget]]` table has no `in`: there is no root (TP-02).
    NoRoot,
    /// A second `[[widget]]` table without `in` (TP-02).
    SecondRoot { place: Place },
    /// `in` names no group defined earlier in the file: an unknown ID, a
    /// later group, the widget itself, or a widget that is not a group.
    /// Since a group must come before its children, there is no cycle.
    UnknownGroup { place: Place, group: String },
    /// `in` names a group whose children already ended: a widget outside it
    /// came after them (TP-02).
    GroupReopened { place: Place, group: String },
    /// `in` names a group whose children are a parameter.
    ChildrenFromParameter { place: Place, group: String },
    /// A group in the footer, which is a flat list (TP-03).
    GroupInFooter { place: Place },
    /// A widget type the footer never holds under `manyui-core`'s rules: a
    /// choice, tree, table, tiles, link, filter, pager, untrusted text,
    /// drawing or instrument (TP-03). Column marks are thus never on the
    /// footer.
    NotInFooter { place: Place, name: String },
    /// A `[[footer]]` table with `in` (TP-03).
    FooterIn { place: Place },
    /// More than [`crate::MAX_TEMPLATE_WIDGETS`] widget and footer tables
    /// (TP-20b).
    TooManyWidgets,
    /// Groups nested deeper than [`manyui_json::GROUP_DEPTH`], or a value
    /// nested deeper than [`crate::MAX_VALUE_DEPTH`] (TP-20b).
    TooDeep { place: Place },
    /// A parameter used at two places with different types (TP-10).
    ParameterTypes { name: String },
    /// A whole-widget or list-of-widgets parameter used at two places: its
    /// widgets' IDs would collide at every fill (TP-10a).
    WidgetParameterTwice { name: String },

    // Reading values from TOML (TP-15).
    /// The values given to [`crate::Values::from_toml`] are over
    /// [`crate::MAX_TEMPLATE_BYTES`], as a template is bounded (TP-20b).
    ValuesTooLarge,
    /// A `revision` key in the values given to
    /// [`crate::Values::from_toml`]: the host sets the revision with
    /// [`crate::Values::revision`] (TP-23). No parameter is called
    /// `revision`.
    ValuesRevision,

    // Filling (TP-10a, TP-11, TP-20).
    /// The same parameter given twice in [`crate::Values`].
    RepeatedParameter { name: String },
    /// [`crate::Values::revision`] called twice.
    RepeatedRevision,
    /// A revision over [`manyui_json::MAX_SAFE_INTEGER`] (2^53 − 1), which
    /// `manyui-document/1` cannot hold.
    RevisionTooLarge,
    /// A parameter the template does not have.
    UnknownParameter { name: String },
    /// A parameter of the template not given: every one is filled (TP-11).
    MissingParameter { name: String },
    /// A parameter given a value of another type, or of the wrong shape;
    /// nothing ([`crate::Values::absent`], or `{ absent = true }` in TOML)
    /// for a parameter whose key may not be absent; or, read from TOML, a
    /// value `manyui-document/1` has no place for: a datetime, a negative
    /// integer for an integer parameter, or a float where the key takes
    /// none or that is not finite.
    ParameterType { name: String, expected: ParamType },
    /// A parameter given a value of its type that the key at `key` does not
    /// take: an integer over its bound, a name it does not have (such as
    /// an alignment or a tone), or a language tag of the wrong syntax.
    ParameterValue { name: String, key: String },
    /// A structured parameter nested deeper than
    /// [`crate::MAX_PARAMETER_DEPTH`].
    ParameterTooDeep { name: String },
    /// Widgets brought by this parameter reuse an ID of the template, of
    /// another parameter, or their own (TP-10a).
    ParameterId { name: String },
    /// The filled document was refused by `manyui-json` and `manyui-core`
    /// (TP-20), with the code and IDs they give.
    Document(manyui_json::JsonError),
}

impl std::fmt::Display for TemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(
                f,
                "the template is over {} bytes",
                crate::MAX_TEMPLATE_BYTES
            ),
            Self::Syntax { position, message } => {
                f.write_str("not TOML")?;
                if let Some((line, column)) = position {
                    write!(f, " at line {line}, column {column}")?;
                }
                write!(f, ": {message}")
            }
            Self::Format => write!(
                f,
                "the template must begin with `format = \"{}\"`, `format` a bare key, \
                 on its first line that is neither blank nor a comment",
                crate::FORMAT
            ),
            Self::UnknownKey { place, key } => write!(f, "{place}: unknown key `{key}`"),
            Self::MissingKey { place, key } => write!(f, "{place}: missing key `{key}`"),
            Self::WrongType { place, key } => write!(f, "{place}: `{key}` has the wrong type"),
            Self::UnknownType { place, name } => write!(f, "{place}: unknown widget type `{name}`"),
            Self::OnScreenOnly { place } => {
                write!(f, "{place}: on-screen-only content is never in a template")
            }
            Self::Revision => f.write_str("`revision` is set when filling, never in a template"),
            Self::StructureParameter { place, key } => {
                write!(f, "{place}: `{key}` is never a parameter")
            }
            Self::MarkParameter { place, key } => {
                write!(f, "{place}: the mark `{key}` is never a parameter")
            }
            Self::MustBeParameter { place, key } => {
                write!(f, "{place}: `{key}` must be a parameter")
            }
            Self::NestedParameter { place, key } => {
                write!(
                    f,
                    "{place}: no parameter is supported at `{key}` in this version"
                )
            }
            Self::ParameterName { place, key } => {
                write!(f, "{place}: `{key}` holds a parameter without a valid name")
            }
            Self::MessageUnsupported { place, key } => write!(
                f,
                "{place}: `{key}`: messages are not supported in this version"
            ),
            Self::WidgetParameter { place } => write!(
                f,
                "{place}: a whole-widget parameter holds only `in` and `param`"
            ),
            Self::StaticChildren { place } => write!(
                f,
                "{place}: a group's children are tables naming it in `in`, or a parameter"
            ),
            Self::DuplicateId { id } => write!(f, "the widget ID `{id}` is repeated"),
            Self::NoRoot => f.write_str("no [[widget]] table without `in`: no root"),
            Self::SecondRoot { place } => write!(f, "{place}: a second root, without `in`"),
            Self::UnknownGroup { place, group } => {
                write!(f, "{place}: `in` names no earlier group `{group}`")
            }
            Self::GroupReopened { place, group } => {
                write!(f, "{place}: the children of group `{group}` already ended")
            }
            Self::ChildrenFromParameter { place, group } => write!(
                f,
                "{place}: the children of group `{group}` are a parameter"
            ),
            Self::GroupInFooter { place } => write!(f, "{place}: a group in the footer"),
            Self::NotInFooter { place, name } => {
                write!(f, "{place}: the footer never holds a `{name}`")
            }
            Self::FooterIn { place } => write!(f, "{place}: a footer widget takes no `in`"),
            Self::TooManyWidgets => write!(
                f,
                "the template has more than {} widgets",
                crate::MAX_TEMPLATE_WIDGETS
            ),
            Self::TooDeep { place } => write!(f, "{place}: nested too deep"),
            Self::ParameterTypes { name } => {
                write!(f, "the parameter `{name}` is used with two types")
            }
            Self::WidgetParameterTwice { name } => {
                write!(f, "the widget parameter `{name}` is used at two places")
            }
            Self::ValuesTooLarge => {
                write!(f, "the values are over {} bytes", crate::MAX_TEMPLATE_BYTES)
            }
            Self::ValuesRevision => f.write_str(
                "`revision` is set by the host with `Values::revision`, never read from values",
            ),
            Self::RepeatedParameter { name } => {
                write!(f, "the parameter `{name}` is given twice")
            }
            Self::RepeatedRevision => f.write_str("the revision is given twice"),
            Self::RevisionTooLarge => {
                write!(f, "the revision is over {}", manyui_json::MAX_SAFE_INTEGER)
            }
            Self::UnknownParameter { name } => write!(f, "unknown parameter `{name}`"),
            Self::MissingParameter { name } => write!(f, "missing parameter `{name}`"),
            Self::ParameterType { name, expected } => {
                write!(f, "the parameter `{name}` takes {expected}")
            }
            Self::ParameterValue { name, key } => {
                write!(
                    f,
                    "the value of parameter `{name}` is not one `{key}` takes"
                )
            }
            Self::ParameterTooDeep { name } => {
                write!(f, "the parameter `{name}` is nested too deep")
            }
            Self::ParameterId { name } => {
                write!(f, "the widgets of parameter `{name}` reuse a widget ID")
            }
            Self::Document(error) => write!(f, "the filled document was refused: {error}"),
        }
    }
}

impl std::error::Error for TemplateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Document(error) => Some(error),
            _ => None,
        }
    }
}
