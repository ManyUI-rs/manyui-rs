// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Loading: the TOML parsed once, its structure checked, and the checked
//! form built, a `manyui-document/1` tree with a placeholder where each
//! parameter goes (TP-31).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value as Json};
use toml::Value as Toml;

use crate::keys::{self, Check, Key, Kind, Shape};
use crate::{
    ParamType, Place, TemplateError, FORMAT, MAX_NAME_BYTES, MAX_TEMPLATE_BYTES,
    MAX_TEMPLATE_WIDGETS, MAX_VALUE_DEPTH,
};

/// One step of the path to a place in the document's JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Seg {
    Key(String),
    Index(usize),
}

/// Where a parameter's value goes.
#[derive(Clone, Debug)]
pub(crate) struct Placement {
    pub(crate) path: Vec<Seg>,
    pub(crate) name: String,
    /// A document-level `ok` or `back`, which `manyui-document/1` writes
    /// only as `true`: `false` leaves it out.
    pub(crate) omit_false: bool,
    /// What the value is checked against, besides its type.
    pub(crate) check: Check,
    /// The key as written, such as `caret` or `columns[0].align`, named
    /// when a value does not pass `check`.
    pub(crate) key: String,
}

/// A parameter's type, the shape of its value, and whether it may be
/// filled as absent. Two places share a name only with the same info.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParamInfo {
    pub(crate) ty: ParamType,
    pub(crate) shape: Shape,
    pub(crate) optional: bool,
}

/// The checked form of a template.
#[derive(Clone, Debug)]
pub(crate) struct Loaded {
    pub(crate) base: Json,
    pub(crate) placements: Vec<Placement>,
    pub(crate) params: BTreeMap<String, ParamInfo>,
    pub(crate) ids: BTreeSet<String>,
}

