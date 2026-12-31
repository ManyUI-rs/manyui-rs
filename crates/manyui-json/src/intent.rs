//! `manyui-intent/1`: what a browser adapter gives its host's callback, a
//! choice made, an action on an item, an edit of a text entry or text area
//! (MUI-059), a command
//! or a split moved, as JSON (MUI-032, MUI-033, MUI-048, MUI-061,
//! MUI-070). Nothing here executes anything: the host checks each event
//! against the document it showed (`Interaction::select`,
//! `Document::check_item_intent`, `Document::check_entry_intent`,
//! `Document::check_command_intent`, `Document::check_split_intent`) and
//! decides.
use alloc::{borrow::ToOwned, string::String};

use manyui_core::{
    CaretMove, CommandIntent, CommandName, CommandTarget, EntryIntent, ItemAction, ItemIntent,
    PageStep, Select, SortDirection, SplitIntent, TextEdit,
};
use serde::{Deserialize, Serialize};

use crate::command::{standard_from, standard_to, StandardJson};
use crate::{json_error, safe, JsonError};

/// The format's version, the value of its `version` member.
pub const INTENT_VERSION: &str = "manyui-intent/1";

/// The JSON Schema (draft 2020-12) of `manyui-intent/1`.
pub const INTENT_SCHEMA: &str = include_str!("../schema/manyui-intent-1.schema.json");

/// How deep arrays and objects nest in a valid `manyui-intent/1` event,
/// each `{` and `[` counting one level, the event's own object the first:
/// 3, for an edit moving the caret, `{"edit": {"caret": {"to": 3}}}`.
/// Every other event reaches 2 at most: an item's `action`, a command's
/// `{"item": …}` target or `{"standard": …}` name.
///
/// A contract of this crate, as [`crate::MAX_JSON_DEPTH`] is for a
/// document: no valid event is deeper, and [`decode_event`] refuses deeper
/// JSON as `json.depth` before anything parses it. A later version of the
/// format may raise it, for MUI-069's `{"selection": …}` target, say; its
/// changelog will say so. Since the depth is checked before the version, a
/// later version's event nested deeper is refused by this one as
/// `json.depth`, not `version`.
pub const MAX_INTENT_DEPTH: usize = 3;

/// An event for the host.
///
/// More events may come (MUI-069): match with a wildcard arm that fails
/// closed, refusing an event it does not know.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A choice was made (MUI-003).
    Choice(Select),
    /// An action on an item of a tree, table or tiles (MUI-027).
    Item(ItemIntent),
    /// An edit of a text entry (MUI-048) or a text area (MUI-059).
    Entry(EntryIntent),
    /// A command chosen on an item or a widget (MUI-061, MUI-068).
    Command(CommandIntent),
    /// The width the person gave a region (MUI-070 LR-27): never held,
    /// and never refused for an older revision of the same screen.
    Split(SplitIntent),
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum EventJson {
    Choice {
        version: String,
        screen_id: String,
        choice: String,
    },
    Item {
        version: String,
        screen_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
        widget: String,
        action: ActionJson,
    },
    Entry {
        version: String,
        screen_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
        widget: String,
        edit: EditJson,
    },
    Command {
        version: String,
        screen_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
        widget: String,
        target: TargetJson,
        command: CommandJson,
    },
    Split {
        version: String,
        screen_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
        region: String,
        pixels: u16,
        collapsed: bool,
    },
}

/// `{"item": "a1"}` or `"widget"`; MUI-069 adds `{"selection": …}`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TargetJson {
    Item(String),
    Widget,
}

/// `"rename"`, a host command's ID, or `{"standard": "copy"}`.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum CommandJson {
    Host(String),
    Standard(StandardNameJson),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StandardNameJson {
    standard: StandardJson,
}

