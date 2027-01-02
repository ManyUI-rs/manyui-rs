// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    Align, Choice, Column, DocumentError, ItemCommand, StandardDecl, StandardProblem, TableRow,
    Widget,
};

fn choice(id: &str, enabled: bool) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled,
    })
}

fn table() -> Widget {
    named_table("files")
}

fn named_table(id: &str) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: ["..", "a", "b"]
            .into_iter()
            .map(|id| TableRow {
                id: id.into(),
                cells: vec![id.into()],
            })
            .collect(),
        window: None,
        focused: None,
    }
}

fn entry() -> Widget {
    Widget::TextEntry {
        id: "name".into(),
        label: "Name".into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled: true,
        error: None,
    }
}

/// A file list, a text entry, the actions `reload` and `next`, and a
/// disabled action `close`, with `extra` after them.
fn screen(extra: Vec<Widget>) -> Document {
    let mut children = vec![
        table(),
        entry(),
        choice("reload", true),
        choice("next", true),
        choice("close", false),
    ];
    children.extend(extra);
    let root = Widget::Group {
        id: "body".into(),
        label: String::new(),
        children,
    };
    Document::new("folder".into(), "Documents".into(), root)
        .unwrap()
        .with_action("reload")
        .unwrap()
        .with_action("next")
        .unwrap()
        .with_action("close")
        .unwrap()
}

fn key(key: ShortcutKey) -> Shortcut {
    Shortcut::new(key)
}

fn letter(letter: char) -> Shortcut {
    key(ShortcutKey::Letter(letter))
}

fn ctrl(letter: char) -> Shortcut {
    self::letter(letter).with_primary()
}

fn f(number: u8) -> Shortcut {
    key(ShortcutKey::F(number))
}

fn bound(id: &str, shortcut: Shortcut) -> ItemCommand {
    ItemCommand {
        shortcut: Some(shortcut),
        ..ItemCommand::new(id, id.to_uppercase())
    }
}

fn standard(command: StandardCommand, enabled: bool, shortcut: Option<Shortcut>) -> StandardDecl {
    StandardDecl {
        command,
        enabled,
        shortcut,
    }
}

/// [`screen`] with shortcuts: Ctrl+R reloads, `n` goes next, F11 closes,
/// disabled; F2 renames, Delete moves to the trash, F4 shares, disabled,
/// and `o` opens; `..` takes no command and `b` only rename (IA-02); Copy
/// on Primary+Insert, Paste on `p`, a disabled Undo on F7, Back on F8 and
/// Forward on `u`.
fn declared(extra: Vec<Widget>) -> Document {
    let share = ItemCommand {
        enabled: false,
        ..bound("share", f(4))
    };
    let commands = vec![
        bound("rename", f(2)),
        bound("trash", key(ShortcutKey::Delete)),
        share,
        bound("open", letter('o')),
    ];
    let copy_key = key(ShortcutKey::Insert).with_primary();
    let standards = vec![
        standard(StandardCommand::Copy, true, Some(copy_key)),
        standard(StandardCommand::Paste, true, Some(letter('p'))),
        standard(StandardCommand::Undo, false, Some(f(7))),
        standard(StandardCommand::Back, true, Some(f(8))),
        standard(StandardCommand::Forward, true, Some(letter('u'))),
    ];
    screen(extra)
        .with_shortcut("reload", ctrl('r'))
        .unwrap()
        .with_shortcut("next", letter('n'))
        .unwrap()
        .with_shortcut("close", f(11))
        .unwrap()
        .with_item_commands("files", commands)
        .unwrap()
        .with_item_command_set("files", "..", &[])
        .unwrap()
        .with_item_command_set("files", "b", &["rename"])
        .unwrap()
        .with_standard_commands("files", standards)
        .unwrap()
}

/// The renderer's own keys of a platform (SC-05): Ctrl+X Cut, Ctrl+V
/// Paste and Ctrl+Z Undo.
fn platform(command: StandardCommand) -> Option<Shortcut> {
    match command {
        StandardCommand::Cut => Some(ctrl('x')),
        StandardCommand::Paste => Some(ctrl('v')),
        StandardCommand::Undo => Some(ctrl('z')),
        _ => None,
    }
}

const ELSEWHERE: ShortcutFocus<'static> = ShortcutFocus::Elsewhere;
const ENTRY: ShortcutFocus<'static> = ShortcutFocus::Entry;

/// The focus on the row `item` of the file list.
fn on(item: &str) -> ShortcutFocus<'_> {
    ShortcutFocus::Collection {
        widget: "files",
        item: Some(item),
    }
}

fn route(
    document: &Document,
    focus: ShortcutFocus<'_>,
    shortcut: Shortcut,
) -> Option<ShortcutRoute> {
    route_shortcut(document, focus, &shortcut, platform)
}

fn activate(document: &Document, choice: &str) -> Option<ShortcutRoute> {
    Some(ShortcutRoute::Activate(Select {
        screen_id: document.screen_id().into(),
        choice_id: choice.into(),
    }))
}

fn command(doc: &Document, target: CommandTarget, name: CommandName) -> Option<ShortcutRoute> {
    Some(ShortcutRoute::Command(CommandIntent {
        screen_id: doc.screen_id().into(),
        revision: doc.revision(),
        widget: "files".into(),
        target,
        command: name,
    }))
}

