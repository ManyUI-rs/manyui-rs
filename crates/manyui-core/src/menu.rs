// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The model of a row menu (MUI-068 §7, MUI-061 IA-20 to IA-24): which
//! entries the menu of a row or tile lists, in which order and sections,
//! what each one's intent names, its title, and how a shortcut's hint is
//! written. Every renderer that draws a row menu takes them from here, so
//! that two renderers' menus cannot drift.
//!
//! Nothing here draws, decodes a key or keeps a menu open. What stays a
//! renderer's: which keys it receives (MK-12), the keys it gives the
//! standard commands on its platform (SC-05), and the box, its focus, its
//! paging and its pointer (CM-09, CM-15 to CM-18). A menu is renderer
//! state, never part of the document or of an intent until an entry is
//! chosen (IA-23); choosing one gives a [`crate::CommandIntent`] with the
//! entry's command and target, checked by
//! [`Document::check_command_intent`] (CM-02).
use crate::{
    CommandName, CommandTarget, Document, Labels, Shortcut, ShortcutKey, StandardCommand, Widget,
};

/// Where an entry stands in a row menu (MUI-068 SC-11, MUI-061 IA-24):
/// Copy, Cut and Paste first, then the host's commands, then its
/// destructive ones. The variants are in that order, so that sorting by
/// them gives the menu's order. A renderer sets two sections apart with a
/// separator ([`menu_separator_before`]).
///
/// More sections may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MenuSection {
    /// The standard commands Copy, Cut and Paste that the widget declares
    /// (SC-11), in the order declared.
    Standard,
    /// The host's commands that apply to the item (IA-02) and are not
    /// destructive, in the host's order.
    Host,
    /// The host's destructive commands that apply to the item, in the
    /// host's order, set apart (IA-24).
    Destructive,
}

/// One entry of a row menu ([`menu_entries`]): what choosing it gives, and
/// what it shows.
///
/// Built only by [`menu_entries`]. Two lists of entries compare equal when
/// they have the same commands, targets, labels, enabled states, sections
/// and host keys, as a menu kept open across revisions needs (CM-13).
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    /// The command its intent names (SC-03).
    pub command: CommandName,
    /// What its intent acts on (CM-04): the item for a host command, Copy
    /// and Cut; the widget for Paste.
    pub target: CommandTarget,
    /// The host's label; empty for a standard command, which is labelled
    /// from [`Labels::standard`]: see [`Self::text`].
    pub label: String,
    /// A disabled entry is drawn, skipped by Up and Down and never chosen
    /// (CM-07).
    pub enabled: bool,
    pub section: MenuSection,
    /// The host's key for it: [`crate::ItemCommand::shortcut`] or
    /// [`crate::StandardDecl::shortcut`]. A standard command also has the
    /// renderer's own key (SC-05), which [`Self::hint`] takes.
    pub shortcut: Option<Shortcut>,
}

impl MenuEntry {
    /// The entry's text: the host's label, or for a standard command its
    /// label in `labels` (SC-11).
    pub fn text<'a>(&'a self, labels: &Labels<'a>) -> &'a str {
        match &self.command {
            CommandName::Standard(command) => labels.standard(*command).unwrap_or_default(),
            CommandName::Host(_) => self.label.as_str(),
        }
    }

    /// The hint drawn beside the entry (MUI-068 MK-19, MUI-061 IA-16), as
    /// [`shortcut_hint`] writes it with `labels`: that of the first of its
    /// keys that acts on the renderer's screen, `acts` saying which do.
    /// Its keys are the host's ([`Self::shortcut`]), then, for a standard
    /// command, the renderer's own, `standard_key` giving it by platform
    /// (SC-05). `None` when none acts: a key the renderer does not receive
    /// has no hint (MK-12), and the entry stays reachable from the menu.
    pub fn hint(
        &self,
        labels: &Labels<'_>,
        standard_key: impl Fn(StandardCommand) -> Option<Shortcut>,
        acts: impl Fn(&Shortcut) -> bool,
    ) -> Option<String> {
        let renderer = match &self.command {
            CommandName::Standard(command) => standard_key(*command),
            CommandName::Host(_) => None,
        };
        self.shortcut
            .into_iter()
            .chain(renderer)
            .find(&acts)
            .and_then(|shortcut| shortcut_hint(&shortcut, labels))
    }
}

