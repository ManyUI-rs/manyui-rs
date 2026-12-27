// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{Align, Column, ItemCommand, Shading, StandardDecl, TableRow, Tile, Tone};

fn table() -> Widget {
    Widget::Table {
        id: "files".into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: [("a1", "Report"), ("b7", "..")]
            .into_iter()
            .map(|(id, name)| TableRow {
                id: id.into(),
                cells: vec![name.into()],
            })
            .collect(),
        window: None,
        focused: None,
    }
}

fn tiles(label: Option<&str>) -> Widget {
    Widget::Tiles {
        id: "map".into(),
        equivalent: "files".into(),
        tiles: vec![Tile {
            id: "a1".into(),
            x: 0,
            y: 0,
            w: 10_000,
            h: 10_000,
            tone: Tone::Neutral,
            depth: 0,
            frame: false,
            label: label.map(str::to_owned),
            detail: None,
        }],
        selected: None,
        shading: Shading::Flat,
        fallback: String::new(),
    }
}

/// A file list and its treemap, with `extra` after them.
fn screen(label: Option<&str>, extra: Vec<Widget>) -> Document {
    let mut children = vec![table(), tiles(label)];
    children.extend(extra);
    let root = Widget::Group {
        id: "body".into(),
        label: String::new(),
        children,
    };
    Document::new("folder".into(), "Documents".into(), root).unwrap()
}

fn key(key: ShortcutKey) -> Shortcut {
    Shortcut::new(key)
}

fn ctrl(letter: char) -> Shortcut {
    key(ShortcutKey::Letter(letter)).with_primary()
}

fn standard(command: StandardCommand, enabled: bool, shortcut: Option<Shortcut>) -> StandardDecl {
    StandardDecl {
        command,
        enabled,
        shortcut,
    }
}

/// `document` with rename on F2, a disabled move to the trash on Delete,
/// destructive, and open, in that order; and Paste, a disabled Undo, Copy
/// on Primary+Insert and Back, in that order, on the file list.
fn declared(document: Document) -> Document {
    let rename = ItemCommand {
        shortcut: Some(key(ShortcutKey::F(2))),
        ..ItemCommand::new("rename", "Rename")
    };
    let trash = ItemCommand {
        enabled: false,
        destructive: true,
        shortcut: Some(key(ShortcutKey::Delete)),
        ..ItemCommand::new("trash", "Move to the trash")
    };
    let open = ItemCommand::new("open", "Open");
    let copy_key = key(ShortcutKey::Insert).with_primary();
    document
        .with_item_commands("files", vec![rename, trash, open])
        .unwrap()
        .with_standard_commands(
            "files",
            vec![
                standard(StandardCommand::Paste, true, None),
                standard(StandardCommand::Undo, false, None),
                standard(StandardCommand::Copy, true, Some(copy_key)),
                standard(StandardCommand::Back, true, None),
            ],
        )
        .unwrap()
}

fn names(entries: &[MenuEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match &entry.command {
            CommandName::Host(id) => id.clone(),
            CommandName::Standard(command) => format!("{command:?}"),
        })
        .collect()
}

fn item(id: &str) -> CommandTarget {
    CommandTarget::Item(id.into())
}

/// MUI-068 SC-11, IA-24, CM-01: Copy, Cut and Paste first, in the order
/// declared, then the host's commands in its order, then its destructive
/// ones; Undo and Back are no entries.
#[test]
fn entries_come_in_the_menus_order() {
    let document = declared(screen(None, Vec::new()));
    let entries = menu_entries(&document, "files", "a1");
    let order = ["Paste", "Copy", "rename", "open", "trash"];
    assert_eq!(names(&entries), order);
    let sections: Vec<MenuSection> = entries.iter().map(|entry| entry.section).collect();
    assert_eq!(
        sections,
        [
            MenuSection::Standard,
            MenuSection::Standard,
            MenuSection::Host,
            MenuSection::Host,
            MenuSection::Destructive,
        ]
    );
    // Paste acts on the widget, Copy and the host's commands on the item
    // (CM-04, SC-03).
    let targets: Vec<&CommandTarget> = entries.iter().map(|entry| &entry.target).collect();
    let a1 = item("a1");
    assert_eq!(targets, [&CommandTarget::Widget, &a1, &a1, &a1, &a1]);
    // The host's labels and keys; a standard command's label is the
    // renderer's.
    assert_eq!(entries[2].label, "Rename");
    assert_eq!(entries[2].shortcut, Some(key(ShortcutKey::F(2))));
    assert_eq!(entries[0].label, "");
    assert_eq!(entries[0].shortcut, None);
    let copy_key = key(ShortcutKey::Insert).with_primary();
    assert_eq!(entries[1].shortcut, Some(copy_key));
}