fn on_item(document: &Document, item: &str, name: CommandName) -> Option<ShortcutRoute> {
    command(document, CommandTarget::Item(item.into()), name)
}

fn host(id: &str) -> CommandName {
    CommandName::Host(id.into())
}

fn intent(document: &Document, action: ItemAction) -> Option<ShortcutRoute> {
    Some(ShortcutRoute::Intent(ItemIntent {
        screen_id: document.screen_id().into(),
        revision: document.revision(),
        widget: "files".into(),
        action,
    }))
}

/// MUI-068 MK-02, SC-03: an action's shortcut acts wherever the focus is,
/// an item command's and a standard command's only on their widget, each
/// with its target.
#[test]
fn each_shortcut_gives_what_it_is_bound_to() {
    let document = declared(Vec::new());
    for focus in [ELSEWHERE, ENTRY, on("a")] {
        let reload = route(&document, focus, ctrl('r'));
        assert_eq!(reload, activate(&document, "reload"), "{focus:?}");
    }
    let copy = CommandName::Standard(StandardCommand::Copy);
    let paste = CommandName::Standard(StandardCommand::Paste);
    let cut = CommandName::Standard(StandardCommand::Cut);
    let insert = key(ShortcutKey::Insert).with_primary();
    let delete = key(ShortcutKey::Delete);
    let on_widget = command(&document, CommandTarget::Widget, paste);
    for (shortcut, expected) in [
        (f(2), on_item(&document, "a", host("rename"))),
        (delete, on_item(&document, "a", host("trash"))),
        // A letter alone beside its hint in the row menu (IA-13,
        // condition 4).
        (letter('o'), on_item(&document, "a", host("open"))),
        (insert, on_item(&document, "a", copy)),
        // The host's key and the platform's (SC-05).
        (letter('p'), on_widget.clone()),
        (ctrl('v'), on_widget),
        (f(8), intent(&document, ItemAction::Back)),
        // Bound to a key nothing declares.
        (ctrl('x'), None),
        (f(9), None),
    ] {
        let routed = route(&document, on("a"), shortcut);
        assert_eq!(routed, expected, "{shortcut:?}");
        assert_eq!(route(&document, ELSEWHERE, shortcut), None, "{shortcut:?}");
    }
    // Another widget declares nothing.
    let map = ShortcutFocus::Collection {
        widget: "map",
        item: Some("a"),
    };
    assert_eq!(route(&document, map, f(2)), None);
    // Cut, once declared, on the platform's key.
    let with_cut = screen(Vec::new())
        .with_standard_commands("files", vec![standard(StandardCommand::Cut, true, None)])
        .unwrap();
    let expected = on_item(&with_cut, "b", cut);
    assert_eq!(route(&with_cut, on("b"), ctrl('x')), expected);
}

/// MUI-068 MK-02, SC-03, IA-12: the action first, then the focused
/// widget's item command, then its standard command. A document binds
/// each key once, so the order shows where a renderer's own key of a
/// standard command meets a host's key.
#[test]
fn the_lookup_order_is_action_item_command_standard_command() {
    let document = declared(Vec::new());
    // Whatever the platform gives Paste, Undo, Back or Forward, the
    // host's keys come first.
    let clash = |command: StandardCommand| match command {
        StandardCommand::Paste => Some(ctrl('r')),
        StandardCommand::Undo => Some(f(2)),
        StandardCommand::Back => Some(f(5)),
        StandardCommand::Forward => Some(f(11)),
        _ => None,
    };
    let reload = route_shortcut(&document, on("a"), &ctrl('r'), clash);
    assert_eq!(reload, activate(&document, "reload"));
    let rename = route_shortcut(&document, on("a"), &f(2), clash);
    assert_eq!(rename, on_item(&document, "a", host("rename")));
    // On a row its set leaves without rename, the item command is found
    // and refused: nothing, never the standard command behind it.
    assert_eq!(route_shortcut(&document, on(".."), &f(2), clash), None);
    // The disabled action `close` is found and refused: nothing, never
    // Forward on the widget.
    assert_eq!(route_shortcut(&document, on("a"), &f(11), clash), None);
    // F5 is bound to no action nor item command: the standard command.
    let back = route_shortcut(&document, on("a"), &f(5), clash);
    assert_eq!(back, intent(&document, ItemAction::Back));
}

/// MUI-061 IA-14, MUI-068 MK-17: in a text entry only an action's
/// shortcut with Primary or Alt, or on a function key alone, acts.
#[test]
fn in_a_text_entry_only_an_actions_modified_or_function_key_acts() {
    let alt_s = letter('s').with_alt();
    let document = screen(Vec::new())
        .with_shortcut("reload", f(5))
        .unwrap()
        .with_shortcut("next", alt_s)
        .unwrap()
        .with_item_commands("files", vec![bound("rename", f(2))])
        .unwrap();
    let reload = activate(&document, "reload");
    assert_eq!(route(&document, ENTRY, f(5)), reload);
    assert_eq!(route(&document, ENTRY, alt_s), activate(&document, "next"));
    // An item command needs the focus on its widget.
    assert_eq!(route(&document, ENTRY, f(2)), None);
    let rename = on_item(&document, "a", host("rename"));
    assert_eq!(route(&document, on("a"), f(2)), rename);
    // A letter alone, or a function key with Shift, is the entry's.
    let typed = screen(Vec::new())
        .with_shortcut("next", letter('n'))
        .unwrap()
        .with_shortcut("reload", f(5).with_shift())
        .unwrap();
    for shortcut in [letter('n'), f(5).with_shift()] {
        assert_eq!(route(&typed, ENTRY, shortcut), None, "{shortcut:?}");
        assert!(route(&typed, ELSEWHERE, shortcut).is_some(), "{shortcut:?}");
    }
}

