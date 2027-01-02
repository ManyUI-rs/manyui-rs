// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Item commands, shortcuts and standard commands (MUI-061, MUI-068): what
//! a document declares a person may ask of a tree, table or tiles, and the
//! check of a [`CommandIntent`] against the document shown. Nothing here
//! executes a command, reads a key or touches a clipboard: a renderer
//! matches its own input against these declarations and gives an intent,
//! and the application decides, after its own checks (MUI-004).
use alloc::{borrow::ToOwned, string::String, vec::Vec};

use crate::intent::holds_item;
use crate::{Document, DocumentError, IntentError, Widget};

/// Most item commands a widget may declare (MUI-061 IA-01).
pub const MAX_ITEM_COMMANDS: usize = 32;

/// A command on the items of a tree, table or tiles (MUI-061 IA-01), such
/// as rename or move to the trash, declared with
/// [`Document::with_item_commands`]. Choosing it gives a [`CommandIntent`];
/// it is never an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemCommand {
    /// Unique within its widget, not empty, at most
    /// [`crate::ITEM_ID_BYTES`].
    pub id: String,
    /// Public text, such as "Rename"; not empty (IA-05).
    pub label: String,
    /// A disabled command is shown and never activated (MUI-068 CM-07).
    pub enabled: bool,
    /// Lets a renderer set the command apart (IA-24). It is never a check:
    /// the host confirms a destructive command on its own screen (IA-04).
    pub destructive: bool,
    /// The host's key for it, from the person's settings (IA-10). Never a
    /// letter or digit alone, or with Shift, on a destructive command
    /// (IA-13, condition 3, [`ShortcutProblem::BareDestructive`]).
    pub shortcut: Option<Shortcut>,
}

impl ItemCommand {
    /// An enabled command that is not destructive and has no shortcut.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
            destructive: false,
            shortcut: None,
        }
    }
}

/// One key with modifiers (MUI-061 IA-10, MUI-068 MK-07). `primary` is
/// Ctrl, or Cmd on macOS. A key sequence is never a shortcut (MK-24).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: ShortcutKey,
}

impl Shortcut {
    /// The key alone.
    pub const fn new(key: ShortcutKey) -> Self {
        Self {
            primary: false,
            shift: false,
            alt: false,
            key,
        }
    }

    /// The same shortcut with Primary.
    pub const fn with_primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// The same shortcut with Shift.
    pub const fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    /// The same shortcut with Alt.
    pub const fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }

    /// Whether this is a letter or digit alone, or with Shift, without
    /// Primary or Alt (MUI-061 IA-13): a key that acts only beside its
    /// drawn hint (condition 4, [`crate::route_shortcut`]), never on a
    /// screen holding literal or untrusted text
    /// ([`crate::bare_shortcut_refused`]), and never on a destructive
    /// command ([`ShortcutProblem::BareDestructive`]).
    pub fn is_bare(&self) -> bool {
        bare(self)
    }

    /// Whether no document may bind this shortcut (MUI-061 IA-11, MUI-068
    /// MK-10, MK-10a, MUI-070 LR-24), because the gate, text editing, a
    /// terminal or a console keeps it on at least one renderer: what
    /// [`DocumentError::ReservedShortcut`] refuses, asked before building
    /// the document. `standard` is the standard command it would be
    /// declared for, `None` for an item command or an action; `table` is
    /// whether it is declared on a table, whose `s` and `S` sort.
    ///
    /// Reserved today:
    ///
    /// - Primary with Alt and any key: consoles switch on Ctrl+Alt with a
    ///   function key, and AltGr may arrive as Ctrl+Alt;
    /// - Primary with A, C, Q, V, X, Y or Z, with or without Shift (copy,
    ///   paste, cut, select all, undo, redo, Interrupt);
    /// - the letters a terminal scrolls with, alone or with Shift (`b`,
    ///   `j`, `k`, `g`, `G`), and on a table `s` and `S`;
    /// - Alt with a function key, F10 and Shift+F10 (the menu), F6 and
    ///   Shift+F6 (regions), and Primary with Delete (delete a word);
    /// - Shift+Insert and Primary+Insert, except as Paste's and Copy's own
    ///   standard command shortcut;
    /// - Enter alone and with any modifiers but Primary alone (IA-11 as
    ///   amended by MK-07c). Primary+Enter is not reserved, but only an
    ///   action takes it ([`ShortcutProblem::Key`] elsewhere, MK-07c-5),
    ///   and never on a screen marked OK (MK-07c-2), which
    ///   [`Document::with_shortcut`] and [`Document::validate`] refuse as
    ///   reserved.
    ///
    /// The list may grow; a host that lets the person choose a key asks
    /// here rather than keeping its own copy.
    ///
    /// Not reserved does not mean that the key acts. Building the document
    /// may still refuse it, such as a letter or digit alone on a
    /// destructive item command ([`ShortcutProblem::BareDestructive`]),
    /// and on a given screen it may never act: a letter or digit alone
    /// beside literal or untrusted text ([`crate::bare_shortcut_refused`])
    /// or away from its drawn hint (IA-13, condition 4), or on a screen
    /// holding a secret entry or a slot ([`crate::commands_act`]).
    pub fn is_reserved(&self, standard: Option<StandardCommand>, table: bool) -> bool {
        reserved(self, standard, table)
    }
}