/// MUI-068 CM-07: a disabled command or standard command is listed,
/// disabled.
#[test]
fn disabled_entries_are_listed() {
    let document = declared(screen(None, Vec::new()))
        .with_standard_commands(
            "map",
            vec![
                standard(StandardCommand::Cut, false, None),
                standard(StandardCommand::Undo, true, None),
            ],
        )
        .unwrap();
    let entries = menu_entries(&document, "files", "a1");
    let enabled: Vec<bool> = entries.iter().map(|entry| entry.enabled).collect();
    assert_eq!(enabled, [true, true, true, true, false]);
    assert_eq!(entries[4].section, MenuSection::Destructive);
    let map = menu_entries(&document, "map", "a1");
    assert_eq!(names(&map), ["Cut"]);
    assert!(!map[0].enabled);
    assert_eq!(map[0].target, item("a1"));
}

/// MUI-068 SC-11, IA-24: a separator between two sections, and nowhere
/// else.
#[test]
fn a_separator_stands_between_sections() {
    let document = declared(screen(None, Vec::new()));
    let entries = menu_entries(&document, "files", "a1");
    let separators: Vec<bool> = (0..=entries.len())
        .map(|index| menu_separator_before(&entries, index))
        .collect();
    assert_eq!(separators, [false, false, true, false, true, false]);
    assert!(!menu_separator_before(&[], 0));
    assert!(!menu_separator_before(&[], 1));
    // Without standard commands, the host's first entry follows nothing.
    let plain = screen(None, Vec::new())
        .with_item_commands("files", vec![ItemCommand::new("open", "Open")])
        .unwrap();
    let entries = menu_entries(&plain, "files", "a1");
    assert_eq!(names(&entries), ["open"]);
    assert!(!menu_separator_before(&entries, 0));
}

/// MUI-061 IA-02, MUI-068 CM-06: an item's set decides which host
/// commands it lists; a widget without commands lists none.
#[test]
fn only_applicable_commands_are_entries() {
    let document = declared(screen(None, Vec::new()))
        .with_item_command_set("files", "a1", &["trash", "rename"])
        .unwrap()
        .with_item_command_set("files", "b7", &[])
        .unwrap();
    // The widget's order, not the set's.
    let a1 = menu_entries(&document, "files", "a1");
    assert_eq!(names(&a1), ["Paste", "Copy", "rename", "trash"]);
    // A row without an applicable command keeps the standard ones.
    let b7 = menu_entries(&document, "files", "b7");
    assert_eq!(names(&b7), ["Paste", "Copy"]);
    assert_eq!(b7[1].target, item("b7"));
    // No command on the tiles: no menu.
    assert!(menu_entries(&document, "map", "a1").is_empty());
    let plain = screen(None, Vec::new())
        .with_item_commands("files", vec![ItemCommand::new("open", "Open")])
        .unwrap()
        .with_item_command_set("files", "b7", &[])
        .unwrap();
    assert!(menu_entries(&plain, "files", "b7").is_empty());
}

/// MUI-068 CM-01, CM-06, MK-06: a screen has menus when it declares item
/// commands, or Copy, Cut or Paste, and never with a slot.
#[test]
fn menus_need_entries_and_a_screen_where_commands_act() {
    assert!(!has_menus(&screen(None, Vec::new())));
    assert!(has_menus(&declared(screen(None, Vec::new()))));
    let standard_only = |command| {
        screen(None, Vec::new())
            .with_standard_commands("files", vec![standard(command, false, None)])
            .unwrap()
    };
    assert!(has_menus(&standard_only(StandardCommand::Paste)));
    assert!(!has_menus(&standard_only(StandardCommand::Undo)));
    assert!(!has_menus(&standard_only(StandardCommand::Back)));
    let undo = standard_only(StandardCommand::Undo);
    assert!(menu_entries(&undo, "files", "a1").is_empty());
    let slot = Widget::Slot { id: "key".into() };
    let private = declared(screen(None, vec![slot]));
    assert!(!has_menus(&private));
    assert!(menu_entries(&private, "files", "a1").is_empty());
}