#[test]
fn in_a_text_entry_only_primary_alt_and_function_keys_alone_act() {
    assert!(acts_in_entry(&ctrl('r')));
    assert!(acts_in_entry(&letter('r').with_alt()));
    assert!(acts_in_entry(&f(2)));
    assert!(acts_in_entry(&f(2).with_primary()));
    for shortcut in [
        letter('r'),
        letter('r').with_shift(),
        key(ShortcutKey::Digit(1)),
        key(ShortcutKey::Delete),
        key(ShortcutKey::Delete).with_shift(),
        key(ShortcutKey::Insert),
        f(2).with_shift(),
    ] {
        assert!(!acts_in_entry(&shortcut), "{shortcut:?}");
    }
}

/// MUI-068 MK-04 to MK-06: no route on a screen holding a secret entry,
/// which binds nothing, nor on one holding a slot, whatever it binds.
#[test]
fn nothing_acts_with_a_secret_entry_or_a_slot() {
    let secret = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let secret = screen(vec![secret]);
    assert!(!commands_act(&secret));
    let slot = Widget::Slot { id: "key".into() };
    let private = declared(vec![slot]);
    assert!(!commands_act(&private));
    assert!(commands_act(&declared(Vec::new())));
    let keys = [ctrl('r'), letter('n'), f(2), letter('o'), ctrl('v'), f(8)];
    for document in [&secret, &private] {
        for focus in [ELSEWHERE, ENTRY, on("a")] {
            for shortcut in keys {
                let routed = route(document, focus, shortcut);
                assert_eq!(routed, None, "{focus:?} {shortcut:?}");
            }
        }
    }
}

/// MUI-061 IA-13, condition 3: a letter or digit alone, or with Shift,
/// gives nothing on a screen holding literal or untrusted text, whatever
/// it is bound to; other keys still act.
#[test]
fn a_bare_letter_gives_nothing_on_literal_or_untrusted_text() {
    let untrusted = Widget::Untrusted {
        id: "log".into(),
        label: "Log".into(),
        lines: vec!["line".into()],
    };
    let marked = [
        declared(Vec::new()).with_literal("files").unwrap(),
        declared(Vec::new())
            .with_untrusted_column("files", 0)
            .unwrap(),
        declared(vec![untrusted]),
    ];
    for document in &marked {
        for shortcut in [letter('n'), letter('o'), letter('p')] {
            for focus in [ELSEWHERE, on("a")] {
                let routed = route(document, focus, shortcut);
                assert_eq!(routed, None, "{focus:?} {shortcut:?}");
            }
        }
        let rename = on_item(document, "a", host("rename"));
        assert_eq!(route(document, on("a"), f(2)), rename);
        let reload = activate(document, "reload");
        assert_eq!(route(document, ELSEWHERE, ctrl('r')), reload);
    }
    let plain = declared(Vec::new());
    let next = activate(&plain, "next");
    assert_eq!(route(&plain, ELSEWHERE, letter('n')), next);
}

/// MUI-061 IA-13, condition 4: a letter alone bound to a standard command
/// that the row menu does not list gives nothing; Paste's does.
#[test]
fn a_bare_letter_acts_only_beside_its_drawn_hint() {
    let document = declared(Vec::new());
    assert_eq!(route(&document, on("a"), letter('u')), None);
    let paste = CommandName::Standard(StandardCommand::Paste);
    let expected = command(&document, CommandTarget::Widget, paste);
    assert_eq!(route(&document, on("a"), letter('p')), expected);
    // Forward with a modifier acts.
    let forward = screen(Vec::new())
        .with_standard_commands(
            "files",
            vec![standard(StandardCommand::Forward, true, Some(f(9)))],
        )
        .unwrap();
    let expected = intent(&forward, ItemAction::Forward);
    assert_eq!(route(&forward, on("a"), f(9)), expected);
}

