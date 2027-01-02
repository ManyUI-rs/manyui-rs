// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! What a shortcut gives on the document shown (MUI-068 MK-02, MK-06,
//! MK-17, SC-03 to SC-10, MUI-061 IA-10 to IA-14): the action, item
//! command or standard command it names, looked for in one order and
//! checked against that document. Every renderer that routes shortcuts
//! takes it from here, so that two renderers cannot give different
//! intents for one key on one screen.
//!
//! Nothing here decodes a key or knows of a frame. What stays a
//! renderer's: which keys it receives (MK-12), Caps Lock's pairs where it
//! reads Shift from a letter's case, and the keys it gives the standard
//! commands on its platform (SC-05), passed as `standard_key`; Interrupt
//! where SC-07 keeps Ctrl+C, checked before any shortcut; the frame
//! presented, since a shortcut acts only once a frame of the revision
//! followed is presented, and on a row or tile only once a frame drew it
//! focused ([`ShortcutRoute::item`], IA-15, CM-05); one outcome per
//! revision (IA-15); and holding a shortcut while edits are in flight
//! (MK-03).
//!
//! The same holds for Back and Forward from a renderer's own key or the
//! mouse's buttons ([`route_standard`]), and for which keys a renderer
//! decodes as shortcuts at all ([`ShortcutBindings`]), so that a key
//! bound to nothing keeps its own meaning on every renderer alike.
use alloc::{borrow::ToOwned, string::String, vec::Vec};

use crate::command::{bare, primary_enter};
use crate::{
    bare_shortcut_refused, commands_act, CommandIntent, CommandName, CommandTarget, Document,
    Interaction, ItemAction, ItemIntent, Select, Shortcut, ShortcutKey, StandardCommand, Widget,
};

/// Where the focus is when a shortcut arrives, as the renderer has it
/// ([`route_shortcut`]).
///
/// More places may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutFocus<'a> {
    /// Neither a tree, table or tiles nor a text entry: a choice, a
    /// button, or nothing. Only an action's shortcut and a focus shortcut
    /// act.
    Elsewhere,
    /// A text entry: only an action's shortcut that [`acts_in_entry`]
    /// (IA-14, MK-17), and a focus shortcut, which always does (IA-18b).
    Entry,
    /// The tree, table or tiles `widget`, on its focused row or selected
    /// tile `item`, `None` when it has none. An action's shortcut acts,
    /// then a focus shortcut, then the widget's item commands and standard
    /// commands.
    Collection {
        widget: &'a str,
        item: Option<&'a str>,
    },
}

/// What a shortcut gives ([`route_shortcut`]), checked against the
/// document shown. A renderer gives it as its own outcome, under its
/// guards; the application checks it again and decides.
///
/// More routes may come (MUI-069): match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutRoute {
    /// The action whose shortcut it is (MUI-051): the selection of the
    /// choice it names, `choice_id`, as activating that choice gives,
    /// checked as a selection is: an enabled choice of the screen (MK-02).
    /// It names the choice, never the focused one, so that a focus moved
    /// since cannot change what it selects.
    Activate(Select),
    /// An item command, or Copy or Cut, on the focused row or tile, or
    /// Paste or Undo on the widget (SC-03), checked with
    /// [`Document::check_command_intent`]: declared, enabled, and for a
    /// row one that the revision holds and the command applies to (IA-02).
    Command(CommandIntent),
    /// Back or Forward as [`ItemAction::Back`] or [`ItemAction::Forward`]
    /// on the widget (SC-03), checked with [`Document::check_item_intent`].
    Intent(ItemIntent),
    /// A focus shortcut (MUI-061 IA-18): the text entry, text area, tree,
    /// table or tiles, by widget ID, that the renderer moves its focus to,
    /// as Tab reaching it does. It is no intent: the renderer answers
    /// nothing and activates nothing, and gives only the select that the
    /// focus reaching a row already gives, where it gives one (IA-18c).
    /// Never for a disabled text entry or text area, where the key does
    /// nothing.
    Focus(String),
}