/// The entries of the menu of the row or tile `item` of the tree, table or
/// tiles `widget` (MUI-068 CM-01, SC-11, MUI-061 IA-02, IA-24), in the
/// menu's order: the Copy, Cut and Paste that the widget declares, in the
/// order declared; then the host's commands that apply to the item, in
/// the host's order; then its destructive ones. Disabled entries are
/// listed (CM-07). Select all, Undo, Back and Forward are not row entries
/// (SC-11).
///
/// None on a screen where no command acts, one holding a secret entry or a
/// slot (MK-05a, MK-06), and none for an item without an applicable
/// command, which opens no menu (CM-06).
pub fn menu_entries(document: &Document, widget: &str, item: &str) -> Vec<MenuEntry> {
    if !commands_act(document) {
        return Vec::new();
    }
    let mut entries = Vec::new();
    for declared in document.standard_commands(widget) {
        let target = match declared.command {
            StandardCommand::Copy | StandardCommand::Cut => CommandTarget::Item(item.to_owned()),
            StandardCommand::Paste => CommandTarget::Widget,
            _ => continue,
        };
        entries.push(MenuEntry {
            command: CommandName::Standard(declared.command),
            target,
            label: String::new(),
            enabled: declared.enabled,
            section: MenuSection::Standard,
            shortcut: declared.shortcut,
        });
    }
    for command in document.applicable_commands(widget, item) {
        let section = if command.destructive {
            MenuSection::Destructive
        } else {
            MenuSection::Host
        };
        entries.push(MenuEntry {
            command: CommandName::Host(command.id.clone()),
            target: CommandTarget::Item(item.to_owned()),
            label: command.label.clone(),
            enabled: command.enabled,
            section,
            shortcut: command.shortcut,
        });
    }
    // A stable sort: each section keeps the host's order.
    entries.sort_by_key(|entry| entry.section);
    entries
}

/// Whether a widget of `document` has a row menu (MUI-068 CM-01, CM-06,
/// CM-20): it declares item commands, or Copy, Cut or Paste, on a screen
/// where commands act (MK-05a, MK-06). Only then does a renderer take the
/// menu key or a secondary click as opening a menu.
pub fn has_menus(document: &Document) -> bool {
    let commands = document
        .item_command_marks()
        .iter()
        .any(|(_, commands)| !commands.is_empty());
    let standard = document
        .standard_command_marks()
        .iter()
        .flat_map(|(_, declarations)| declarations)
        .any(|declared| declared.command.in_row_menu());
    commands_act(document) && (commands || standard)
}

/// Whether a separator comes before entry `index` of `entries` (MUI-068
/// SC-11, MUI-061 IA-24): it starts another section than the entry before
/// it. Never before the first entry, nor for an index out of `entries`.
pub fn menu_separator_before(entries: &[MenuEntry], index: usize) -> bool {
    let previous = index.checked_sub(1).and_then(|before| entries.get(before));
    match (previous, entries.get(index)) {
        (Some(previous), Some(entry)) => previous.section != entry.section,
        _ => false,
    }
}

/// The title of a row menu, its target in words (MUI-068 CM-04), as the
/// document holds it ([`menu_title`]). A renderer prepares it as one field
/// of host text, as it draws the row: escaped when `untrusted` (MUI-043),
/// literal when `literal` (UT-13).
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuTitle {
    pub text: String,
    /// The row's first column is marked literal, or the whole widget is
    /// ([`Document::is_literal_column`]); for a tile, the widget is marked
    /// literal, or the tile has no label and is named by its ID.
    pub literal: bool,
    /// The row's first column is marked untrusted
    /// ([`Document::is_untrusted_column`]); never for a tile.
    pub untrusted: bool,
}