/// MUI-061 IA-03, MUI-068 CM-07, SC-03: a disabled action, item command
/// or standard command, and a command outside the item's set (IA-02),
/// give nothing, as their checks refuse them.
#[test]
fn disabled_or_inapplicable_commands_give_nothing() {
    let document = declared(Vec::new());
    for (focus, shortcut) in [
        // The disabled action `close`.
        (ELSEWHERE, f(11)),
        // The disabled `share`.
        (on("a"), f(4)),
        // The disabled Undo, on the host's key and the platform's.
        (on("a"), f(7)),
        (on("a"), ctrl('z')),
        // `..` takes no command, and `b` only rename.
        (on(".."), f(2)),
        (on(".."), letter('o')),
        (on("b"), key(ShortcutKey::Delete)),
    ] {
        let routed = route(&document, focus, shortcut);
        assert_eq!(routed, None, "{focus:?} {shortcut:?}");
    }
    // The standard commands have no set (SC-03).
    let copy = CommandName::Standard(StandardCommand::Copy);
    let insert = key(ShortcutKey::Insert).with_primary();
    let expected = on_item(&document, "..", copy);
    assert_eq!(route(&document, on(".."), insert), expected);
    let rename = on_item(&document, "b", host("rename"));
    assert_eq!(route(&document, on("b"), f(2)), rename);
}

/// MUI-068 CM-06, MUI-027: a focus on an item that the widget does not
/// hold, such as one from an earlier revision, or on no item, gives no
/// command on an item; the widget's own commands still act.
#[test]
fn a_stale_focus_gives_nothing() {
    let document = declared(Vec::new());
    let insert = key(ShortcutKey::Insert).with_primary();
    let stale = [
        on("z9"),
        on(""),
        ShortcutFocus::Collection {
            widget: "files",
            item: None,
        },
        ShortcutFocus::Collection {
            widget: "gone",
            item: Some("a"),
        },
    ];
    for focus in stale {
        for shortcut in [f(2), letter('o'), insert] {
            let routed = route(&document, focus, shortcut);
            assert_eq!(routed, None, "{focus:?} {shortcut:?}");
        }
    }
    let empty = ShortcutFocus::Collection {
        widget: "files",
        item: None,
    };
    let paste = CommandName::Standard(StandardCommand::Paste);
    let expected = command(&document, CommandTarget::Widget, paste);
    assert_eq!(route(&document, empty, ctrl('v')), expected);
    let back = intent(&document, ItemAction::Back);
    assert_eq!(route(&document, empty, f(8)), back);
}

/// The routes carry the document's screen and revision, so that a
/// renderer's outcome on another revision is refused (MUI-027).
#[test]
fn a_route_names_the_revision_shown() {
    let document = declared(Vec::new()).with_revision(7);
    let routed = route(&document, on("a"), f(2));
    let Some(ShortcutRoute::Command(given)) = &routed else {
        panic!("{routed:?}");
    };
    assert_eq!(given.revision, Some(7));
    assert_eq!(document.check_command_intent(given), Ok(()));
    let later = declared(Vec::new()).with_revision(8);
    assert!(later.check_command_intent(given).is_err());
}

/// MUI-051, MK-02: an action's route names its choice, whatever has the
/// focus, so that the focus moving cannot change what it selects; and
/// [`ShortcutRoute::item`] names the row of a command on an item only.
#[test]
fn a_choice_activation_names_the_choice() {
    let document = declared(Vec::new());
    for focus in [ELSEWHERE, ENTRY, on("a"), on("b")] {
        let routed = route(&document, focus, ctrl('r'));
        let Some(ShortcutRoute::Activate(select)) = &routed else {
            panic!("{routed:?}");
        };
        assert_eq!(select.choice_id, "reload");
        assert_eq!(select.screen_id, "folder");
        assert_eq!(routed.as_ref().and_then(ShortcutRoute::item), None);
    }
    let next = route(&document, ELSEWHERE, letter('n'));
    assert_eq!(next, activate(&document, "next"));
    let rename = route(&document, on("b"), f(2)).unwrap();
    assert_eq!(rename.item(), Some(("files", "b")));
    let paste = route(&document, on("b"), ctrl('v')).unwrap();
    assert_eq!(paste.item(), None);
    let back = route(&document, on("b"), f(8)).unwrap();
    assert_eq!(back.item(), None);
}

/// MUI-061 IA-13: a letter or digit alone, or with Shift, is bare; a key
/// with Primary or Alt, a function key, Delete and Insert are not.
#[test]
fn bare_keys_are_letters_and_digits_without_primary_or_alt() {
    for shortcut in [
        letter('o'),
        letter('o').with_shift(),
        key(ShortcutKey::Digit(3)),
        key(ShortcutKey::Digit(3)).with_shift(),
    ] {
        assert!(shortcut.is_bare(), "{shortcut:?}");
    }
    for shortcut in [
        ctrl('o'),
        letter('o').with_alt(),
        f(2),
        key(ShortcutKey::Delete),
        key(ShortcutKey::Insert),
    ] {
        assert!(!shortcut.is_bare(), "{shortcut:?}");
    }
}

const KEY: StandardSource = StandardSource::Key;
const BUTTON: StandardSource = StandardSource::Button;
const BACK: StandardCommand = StandardCommand::Back;
const FORWARD: StandardCommand = StandardCommand::Forward;

/// Back's or Forward's intent for `widget`.
fn intent_on(document: &Document, widget: &str, action: ItemAction) -> Option<ShortcutRoute> {
    Some(ShortcutRoute::Intent(ItemIntent {
        screen_id: document.screen_id().into(),
        revision: document.revision(),
        widget: widget.into(),
        action,
    }))
}

/// The focus on the row `a` of the table `widget`.
fn in_widget(widget: &str) -> ShortcutFocus<'_> {
    ShortcutFocus::Collection {
        widget,
        item: Some("a"),
    }
}

