// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The wire shapes of row icons and presentations (MUI-071 GV-02, GV-28):
//! top-level objects by widget ID, `{"files": {"docs": "folder"}}` and
//! `{"files": {"grid": {"detail": 1}}}` or `{"files": "grid"}`, read and
//! written in their members' order.
use alloc::{borrow::ToOwned, string::String};

use manyui_core::{Icon, Presentation};
use serde::{Deserialize, Serialize};

use crate::JsonError;

/// The icon named `name` for the item `item` of `widget`: a name this
/// version does not know is refused (`icon.name`), never guessed (GV-02).
pub(crate) fn icon_from(name: &str, widget: &str, item: &str) -> Result<Icon, JsonError> {
    Icon::from_name(name).ok_or_else(|| JsonError {
        item: Some(item.to_owned()),
        ..JsonError::widget("icon.name", widget)
    })
}

/// The name of `icon` on `widget`; an icon this version does not know has
/// none.
pub(crate) fn icon_to(icon: Icon, widget: &str) -> Result<String, JsonError> {
    if Icon::ALL.contains(&icon) {
        Ok(icon.name().to_owned())
    } else {
        Err(JsonError::widget("invalid", widget))
    }
}

/// `"grid"`, or `{"grid": {"detail": 1}}` with a detail column: one form
/// for each, so that decoding then encoding gives the same bytes.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum PresentationJson {
    Name(String),
    Grid(GridJson),
}

/// `{"grid": {"detail": 1}}`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GridJson {
    grid: DetailJson,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DetailJson {
    detail: u32,
}

/// The presentation of `widget`: a name this version does not know, such
/// as `"cascade"` (GV-29, later), is refused (`presentation.name`).
pub(crate) fn presentation_from(
    json: PresentationJson,
    widget: &str,
) -> Result<Presentation, JsonError> {
    match json {
        PresentationJson::Name(name) if name == "grid" => Ok(Presentation::Grid { detail: None }),
        PresentationJson::Name(_) => Err(JsonError::widget("presentation.name", widget)),
        PresentationJson::Grid(GridJson { grid }) => Ok(Presentation::Grid {
            detail: Some(crate::count(grid.detail, widget)?),
        }),
    }
}

pub(crate) fn presentation_to(
    presentation: &Presentation,
    widget: &str,
) -> Result<PresentationJson, JsonError> {
    match presentation {
        Presentation::Grid { detail: None } => Ok(PresentationJson::Name("grid".to_owned())),
        Presentation::Grid {
            detail: Some(detail),
        } => Ok(PresentationJson::Grid(GridJson {
            grid: DetailJson {
                detail: crate::narrow(*detail, widget)?,
            },
        })),
        // A presentation this version does not know has no name here.
        _ => Err(JsonError::widget("invalid", widget)),
    }
}