/// The key of a [`Shortcut`] (MUI-068 MK-07).
///
/// More keys may come (MK-07a, MK-07b): match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutKey {
    /// An ASCII letter, written in lower case, with `shift` for Shift
    /// (MK-08): `Letter('r')`.
    Letter(char),
    /// A digit, 0 to 9.
    Digit(u8),
    /// A function key, F1 to F12.
    F(u8),
    Delete,
    Insert,
    /// Enter (MUI-068 MK-07c): only as Primary+Enter, with no other
    /// modifier, and only on an action ([`Document::with_shortcut`]), so
    /// that an action such as Send acts from every field of a screen not
    /// marked OK. Refused on a screen marked OK
    /// ([`DocumentError::ReservedShortcut`], MK-07c-2), on an item command,
    /// on a standard command and as a focus shortcut
    /// ([`ShortcutProblem::Key`], MK-07c-5);
    /// with any other modifiers, or alone, it stays the gate's
    /// ([`DocumentError::ReservedShortcut`], IA-11).
    Enter,
}

/// A command of ManyUI whose keys each renderer owns, by platform (MUI-068
/// §7a, SC-05): a document says that a widget supports it, never which key
/// gives it, so that no document binds a reserved key.
///
/// More commands may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StandardCommand {
    /// A [`CommandIntent`] on the focused row (SC-03).
    Copy,
    /// A [`CommandIntent`] on the focused row (SC-03).
    Cut,
    /// A [`CommandIntent`] on [`CommandTarget::Widget`] (SC-03).
    Paste,
    /// Declared only on a multiselectable widget, which MUI-069 brings;
    /// until then it is refused (SC-01, [`StandardProblem::SelectAll`]).
    SelectAll,
    /// A [`CommandIntent`] on [`CommandTarget::Widget`] (SC-03).
    Undo,
    /// Given as [`crate::ItemAction::Back`] for the widget (SC-03).
    Back,
    /// Given as [`crate::ItemAction::Forward`] for the widget (SC-03).
    Forward,
}

impl StandardCommand {
    /// Whether a row menu lists this command, with its hint: Copy, Cut and
    /// Paste (MUI-068 SC-11). Select all, Undo, Back and Forward are not
    /// row entries; a host that declares them also offers them as actions
    /// or commands.
    pub const fn in_row_menu(self) -> bool {
        matches!(self, Self::Copy | Self::Cut | Self::Paste)
    }
}

/// A standard command a widget supports (MUI-068 SC-01), declared with
/// [`Document::with_standard_commands`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StandardDecl {
    pub command: StandardCommand,
    /// A disabled command is shown and never activated (CM-07); its keys
    /// give nothing.
    pub enabled: bool,
    /// A key of the host's in addition to the renderer's own, from
    /// [`ShortcutKey`]'s vocabulary, such as Primary+Insert for Copy where
    /// Ctrl+C stays Interrupt (SC-07).
    pub shortcut: Option<Shortcut>,
}

/// Why item commands were refused ([`DocumentError::InvalidCommand`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandProblem {
    /// The widget is not a tree, table or tiles of the body.
    Widget,
    /// The widget's commands were already declared.
    Repeated,
    /// A command ID is empty or longer than [`crate::ITEM_ID_BYTES`].
    Id,
    /// Two commands of the widget have the same ID.
    Duplicate,
    /// A command's label is empty.
    Label,
    /// More than [`MAX_ITEM_COMMANDS`] commands.
    TooMany,
}