impl ShortcutRoute {
    /// The row or tile it acts on, `(widget, item)`: that of a command on
    /// an item. A renderer gives such a route only once a frame it
    /// presented drew that item focused (IA-15, MUI-029); otherwise it
    /// shows the item, and the next press acts (CM-05), as for Enter.
    pub fn item(&self) -> Option<(&str, &str)> {
        match self {
            Self::Command(CommandIntent {
                widget,
                target: CommandTarget::Item(item),
                ..
            }) => Some((widget.as_str(), item.as_str())),
            _ => None,
        }
    }
}

/// What `shortcut` gives on `document`, the one shown, with the focus at
/// `focus` (MUI-068 MK-02, SC-03 to SC-10, MUI-061 IA-10 to IA-14), looked
/// for in this order:
///
/// 1. the action whose shortcut it is, wherever the focus is:
///    [`ShortcutRoute::Activate`], when its choice is enabled; then the
///    widget whose focus shortcut it is, wherever the focus is, a text entry
///    included: [`ShortcutRoute::Focus`], when it is enabled (IA-18);
/// 2. on a tree, table or tiles, the item command of that widget whose
///    shortcut it is: [`ShortcutRoute::Command`] on the focused row or
///    tile;
/// 3. then the standard command that widget declares with this key, its
///    host's shortcut or the renderer's own, `standard_key` giving it by
///    platform (SC-05): Copy and Cut on the focused row or tile, Paste and
///    Undo on the widget, as [`ShortcutRoute::Command`], and Back and
///    Forward as [`ShortcutRoute::Intent`].
///
/// Shortcuts are unique on a screen (IA-12), so at most one of these is
/// bound; the first found decides, and a route it refuses, such as a
/// disabled action or command, gives `None` rather than the next one.
///
/// `None` as well:
///
/// - on a screen where no command acts ([`commands_act`]): one holding a
///   secret entry or a slot (MK-06);
/// - for Primary+Enter on a screen marked OK, whose key it is
///   ([`ok_takes_shortcut`], MK-07c-2);
/// - for a letter or digit alone, or with Shift, that
///   [`bare_shortcut_refused`] refuses on `document` (IA-13, condition 3);
/// - in a text entry, for a key that does not [`acts_in_entry`] (IA-14,
///   MK-17), and for anything but an action: an item or a standard command
///   needs the focus on its widget;
/// - for a letter or digit alone, or with Shift, bound to a standard
///   command that the row menu does not list (IA-13, condition 4): it acts
///   only beside its drawn hint, which the row menu draws for item
///   commands, Copy, Cut and Paste (SC-11);
/// - for a command on an item when `focus` has none, or names one that
///   the widget does not hold, such as a stale focus;
/// - for Select all, whose selection change MUI-069 brings (SC-01).
///
/// Every route is checked against `document`. Which keys arrive, and
/// whether the frame presented allows one to act, are the renderer's: see
/// the module's documentation, and [`ShortcutRoute::item`]. An action's
/// route ([`ShortcutRoute::Activate`]) has no item to guard, so
/// [`ShortcutRoute::item`] gives `None` for it, but the renderer's
/// presented-frame guard (IA-15) still applies: no route acts before a
/// frame of `document` has been presented.
pub fn route_shortcut(
    document: &Document,
    focus: ShortcutFocus<'_>,
    shortcut: &Shortcut,
    standard_key: impl Fn(StandardCommand) -> Option<Shortcut>,
) -> Option<ShortcutRoute> {
    if !commands_act(document)
        || bare_shortcut_refused(document, shortcut)
        || ok_takes_shortcut(document, shortcut)
    {
        return None;
    }
    if matches!(focus, ShortcutFocus::Entry) && !acts_in_entry(shortcut) {
        return None;
    }
    let shortcut = *shortcut;
    let action = document
        .shortcuts()
        .iter()
        .find(|(_, bound)| *bound == shortcut);
    if let Some((choice, _)) = action {
        return activate(document, choice);
    }
    // A focus shortcut acts wherever the focus is, a text entry included:
    // its key acts there (IA-18b, IA-18e).
    let focus_shortcut = document
        .focus_shortcuts()
        .iter()
        .find(|(_, bound)| *bound == shortcut);
    if let Some((widget, _)) = focus_shortcut {
        return focus_target(document, widget);
    }
    let ShortcutFocus::Collection { widget, item } = focus else {
        return None;
    };
    let command = document
        .item_commands(widget)
        .iter()
        .find(|command| command.shortcut == Some(shortcut));
    if let Some(command) = command {
        let name = CommandName::Host(command.id.clone());
        return on_item(document, widget, item, name);
    }
    let declared = document
        .standard_commands(widget)
        .iter()
        .find(|declared| {
            declared.shortcut == Some(shortcut) || standard_key(declared.command) == Some(shortcut)
        })
        .map(|declared| declared.command);
    // IA-13, condition 4: a letter or digit alone acts only beside its
    // drawn hint. The row menu draws those of item commands, Copy, Cut
    // and Paste (CM-15), not of the other standard commands.
    if bare(&shortcut) && !declared.is_some_and(StandardCommand::in_row_menu) {
        return None;
    }
    match declared? {
        command @ (StandardCommand::Copy | StandardCommand::Cut) => {
            on_item(document, widget, item, CommandName::Standard(command))
        }
        command @ (StandardCommand::Paste | StandardCommand::Undo) => {
            let name = CommandName::Standard(command);
            checked_command(document, widget, CommandTarget::Widget, name)
        }
        StandardCommand::Back => checked_action(document, widget, ItemAction::Back),
        StandardCommand::Forward => checked_action(document, widget, ItemAction::Forward),
        // Select all gives MUI-069's selection change, which does not
        // exist yet; the core refuses to declare it until then (SC-01).
        StandardCommand::SelectAll => None,
    }
}