/// [`screen`] with a second table, `other`, and the standard commands
/// `files` and `other` declare.
fn two_tables(files: Vec<StandardDecl>, other: Vec<StandardDecl>) -> Document {
    screen(vec![named_table("other")])
        .with_standard_commands("files", files)
        .unwrap()
        .with_standard_commands("other", other)
        .unwrap()
}

/// MUI-068 SC-03, SC-05, SC-09: Back and Forward act on the focused
/// widget that declares them, from the renderer's key and the mouse's
/// button alike, on the widget and never on a row; the key never in a
/// text entry, nor away from that widget, and the button on the one
/// widget that declares them, whatever has the focus (SC-09a).
#[test]
fn back_and_forward_act_on_the_widget_that_declares_them() {
    let document = declared(Vec::new());
    let no_row = ShortcutFocus::Collection {
        widget: "files",
        item: None,
    };
    for source in [KEY, BUTTON] {
        for (command, action) in [(BACK, ItemAction::Back), (FORWARD, ItemAction::Forward)] {
            for focus in [on("a"), on(".."), no_row] {
                let routed = route_standard(&document, focus, command, source);
                assert_eq!(
                    routed,
                    intent(&document, action.clone()),
                    "{focus:?} {source:?}"
                );
                assert_eq!(routed.as_ref().and_then(ShortcutRoute::item), None);
            }
        }
        // Only Back and Forward are routed here.
        for command in [
            StandardCommand::Copy,
            StandardCommand::Cut,
            StandardCommand::Paste,
            StandardCommand::Undo,
            StandardCommand::SelectAll,
        ] {
            let routed = route_standard(&document, on("a"), command, source);
            assert_eq!(routed, None, "{command:?} {source:?}");
        }
    }
    for focus in [ELSEWHERE, ENTRY] {
        assert_eq!(route_standard(&document, focus, BACK, KEY), None);
        let back = intent(&document, ItemAction::Back);
        assert_eq!(route_standard(&document, focus, BACK, BUTTON), back);
    }
    // A revision's route is refused by the next one (MUI-027).
    let shown = declared(Vec::new()).with_revision(2);
    let Some(ShortcutRoute::Intent(given)) = route_standard(&shown, on("a"), BACK, KEY) else {
        panic!("no route");
    };
    assert_eq!(shown.check_item_intent(&given), Ok(()));
    let later = declared(Vec::new()).with_revision(3);
    assert!(later.check_item_intent(&given).is_err());
}

/// MUI-027, SC-09a: a focus on a widget the document does not hold, such
/// as one from an earlier screen, takes no key; the button then acts as
/// with the focus elsewhere. A stale row changes nothing, since Back acts
/// on the widget.
#[test]
fn a_stale_focus_takes_no_key_and_the_button_acts_as_elsewhere() {
    let document = declared(Vec::new());
    let gone = in_widget("gone");
    assert_eq!(route_standard(&document, gone, BACK, KEY), None);
    let back = intent(&document, ItemAction::Back);
    assert_eq!(route_standard(&document, gone, BACK, BUTTON), back);
    assert_eq!(route_standard(&document, on("z9"), BACK, KEY), back);
    // Two widgets declare it: the stale focus names neither.
    let enabled = || vec![standard(BACK, true, None)];
    let two = two_tables(enabled(), enabled());
    assert_eq!(route_standard(&two, gone, BACK, BUTTON), None);
}

/// MUI-068 CM-07, SC-03: a disabled Back gives nothing, and the
/// declaration found decides: never the next widget that declares it.
#[test]
fn a_disabled_back_gives_nothing_and_never_falls_through() {
    let document = two_tables(
        vec![standard(BACK, false, None)],
        vec![standard(BACK, true, None)],
    );
    for source in [KEY, BUTTON] {
        let routed = route_standard(&document, on("a"), BACK, source);
        assert_eq!(routed, None, "{source:?}");
        let other = route_standard(&document, in_widget("other"), BACK, source);
        assert_eq!(other, intent_on(&document, "other", ItemAction::Back));
    }
    // Two declare it, one disabled: the button takes neither.
    for focus in [ELSEWHERE, ENTRY] {
        assert_eq!(route_standard(&document, focus, BACK, BUTTON), None);
    }
    // The one widget that declares it, disabled: nothing.
    let alone = screen(Vec::new())
        .with_standard_commands("files", vec![standard(BACK, false, None)])
        .unwrap();
    for focus in [ELSEWHERE, ENTRY, on("a")] {
        assert_eq!(route_standard(&alone, focus, BACK, BUTTON), None);
    }
}