#[test]
fn only_copy_cut_and_paste_are_row_entries() {
    let commands = [
        (StandardCommand::Copy, true),
        (StandardCommand::Cut, true),
        (StandardCommand::Paste, true),
        (StandardCommand::SelectAll, false),
        (StandardCommand::Undo, false),
        (StandardCommand::Back, false),
        (StandardCommand::Forward, false),
    ];
    for (command, listed) in commands {
        assert_eq!(command.in_row_menu(), listed, "{command:?}");
    }
}

/// MUI-068 SC-11, MK-19, MK-12: an entry's text and hint.
#[test]
fn texts_and_hints() {
    let english = Labels::english();
    let document = declared(screen(None, Vec::new()));
    let entries = menu_entries(&document, "files", "a1");
    let texts: Vec<&str> = entries.iter().map(|entry| entry.text(&english)).collect();
    let expected = ["Paste", "Copy", "Rename", "Open", "Move to the trash"];
    assert_eq!(texts, expected);
    let french = Labels {
        copy: "Copier",
        ..Labels::english()
    };
    assert_eq!(entries[1].text(&french), "Copier");
    // The platform's keys, as the desktop gives them (SC-05).
    let desktop = |command: StandardCommand| match command {
        StandardCommand::Copy => Some(ctrl('c')),
        StandardCommand::Paste => Some(ctrl('v')),
        _ => None,
    };
    // Each entry's hint, `-` for none.
    let hints = |acts: &dyn Fn(&Shortcut) -> bool| -> Vec<String> {
        entries
            .iter()
            .map(|entry| entry.hint(&document, &english, desktop, acts))
            .map(|hint| hint.unwrap_or_else(|| "-".into()))
            .collect()
    };
    // The host's key first, then the platform's.
    assert_eq!(hints(&|_| true), ["Ctrl+V", "Ctrl+Ins", "F2", "-", "Del"]);
    // The first key that acts: without Insert, Copy shows the platform's.
    let no_insert = |shortcut: &Shortcut| shortcut.key != ShortcutKey::Insert;
    assert_eq!(hints(&no_insert), ["Ctrl+V", "Ctrl+C", "F2", "-", "Del"]);
    // No key acts: no hint.
    assert_eq!(hints(&|_| false), ["-", "-", "-", "-", "-"]);
    // A host command never takes a platform's key.
    let everything = |_: StandardCommand| Some(ctrl('x'));
    let open = entries[3].hint(&document, &english, everything, |_| true);
    assert_eq!(open, None);
}

/// MUI-061 IA-13, condition 3, IA-16: a letter or digit alone, or with
/// Shift, is refused on a screen holding literal or untrusted text, and
/// only there; a key with Primary or Alt, a function key, Delete and
/// Insert never are.
#[test]
fn bare_keys_are_refused_on_literal_or_untrusted_text() {
    let letter = |letter| key(ShortcutKey::Letter(letter));
    let (o, digit) = (letter('o'), key(ShortcutKey::Digit(3)));
    let bare_keys = [o, o.with_shift(), digit, digit.with_shift()];
    let modified = [
        ctrl('o'),
        o.with_alt(),
        o.with_alt().with_shift(),
        digit.with_alt(),
        key(ShortcutKey::F(2)),
        key(ShortcutKey::Delete),
        key(ShortcutKey::Insert).with_shift(),
    ];
    let untrusted = Widget::Untrusted {
        id: "log".into(),
        label: "Log".into(),
        lines: vec!["line".into()],
    };
    let plain = screen(None, Vec::new());
    let marked = [
        screen(None, Vec::new()).with_literal("files").unwrap(),
        screen(None, Vec::new()).with_literal("map").unwrap(),
        screen(None, Vec::new())
            .with_literal_column("files", 0)
            .unwrap(),
        screen(None, Vec::new())
            .with_untrusted_column("files", 0)
            .unwrap(),
        screen(None, vec![untrusted]),
    ];
    for shortcut in bare_keys.iter().chain(&modified) {
        assert!(!bare_shortcut_refused(&plain, shortcut), "{shortcut:?}");
    }
    for document in &marked {
        for shortcut in &bare_keys {
            assert!(bare_shortcut_refused(document, shortcut), "{shortcut:?}");
        }
        for shortcut in &modified {
            assert!(!bare_shortcut_refused(document, shortcut), "{shortcut:?}");
        }
    }
}