/// What gives Back or Forward outside the shortcut vocabulary
/// ([`route_standard`], MUI-068 SC-05).
///
/// More sources may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StandardSource {
    /// The renderer's own key of the command, by platform: Alt+Left and
    /// Alt+Right, `Cmd+[` and `Cmd+]` on macOS (SC-05). It acts on the
    /// focused tree, table or tiles only, and never while a text entry has
    /// the focus, whose keys these are (SC-09).
    Key,
    /// The mouse's Back or Forward button (SC-05, SC-09, SC-09a): on the
    /// focused tree, table or tiles when it declares the command, else on
    /// the one widget of the body that declares it, if exactly one does,
    /// whatever has the focus, a text entry included.
    Button,
}

/// What the standard command Back or Forward gives on `document`, the one
/// shown, from `source` with the focus at `focus` (MUI-068 SC-03, SC-05,
/// SC-09, SC-09a): [`ShortcutRoute::Intent`] with [`ItemAction::Back`] or
/// [`ItemAction::Forward`] for the widget it acts on, checked with
/// [`Document::check_item_intent`]. The widget is:
///
/// 1. the focused tree, table or tiles, when it declares `command`;
/// 2. otherwise, for [`StandardSource::Button`] only, the one tree, table
///    or tiles of the body that declares it, if exactly one does: never
///    when two or more do, never a widget of the footer (SC-09a).
///
/// A declaration found decides: a route its check refuses, such as a
/// disabled Back on the focused widget, gives `None`, never the next
/// widget. A tiles widget that does not declare Back keeps its own Back
/// ([`crate::TileKey::Back`]), which this does not give.
///
/// `None` as well:
///
/// - for any command but Back and Forward;
/// - on a screen where no command acts ([`commands_act`]): one holding a
///   secret entry or a slot (MK-06, SC-02);
/// - for [`StandardSource::Key`] while a text entry has the focus (SC-09),
///   or when the focus is on no widget that declares `command`, a focus
///   on a widget the document does not hold included.
///
/// Back and Forward act on the widget, never on a row, so the route names
/// no item ([`ShortcutRoute::item`] gives `None`). The guards stay the
/// renderer's, as for [`route_shortcut`]: the frame presented (SC-10,
/// IA-15), one outcome per revision, holding while edits are in flight
/// (MK-03), and nothing while an input method composes (SC-09).
pub fn route_standard(
    document: &Document,
    focus: ShortcutFocus<'_>,
    command: StandardCommand,
    source: StandardSource,
) -> Option<ShortcutRoute> {
    if !commands_act(document) {
        return None;
    }
    let action = match command {
        StandardCommand::Back => ItemAction::Back,
        StandardCommand::Forward => ItemAction::Forward,
        _ => return None,
    };
    let declares = |widget: &str| document.standard_command(widget, command).is_some();
    let focused = match focus {
        ShortcutFocus::Collection { widget, .. } => Some(widget),
        // The entry's own keys (SC-09); the mouse's buttons edit nothing.
        ShortcutFocus::Entry if source == StandardSource::Key => return None,
        _ => None,
    };
    if let Some(widget) = focused.filter(|&widget| declares(widget)) {
        return checked_action(document, widget, action);
    }
    if source != StandardSource::Button {
        return None;
    }
    // Only a tree, table or tiles of the body declares standard commands
    // (`StandardProblem::Widget`); the body is checked again here, so that
    // a footer can never take a button (SC-09a).
    let mut declaring = document
        .standard_command_marks()
        .iter()
        .map(|(widget, _)| widget.as_str())
        .filter(|&widget| declares(widget) && document.is_commandable(widget));
    match (declaring.next(), declaring.next()) {
        (Some(widget), None) => checked_action(document, widget, action),
        _ => None,
    }
}

