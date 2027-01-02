// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The wire shapes of item commands, shortcuts and standard commands
//! (MUI-061, MUI-068 §8): top-level objects by widget or choice ID, read
//! and written in their members' order, so that decoding then encoding
//! gives back the same bytes.
use alloc::{
    borrow::ToOwned,
    format,
    string::{String, ToString},
    vec::Vec,
};

use core::fmt;
use core::marker::PhantomData;

use manyui_core::{ItemCommand, Shortcut, ShortcutKey, StandardCommand, StandardDecl};
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::JsonError;

/// A JSON object kept as its members, in order. A repeated member is kept
/// too, for `manyui-core` to refuse it by name rather than one silently
/// replacing the other.
pub(crate) struct Keyed<V>(pub(crate) Vec<(String, V)>);

impl<V: Serialize> Serialize for Keyed<V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de, V: Deserialize<'de>> Deserialize<'de> for Keyed<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Members<V>(PhantomData<V>);

        impl<'de, V: Deserialize<'de>> Visitor<'de> for Members<V> {
            type Value = Keyed<V>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object by widget ID")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Keyed<V>, A::Error> {
                let mut members = Vec::new();
                while let Some(member) = access.next_entry::<String, V>()? {
                    members.push(member);
                }
                Ok(Keyed(members))
            }
        }

        deserializer.deserialize_map(Members(PhantomData))
    }
}

/// `{"id": "rename", "label": "Rename", "enabled": true, "destructive":
/// false, "shortcut": {"key": "f2"}}`, the shortcut only when given.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ItemCommandJson {
    id: String,
    label: String,
    enabled: bool,
    destructive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcut: Option<ShortcutJson>,
}

/// `{"key": "r", "primary": true}`: each modifier written only when held,
/// and refused as `false`, as `ok` and `back` are.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShortcutJson {
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    primary: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shift: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alt: Option<bool>,
}

/// `{"command": "copy", "enabled": true}`, the shortcut only when given.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StandardDeclJson {
    command: StandardJson,
    enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcut: Option<ShortcutJson>,
}

/// A standard command's name: `copy`, `cut`, `paste`, `select_all`,
/// `undo`, `back` or `forward`.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StandardJson {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Back,
    Forward,
}

pub(crate) fn standard_to(command: StandardCommand) -> Result<StandardJson, JsonError> {
    Ok(match command {
        StandardCommand::Copy => StandardJson::Copy,
        StandardCommand::Cut => StandardJson::Cut,
        StandardCommand::Paste => StandardJson::Paste,
        StandardCommand::SelectAll => StandardJson::SelectAll,
        StandardCommand::Undo => StandardJson::Undo,
        StandardCommand::Back => StandardJson::Back,
        StandardCommand::Forward => StandardJson::Forward,
        // A command this version does not know has no name here.
        _ => return Err(JsonError::new("invalid")),
    })
}

pub(crate) fn standard_from(command: StandardJson) -> StandardCommand {
    match command {
        StandardJson::Copy => StandardCommand::Copy,
        StandardJson::Cut => StandardCommand::Cut,
        StandardJson::Paste => StandardCommand::Paste,
        StandardJson::SelectAll => StandardCommand::SelectAll,
        StandardJson::Undo => StandardCommand::Undo,
        StandardJson::Back => StandardCommand::Back,
        StandardJson::Forward => StandardCommand::Forward,
    }
}

pub(crate) fn command_to(
    command: &ItemCommand,
    widget: &str,
) -> Result<ItemCommandJson, JsonError> {
    Ok(ItemCommandJson {
        id: command.id.clone(),
        label: command.label.clone(),
        enabled: command.enabled,
        destructive: command.destructive,
        shortcut: command
            .shortcut
            .map(|shortcut| shortcut_to(&shortcut, widget))
            .transpose()?,
    })
}

pub(crate) fn command_from(json: ItemCommandJson, widget: &str) -> Result<ItemCommand, JsonError> {
    Ok(ItemCommand {
        id: json.id,
        label: json.label,
        enabled: json.enabled,
        destructive: json.destructive,
        shortcut: json
            .shortcut
            .map(|shortcut| shortcut_from(shortcut, widget))
            .transpose()?,
    })
}

pub(crate) fn standard_decl_to(
    declared: &StandardDecl,
    widget: &str,
) -> Result<StandardDeclJson, JsonError> {
    Ok(StandardDeclJson {
        command: standard_to(declared.command)?,
        enabled: declared.enabled,
        shortcut: declared
            .shortcut
            .map(|shortcut| shortcut_to(&shortcut, widget))
            .transpose()?,
    })
}

pub(crate) fn standard_decl_from(
    json: StandardDeclJson,
    widget: &str,
) -> Result<StandardDecl, JsonError> {
    Ok(StandardDecl {
        command: standard_from(json.command),
        enabled: json.enabled,
        shortcut: json
            .shortcut
            .map(|shortcut| shortcut_from(shortcut, widget))
            .transpose()?,
    })
}

/// A shortcut of `widget`, a tree, table or tiles, or an action's choice.
pub(crate) fn shortcut_to(shortcut: &Shortcut, widget: &str) -> Result<ShortcutJson, JsonError> {
    let key = match shortcut.key {
        ShortcutKey::Letter(letter) => letter.to_string(),
        ShortcutKey::Digit(digit) => digit.to_string(),
        ShortcutKey::F(number) => format!("f{number}"),
        ShortcutKey::Delete => "delete".to_owned(),
        ShortcutKey::Insert => "insert".to_owned(),
        ShortcutKey::Enter => "enter".to_owned(),
        // A key this version does not know has no name here.
        _ => return Err(JsonError::widget("shortcut.key", widget)),
    };
    Ok(ShortcutJson {
        key,
        primary: shortcut.primary.then_some(true),
        shift: shortcut.shift.then_some(true),
        alt: shortcut.alt.then_some(true),
    })
}

/// Read a shortcut. Its key is checked by `manyui-core` (`shortcut.key`,
/// `shortcut.case`); a name that is no key at all is `shortcut.key` here.
pub(crate) fn shortcut_from(json: ShortcutJson, widget: &str) -> Result<Shortcut, JsonError> {
    if [json.primary, json.shift, json.alt].contains(&Some(false)) {
        return Err(JsonError::new("json.shape"));
    }
    let key = key_from(&json.key).ok_or_else(|| JsonError::widget("shortcut.key", widget))?;
    Ok(Shortcut {
        primary: json.primary.is_some(),
        shift: json.shift.is_some(),
        alt: json.alt.is_some(),
        key,
    })
}

/// A key by its name: one character for a letter or a digit, `f1` to
/// `f12` (any number, for the core to refuse, but written without a
/// leading zero), `delete`, `insert` or `enter` (MUI-068 MK-07c).
fn key_from(name: &str) -> Option<ShortcutKey> {
    match name {
        "delete" => return Some(ShortcutKey::Delete),
        "insert" => return Some(ShortcutKey::Insert),
        "enter" => return Some(ShortcutKey::Enter),
        _ => {}
    }
    let mut characters = name.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        // `to_digit` takes only the ASCII digits.
        return Some(match character.to_digit(10) {
            Some(digit) => ShortcutKey::Digit(digit as u8),
            None => ShortcutKey::Letter(character),
        });
    }
    let number: u8 = name.strip_prefix('f')?.parse().ok()?;
    (format!("f{number}") == name).then_some(ShortcutKey::F(number))
}