/// MUI-068 IA-16: an entry never shows the hint of a key that the core
/// refuses on the screen, whatever the renderer says it receives.
#[test]
fn a_hint_is_never_that_of_a_refused_key() {
    let english = Labels::english();
    let open = ItemCommand {
        shortcut: Some(key(ShortcutKey::Letter('o'))),
        ..ItemCommand::new("open", "Open")
    };
    let with_open = |document: Document| {
        document
            .with_item_commands("files", vec![open.clone()])
            .unwrap()
    };
    let none = |_: StandardCommand| None;
    let plain = with_open(screen(None, Vec::new()));
    let entries = menu_entries(&plain, "files", "a1");
    let hint = entries[0].hint(&plain, &english, none, |_| true);
    assert_eq!(hint.as_deref(), Some("o"));
    let literal = with_open(screen(None, Vec::new()).with_literal("files").unwrap());
    let entries = menu_entries(&literal, "files", "a1");
    assert_eq!(entries[0].hint(&literal, &english, none, |_| true), None);
    // The next key that acts is shown instead: the platform's.
    let paste = |_: StandardCommand| Some(ctrl('v'));
    let p = Some(key(ShortcutKey::Letter('p')));
    let declared = literal
        .with_standard_commands("files", vec![standard(StandardCommand::Paste, true, p)])
        .unwrap();
    let entries = menu_entries(&declared, "files", "a1");
    let hint = entries[0].hint(&declared, &english, paste, |_| true);
    assert_eq!(hint.as_deref(), Some("Ctrl+V"));
}

/// MUI-068 CM-06: an item that the widget does not hold, such as a stale
/// focus, opens no menu, as it has no title.
#[test]
fn an_item_the_widget_does_not_hold_has_no_entry() {
    let document = declared(screen(None, Vec::new()))
        .with_standard_commands("map", vec![standard(StandardCommand::Copy, true, None)])
        .unwrap();
    assert!(!menu_entries(&document, "files", "a1").is_empty());
    assert!(!menu_entries(&document, "map", "a1").is_empty());
    let stale = [
        ("files", "z9"),
        ("map", "b7"),
        ("nothing", "a1"),
        ("files", ""),
    ];
    for (widget, item) in stale {
        let entries = menu_entries(&document, widget, item);
        assert!(entries.is_empty(), "{widget} {item}");
        let title = menu_title(&document, widget, item);
        assert_eq!(title, None, "{widget} {item}");
    }
}

/// MUI-068 SC-11: the English labels name Copy, Cut and Paste, so that no
/// standard entry is drawn empty, and only them.
#[test]
fn the_standard_entries_have_labels() {
    let english = Labels::english();
    for text in [english.copy, english.cut, english.paste] {
        assert!(!text.is_empty());
    }
    for command in [
        StandardCommand::Copy,
        StandardCommand::Cut,
        StandardCommand::Paste,
    ] {
        let label = english.standard(command);
        assert!(label.is_some_and(|label| !label.is_empty()), "{command:?}");
    }
    for command in [
        StandardCommand::SelectAll,
        StandardCommand::Undo,
        StandardCommand::Back,
        StandardCommand::Forward,
    ] {
        assert_eq!(english.standard(command), None, "{command:?}");
    }
    let document = declared(screen(None, Vec::new()))
        .with_standard_commands(
            "map",
            vec![
                standard(StandardCommand::Copy, true, None),
                standard(StandardCommand::Cut, true, None),
            ],
        )
        .unwrap();
    let entries = menu_entries(&document, "map", "a1");
    let texts: Vec<&str> = entries.iter().map(|entry| entry.text(&english)).collect();
    assert_eq!(texts, ["Copy", "Cut"]);
}