/// The commands that apply to one item of a tree, table or tiles (MUI-061
/// IA-02), declared with [`Document::with_item_command_set`]: the IDs of
/// some of its widget's [`ItemCommand`]s, in the host's order. An empty
/// set means that no command applies, such as on a file list's `..` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemCommandSet {
    /// An item the widget holds: a row of its window, or a tile.
    pub item: String,
    /// IDs of commands the widget declares, each once.
    pub commands: Vec<String>,
}

/// Why an item's command set was refused
/// ([`DocumentError::InvalidCommandSet`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandSetProblem {
    /// The widget is not a tree, table or tiles of the body.
    Widget,
    /// The widget does not hold the item: not a row of its window, nor a
    /// tile.
    Item,
    /// The set names a command that the widget does not declare.
    Unknown,
    /// The set names a command twice.
    Duplicate,
    /// The item's set was already declared.
    Repeated,
}

/// Why standard commands were refused ([`DocumentError::InvalidStandard`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardProblem {
    /// The widget is not a tree, table or tiles of the body.
    Widget,
    /// The widget's standard commands were already declared.
    Repeated,
    /// A standard command is declared twice for the widget (SC-01).
    Duplicate,
    /// Select all on a widget that is not multiselectable (SC-01). No
    /// widget is until MUI-069, so it is always refused for now.
    SelectAll,
}

/// Why a shortcut was refused ([`DocumentError::InvalidShortcut`]).
/// A reserved key is [`DocumentError::ReservedShortcut`].
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// A letter that is not ASCII, a digit beyond 9, or a function key
    /// outside F1 to F12 (MK-07); or Primary+Enter for anything but an
    /// action: an item command, a standard command or a focus shortcut
    /// (MK-07c-5).
    Key,
    /// An upper-case letter: a letter is written in lower case, with
    /// `shift` for Shift (MK-08).
    Case,
    /// Another command or action of the screen has the same shortcut
    /// (IA-12): a shortcut is unique across the screen. Widget-scoped
    /// bindings, one key bound by several widgets that each act on it only
    /// while focused, such as Delete on each table of a split view, are a
    /// planned follow-up (MUI-068 §8); until then they are refused here.
    Duplicate,
    /// A shortcut for a choice that is not an action, or for an action
    /// that already has one (IA-10); a focus shortcut for an ID that names
    /// no text entry, text area, tree, table or tiles of the body, or for a
    /// widget that already has one (IA-18a).
    Target,
    /// A letter or digit alone, or with Shift, for a destructive item
    /// command (MUI-061 IA-13, condition 3): a key typed by mistake, or
    /// meant for a text field, would give it. Delete, Shift+Delete, keys
    /// with Primary or Alt and function keys stay, and so does its entry
    /// in the row menu.
    BareDestructive,
    /// A focus shortcut's key that does not act while a text entry or text
    /// area has the focus ([`crate::acts_in_entry`], MUI-061 IA-18b): a
    /// focus shortcut acts from the field it leaves, so it has Primary or
    /// Alt, or is a function key alone; Shift+F5, a letter alone and
    /// Delete are refused.
    FocusKey,
}

/// A command chosen on one revision of one screen (MUI-061 IA-03, MUI-068
/// CM-02): from a menu, a shortcut or a standard command's key. It is
/// revision-bound (MUI-027). Check it with
/// [`Document::check_command_intent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandIntent {
    pub screen_id: String,
    /// The revision shown when the command was chosen, `None` for a
    /// document without revisions.
    pub revision: Option<u64>,
    /// The tree, table or tiles that declares the command.
    pub widget: String,
    pub target: CommandTarget,
    pub command: CommandName,
}

/// What a command acts on (MUI-068 CM-04), named in the menu's title.
///
/// MUI-069 (multi-selection) adds `Selection { count, generation }` (its
/// MS-25), echoing the selection drawn; match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandTarget {
    /// One item the revision holds: a row or a tile.
    Item(String),
    /// The widget as a whole, only for the standard commands that name no
    /// row: Paste and Undo (SC-03).
    Widget,
}