/// Never parameters: structure never comes from data (TP-10).
const STRUCTURE: [&str; 3] = ["id", "type", "in"];
/// Never parameters either (TP-04, TP-10): a mark, or `actions`, which
/// turns choices into actions, is written in the template or added in code.
const MARKS: [&str; 5] = [
    "literal",
    "untrusted",
    "literal_columns",
    "untrusted_columns",
    "actions",
];
/// On-screen-only content, never in a template (TP-21).
const ON_SCREEN_ONLY: [&str; 3] = ["slot", "private_view", "on_screen"];
/// Document-level keys the loader handles itself.
const DOCUMENT_OWN: [&str; 6] = [
    "format",
    "literal",
    "actions",
    "requires_full_view",
    "widget",
    "footer",
];
/// Widget types the footer never holds, as `manyui-core` has it.
const NOT_IN_FOOTER: [&str; 10] = [
    "choice",
    "tree",
    "table",
    "tiles",
    "link",
    "filter",
    "pager",
    "untrusted",
    "drawing",
    "instrument",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeKind {
    Widget,
    /// A group whose children are the tables naming it in `in`.
    Group,
    /// A group whose children are a parameter.
    ParamGroup,
    /// A whole-widget parameter.
    Param,
}

struct Node {
    kind: NodeKind,
    /// The widget's JSON object, without the children of a `Group`.
    object: Map<String, Json>,
    /// Placements relative to the widget.
    placements: Vec<Placement>,
    children: Vec<usize>,
}

struct Parsed {
    id: Option<String>,
    parent: Option<String>,
    place: Place,
    node: Node,
    literal_columns: Vec<u32>,
    untrusted_columns: Vec<u32>,
}

#[derive(Default)]
struct Loader {
    params: BTreeMap<String, ParamInfo>,
}

pub(crate) fn load(source: &str) -> Result<Loaded, TemplateError> {
    if source.len() > MAX_TEMPLATE_BYTES {
        return Err(TemplateError::TooLarge);
    }
    let top = parse(source)?;
    if top.get("format").and_then(Toml::as_str) != Some(FORMAT) || !format_first(source) {
        return Err(TemplateError::Format);
    }
    let mut loader = Loader::default();
    let mut placements = Vec::new();
    let mut document = Map::new();
    document.insert(
        "version".to_owned(),
        Json::String(manyui_json::VERSION.to_owned()),
    );

    // Document-level keys.
    for (key, value) in sorted(&top) {
        let key = key.as_str();
        if key == "revision" {
            return Err(TemplateError::Revision);
        }
        if DOCUMENT_OWN.contains(&key) {
            continue;
        }
        match keys::DOCUMENT.iter().find(|spec| spec.name == key) {
            Some(spec) => {
                let omit_false = key == "ok" || key == "back";
                let json =
                    loader.key_value(spec, value, &Place::Document, &mut placements, omit_false)?;
                if !(omit_false && json == Json::Bool(false)) {
                    document.insert(key.to_owned(), json);
                }
            }
            None => return Err(unknown_key(&Place::Document, key, value)),
        }
    }
    for spec in keys::DOCUMENT {
        if spec.required && !top.contains_key(spec.name) {
            return Err(TemplateError::MissingKey {
                place: Place::Document,
                key: spec.name.to_owned(),
            });
        }
    }
    // Lists of widget IDs, written in the template only (TP-04).
    for key in ["actions", "literal"] {
        let Some(value) = top.get(key) else {
            continue;
        };
        if is_param_table(value) {
            return Err(TemplateError::MarkParameter {
                place: Place::Document,
                key: key.to_owned(),
            });
        }
        let list = string_list(value).ok_or_else(|| TemplateError::WrongType {
            place: Place::Document,
            key: key.to_owned(),
        })?;
        document.insert(key.to_owned(), Json::Array(list));
    }
    // Structure, never a parameter (FV-03, TP-10): no value filled at run
    // time can turn it off. Written only as `true`, as `manyui-document/1`
    // writes it.
    if let Some(value) = top.get("requires_full_view") {
        let key = "requires_full_view".to_owned();
        if is_param_table(value) {
            return Err(TemplateError::MarkParameter {
                place: Place::Document,
                key,
            });
        }
        if value.as_bool() != Some(true) {
            return Err(TemplateError::WrongType {
                place: Place::Document,
                key,
            });
        }
        document.insert(key, Json::Bool(true));
    }

    let empty: Vec<Toml> = Vec::new();
    let widgets = table_list(&top, "widget", &empty)?;
    let footers = table_list(&top, "footer", &empty)?;
    if widgets.len() + footers.len() > MAX_TEMPLATE_WIDGETS {
        return Err(TemplateError::TooManyWidgets);
    }

    let mut ids = BTreeSet::new();
    let mut literal_columns = Vec::new();
    let mut untrusted_columns = Vec::new();

    // The body, flat and depth first (TP-02).
    let mut nodes: Vec<Node> = Vec::new();
    let mut root: Option<usize> = None;
    // The groups still open, from the root: a widget's `in` names one of
    // them, and the groups after it end there.
    let mut open: Vec<(String, usize)> = Vec::new();
    let mut closed: BTreeSet<String> = BTreeSet::new();
    let mut param_groups: BTreeSet<String> = BTreeSet::new();
    for (index, entry) in widgets.iter().enumerate() {
        let fallback = Place::WidgetTable(index + 1);
        let Some(table) = entry.as_table() else {
            return Err(TemplateError::WrongType {
                place: fallback,
                key: "widget".to_owned(),
            });
        };
        let parsed = loader.widget(table, fallback, false)?;
        if let Some(id) = &parsed.id {
            if !ids.insert(id.clone()) {
                return Err(TemplateError::DuplicateId { id: id.clone() });
            }
        }
        let at = nodes.len();
        let depth = match &parsed.parent {
            None => {
                if root.is_some() {
                    return Err(TemplateError::SecondRoot {
                        place: parsed.place,
                    });
                }
                root = Some(at);
                1
            }
            Some(group) => {
                if let Some(position) = open.iter().position(|(id, _)| id == group) {
                    for (ended, _) in open.drain(position + 1..) {
                        closed.insert(ended);
                    }
                    let parent = open[position].1;
                    nodes[parent].children.push(at);
                    open.len() + 1
                } else if closed.contains(group) {
                    return Err(TemplateError::GroupReopened {
                        place: parsed.place,
                        group: group.clone(),
                    });
                } else if param_groups.contains(group) {
                    return Err(TemplateError::ChildrenFromParameter {
                        place: parsed.place,
                        group: group.clone(),
                    });
                } else {
                    return Err(TemplateError::UnknownGroup {
                        place: parsed.place,
                        group: group.clone(),
                    });
                }
            }
        };
        let kind = parsed.node.kind;
        let group = matches!(kind, NodeKind::Group | NodeKind::ParamGroup);
        if group && depth > manyui_json::GROUP_DEPTH {
            return Err(TemplateError::TooDeep {
                place: parsed.place,
            });
        }
        if let Some(id) = parsed.id {
            match kind {
                NodeKind::Group => open.push((id.clone(), at)),
                NodeKind::ParamGroup => {
                    param_groups.insert(id.clone());
                }
                NodeKind::Widget | NodeKind::Param => {}
            }
            for column in parsed.literal_columns {
                literal_columns.push(column_mark(&id, column));
            }
            for column in parsed.untrusted_columns {
                untrusted_columns.push(column_mark(&id, column));
            }
        }
        nodes.push(parsed.node);
    }
    let Some(root) = root else {
        return Err(TemplateError::NoRoot);
    };
    let mut path = vec![Seg::Key("root".to_owned())];
    let root = emit(&nodes, root, &mut path, &mut placements);
    document.insert("root".to_owned(), root);

    // The footer, a flat list (TP-03).
    let mut footer = Vec::with_capacity(footers.len());
    for (index, entry) in footers.iter().enumerate() {
        let fallback = Place::FooterTable(index + 1);
        let Some(table) = entry.as_table() else {
            return Err(TemplateError::WrongType {
                place: fallback,
                key: "footer".to_owned(),
            });
        };
        let parsed = loader.widget(table, fallback, true)?;
        // The footer holds no tree or table, so no column mark: `widget`
        // refuses both.
        if let Some(id) = &parsed.id {
            if !ids.insert(id.clone()) {
                return Err(TemplateError::DuplicateId { id: id.clone() });
            }
        }
        let nodes = [parsed.node];
        let mut path = vec![Seg::Key("footer".to_owned()), Seg::Index(index)];
        footer.push(emit(&nodes, 0, &mut path, &mut placements));
    }
    if !footer.is_empty() {
        document.insert("footer".to_owned(), Json::Array(footer));
    }
    if !literal_columns.is_empty() {
        document.insert("literal_columns".to_owned(), Json::Array(literal_columns));
    }
    if !untrusted_columns.is_empty() {
        document.insert(
            "untrusted_columns".to_owned(),
            Json::Array(untrusted_columns),
        );
    }
    Ok(Loaded {
        base: Json::Object(document),
        placements,
        params: loader.params,
        ids,
    })
}

impl Loader {
    /// One `[[widget]]` or `[[footer]]` table.
    fn widget(
        &mut self,
        table: &toml::Table,
        fallback: Place,
        footer: bool,
    ) -> Result<Parsed, TemplateError> {
        let place = match table.get("id").and_then(Toml::as_str) {
            Some(id) => Place::Widget(id.to_owned()),
            None => fallback,
        };
        let parent = match table.get("in") {
            None => None,
            Some(_) if footer => return Err(TemplateError::FooterIn { place }),
            Some(value) if is_param_table(value) => {
                return Err(TemplateError::StructureParameter {
                    place,
                    key: "in".to_owned(),
                })
            }
            Some(Toml::String(group)) => Some(group.clone()),
            Some(_) => {
                return Err(TemplateError::WrongType {
                    place,
                    key: "in".to_owned(),
                })
            }
        };

        // A whole widget as a parameter: only `in` and `param` (TP-10).
        if let Some(name) = table.get("param") {
            if table
                .keys()
                .any(|key| key.as_str() != "param" && key.as_str() != "in")
            {
                return Err(TemplateError::WidgetParameter { place });
            }
            let name = match name {
                Toml::String(name) if valid_name(name) => name.clone(),
                _ => {
                    return Err(TemplateError::ParameterName {
                        place,
                        key: "param".to_owned(),
                    })
                }
            };
            self.register(
                &name,
                ParamInfo {
                    ty: ParamType::Widget,
                    shape: Shape::Object,
                    optional: false,
                },
            )?;
            return Ok(Parsed {
                id: None,
                parent,
                place,
                node: Node {
                    kind: NodeKind::Param,
                    object: Map::new(),
                    placements: vec![Placement {
                        path: Vec::new(),
                        name,
                        omit_false: false,
                        check: Check::None,
                        key: "param".to_owned(),
                    }],
                    children: Vec::new(),
                },
                literal_columns: Vec::new(),
                untrusted_columns: Vec::new(),
            });
        }

        let type_name = match table.get("type") {
            None => {
                return Err(TemplateError::MissingKey {
                    place,
                    key: "type".to_owned(),
                })
            }
            Some(value) if is_param_table(value) => {
                return Err(TemplateError::StructureParameter {
                    place,
                    key: "type".to_owned(),
                })
            }
            Some(Toml::String(name)) => name.as_str(),
            Some(_) => {
                return Err(TemplateError::WrongType {
                    place,
                    key: "type".to_owned(),
                })
            }
        };
        if ON_SCREEN_ONLY.contains(&type_name) {
            return Err(TemplateError::OnScreenOnly { place });
        }
        let Some(specs) = keys::widget_keys(type_name) else {
            return Err(TemplateError::UnknownType {
                place,
                name: type_name.to_owned(),
            });
        };
        let id = match table.get("id") {
            None => {
                return Err(TemplateError::MissingKey {
                    place,
                    key: "id".to_owned(),
                })
            }
            Some(value) if is_param_table(value) => {
                return Err(TemplateError::StructureParameter {
                    place,
                    key: "id".to_owned(),
                })
            }
            Some(Toml::String(id)) => id.clone(),
            Some(_) => {
                return Err(TemplateError::WrongType {
                    place,
                    key: "id".to_owned(),
                })
            }
        };
        if footer && type_name == "group" {
            return Err(TemplateError::GroupInFooter { place });
        }
        if footer && NOT_IN_FOOTER.contains(&type_name) {
            return Err(TemplateError::NotInFooter {
                place,
                name: type_name.to_owned(),
            });
        }

        let collection = type_name == "tree" || type_name == "table";
        let mut object = Map::new();
        object.insert("type".to_owned(), Json::String(type_name.to_owned()));
        object.insert("id".to_owned(), Json::String(id.clone()));
        let mut placements = Vec::new();
        let mut literal_columns = Vec::new();
        let mut untrusted_columns = Vec::new();
        for (key, value) in sorted(table) {
            let key = key.as_str();
            if STRUCTURE.contains(&key) {
                continue;
            }
            if key == "literal_columns" || key == "untrusted_columns" {
                if is_param_table(value) {
                    return Err(TemplateError::MarkParameter {
                        place,
                        key: key.to_owned(),
                    });
                }
                if !collection {
                    return Err(TemplateError::UnknownKey {
                        place,
                        key: key.to_owned(),
                    });
                }
                let Some(columns) = column_list(value) else {
                    return Err(TemplateError::WrongType {
                        place,
                        key: key.to_owned(),
                    });
                };
                if key == "literal_columns" {
                    literal_columns = columns;
                } else {
                    untrusted_columns = columns;
                }
                continue;
            }
            match specs.iter().find(|spec| spec.name == key) {
                Some(spec) => {
                    let json = self.key_value(spec, value, &place, &mut placements, false)?;
                    object.insert(key.to_owned(), json);
                }
                None => return Err(unknown_key(&place, key, value)),
            }
        }
        for spec in specs {
            if spec.required && !table.contains_key(spec.name) {
                return Err(TemplateError::MissingKey {
                    place,
                    key: spec.name.to_owned(),
                });
            }
        }
        let kind = match type_name {
            "group" if object.contains_key("children") => NodeKind::ParamGroup,
            "group" => NodeKind::Group,
            _ => NodeKind::Widget,
        };
        Ok(Parsed {
            id: Some(id),
            parent,
            place,
            node: Node {
                kind,
                object,
                placements,
                children: Vec::new(),
            },
            literal_columns,
            untrusted_columns,
        })
    }

    /// The value of a key of `manyui-document/1`, static or a parameter.
    fn key_value(
        &mut self,
        spec: &Key,
        value: &Toml,
        place: &Place,
        placements: &mut Vec<Placement>,
        omit_false: bool,
    ) -> Result<Json, TemplateError> {
        if let Some(name) = placeholder(value, place, spec.name)? {
            let (ty, shape, optional) = keys::param_info(spec.kind, spec.required);
            self.register(
                &name,
                ParamInfo {
                    ty,
                    shape,
                    optional,
                },
            )?;
            placements.push(Placement {
                path: vec![Seg::Key(spec.name.to_owned())],
                name,
                omit_false,
                check: spec.kind.check(),
                key: spec.name.to_owned(),
            });
            return Ok(Json::Null);
        }
        if spec.param_only {
            return Err(TemplateError::MustBeParameter {
                place: place.clone(),
                key: spec.name.to_owned(),
            });
        }
        match spec.kind {
            Kind::Text(_) | Kind::Integer { .. } | Kind::Boolean => {
                // In the bounds and among the names `manyui-json` takes, so
                // that a written value never makes every fill fail.
                if !spec.kind.fits(value) {
                    return Err(TemplateError::WrongType {
                        place: place.clone(),
                        key: spec.name.to_owned(),
                    });
                }
                Ok(scalar(value))
            }
            Kind::Children => Err(TemplateError::StaticChildren {
                place: place.clone(),
            }),
            Kind::Structured { member, .. } => {
                let mut path = vec![Seg::Key(spec.name.to_owned())];
                self.structured(value, place, member, &mut path, placements, 1)
            }
        }
    }

    /// A structured value written in the template, as JSON, with the
    /// parameters it holds at the places `keys::nested_kind` lists, by
    /// their path from `member`. A scalar written at such a place is
    /// checked as a parameter there would be.
    fn structured(
        &mut self,
        value: &Toml,
        place: &Place,
        member: &'static str,
        path: &mut Vec<Seg>,
        placements: &mut Vec<Placement>,
        depth: usize,
    ) -> Result<Json, TemplateError> {
        if depth > MAX_VALUE_DEPTH {
            return Err(TemplateError::TooDeep {
                place: place.clone(),
            });
        }
        let wrong = |path: &[Seg]| TemplateError::WrongType {
            place: place.clone(),
            key: written(path),
        };
        Ok(match value {
            Toml::String(_) | Toml::Integer(_) | Toml::Boolean(_) => {
                if let Some(kind) = keys::nested_kind(&pattern(member, path)) {
                    if !kind.fits(value) {
                        return Err(wrong(path.as_slice()));
                    }
                }
                scalar(value)
            }
            // No place a parameter may stand takes a float.
            Toml::Float(_) if keys::nested_kind(&pattern(member, path)).is_some() => {
                return Err(wrong(path.as_slice()))
            }
            Toml::Float(number) => match serde_json::Number::from_f64(*number) {
                Some(number) => Json::Number(number),
                None => return Err(wrong(path.as_slice())),
            },
            Toml::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    path.push(Seg::Index(index));
                    if placeholder(item, place, last_key(path))?.is_some() {
                        return Err(TemplateError::NestedParameter {
                            place: place.clone(),
                            key: written(path),
                        });
                    }
                    out.push(self.structured(item, place, member, path, placements, depth + 1)?);
                    path.pop();
                }
                Json::Array(out)
            }
            Toml::Table(table) => {
                let mut out = Map::new();
                for (name, item) in sorted(table) {
                    path.push(Seg::Key(name.clone()));
                    if let Some(param) = placeholder(item, place, name)? {
                        let Some(kind) = keys::nested_kind(&pattern(member, path)) else {
                            return Err(TemplateError::NestedParameter {
                                place: place.clone(),
                                key: written(path),
                            });
                        };
                        let (ty, shape, optional) = keys::param_info(kind, true);
                        self.register(
                            &param,
                            ParamInfo {
                                ty,
                                shape,
                                optional,
                            },
                        )?;
                        placements.push(Placement {
                            path: path.clone(),
                            name: param,
                            omit_false: false,
                            check: kind.check(),
                            key: written(path),
                        });
                        out.insert(name.clone(), Json::Null);
                    } else {
                        let json =
                            self.structured(item, place, member, path, placements, depth + 1)?;
                        out.insert(name.clone(), json);
                    }
                    path.pop();
                }
                Json::Object(out)
            }
            // A date or time: `manyui-document/1` has none.
            _ => return Err(wrong(path.as_slice())),
        })
    }

    /// A parameter used here with this info: the same as wherever else the
    /// name is used (TP-10). A widget or list of widgets goes at one place
    /// only: at two, its IDs would always collide (TP-10a).
    fn register(&mut self, name: &str, info: ParamInfo) -> Result<(), TemplateError> {
        match self.params.get(name) {
            Some(known) if *known != info => Err(TemplateError::ParameterTypes {
                name: name.to_owned(),
            }),
            Some(_) if matches!(info.ty, ParamType::Widget | ParamType::Widgets) => {
                Err(TemplateError::WidgetParameterTwice {
                    name: name.to_owned(),
                })
            }
            Some(_) => Ok(()),
            None => {
                self.params.insert(name.to_owned(), info);
                Ok(())
            }
        }
    }
}