/// MUI-068 SC-09a: with two widgets of the body declaring Back, the
/// button acts on the focused one only, and on neither from elsewhere;
/// Forward, declared by one of them, still goes to that one.
#[test]
fn the_button_takes_no_widget_when_two_declare_the_command() {
    let back = standard(BACK, true, None);
    let forward = standard(FORWARD, true, None);
    let document = two_tables(vec![back], vec![back, forward]);
    for focus in [ELSEWHERE, ENTRY] {
        assert_eq!(route_standard(&document, focus, BACK, BUTTON), None);
        let forward = intent_on(&document, "other", ItemAction::Forward);
        assert_eq!(route_standard(&document, focus, FORWARD, BUTTON), forward);
    }
    let files = intent_on(&document, "files", ItemAction::Back);
    assert_eq!(route_standard(&document, on("a"), BACK, BUTTON), files);
    let other = intent_on(&document, "other", ItemAction::Back);
    let routed = route_standard(&document, in_widget("other"), BACK, BUTTON);
    assert_eq!(routed, other);
    // On `files`, which does not declare Forward: the button goes to
    // `other`, the key nowhere.
    let forward = intent_on(&document, "other", ItemAction::Forward);
    let button = route_standard(&document, on("a"), FORWARD, BUTTON);
    assert_eq!(button, forward);
    assert_eq!(route_standard(&document, on("a"), FORWARD, KEY), None);
}

/// MUI-068 SC-01, SC-09a: a widget of the footer declares no standard
/// command, so the button never acts there; with none in the body, it
/// gives nothing wherever the focus is.
#[test]
fn the_button_never_takes_a_footer_widget() {
    let hint = Widget::Text {
        id: "hint".into(),
        text: "Alt+Left: back".into(),
    };
    let document = screen(Vec::new()).with_footer(vec![hint]).unwrap();
    let footer = document
        .clone()
        .with_standard_commands("hint", vec![standard(BACK, true, None)]);
    let refused = DocumentError::InvalidStandard {
        widget: "hint".into(),
        problem: StandardProblem::Widget,
    };
    assert_eq!(footer, Err(refused));
    let footer_focus = in_widget("hint");
    for focus in [ELSEWHERE, ENTRY, on("a"), footer_focus] {
        for source in [KEY, BUTTON] {
            let routed = route_standard(&document, focus, BACK, source);
            assert_eq!(routed, None, "{focus:?} {source:?}");
        }
    }
}

/// MUI-068 MK-06, SC-02: no Back or Forward on a screen holding a secret
/// entry, which declares none, nor on one holding a slot, whatever it
/// declares.
#[test]
fn no_back_or_forward_with_a_secret_entry_or_a_slot() {
    let secret = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let secret = screen(vec![secret]);
    let slot = Widget::Slot { id: "key".into() };
    let private = declared(vec![slot]);
    assert!(!private.standard_command_marks().is_empty());
    for document in [&secret, &private] {
        for focus in [ELSEWHERE, ENTRY, on("a")] {
            for source in [KEY, BUTTON] {
                for command in [BACK, FORWARD] {
                    let routed = route_standard(document, focus, command, source);
                    assert_eq!(routed, None, "{focus:?} {source:?} {command:?}");
                }
            }
        }
    }
}

/// MUI-061 IA-10, MUI-068 MK-16a, SC-05: the bindings are the keys
/// [`route_shortcut`] looks for, of the screen and not of the focused
/// widget, disabled ones included; a letter alone of a standard command
/// the row menu does not list is not bound (IA-13, condition 4).
#[test]
fn the_bindings_are_the_keys_route_shortcut_looks_for() {
    let document = declared(Vec::new());
    let bindings = ShortcutBindings::new(&document, platform);
    assert!(!bindings.is_empty());
    let insert = key(ShortcutKey::Insert).with_primary();
    let bound = [
        // The actions, `close` disabled.
        ctrl('r'),
        letter('n'),
        f(11),
        // The item commands, `share` disabled, `open` beside its hint.
        f(2),
        key(ShortcutKey::Delete),
        f(4),
        letter('o'),
        // The standard commands: the host's keys and the platform's.
        insert,
        letter('p'),
        ctrl('v'),
        f(7),
        ctrl('z'),
        f(8),
    ];
    // Cut is not declared; Forward's `u` never acts (IA-13, condition 4).
    let unbound = [ctrl('x'), f(9), letter('u'), letter('q'), ctrl('c')];
    let map = in_widget("map");
    for focus in [ELSEWHERE, on("a"), map] {
        for shortcut in bound {
            assert!(bindings.binds(focus, &shortcut), "{focus:?} {shortcut:?}");
            assert!(binds_shortcut(&document, focus, &shortcut, platform));
        }
        for shortcut in unbound {
            assert!(!bindings.binds(focus, &shortcut), "{focus:?} {shortcut:?}");
            assert!(!binds_shortcut(&document, focus, &shortcut, platform));
        }
    }
    // Whatever routes is bound.
    for focus in [ELSEWHERE, ENTRY, on("a"), on("b"), on("..")] {
        for shortcut in bound.into_iter().chain(unbound) {
            if route(&document, focus, shortcut).is_some() {
                assert!(bindings.binds(focus, &shortcut), "{focus:?} {shortcut:?}");
            }
        }
    }
    // Bound beside literal text, where a letter alone gives nothing: it
    // is still the screen's, and reaches no widget.
    let literal = declared(Vec::new()).with_literal("files").unwrap();
    let bindings = ShortcutBindings::new(&literal, platform);
    assert!(bindings.binds(ELSEWHERE, &letter('n')));
    assert_eq!(route(&literal, ELSEWHERE, letter('n')), None);
}