/// Which command an intent names (MUI-068 SC-03).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandName {
    /// An [`ItemCommand`]'s ID.
    Host(String),
    /// A declared standard command: Copy, Cut, Paste or Undo. Select all,
    /// Back and Forward are given as other intents.
    Standard(StandardCommand),
}

/// What a printable key does in a decoder that scrolls or sorts with it
/// ([`SCROLL_KEYS`]).
///
/// Not `non_exhaustive`, so that a decoder's `match` on it is exhaustive:
/// a key added to [`SCROLL_KEYS`] with a new action does not build until
/// every decoder handles it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollAction {
    PageUp,
    LineDown,
    LineUp,
    Top,
    Bottom,
    /// Sort a table by the next column.
    SortNext,
    /// Reverse a table's sort.
    SortReverse,
}

impl ScrollAction {
    /// Whether the key acts only on a screen holding a table, and so is
    /// reserved only there: the sort keys.
    pub const fn table_only(self) -> bool {
        matches!(self, Self::SortNext | Self::SortReverse)
    }
}

/// The printable keys a decoder uses for scrolling and sorting, as typed
/// without a modifier other than Shift: an upper-case letter is the letter
/// with Shift (MUI-061 IA-11, MUI-068 MK-10). Serial consoles may send no
/// navigation key, so `manyui-tui` decodes these, and the shortcut check
/// reserves each of them, the sort keys only on a screen holding a table
/// ([`ScrollAction::table_only`]): one list, so that the two cannot drift.
/// Space, which pages down, is no shortcut key at all.
pub const SCROLL_KEYS: [(char, ScrollAction); 7] = [
    ('b', ScrollAction::PageUp),
    ('j', ScrollAction::LineDown),
    ('k', ScrollAction::LineUp),
    ('g', ScrollAction::Top),
    ('G', ScrollAction::Bottom),
    ('s', ScrollAction::SortNext),
    ('S', ScrollAction::SortReverse),
];

/// The action of the printable key `character` in [`SCROLL_KEYS`], if it
/// is one.
pub fn scroll_key(character: char) -> Option<ScrollAction> {
    SCROLL_KEYS
        .iter()
        .find(|(key, _)| *key == character)
        .map(|(_, action)| *action)
}

/// The standard command whose CUA clipboard key `shortcut` is, if it is
/// one (MUI-068 MK-10a): Shift+Insert pastes and Primary+Insert copies,
/// in X11 and VTE terminals and in GTK, Qt and Windows text fields.
/// Shift+Delete is not one: on a list it is a file manager's "delete
/// permanently", and it cuts only in a focused text field, whose keys stay
/// the entry's (MK-17); it may also be Cut's shortcut.
fn cua_clipboard_command(shortcut: &Shortcut) -> Option<StandardCommand> {
    match *shortcut {
        Shortcut {
            primary: false,
            shift: true,
            alt: false,
            key: ShortcutKey::Insert,
        } => Some(StandardCommand::Paste),
        Shortcut {
            primary: true,
            shift: false,
            alt: false,
            key: ShortcutKey::Insert,
        } => Some(StandardCommand::Copy),
        _ => None,
    }
}

/// Whether `shortcut` is a letter or digit alone, or with Shift, without
/// Primary or Alt (MUI-061 IA-13).
pub(crate) fn bare(shortcut: &Shortcut) -> bool {
    !shortcut.primary
        && !shortcut.alt
        && matches!(shortcut.key, ShortcutKey::Letter(_) | ShortcutKey::Digit(_))
}

/// What a shortcut is declared for: an action, an item command or a
/// standard command, each of which takes its own keys (MUI-068 MK-07c,
/// MK-10a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// A choice marked as an action (IA-10).
    Action,
    /// An item command of a tree, table or tiles (IA-01).
    Command,
    /// A standard command's host shortcut (SC-01).
    Standard(StandardCommand),
    /// A focus shortcut of a text entry, text area, tree, table or tiles
    /// (MUI-061 IA-18).
    Focus,
}

impl Owner {
    /// The standard command, for the CUA clipboard keys (MK-10a).
    fn standard(self) -> Option<StandardCommand> {
        match self {
            Self::Standard(command) => Some(command),
            _ => None,
        }
    }
}