/// The shortcuts a document binds (MUI-061 IA-10, MUI-068 MK-16a, SC-05),
/// as [`route_shortcut`] looks for them: what a renderer decodes as a
/// shortcut, so that a key bound to nothing keeps its own meaning, such as
/// a letter typed or a scroll key. Made once per revision by a renderer
/// that keeps no document between keys; [`binds_shortcut`] asks once.
///
/// A key is bound by the screen, not by the focused widget: one that
/// another widget binds is still taken as a shortcut, and gives nothing
/// there, rather than reaching the focused widget with another meaning.
/// So are the renderer's own keys of Back and Forward outside the
/// shortcut vocabulary, such as Alt+Left ([`Self::binds_standard`]).
/// Being bound does not mean that it acts: [`route_shortcut`] decides,
/// and refuses a disabled command, a letter or digit alone beside literal
/// or untrusted text ([`bare_shortcut_refused`]), a stale focus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutBindings {
    /// The actions' shortcuts.
    actions: Vec<Shortcut>,
    /// The focus shortcuts (MUI-061 IA-18e).
    focus: Vec<Shortcut>,
    /// The item commands' shortcuts, and the standard commands' keys.
    widgets: Vec<Shortcut>,
    /// Back and Forward, when a widget of the body declares them.
    arrows: Vec<StandardCommand>,
}

impl ShortcutBindings {
    /// The shortcuts `document` binds: its actions', its focus shortcuts
    /// (IA-18e), its item commands', and for each standard command it
    /// declares, the host's key and the
    /// renderer's own, which `standard_key` gives by platform (SC-05), as
    /// for [`route_shortcut`]. A letter or digit alone, or with Shift, of a
    /// standard command that the row menu does not list is not bound, since
    /// it never acts (IA-13, condition 4). Back and Forward declared by a
    /// tree, table or tiles of the body also bind the renderer's own keys
    /// outside the vocabulary ([`Self::binds_standard`]). Disabled actions
    /// and commands bind their keys, which give nothing (CM-07): a disabled
    /// action's Primary+Enter is consumed, never a line break in a text
    /// area nor Enter in a text entry (MK-07c-6). Never Primary+Enter on a
    /// screen marked OK, where it is OK's ([`ok_takes_shortcut`],
    /// MK-07c-2). None on a screen where no command acts ([`commands_act`],
    /// MK-06).
    pub fn new(
        document: &Document,
        standard_key: impl Fn(StandardCommand) -> Option<Shortcut>,
    ) -> Self {
        if !commands_act(document) {
            return Self::default();
        }
        // OK's Primary+Enter is never an action's (MK-07c-2).
        let actions = document
            .shortcuts()
            .iter()
            .map(|(_, shortcut)| *shortcut)
            .filter(|shortcut| !ok_takes_shortcut(document, shortcut))
            .collect();
        let mut widgets: Vec<Shortcut> = document
            .item_command_marks()
            .iter()
            .flat_map(|(_, commands)| commands.iter().filter_map(|command| command.shortcut))
            .collect();
        let mut arrows = Vec::new();
        for (widget, declarations) in document.standard_command_marks() {
            for declared in declarations {
                let keys = [declared.shortcut, standard_key(declared.command)];
                let shown = declared.command.in_row_menu();
                let bound = keys.into_iter().flatten();
                widgets.extend(bound.filter(|key| shown || !bare(key)));
                let arrow = matches!(
                    declared.command,
                    StandardCommand::Back | StandardCommand::Forward
                );
                let body = document.is_commandable(widget);
                if arrow && body && !arrows.contains(&declared.command) {
                    arrows.push(declared.command);
                }
            }
        }
        let focus = document
            .focus_shortcuts()
            .iter()
            .map(|(_, shortcut)| *shortcut)
            .collect();
        Self {
            actions,
            focus,
            widgets,
            arrows,
        }
    }