/// MUI-061 IA-14, MUI-068 MK-17: in a text entry, only an action's key
/// that acts there is bound; every other key is the entry's.
#[test]
fn in_a_text_entry_only_an_actions_key_that_acts_there_is_bound() {
    let document = declared(Vec::new());
    let bindings = ShortcutBindings::new(&document, platform);
    for shortcut in [ctrl('r'), f(11)] {
        assert!(bindings.binds(ENTRY, &shortcut), "{shortcut:?}");
    }
    let insert = key(ShortcutKey::Insert).with_primary();
    for shortcut in [letter('n'), f(2), letter('o'), insert, ctrl('v'), f(8)] {
        assert!(!bindings.binds(ENTRY, &shortcut), "{shortcut:?}");
        assert!(bindings.binds(ELSEWHERE, &shortcut), "{shortcut:?}");
    }
}

/// MUI-068 MK-06: nothing is bound on a screen holding a secret entry or
/// a slot, nor on one that declares nothing.
#[test]
fn nothing_is_bound_with_a_secret_entry_or_a_slot() {
    let secret = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let slot = Widget::Slot { id: "key".into() };
    let documents = [screen(vec![secret]), declared(vec![slot])];
    for document in documents.into_iter().chain([screen(Vec::new())]) {
        let bindings = ShortcutBindings::new(&document, platform);
        assert!(bindings.is_empty());
        for shortcut in [ctrl('r'), letter('n'), f(2), ctrl('v'), f(8)] {
            assert!(!bindings.binds(on("a"), &shortcut), "{shortcut:?}");
        }
    }
    assert_eq!(
        ShortcutBindings::new(&screen(Vec::new()), platform),
        ShortcutBindings::default()
    );
}

/// MUI-068 SC-05, SC-09, MK-16a: the renderer's own keys of Back and
/// Forward are bound for the whole screen when a widget of the body
/// declares the command, enabled or not, whichever widget has the focus;
/// never in a text entry, nor where no command acts.
#[test]
fn the_keys_of_back_and_forward_are_bound_for_the_whole_screen() {
    let back = standard(BACK, true, None);
    let forward = standard(FORWARD, false, None);
    let document = two_tables(Vec::new(), vec![back, forward]);
    let bindings = ShortcutBindings::new(&document, platform);
    assert!(!bindings.is_empty());
    // On the declarer, on a widget without the declaration, elsewhere.
    for focus in [in_widget("other"), on("a"), ELSEWHERE] {
        assert!(bindings.binds_standard(focus, BACK), "{focus:?}");
        assert!(bindings.binds_standard(focus, FORWARD), "{focus:?}");
    }
    // The key is bound on `files`, but only the declarer routes it.
    assert_eq!(route_standard(&document, on("a"), BACK, KEY), None);
    let other = intent_on(&document, "other", ItemAction::Back);
    let routed = route_standard(&document, in_widget("other"), BACK, KEY);
    assert_eq!(routed, other);
    // Never in a text entry (SC-09).
    assert!(!bindings.binds_standard(ENTRY, BACK));
    assert!(!bindings.binds_standard(ENTRY, FORWARD));
    // Only Back and Forward have such keys.
    for command in [StandardCommand::Copy, StandardCommand::Paste] {
        let declares = screen(Vec::new())
            .with_standard_commands("files", vec![standard(command, true, None)])
            .unwrap();
        let bindings = ShortcutBindings::new(&declares, platform);
        assert!(!bindings.binds_standard(on("a"), command), "{command:?}");
    }
    // Nothing declares Back: not bound, whatever else is.
    let forward_only = screen(Vec::new())
        .with_standard_commands("files", vec![standard(FORWARD, true, None)])
        .unwrap();
    let bindings = ShortcutBindings::new(&forward_only, platform);
    assert!(bindings.binds_standard(on("a"), FORWARD));
    for focus in [on("a"), ELSEWHERE] {
        assert!(!bindings.binds_standard(focus, BACK), "{focus:?}");
    }
    let plain = ShortcutBindings::new(&screen(Vec::new()), platform);
    assert!(!plain.binds_standard(on("a"), BACK));
    // A secret entry declares nothing; a slot binds nothing, whatever it
    // declares (MK-06).
    let secret = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let slot = Widget::Slot { id: "key".into() };
    for document in [screen(vec![secret]), declared(vec![slot])] {
        let bindings = ShortcutBindings::new(&document, platform);
        for focus in [ELSEWHERE, on("a")] {
            for command in [BACK, FORWARD] {
                let bound = bindings.binds_standard(focus, command);
                assert!(!bound, "{focus:?} {command:?}");
            }
        }
    }
}

fn primary_enter() -> Shortcut {
    key(ShortcutKey::Enter).with_primary()
}