/// The title of the menu of the row or tile `item` of `widget` (MUI-068
/// CM-04): the row's first cell, or the tile's label; a tile without a
/// label is named by its ID, literal. `None` when the document holds no
/// such row or tile.
pub fn menu_title(document: &Document, widget: &str, item: &str) -> Option<MenuTitle> {
    let first_cell = |cells: &[String]| MenuTitle {
        text: cells.first().cloned().unwrap_or_default(),
        literal: document.is_literal_column(widget, 0),
        untrusted: document.is_untrusted_column(widget, 0),
    };
    document
        .entries()
        .into_iter()
        .find_map(|entry| match entry.widget {
            Widget::Tree { id, rows, .. } if id == widget => {
                let row = rows.iter().find(|row| row.id == item)?;
                Some(first_cell(&row.cells))
            }
            Widget::Table { id, rows, .. } if id == widget => {
                let row = rows.iter().find(|row| row.id == item)?;
                Some(first_cell(&row.cells))
            }
            Widget::Tiles { id, tiles, .. } if id == widget => {
                let tile = tiles.iter().find(|tile| tile.id == item)?;
                Some(match &tile.label {
                    Some(label) => MenuTitle {
                        text: label.clone(),
                        literal: document.is_literal(widget),
                        untrusted: false,
                    },
                    None => MenuTitle {
                        text: tile.id.clone(),
                        literal: true,
                        untrusted: false,
                    },
                })
            }
            _ => None,
        })
}

/// A shortcut's hint (MUI-061 IA-17, MUI-068 MK-19), with the key names of
/// `labels` joined by `+`, the modifiers in the order Ctrl, Alt, Shift:
/// with [`Labels::english`], in ASCII, `Ctrl+R`, `Shift+F2`, `Del`,
/// `Ctrl+Ins`, and a letter alone as typed, `r`; with French names,
/// `Maj+F2` and `Suppr`. A host on macOS gives its own key names in its
/// labels. `None` for a key outside [`ShortcutKey`]'s vocabulary, which no
/// document binds.
pub fn shortcut_hint(shortcut: &Shortcut, labels: &Labels<'_>) -> Option<String> {
    let modified = shortcut.primary || shortcut.alt || shortcut.shift;
    let key = match shortcut.key {
        ShortcutKey::Letter(letter) if letter.is_ascii_alphabetic() => {
            if modified {
                letter.to_ascii_uppercase().to_string()
            } else {
                letter.to_string()
            }
        }
        ShortcutKey::Digit(digit) if digit <= 9 => digit.to_string(),
        ShortcutKey::F(number) if (1..=12).contains(&number) => {
            format!("{}{number}", labels.key_function)
        }
        ShortcutKey::Delete => labels.key_delete.to_owned(),
        ShortcutKey::Insert => labels.key_insert.to_owned(),
        _ => return None,
    };
    let mut hint = String::new();
    for (on, name) in [
        (shortcut.primary, labels.key_ctrl),
        (shortcut.alt, labels.key_alt),
        (shortcut.shift, labels.key_shift),
    ] {
        if on {
            hint.push_str(name);
            hint.push('+');
        }
    }
    hint.push_str(&key);
    Some(hint)
}

/// Whether commands may act on `document` (MUI-068 MK-06): never on a
/// screen holding a secret entry, nor on a private view's, which holds a
/// slot, whatever it declares. The core already refuses commands on both
/// (MK-04, MK-05a); this is defence in depth.
fn commands_act(document: &Document) -> bool {
    let mut pending: Vec<&Widget> = vec![document.root()];
    pending.extend(document.footer());
    while let Some(widget) = pending.pop() {
        match widget {
            Widget::Slot { .. } => return false,
            Widget::Group { children, .. } => pending.extend(children),
            _ => {}
        }
    }
    !document.has_secret_entry()
}

#[cfg(test)]
mod tests;