/// A string, integer or boolean as JSON.
fn scalar(value: &Toml) -> Json {
    match value {
        Toml::String(text) => Json::String(text.clone()),
        Toml::Integer(number) => Json::from(*number),
        Toml::Boolean(flag) => Json::Bool(*flag),
        _ => Json::Null,
    }
}

/// A path as the template writes it, from the widget's key, such as
/// `columns[0].align`.
fn written(path: &[Seg]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            Seg::Key(key) if out.is_empty() => out.push_str(key),
            Seg::Key(key) => {
                out.push('.');
                out.push_str(key);
            }
            Seg::Index(index) => {
                out.push('[');
                out.push_str(&index.to_string());
                out.push(']');
            }
        }
    }
    out
}

/// A path from the member, without indices, such as `columns[].align`: the
/// widget's key (the first step) is replaced by the member's name.
fn pattern(member: &str, path: &[Seg]) -> String {
    let mut out = member.to_owned();
    for seg in path.iter().skip(1) {
        match seg {
            Seg::Key(key) => {
                out.push('.');
                out.push_str(key);
            }
            Seg::Index(_) => out.push_str("[]"),
        }
    }
    out
}

/// The last key of a path, for the refusals that name a key.
fn last_key(path: &[Seg]) -> &str {
    path.iter()
        .rev()
        .find_map(|seg| match seg {
            Seg::Key(key) => Some(key.as_str()),
            Seg::Index(_) => None,
        })
        .unwrap_or("")
}