/// Whether `shortcut` is Primary+Enter with no other modifier (MUI-068
/// MK-07c): the one form of [`ShortcutKey::Enter`] a document may bind, and
/// only to an action.
pub(crate) fn primary_enter(shortcut: &Shortcut) -> bool {
    shortcut.key == ShortcutKey::Enter && shortcut.primary && !shortcut.shift && !shortcut.alt
}

/// A shortcut's refusal for the widget or choice `widget`: its key
/// (MK-07, MK-08, MK-07c-5), then whether it is reserved (IA-11, MK-10,
/// MK-10a). `owner` is what the shortcut is declared for. `table` says
/// whether the screen holds a table.
pub(crate) fn shortcut_refusal(
    widget: &str,
    shortcut: &Shortcut,
    owner: Owner,
    table: bool,
) -> Option<DocumentError> {
    let problem = match shortcut.key {
        ShortcutKey::Letter(letter) if letter.is_ascii_lowercase() => None,
        ShortcutKey::Letter(letter) if letter.is_ascii_uppercase() => Some(ShortcutProblem::Case),
        ShortcutKey::Digit(digit) if digit <= 9 => None,
        ShortcutKey::F(number) if (1..=12).contains(&number) => None,
        ShortcutKey::Letter(_) | ShortcutKey::Digit(_) | ShortcutKey::F(_) => {
            Some(ShortcutProblem::Key)
        }
        ShortcutKey::Delete | ShortcutKey::Insert => None,
        // Primary+Enter only on an action (MK-07c, MK-07c-5); with other
        // modifiers, Enter is reserved, below.
        ShortcutKey::Enter if primary_enter(shortcut) && owner != Owner::Action => {
            Some(ShortcutProblem::Key)
        }
        ShortcutKey::Enter => None,
    };
    if let Some(problem) = problem {
        return Some(DocumentError::InvalidShortcut {
            widget: widget.to_owned(),
            problem,
        });
    }
    reserved(shortcut, owner.standard(), table).then(|| DocumentError::ReservedShortcut {
        widget: widget.to_owned(),
    })
}

/// Whether the gate, text editing, a terminal or a console keeps
/// `shortcut` on at least one renderer (MUI-061 IA-11, MUI-068 MK-10,
/// MUI-070 LR-24), so that no document may bind it, for the standard
/// command `standard` or, with `None`, for an item command or an action.
/// Keys outside the vocabulary (Tab, Escape, Space, Backspace, the arrows,
/// Page Up and Down, Home, End, the Menu key) cannot be written at all;
/// Enter is reserved but as Primary+Enter (IA-11 as amended, MK-07c).
/// Primary with I, M, H and J is not reserved: renderers that cannot
/// receive it hide its hint (MK-12).
fn reserved(shortcut: &Shortcut, standard: Option<StandardCommand>, table: bool) -> bool {
    // A CUA clipboard key is only its own standard command's (MK-10a,
    // SC-07): a terminal turns Shift+Insert into a bracketed paste, so a
    // command bound to it would never fire there.
    if let Some(command) = cua_clipboard_command(shortcut) {
        return standard != Some(command);
    }
    let Shortcut {
        primary,
        shift,
        alt,
        key,
    } = *shortcut;
    // Consoles switch on Ctrl+Alt with a function key, and a terminal or
    // platform may report AltGr as Ctrl+Alt (MK-10).
    if primary && alt {
        return true;
    }
    match key {
        // Copy, paste, cut, select all and undo (IA-11), redo and Interrupt
        // on the desktop (MK-10), with or without Shift: they stay the text
        // entry's and the standard commands' (MK-18, SC-05).
        ShortcutKey::Letter('a' | 'c' | 'q' | 'v' | 'x' | 'y' | 'z') => primary,
        // The printable keys a decoder scrolls with, `b`, `j`, `k`, `g` and
        // `G`, and `s` and `S`, which sort a table (IA-11, MK-10): the
        // TUI's own list, so that the two cannot drift.
        ShortcutKey::Letter(letter) if !primary && !alt => {
            let typed = if shift {
                letter.to_ascii_uppercase()
            } else {
                letter
            };
            scroll_key(typed).is_some_and(|action| table || !action.table_only())
        }
        // Alt with a function key switches consoles (MK-10).
        ShortcutKey::F(_) if alt => true,
        // F10 alone opens the TUI's menu, and Shift+F10 every menu (IA-11,
        // MK-10, CM-03).
        ShortcutKey::F(10) => !primary,
        // F6 and Shift+F6 move between regions, on every screen, with
        // regions or not (MUI-070 LR-24). Ctrl+F6 stays the platform's (the
        // next window or document, MUI-065), which the gate never takes.
        ShortcutKey::F(6) => !primary,
        // Primary with Delete deletes a word (MK-10).
        ShortcutKey::Delete => primary,
        // Enter is the gate's and the text area's, alone and with every
        // modifier but Primary alone (IA-11, amended by MK-07c).
        ShortcutKey::Enter => !(primary && !shift && !alt),
        _ => false,
    }
}