    /// Whether the screen binds `shortcut` with the focus at `focus`: in a
    /// text entry, only an action's shortcut that [`acts_in_entry`]
    /// (IA-14, MK-17), and the focus shortcuts, whose keys act there
    /// (IA-18b, IA-18e), every other key being the entry's; elsewhere, any
    /// shortcut of the screen, whichever widget has the focus.
    pub fn binds(&self, focus: ShortcutFocus<'_>, shortcut: &Shortcut) -> bool {
        let action = self.actions.contains(shortcut);
        // A focus shortcut's key acts in a text entry (IA-18b), so it is
        // bound there as everywhere (IA-18e).
        let moves = self.focus.contains(shortcut);
        match focus {
            ShortcutFocus::Entry => (action && acts_in_entry(shortcut)) || moves,
            _ => action || moves || self.widgets.contains(shortcut),
        }
    }

    /// Whether `shortcut` is one of the screen's focus shortcuts (MUI-061
    /// IA-18e), whatever widget has the focus: a key a renderer takes as a
    /// focus move, never held behind edits in flight (IA-18d). None on a
    /// screen where no command acts ([`commands_act`], MK-06).
    pub fn binds_focus(&self, shortcut: &Shortcut) -> bool {
        self.focus.contains(shortcut)
    }

    /// Whether the screen binds the renderer's own key of the standard
    /// command `command` outside the shortcut vocabulary, Alt+Left or
    /// Alt+Right, `Cmd+[` or `Cmd+]` on macOS (MUI-068 SC-05, MK-16a), with
    /// the focus at `focus`: Back or Forward, when a tree, table or tiles of
    /// the body declares it, enabled or not, whichever widget has the focus,
    /// so that the key never reaches a widget that does not declare it with
    /// another meaning, such as Left on a tree; never in a text entry, whose
    /// keys these are (SC-09), and never where no command acts
    /// ([`commands_act`], MK-06). A key it binds goes to
    /// [`route_standard`] with [`StandardSource::Key`], which gives nothing
    /// unless the focused widget declares the command.
    pub fn binds_standard(&self, focus: ShortcutFocus<'_>, command: StandardCommand) -> bool {
        !matches!(focus, ShortcutFocus::Entry) && self.arrows.contains(&command)
    }

    /// Whether the screen binds no key at all, such as one where no command
    /// acts: a renderer then decodes every key as before (IA-13).
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
            && self.focus.is_empty()
            && self.widgets.is_empty()
            && self.arrows.is_empty()
    }
}

/// Whether `document`, the one shown, binds `shortcut` with the focus at
/// `focus`, `standard_key` giving the renderer's own keys of the standard
/// commands by platform (SC-05): [`ShortcutBindings::binds`], for a
/// renderer that has the document at hand. A key it binds goes to
/// [`route_shortcut`]; any other keeps its own meaning.
pub fn binds_shortcut(
    document: &Document,
    focus: ShortcutFocus<'_>,
    shortcut: &Shortcut,
    standard_key: impl Fn(StandardCommand) -> Option<Shortcut>,
) -> bool {
    let bindings = ShortcutBindings::new(document, standard_key);
    bindings.binds(focus, shortcut)
}

