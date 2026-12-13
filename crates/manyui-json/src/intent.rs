//! `manyui-intent/1`: what a browser adapter gives its host's callback, a
//! choice made or an action on an item, as JSON (MUI-032, MUI-033). Nothing
//! here executes anything: the host checks each event against the document
//! it showed (`Interaction::select`, `Document::check_item_intent`) and
//! decides.
use manyui_core::{ItemAction, ItemIntent, PageStep, Select, SortDirection};
use serde::{Deserialize, Serialize};

use crate::{json_error, safe, JsonError};

/// The format's version, the value of its `version` member.
pub const INTENT_VERSION: &str = "manyui-intent/1";

/// The JSON Schema (draft 2020-12) of `manyui-intent/1`.
pub const INTENT_SCHEMA: &str = include_str!("../schema/manyui-intent-1.schema.json");

/// An event for the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A choice was made (MUI-003).
    Choice(Select),
    /// An action on an item of a tree, table or tiles (MUI-027).
    Item(ItemIntent),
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
/// [`crate::MAX_SAFE_INTEGER`] (`unsafe-integer`).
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
                },
            }
        }
    };
    serde_json::to_string(&event).map_err(json_error)
}

/// Read a `manyui-intent/1` event, for a host in Rust. It is not checked
/// against any document: the host does that with the document it showed.
pub fn decode_event(json: &str) -> Result<Event, JsonError> {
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
    })
}