/// MUI-068 MK-07c-1, MK-07c-6: an action's Primary+Enter acts from
/// anywhere on the screen, a text entry included, since it has Primary; a
/// disabled one is still bound, and so consumed, and gives nothing.
#[test]
fn primary_enter_acts_from_every_field_and_a_disabled_one_is_consumed() {
    let send = screen(Vec::new())
        .with_shortcut("next", primary_enter())
        .unwrap();
    let bindings = ShortcutBindings::new(&send, platform);
    assert!(acts_in_entry(&primary_enter()));
    for focus in [ELSEWHERE, ENTRY, on("a")] {
        assert!(bindings.binds(focus, &primary_enter()), "{focus:?}");
        assert_eq!(
            route(&send, focus, primary_enter()),
            activate(&send, "next")
        );
    }
    // Send disabled: bound on every focus, the entry's included, so that a
    // renderer consumes the key rather than giving it Enter's meaning.
    let disabled = screen(Vec::new())
        .with_shortcut("close", primary_enter())
        .unwrap();
    let bindings = ShortcutBindings::new(&disabled, platform);
    for focus in [ELSEWHERE, ENTRY, on("a")] {
        assert!(bindings.binds(focus, &primary_enter()), "{focus:?}");
        assert_eq!(route(&disabled, focus, primary_enter()), None);
    }
    // Enter alone, and Primary+Enter on a screen that binds nothing, are
    // not shortcuts.
    let enter = key(ShortcutKey::Enter);
    assert!(!bindings.binds(ELSEWHERE, &enter));
    let plain = ShortcutBindings::new(&screen(Vec::new()), platform);
    assert!(!plain.binds(ENTRY, &primary_enter()));
}

fn area(id: &str) -> Widget {
    Widget::TextArea {
        id: id.into(),
        label: "Message".into(),
        value: "".into(),
        caret: 0,
        anchor: 0,
        max_length: 1000,
        max_lines: 10,
        enabled: true,
        error: None,
        marks: Vec::new(),
    }
}

fn disabled_entry(id: &str) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: "Filter".into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled: false,
        error: None,
    }
}

/// [`declared`] with a message area and a disabled filter, and focus
/// shortcuts: Ctrl+F the name entry, Alt+M the area, Ctrl+L the file list,
/// F9 the filter.
fn with_focus() -> Document {
    declared(vec![area("message"), disabled_entry("filter")])
        .with_focus_shortcut("name", ctrl('f'))
        .unwrap()
        .with_focus_shortcut("message", letter('m').with_alt())
        .unwrap()
        .with_focus_shortcut("files", ctrl('l'))
        .unwrap()
        .with_focus_shortcut("filter", f(9))
        .unwrap()
}

fn focus_to(widget: &str) -> Option<ShortcutRoute> {
    Some(ShortcutRoute::Focus(widget.into()))
}

/// MUI-061 IA-18c, IA-18e: a focus shortcut routes to its widget wherever
/// the focus is, a text entry included, and gives no intent: the route
/// names the widget and no item. A disabled entry's key gives nothing.
#[test]
fn a_focus_shortcut_routes_to_its_widget_from_anywhere() {
    let document = with_focus();
    for focus in [ELSEWHERE, ENTRY, on("a"), on(".."), in_widget("map")] {
        assert_eq!(route(&document, focus, ctrl('f')), focus_to("name"));
        assert_eq!(
            route(&document, focus, letter('m').with_alt()),
            focus_to("message")
        );
        assert_eq!(route(&document, focus, ctrl('l')), focus_to("files"));
        assert_eq!(route(&document, focus, f(9)), None, "{focus:?}");
    }
    assert_eq!(focus_to("files").unwrap().item(), None);
    // The other shortcuts are as before.
    assert_eq!(
        route(&document, ELSEWHERE, ctrl('r')),
        activate(&document, "reload")
    );
}

/// MUI-061 IA-18e, MUI-068 MK-16a: the focus shortcuts are part of the one
/// binding rule, for the whole screen, in a text entry too; none where no
/// command acts (MK-06).
#[test]
fn focus_shortcuts_are_bound_on_the_whole_screen_and_in_an_entry() {
    let document = with_focus();
    let bindings = ShortcutBindings::new(&document, platform);
    for shortcut in [ctrl('f'), letter('m').with_alt(), ctrl('l'), f(9)] {
        for focus in [ELSEWHERE, ENTRY, on("a"), in_widget("map")] {
            assert!(bindings.binds(focus, &shortcut), "{focus:?} {shortcut:?}");
            assert!(binds_shortcut(&document, focus, &shortcut, platform));
        }
        assert!(bindings.binds_focus(&shortcut), "{shortcut:?}");
    }
    // An action's or a command's key is no focus shortcut.
    for shortcut in [ctrl('r'), f(2), letter('n')] {
        assert!(!bindings.binds_focus(&shortcut), "{shortcut:?}");
    }
    // Only focus shortcuts: the screen binds them.
    let only = screen(Vec::new())
        .with_focus_shortcut("files", ctrl('l'))
        .unwrap();
    let bindings = ShortcutBindings::new(&only, platform);
    assert!(!bindings.is_empty());
    assert!(bindings.binds(ENTRY, &ctrl('l')));
    // Where no command acts, nothing is bound nor routed (MK-06): a slot
    // here, since a secret entry refuses every shortcut.
    let slot = screen(vec![Widget::Slot { id: "key".into() }])
        .with_focus_shortcut("files", ctrl('l'))
        .unwrap();
    let bindings = ShortcutBindings::new(&slot, platform);
    assert!(bindings.is_empty());
    assert!(!bindings.binds_focus(&ctrl('l')));
    assert_eq!(route(&slot, ELSEWHERE, ctrl('l')), None);
}