/// Whether `shortcut` is OK's own key on `document` rather than an
/// action's (MUI-068 MK-07c-2): Primary+Enter on a screen marked OK
/// ([`Document::with_ok`]), which the core refuses as an action's shortcut
/// ([`Document::with_shortcut`], [`Document::validate`]). A document built
/// with the shortcut before the mark, and not validated, still never binds
/// it: [`ShortcutBindings`] and [`route_shortcut`] leave it to OK, and a
/// renderer shows no hint for it, so that OK wins whatever the order.
pub fn ok_takes_shortcut(document: &Document, shortcut: &Shortcut) -> bool {
    document.has_ok() && primary_enter(shortcut)
}

/// Whether `shortcut` acts while a text entry has the focus (MUI-061
/// IA-14, MUI-068 MK-17): one with Primary or Alt, or a function key
/// alone. Delete, Insert, letters and digits alone, a function key with
/// Shift alone, and every other key, are the entry's. A renderer also
/// gives none while an input method composes (MK-17), which only it
/// knows.
pub fn acts_in_entry(shortcut: &Shortcut) -> bool {
    shortcut.primary
        || shortcut.alt
        || (matches!(shortcut.key, ShortcutKey::F(_)) && !shortcut.shift)
}

/// The focus move to `widget`, a focus shortcut's target (MUI-061 IA-18c):
/// `None` for a disabled text entry or text area, where the key does
/// nothing, and for a widget the document no longer holds.
fn focus_target(document: &Document, widget: &str) -> Option<ShortcutRoute> {
    let enabled = document
        .entries()
        .into_iter()
        .find(|entry| entry.widget.id() == widget)
        .map(|entry| match entry.widget {
            Widget::TextEntry { enabled, .. } | Widget::TextArea { enabled, .. } => *enabled,
            _ => true,
        })?;
    enabled.then(|| ShortcutRoute::Focus(widget.to_owned()))
}

/// The selection of the action `choice` (MUI-051), as activating it gives,
/// checked as a selection is: an enabled choice of `document` (MK-02).
fn activate(document: &Document, choice: &str) -> Option<ShortcutRoute> {
    let screen = document.choice_screen();
    let event = Select {
        screen_id: screen.id.clone(),
        choice_id: choice.to_owned(),
    };
    let mut interaction = Interaction::new(screen).ok()?;
    interaction.select(&event).ok()?;
    Some(ShortcutRoute::Activate(event))
}

/// The command `command` of `widget` on the focused `item`, checked; `None`
/// without one.
fn on_item(
    document: &Document,
    widget: &str,
    item: Option<&str>,
    command: CommandName,
) -> Option<ShortcutRoute> {
    let target = CommandTarget::Item(item?.to_owned());
    checked_command(document, widget, target, command)
}

/// The command intent `command` on `target` of `widget`, when `document`
/// accepts it (MUI-061 IA-03).
fn checked_command(
    document: &Document,
    widget: &str,
    target: CommandTarget,
    command: CommandName,
) -> Option<ShortcutRoute> {
    let intent = CommandIntent {
        screen_id: document.screen_id().to_owned(),
        revision: document.revision(),
        widget: widget.to_owned(),
        target,
        command,
    };
    document.check_command_intent(&intent).ok()?;
    Some(ShortcutRoute::Command(intent))
}

/// The item intent `action` of `widget`, when `document` accepts it: the
/// standard commands Back and Forward (MUI-068 SC-03).
fn checked_action(document: &Document, widget: &str, action: ItemAction) -> Option<ShortcutRoute> {
    let intent = ItemIntent {
        screen_id: document.screen_id().to_owned(),
        revision: document.revision(),
        widget: widget.to_owned(),
        action,
    };
    document.check_item_intent(&intent).ok()?;
    Some(ShortcutRoute::Intent(intent))
}

#[cfg(test)]
mod tests;
