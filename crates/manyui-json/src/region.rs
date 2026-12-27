// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The wire shapes of layout regions and split hints (MUI-070 LR-08):
//! top-level objects by group ID, `{"places": {"role": "navigation"}}` and
//! `{"places": {"pixels": 220, "cells": 24, "collapsed": false}}`, read and
//! written in their members' order.
use manyui_core::{RegionRole, SplitHint};
use serde::{Deserialize, Serialize};

use crate::JsonError;

/// `{"role": "navigation"}`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegionJson {
    role: RoleJson,
}

/// A region's role: `toolbar`, `navigation`, `main` or `aside`.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoleJson {
    Toolbar,
    Navigation,
    Main,
    Aside,
}

/// `{"pixels": 220, "cells": 24, "collapsed": false}`, each width only
/// when given.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SplitJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pixels: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cells: Option<u16>,
    collapsed: bool,
}

/// The role of the region `group`.
pub(crate) fn region_to(role: RegionRole, group: &str) -> Result<RegionJson, JsonError> {
    let role = match role {
        RegionRole::Toolbar => RoleJson::Toolbar,
        RegionRole::Navigation => RoleJson::Navigation,
        RegionRole::Main => RoleJson::Main,
        RegionRole::Aside => RoleJson::Aside,
        // A role this version does not know has no name here.
        _ => return Err(JsonError::widget("invalid", group)),
    };
    Ok(RegionJson { role })
}

pub(crate) fn region_from(json: RegionJson) -> RegionRole {
    match json.role {
        RoleJson::Toolbar => RegionRole::Toolbar,
        RoleJson::Navigation => RegionRole::Navigation,
        RoleJson::Main => RegionRole::Main,
        RoleJson::Aside => RegionRole::Aside,
    }
}

pub(crate) fn split_to(hint: &SplitHint) -> SplitJson {
    SplitJson {
        pixels: hint.pixels,
        cells: hint.cells,
        collapsed: hint.collapsed,
    }
}

pub(crate) fn split_from(json: SplitJson) -> SplitHint {
    SplitHint {
        pixels: json.pixels,
        cells: json.cells,
        collapsed: json.collapsed,
    }
}