/// The name in `{ param = "name" }`, `None` for any other value. Refuses
/// `{ message = … }`, a parameter at a structure key or a mark, and a
/// malformed parameter.
fn placeholder(value: &Toml, place: &Place, key: &str) -> Result<Option<String>, TemplateError> {
    let Some(table) = value.as_table() else {
        return Ok(None);
    };
    if table.contains_key("message") {
        return Err(TemplateError::MessageUnsupported {
            place: place.clone(),
            key: key.to_owned(),
        });
    }
    let Some(name) = table.get("param") else {
        return Ok(None);
    };
    if STRUCTURE.contains(&key) {
        return Err(TemplateError::StructureParameter {
            place: place.clone(),
            key: key.to_owned(),
        });
    }
    if MARKS.contains(&key) {
        return Err(TemplateError::MarkParameter {
            place: place.clone(),
            key: key.to_owned(),
        });
    }
    match name {
        Toml::String(name) if table.len() == 1 && valid_name(name) => Ok(Some(name.clone())),
        _ => Err(TemplateError::ParameterName {
            place: place.clone(),
            key: key.to_owned(),
        }),
    }
}

/// The error for a key the place does not have: a structure key or a mark
/// written as a parameter is named as such.
fn unknown_key(place: &Place, key: &str, value: &Toml) -> TemplateError {
    let place = place.clone();
    let key = key.to_owned();
    if is_param_table(value) {
        if MARKS.contains(&key.as_str()) {
            return TemplateError::MarkParameter { place, key };
        }
        if STRUCTURE.contains(&key.as_str()) {
            return TemplateError::StructureParameter { place, key };
        }
    }
    TemplateError::UnknownKey { place, key }
}