/// `"backspace"`, `"delete"`, `{"insert": "a"}`, `{"caret": "left"}` or
/// `{"caret": {"to": 3}}`; MUI-059's stage 2 adds `"undo"`, `"redo"`,
/// `{"caret": "extend_left"}`, `"extend_right"`, `"extend_home"`,
/// `"extend_end"`, `"select_all"` and `{"caret": {"extend_to": 3}}`, read
/// and written from stage 1 and refused by the core until stage 2 (TA-59).
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EditJson {
    Insert(String),
    Backspace,
    Delete,
    Caret(CaretJson),
    Undo,
    Redo,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CaretJson {
    Left,
    Right,
    Home,
    End,
    To(u32),
    ExtendLeft,
    ExtendRight,
    ExtendHome,
    ExtendEnd,
    ExtendTo(u32),
    SelectAll,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum ActionJson {
    Select { item: String },
    Activate { item: String },
    Toggle { item: String },
    Parent { item: String },
    Sort { column: u32, direction: Direction },
    Need { first: u64, count: u32 },
    Back,
    Forward,
    Follow,
    Filter { option: String },
    Page { step: StepJson },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StepJson {
    Previous,
    Next,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    Ascending,
    Descending,
}

/// Write an event as `manyui-intent/1`, compact. Refuses an integer beyond
/// [`crate::MAX_SAFE_INTEGER`] (`unsafe-integer`), and an item action or a
/// command target that this version cannot name (`invalid`).
pub fn encode_event(event: &Event) -> Result<String, JsonError> {
    let version = INTENT_VERSION.to_owned();
    let event = match event {
        Event::Choice(select) => EventJson::Choice {
            version,
            screen_id: select.screen_id.clone(),
            choice: select.choice_id.clone(),
        },
        Event::Item(intent) => {
            let widget = Some(intent.widget.as_str());
            EventJson::Item {
                version,
                screen_id: intent.screen_id.clone(),
                revision: intent.revision.map(|r| safe(r, widget)).transpose()?,
                widget: intent.widget.clone(),
                action: match &intent.action {
                    ItemAction::Select(item) => ActionJson::Select { item: item.clone() },
                    ItemAction::Activate(item) => ActionJson::Activate { item: item.clone() },
                    ItemAction::Toggle(item) => ActionJson::Toggle { item: item.clone() },
                    ItemAction::Parent(item) => ActionJson::Parent { item: item.clone() },
                    ItemAction::Sort { column, direction } => ActionJson::Sort {
                        column: u32::try_from(*column)
                            .map_err(|_| JsonError::widget("unsafe-integer", &intent.widget))?,
                        direction: match direction {
                            SortDirection::Ascending => Direction::Ascending,
                            SortDirection::Descending => Direction::Descending,
                        },
                    },
                    ItemAction::Need { first, count } => ActionJson::Need {
                        first: safe(*first, widget)?,
                        count: *count,
                    },
                    ItemAction::Back => ActionJson::Back,
                    ItemAction::Forward => ActionJson::Forward,
                    ItemAction::Follow => ActionJson::Follow,
                    ItemAction::Filter(option) => ActionJson::Filter {
                        option: option.clone(),
                    },
                    ItemAction::Page(step) => ActionJson::Page {
                        step: match step {
                            PageStep::Previous => StepJson::Previous,
                            PageStep::Next => StepJson::Next,
                        },
                    },
                    // An action this version does not know has no name
                    // here.
                    _ => return Err(JsonError::widget("invalid", &intent.widget)),
                },
            }
        }
        Event::Entry(intent) => EventJson::Entry {
            version,
            screen_id: intent.screen_id.clone(),
            revision: intent
                .revision
                .map(|r| safe(r, Some(intent.widget.as_str())))
                .transpose()?,
            widget: intent.widget.clone(),
            edit: edit_to(&intent.edit),
        },
        Event::Command(intent) => EventJson::Command {
            version,
            screen_id: intent.screen_id.clone(),
            revision: intent
                .revision
                .map(|r| safe(r, Some(intent.widget.as_str())))
                .transpose()?,
            widget: intent.widget.clone(),
            target: match &intent.target {
                CommandTarget::Item(item) => TargetJson::Item(item.clone()),
                CommandTarget::Widget => TargetJson::Widget,
                // A target this version does not know has no name here.
                _ => return Err(JsonError::widget("invalid", &intent.widget)),
            },
            command: match &intent.command {
                CommandName::Host(id) => CommandJson::Host(id.clone()),
                CommandName::Standard(command) => CommandJson::Standard(StandardNameJson {
                    standard: standard_to(*command)?,
                }),
            },
        },
        Event::Split(intent) => EventJson::Split {
            version,
            screen_id: intent.screen_id.clone(),
            revision: intent
                .revision
                .map(|r| safe(r, Some(intent.region.as_str())))
                .transpose()?,
            region: intent.region.clone(),
            pixels: intent.pixels,
            collapsed: intent.collapsed,
        },
    };
    serde_json::to_string(&event).map_err(json_error)
}

fn edit_to(edit: &TextEdit) -> EditJson {
    match edit {
        TextEdit::Insert(text) => EditJson::Insert(text.clone()),
        TextEdit::Backspace => EditJson::Backspace,
        TextEdit::Delete => EditJson::Delete,
        TextEdit::Undo => EditJson::Undo,
        TextEdit::Redo => EditJson::Redo,
        TextEdit::Caret(motion) => EditJson::Caret(match motion {
            CaretMove::Left => CaretJson::Left,
            CaretMove::Right => CaretJson::Right,
            CaretMove::Home => CaretJson::Home,
            CaretMove::End => CaretJson::End,
            CaretMove::To(position) => CaretJson::To(*position),
            CaretMove::ExtendLeft => CaretJson::ExtendLeft,
            CaretMove::ExtendRight => CaretJson::ExtendRight,
            CaretMove::ExtendHome => CaretJson::ExtendHome,
            CaretMove::ExtendEnd => CaretJson::ExtendEnd,
            CaretMove::ExtendTo(position) => CaretJson::ExtendTo(*position),
            CaretMove::SelectAll => CaretJson::SelectAll,
        }),
    }
}

fn edit_from(edit: EditJson) -> TextEdit {
    match edit {
        EditJson::Insert(text) => TextEdit::Insert(text),
        EditJson::Backspace => TextEdit::Backspace,
        EditJson::Delete => TextEdit::Delete,
        EditJson::Undo => TextEdit::Undo,
        EditJson::Redo => TextEdit::Redo,
        EditJson::Caret(motion) => TextEdit::Caret(match motion {
            CaretJson::Left => CaretMove::Left,
            CaretJson::Right => CaretMove::Right,
            CaretJson::Home => CaretMove::Home,
            CaretJson::End => CaretMove::End,
            CaretJson::To(position) => CaretMove::To(position),
            CaretJson::ExtendLeft => CaretMove::ExtendLeft,
            CaretJson::ExtendRight => CaretMove::ExtendRight,
            CaretJson::ExtendHome => CaretMove::ExtendHome,
            CaretJson::ExtendEnd => CaretMove::ExtendEnd,
            CaretJson::ExtendTo(position) => CaretMove::ExtendTo(position),
            CaretJson::SelectAll => CaretMove::SelectAll,
        }),
    }
}

/// Read a `manyui-intent/1` event, for a host in Rust. It is not checked
/// against any document: the host does that with the document it showed.
///
/// JSON whose arrays and objects nest deeper than [`MAX_INTENT_DEPTH`],
/// anywhere, is refused as `json.depth` by [`crate::check_intent_depth`]
/// before anything parses it.
pub fn decode_event(json: &str) -> Result<Event, JsonError> {
    crate::check_intent_depth(json.as_bytes())?;
    #[derive(Deserialize)]
    struct Probe {
        version: Option<String>,
    }
    let probe: Probe = serde_json::from_str(json).map_err(json_error)?;
    if probe.version.as_deref() != Some(INTENT_VERSION) {
        return Err(JsonError::new("version"));
    }
    let event: EventJson = serde_json::from_str(json).map_err(json_error)?;
    Ok(match event {
        EventJson::Choice {
            screen_id, choice, ..
        } => Event::Choice(Select {
            screen_id,
            choice_id: choice,
        }),
        EventJson::Item {
            screen_id,
            revision,
            widget,
            action,
            ..
        } => {
            if let Some(revision) = revision {
                safe(revision, Some(&widget))?;
            }
            let action = match action {
                ActionJson::Select { item } => ItemAction::Select(item),
                ActionJson::Activate { item } => ItemAction::Activate(item),
                ActionJson::Toggle { item } => ItemAction::Toggle(item),
                ActionJson::Parent { item } => ItemAction::Parent(item),
                ActionJson::Sort { column, direction } => ItemAction::Sort {
                    column: usize::try_from(column)
                        .map_err(|_| JsonError::widget("unsafe-integer", &widget))?,
                    direction: match direction {
                        Direction::Ascending => SortDirection::Ascending,
                        Direction::Descending => SortDirection::Descending,
                    },
                },
                ActionJson::Need { first, count } => ItemAction::Need {
                    first: safe(first, Some(&widget))?,
                    count,
                },
                ActionJson::Back => ItemAction::Back,
                ActionJson::Forward => ItemAction::Forward,
                ActionJson::Follow => ItemAction::Follow,
                ActionJson::Filter { option } => ItemAction::Filter(option),
                ActionJson::Page { step } => ItemAction::Page(match step {
                    StepJson::Previous => PageStep::Previous,
                    StepJson::Next => PageStep::Next,
                }),
            };
            Event::Item(ItemIntent {
                screen_id,
                revision,
                widget,
                action,
            })
        }
        EventJson::Entry {
            screen_id,
            revision,
            widget,
            edit,
            ..
        } => {
            if let Some(revision) = revision {
                safe(revision, Some(&widget))?;
            }
            Event::Entry(EntryIntent {
                screen_id,
                revision,
                widget,
                edit: edit_from(edit),
            })
        }
        EventJson::Command {
            screen_id,
            revision,
            widget,
            target,
            command,
            ..
        } => {
            if let Some(revision) = revision {
                safe(revision, Some(&widget))?;
            }
            Event::Command(CommandIntent {
                screen_id,
                revision,
                widget,
                target: match target {
                    TargetJson::Item(item) => CommandTarget::Item(item),
                    TargetJson::Widget => CommandTarget::Widget,
                },
                command: match command {
                    CommandJson::Host(id) => CommandName::Host(id),
                    CommandJson::Standard(name) => {
                        CommandName::Standard(standard_from(name.standard))
                    }
                },
            })
        }
        EventJson::Split {
            screen_id,
            revision,
            region,
            pixels,
            collapsed,
            ..
        } => {
            if let Some(revision) = revision {
                safe(revision, Some(&region))?;
            }
            Event::Split(SplitIntent {
                screen_id,
                revision,
                region,
                pixels,
                collapsed,
            })
        }
    })
}