impl Document {
    /// Check a command intent against this document, the one shown (MUI-061
    /// IA-03, MUI-068 SC-03): same screen and revision, a tree, table or
    /// tiles of the body that declares the command
    /// ([`IntentError::UnknownCommand`],
    /// [`IntentError::StandardNotDeclared`]), enabled
    /// ([`IntentError::Disabled`]), and a target that the command takes and
    /// the revision holds. A frontend checks before emitting, and the
    /// application checks again on receipt; a destructive command is still
    /// confirmed by the host (IA-04).
    ///
    /// A host command takes an item, and only one whose command set, if
    /// declared, names it ([`IntentError::NotApplicable`], IA-02); Copy and
    /// Cut take an item, and Paste and Undo the widget. Select all, Back
    /// and Forward are not command intents
    /// ([`IntentError::UnsupportedAction`]): Back and Forward are
    /// [`crate::ItemAction::Back`] and [`crate::ItemAction::Forward`],
    /// checked by [`Self::check_item_intent`].
    pub fn check_command_intent(&self, intent: &CommandIntent) -> Result<(), IntentError> {
        if intent.screen_id != self.screen_id() {
            return Err(IntentError::StaleScreen);
        }
        if intent.revision != self.revision() {
            return Err(IntentError::StaleRevision);
        }
        let widget = self
            .entries()
            .into_iter()
            .map(|entry| entry.widget)
            .find(|widget| commandable(widget) && widget.id() == intent.widget)
            .ok_or(IntentError::UnknownWidget)?;
        let host = match &intent.command {
            CommandName::Host(id) => Some(id.as_str()),
            CommandName::Standard(_) => None,
        };
        let takes_item = match &intent.command {
            CommandName::Host(id) => {
                let command = self
                    .item_commands(&intent.widget)
                    .iter()
                    .find(|command| command.id == *id)
                    .ok_or(IntentError::UnknownCommand)?;
                if !command.enabled {
                    return Err(IntentError::Disabled);
                }
                // The item's command set (MUI-061 IA-02) is checked
                // below, once the target is known to be held.
                true
            }
            CommandName::Standard(command) => {
                let declared = self
                    .standard_command(&intent.widget, *command)
                    .ok_or(IntentError::StandardNotDeclared)?;
                if !declared.enabled {
                    return Err(IntentError::Disabled);
                }
                match command {
                    StandardCommand::Copy | StandardCommand::Cut => true,
                    StandardCommand::Paste | StandardCommand::Undo => false,
                    StandardCommand::SelectAll
                    | StandardCommand::Back
                    | StandardCommand::Forward => return Err(IntentError::UnsupportedAction),
                }
            }
        };
        // MUI-069 adds a selection target here, for host commands marked
        // `multiple` and for Copy and Cut (MS-25, MS-27).
        match (&intent.target, takes_item) {
            (CommandTarget::Item(item), true) => {
                if !holds_item(widget, item) {
                    return Err(IntentError::UnknownItem);
                }
                // A host command outside the item's set (IA-02); the
                // standard commands have no set.
                if host.is_some_and(|id| !self.command_applies(&intent.widget, item, id)) {
                    return Err(IntentError::NotApplicable);
                }
            }
            (CommandTarget::Widget, false) => {}
            _ => return Err(IntentError::UnsupportedTarget),
        }
        Ok(())
    }
}

/// Whether `widget` may declare item and standard commands: a tree, table
/// or tiles (IA-01, SC-01).
pub(crate) fn commandable(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Tree { .. } | Widget::Table { .. } | Widget::Tiles { .. }
    )
}

#[cfg(test)]
mod tests;