/// MUI-068 CM-04: the title is the row's first cell or the tile's label,
/// with the marks the renderer draws it with.
#[test]
fn the_title_names_the_target() {
    let title = |text: &str, literal, untrusted| {
        Some(MenuTitle {
            text: text.into(),
            literal,
            untrusted,
        })
    };
    let plain = screen(None, Vec::new());
    assert_eq!(
        menu_title(&plain, "files", "a1"),
        title("Report", false, false)
    );
    assert_eq!(menu_title(&plain, "files", "b7"), title("..", false, false));
    // A tile without a label is named by its ID, literal.
    assert_eq!(menu_title(&plain, "map", "a1"), title("a1", true, false));
    assert_eq!(menu_title(&plain, "files", "z9"), None);
    assert_eq!(menu_title(&plain, "nothing", "a1"), None);
    let marked = screen(Some("Photos"), Vec::new())
        .with_untrusted_column("files", 0)
        .unwrap()
        .with_literal_column("files", 0)
        .unwrap();
    assert_eq!(
        menu_title(&marked, "files", "a1"),
        title("Report", true, true)
    );
    assert_eq!(
        menu_title(&marked, "map", "a1"),
        title("Photos", false, false)
    );
    let literal = screen(Some("Photos"), Vec::new())
        .with_literal("map")
        .unwrap()
        .with_literal("files")
        .unwrap();
    assert_eq!(
        menu_title(&literal, "map", "a1"),
        title("Photos", true, false)
    );
    assert_eq!(
        menu_title(&literal, "files", "a1"),
        title("Report", true, false)
    );
}

/// MUI-068 MK-19: hints in ASCII with [`Labels::english`].
#[test]
fn hints_are_ascii() {
    let english = Labels::english();
    let f = |number| key(ShortcutKey::F(number));
    let delete = key(ShortcutKey::Delete);
    let insert = key(ShortcutKey::Insert);
    let letter = |letter| key(ShortcutKey::Letter(letter));
    for (shortcut, hint) in [
        (ctrl('r'), "Ctrl+R"),
        (f(2).with_shift(), "Shift+F2"),
        (f(5).with_primary(), "Ctrl+F5"),
        (delete, "Del"),
        (delete.with_shift(), "Shift+Del"),
        (insert.with_primary(), "Ctrl+Ins"),
        (letter('r'), "r"),
        (letter('r').with_shift(), "Shift+R"),
        (ctrl('n').with_shift(), "Ctrl+Shift+N"),
        (letter('x').with_alt(), "Alt+X"),
        (ctrl('x').with_alt().with_shift(), "Ctrl+Alt+Shift+X"),
        (key(ShortcutKey::Digit(3)), "3"),
    ] {
        assert_eq!(shortcut_hint(&shortcut, &english).as_deref(), Some(hint));
    }
    assert_eq!(shortcut_hint(&f(13), &english), None);
    assert_eq!(shortcut_hint(&f(0), &english), None);
    assert_eq!(shortcut_hint(&key(ShortcutKey::Digit(10)), &english), None);
}

/// MUI-061 IA-17: the key names come from the labels.
#[test]
fn hints_take_their_key_names_from_the_labels() {
    let french = Labels {
        key_shift: "Maj",
        key_delete: "Suppr",
        key_insert: "Inser",
        ..Labels::english()
    };
    let delete = key(ShortcutKey::Delete);
    let insert = key(ShortcutKey::Insert);
    for (shortcut, hint) in [
        (ctrl('r'), "Ctrl+R"),
        (key(ShortcutKey::F(2)).with_shift(), "Maj+F2"),
        (delete, "Suppr"),
        (delete.with_shift(), "Maj+Suppr"),
        (insert.with_primary(), "Ctrl+Inser"),
    ] {
        assert_eq!(shortcut_hint(&shortcut, &french).as_deref(), Some(hint));
    }
    let german = Labels {
        key_ctrl: "Strg",
        ..Labels::english()
    };
    let hint = shortcut_hint(&ctrl('r'), &german);
    assert_eq!(hint.as_deref(), Some("Strg+R"));
}