fn is_param_table(value: &Toml) -> bool {
    value
        .as_table()
        .is_some_and(|table| table.contains_key("param"))
}

/// Names no parameter takes: `slot`, and `revision`, which the host sets
/// (TP-23), so that a values table's `revision` key is never a parameter.
const RESERVED_NAMES: [&str; 2] = ["slot", "revision"];

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && !RESERVED_NAMES.contains(&name)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn table_list<'a>(
    top: &'a toml::Table,
    key: &str,
    empty: &'a [Toml],
) -> Result<&'a [Toml], TemplateError> {
    match top.get(key) {
        None => Ok(empty),
        Some(Toml::Array(items)) => Ok(items.as_slice()),
        Some(_) => Err(TemplateError::WrongType {
            place: Place::Document,
            key: key.to_owned(),
        }),
    }
}

fn string_list(value: &Toml) -> Option<Vec<Json>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(|text| Json::String(text.to_owned())))
        .collect()
}

fn column_list(value: &Toml) -> Option<Vec<u32>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_integer().and_then(|n| u32::try_from(n).ok()))
        .collect()
}

fn column_mark(widget: &str, column: u32) -> Json {
    serde_json::json!({ "widget": widget, "column": column })
}

/// A node of the body as JSON at `path`, its placements made absolute.
fn emit(
    nodes: &[Node],
    index: usize,
    path: &mut Vec<Seg>,
    placements: &mut Vec<Placement>,
) -> Json {
    let node = &nodes[index];
    for placement in &node.placements {
        let mut full = path.clone();
        full.extend(placement.path.iter().cloned());
        placements.push(Placement {
            path: full,
            ..placement.clone()
        });
    }
    match node.kind {
        NodeKind::Param => Json::Null,
        NodeKind::Group => {
            let mut object = node.object.clone();
            let mut children = Vec::with_capacity(node.children.len());
            for (position, &child) in node.children.iter().enumerate() {
                path.push(Seg::Key("children".to_owned()));
                path.push(Seg::Index(position));
                children.push(emit(nodes, child, path, placements));
                path.pop();
                path.pop();
            }
            object.insert("children".to_owned(), Json::Array(children));
            Json::Object(object)
        }
        NodeKind::Widget | NodeKind::ParamGroup => Json::Object(node.object.clone()),
    }
}

/// `source` parsed as one TOML table, or the syntax error with its line
/// and column; for templates and, in `values`, for values.
pub(crate) fn parse(source: &str) -> Result<toml::Table, TemplateError> {
    // Only `message()`, the line and the column: never `{error}` or
    // `to_string()`, whose `Display` prints the source line, and so a
    // value, under a caret (TP-11).
    toml::from_str(source).map_err(|error| TemplateError::Syntax {
        position: error.span().map(|span| line_column(source, span.start)),
        message: error.message().to_owned(),
    })
}

/// The line and column, from 1, of a byte offset.
fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let before = source.get(..offset).unwrap_or(source);
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

/// The entries of `table` in the order of their keys, whatever the `toml`
/// crate's features: with `preserve_order`, which another crate of the same
/// build could turn on, a table keeps the file's order instead. Errors are
/// thus reported, and values placed, in the same order in every build.
pub(crate) fn sorted(table: &toml::Table) -> Vec<(&String, &Toml)> {
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_unstable_by_key(|(key, _)| *key);
    entries
}

/// Whether the first line that is neither blank nor a comment sets
/// `format` (TP-01): a reader sees the format before anything else.
fn format_first(source: &str) -> bool {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    for line in source.lines() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        return line
            .strip_prefix("format")
            .is_some_and(|rest| rest.trim_start().starts_with('='));
    }
    false
}
