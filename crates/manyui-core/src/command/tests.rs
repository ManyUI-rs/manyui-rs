// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    Align, Choice, Column, ItemAction, ItemIntent, OnScreen, OnScreenError, PrivateView,
    SecretRepeat, Shading, TableRow, Tile, Tone,
};

fn table() -> Widget {
    Widget::Table {
        id: "files".into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: ["a1", "b7"]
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

fn tiles() -> Widget {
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
            label: None,
            detail: None,
        }],
        selected: None,
        shading: Shading::Flat,
        fallback: String::new(),
    }
}

fn choice(id: &str) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.into(),
        enabled: true,
    })
}

fn secret() -> Widget {
    Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: Some(SecretRepeat::First),
        length: 0,
        cursor: true,
    }
}

/// A file list with a treemap, a note, and two actions.
fn files(extra: Vec<Widget>) -> Document {
    let mut children = vec![
        table(),
        tiles(),
        Widget::Text {
            id: "note".into(),
            text: "2 files".into(),
        },
        choice("quit"),
        choice("help"),
    ];
    children.extend(extra);
    let root = Widget::Group {
        id: "body".into(),
        label: String::new(),
        children,
    };
    Document::new("folder".into(), "Documents".into(), root)
        .unwrap()
        .with_revision(4)
        .with_action("quit")
        .unwrap()
        .with_action("help")
        .unwrap()
}

/// A screen without a table, where `s` and `S` sort nothing.
fn no_table() -> Document {
    let tree = Widget::Tree {
        id: "files".into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        rows: vec![crate::TreeRow {
            id: "a1".into(),
            depth: 0,
            expandable: false,
            expanded: false,
            cells: vec!["a1".into()],
        }],
        window: None,
        ancestors: Vec::new(),
        focused: None,
    };
    Document::new("tree".into(), "Tree".into(), tree).unwrap()
}

fn key(key: ShortcutKey) -> Shortcut {
    Shortcut::new(key)
}

fn letter(letter: char) -> Shortcut {
    key(ShortcutKey::Letter(letter))
}

fn command(id: &str, shortcut: Option<Shortcut>) -> ItemCommand {
    ItemCommand {
        shortcut,
        ..ItemCommand::new(id, id)
    }
}

fn standard(command: StandardCommand, enabled: bool) -> StandardDecl {
    StandardDecl {
        command,
        enabled,
        shortcut: None,
    }
}

/// A file list with rename on F2, a disabled move to the trash on Delete,
/// Copy, Paste and a disabled Undo, and Back.
fn declared() -> Document {
    let trash = ItemCommand {
        enabled: false,
        destructive: true,
        ..command("trash", Some(key(ShortcutKey::Delete)))
    };
    files(Vec::new())
        .with_item_commands(
            "files",
            vec![command("rename", Some(key(ShortcutKey::F(2)))), trash],
        )
        .unwrap()
        .with_standard_commands(
            "files",
            vec![
                standard(StandardCommand::Copy, true),
                standard(StandardCommand::Paste, true),
                standard(StandardCommand::Undo, false),
                standard(StandardCommand::Back, true),
            ],
        )
        .unwrap()
}

fn widget_error(problem: CommandProblem) -> DocumentError {
    DocumentError::InvalidCommand {
        widget: "files".into(),
        problem,
    }
}

fn shortcut_error(widget: &str, problem: ShortcutProblem) -> DocumentError {
    DocumentError::InvalidShortcut {
        widget: widget.into(),
        problem,
    }
}

#[test]
fn a_document_without_marks_is_unchanged() {
    let plain = files(Vec::new());
    assert!(plain.item_command_marks().is_empty());
    assert!(plain.shortcuts().is_empty());
    assert!(plain.standard_command_marks().is_empty());
    assert!(plain.item_commands("files").is_empty());
    assert!(plain.standard_commands("files").is_empty());
    assert_eq!(plain.shortcut("quit"), None);
    assert!(plain.item_command_set_marks().is_empty());
    assert_eq!(plain.item_command_set("files", "a1"), None);
    let debug = format!("{plain:?}");
    for member in [
        "item_commands",
        "shortcuts",
        "standard_commands",
        "item_command_sets",
    ] {
        assert!(!debug.contains(member), "{debug}");
    }
    // An empty list declares nothing.
    let empty = plain
        .clone()
        .with_item_commands("files", Vec::new())
        .unwrap()
        .with_standard_commands("map", Vec::new())
        .unwrap();
    assert_eq!(empty, plain);
    assert_eq!(format!("{empty:?}"), debug);
}

#[test]
fn marks_are_kept_in_order_and_shown_only_when_set() {
    let plain = files(Vec::new());
    let marked = declared()
        .with_item_commands("map", vec![command("open", None)])
        .unwrap()
        .with_shortcut("help", key(ShortcutKey::F(1)))
        .unwrap();
    assert_ne!(marked, plain);
    assert_eq!(marked.screen_id(), plain.screen_id());
    let ids: Vec<&str> = marked
        .item_command_marks()
        .iter()
        .map(|(widget, _)| widget.as_str())
        .collect();
    assert_eq!(ids, ["files", "map"]);
    let commands: Vec<&str> = marked
        .item_commands("files")
        .iter()
        .map(|command| command.id.as_str())
        .collect();
    assert_eq!(commands, ["rename", "trash"]);
    assert_eq!(marked.shortcut("help"), Some(key(ShortcutKey::F(1))));
    assert_eq!(marked.shortcut("quit"), None);
    assert_eq!(
        marked.standard_command("files", StandardCommand::Undo),
        Some(&standard(StandardCommand::Undo, false))
    );
    assert_eq!(marked.standard_command("files", StandardCommand::Cut), None);
    assert_eq!(marked.standard_command("map", StandardCommand::Copy), None);
    let debug = format!("{marked:?}");
    let at = |member: &str| debug.find(member).unwrap();
    assert!(at("item_commands") < at("shortcuts") && at("shortcuts") < at("standard_commands"));
    // The other marks keep them.
    let kept = marked.clone().with_ok().with_back().with_revision(5);
    assert_eq!(kept.item_command_marks(), marked.item_command_marks());
    assert_eq!(kept.shortcuts(), marked.shortcuts());
    assert_eq!(
        kept.standard_command_marks(),
        marked.standard_command_marks()
    );
}

#[test]
fn commands_go_on_trees_tables_and_tiles_of_the_body() {
    assert!(no_table()
        .with_item_commands("files", vec![command("open", None)])
        .is_ok());
    assert!(files(Vec::new())
        .with_item_commands("map", vec![command("open", None)])
        .is_ok());
    for widget in ["note", "quit", "body", "missing"] {
        assert_eq!(
            files(Vec::new()).with_item_commands(widget, vec![command("open", None)]),
            Err(DocumentError::InvalidCommand {
                widget: widget.into(),
                problem: CommandProblem::Widget,
            })
        );
        assert_eq!(
            files(Vec::new())
                .with_standard_commands(widget, vec![standard(StandardCommand::Copy, true)]),
            Err(DocumentError::InvalidStandard {
                widget: widget.into(),
                problem: StandardProblem::Widget,
            })
        );
    }
}

#[test]
fn invalid_commands_are_refused() {
    let long = "x".repeat(crate::ITEM_ID_BYTES + 1);
    let no_label = ItemCommand::new("rename", "");
    for (commands, problem) in [
        (vec![command("", None)], CommandProblem::Id),
        (vec![command(&long, None)], CommandProblem::Id),
        (
            vec![command("rename", None), command("rename", None)],
            CommandProblem::Duplicate,
        ),
        (vec![no_label], CommandProblem::Label),
        (
            (0..=MAX_ITEM_COMMANDS)
                .map(|index| command(&format!("c{index}"), None))
                .collect(),
            CommandProblem::TooMany,
        ),
    ] {
        assert_eq!(
            files(Vec::new()).with_item_commands("files", commands),
            Err(widget_error(problem))
        );
    }
    let most: Vec<ItemCommand> = (0..MAX_ITEM_COMMANDS)
        .map(|index| command(&format!("c{index}"), None))
        .collect();
    assert!(files(Vec::new()).with_item_commands("files", most).is_ok());
    let id = "x".repeat(crate::ITEM_ID_BYTES);
    assert!(files(Vec::new())
        .with_item_commands("files", vec![command(&id, None)])
        .is_ok());
    // Declared once per widget, even when empty the second time.
    for commands in [vec![command("open", None)], Vec::new()] {
        assert_eq!(
            declared().with_item_commands("files", commands),
            Err(widget_error(CommandProblem::Repeated))
        );
    }
}

#[test]
fn keys_are_lower_case_ascii_digits_and_f1_to_f12() {
    let refused = |shortcut| {
        files(Vec::new())
            .with_item_commands("files", vec![command("open", Some(shortcut))])
            .unwrap_err()
    };
    assert_eq!(
        refused(letter('R')),
        shortcut_error("files", ShortcutProblem::Case)
    );
    assert_eq!(
        refused(letter('R').with_shift()),
        shortcut_error("files", ShortcutProblem::Case)
    );
    for shortcut in [
        letter('é'),
        letter('.'),
        letter('1'),
        key(ShortcutKey::Digit(10)),
        key(ShortcutKey::F(0)),
        key(ShortcutKey::F(13)),
        key(ShortcutKey::F(24)).with_primary(),
    ] {
        assert_eq!(
            refused(shortcut),
            shortcut_error("files", ShortcutProblem::Key),
            "{shortcut:?}"
        );
    }
}

#[test]
fn reserved_keys_are_refused() {
    let reserved = |document: Document, shortcut: Shortcut| {
        document
            .with_item_commands("files", vec![command("open", Some(shortcut))])
            .err()
            == Some(DocumentError::ReservedShortcut {
                widget: "files".into(),
            })
    };
    let mut keys = Vec::new();
    // Primary with C, V, X, A, Z (IA-11), Y and Q (MK-10), with or without
    // Shift.
    for letter in ['a', 'c', 'q', 'v', 'x', 'y', 'z'] {
        keys.push(self::letter(letter).with_primary());
        keys.push(self::letter(letter).with_primary().with_shift());
    }
    // Every shortcut with Primary and Alt (MK-10).
    keys.extend([
        letter('r').with_primary().with_alt(),
        key(ShortcutKey::Digit(1)).with_primary().with_alt(),
        key(ShortcutKey::F(1)).with_primary().with_alt(),
        key(ShortcutKey::Delete).with_primary().with_alt(),
    ]);
    // Alt with F1 to F12 (MK-10).
    for number in 1..=12 {
        keys.push(key(ShortcutKey::F(number)).with_alt());
        keys.push(key(ShortcutKey::F(number)).with_alt().with_shift());
    }
    // F10 alone (MK-10) and with Shift (IA-11), Primary with Delete (MK-10),
    // and F6 alone and with Shift, which move between regions on any screen
    // (MUI-070 LR-24).
    keys.extend([
        key(ShortcutKey::F(10)),
        key(ShortcutKey::F(10)).with_shift(),
        key(ShortcutKey::Delete).with_primary(),
        key(ShortcutKey::Delete).with_primary().with_shift(),
        key(ShortcutKey::F(6)),
        key(ShortcutKey::F(6)).with_shift(),
    ]);
    // The TUI's printable fallbacks for scrolling (IA-11).
    keys.extend([
        letter('b'),
        letter('j'),
        letter('k'),
        letter('g'),
        letter('g').with_shift(),
    ]);
    for shortcut in keys {
        assert!(reserved(files(Vec::new()), shortcut), "{shortcut:?}");
        assert!(reserved(no_table(), shortcut), "{shortcut:?}");
        // A host asks the same before building a document.
        assert!(shortcut.is_reserved(None, true), "{shortcut:?}");
        assert!(shortcut.is_reserved(None, false), "{shortcut:?}");
    }
    // `s` and `S` sort a table, so only a screen holding one reserves them.
    for shortcut in [letter('s'), letter('s').with_shift()] {
        assert!(reserved(files(Vec::new()), shortcut));
        assert!(!reserved(no_table(), shortcut));
        assert!(shortcut.is_reserved(None, true));
        assert!(!shortcut.is_reserved(None, false));
        assert!(no_table()
            .with_item_commands("files", vec![command("open", Some(shortcut))])
            .is_ok());
    }
}

#[test]
fn the_scroll_keys_are_one_list_and_each_is_reserved() {
    assert_eq!(
        SCROLL_KEYS.map(|(key, _)| key),
        ['b', 'j', 'k', 'g', 'G', 's', 'S']
    );
    for (typed, action) in SCROLL_KEYS {
        assert_eq!(scroll_key(typed), Some(action));
        // A letter is written in lower case, with Shift for upper case.
        let mut shortcut = letter(typed.to_ascii_lowercase());
        if typed.is_ascii_uppercase() {
            shortcut = shortcut.with_shift();
        }
        let refused = |document: Document| {
            document
                .with_item_commands("files", vec![command("open", Some(shortcut))])
                .err()
        };
        let reserved = Some(DocumentError::ReservedShortcut {
            widget: "files".into(),
        });
        assert_eq!(refused(files(Vec::new())), reserved, "{typed:?}");
        // The sort keys act only on a table, and are reserved only there.
        if action.table_only() {
            assert_eq!(refused(no_table()), None, "{typed:?}");
        } else {
            assert_eq!(refused(no_table()), reserved, "{typed:?}");
        }
    }
    assert!(ScrollAction::SortNext.table_only() && ScrollAction::SortReverse.table_only());
    assert!(!ScrollAction::Top.table_only());
    for typed in ['a', 'B', 'J', 'K', ' ', 'é'] {
        assert_eq!(scroll_key(typed), None, "{typed:?}");
    }
}

#[test]
fn the_keys_file_manager_asked_for_are_accepted() {
    let accepted = [
        key(ShortcutKey::F(2)),
        key(ShortcutKey::Delete),
        key(ShortcutKey::F(5)),
        letter('r').with_primary(),
        letter('l').with_primary(),
        letter('f').with_primary(),
        letter('n').with_primary().with_shift(),
        key(ShortcutKey::Digit(1)).with_primary(),
        key(ShortcutKey::Digit(4)).with_primary(),
        key(ShortcutKey::F(7)),
        // Primary with I, M, H and J: hidden where not receivable (MK-12).
        letter('i').with_primary(),
        letter('m').with_primary(),
        letter('h').with_primary(),
        letter('j').with_primary(),
        // Bare letters and keys (IA-13), Ctrl+F10, Insert, and Shift+Delete
        // for "delete permanently". Shift+Insert and Primary+Insert are the
        // clipboard's (MK-10a). Ctrl+F6 is the platform's convention, which
        // the gate never takes (MUI-070 LR-24).
        letter('r'),
        letter('b').with_shift(),
        letter('r').with_alt(),
        key(ShortcutKey::F(10)).with_primary(),
        key(ShortcutKey::F(6)).with_primary(),
        key(ShortcutKey::Insert),
        key(ShortcutKey::Delete).with_shift(),
    ];
    for shortcut in accepted {
        assert!(
            files(Vec::new())
                .with_item_commands("files", vec![command("open", Some(shortcut))])
                .is_ok(),
            "{shortcut:?}"
        );
        assert!(!shortcut.is_reserved(None, true), "{shortcut:?}");
    }
    // All at once: none is another's.
    let commands = accepted
        .iter()
        .enumerate()
        .map(|(index, shortcut)| command(&format!("c{index}"), Some(*shortcut)))
        .collect();
    assert!(files(Vec::new())
        .with_item_commands("files", commands)
        .is_ok());
}

#[test]
fn the_cua_clipboard_keys_are_only_their_own_standard_commands() {
    let reserved = |widget: &str| -> Result<Document, DocumentError> {
        Err(DocumentError::ReservedShortcut {
            widget: widget.into(),
        })
    };
    let declaring = |command, shortcut| StandardDecl {
        shortcut: Some(shortcut),
        ..standard(command, true)
    };
    // Each key with its own command, then another standard command.
    for (shortcut, own, other) in [
        (
            key(ShortcutKey::Insert).with_shift(),
            StandardCommand::Paste,
            StandardCommand::Copy,
        ),
        (
            key(ShortcutKey::Insert).with_primary(),
            StandardCommand::Copy,
            StandardCommand::Cut,
        ),
    ] {
        // Refused on an item command and on an action (MK-10a).
        assert_eq!(
            files(Vec::new()).with_item_commands("files", vec![command("open", Some(shortcut))]),
            reserved("files"),
            "{shortcut:?}"
        );
        assert_eq!(
            files(Vec::new()).with_shortcut("quit", shortcut),
            reserved("quit"),
            "{shortcut:?}"
        );
        // Accepted as its own standard command's (SC-07).
        let marked = files(Vec::new())
            .with_standard_commands("files", vec![declaring(own, shortcut)])
            .unwrap();
        assert_eq!(
            marked
                .standard_command("files", own)
                .and_then(|declared| declared.shortcut),
            Some(shortcut)
        );
        // An action still may not take it once a standard command has.
        assert_eq!(
            marked.with_shortcut("quit", shortcut),
            reserved("quit"),
            "{shortcut:?}"
        );
        // Refused on another standard command, alone or beside its own
        // command's declaration.
        assert_eq!(
            files(Vec::new()).with_standard_commands("files", vec![declaring(other, shortcut)]),
            reserved("files"),
            "{shortcut:?}"
        );
        assert_eq!(
            files(Vec::new()).with_standard_commands(
                "map",
                vec![standard(own, true), declaring(other, shortcut)]
            ),
            reserved("map"),
            "{shortcut:?}"
        );
    }
    // Primary with Delete stays reserved, even on Cut (MK-10).
    let word = declaring(
        StandardCommand::Cut,
        key(ShortcutKey::Delete).with_primary(),
    );
    assert_eq!(
        files(Vec::new()).with_standard_commands("files", vec![word]),
        reserved("files")
    );
    // Shift+Delete is no clipboard key (MK-10a): an item command's, an
    // action's or Cut's, once per screen (IA-12).
    let shift_delete = key(ShortcutKey::Delete).with_shift();
    let purge = files(Vec::new())
        .with_item_commands("files", vec![command("purge", Some(shift_delete))])
        .unwrap();
    assert!(files(Vec::new())
        .with_shortcut("quit", shift_delete)
        .is_ok());
    let cut = files(Vec::new())
        .with_standard_commands("map", vec![declaring(StandardCommand::Cut, shift_delete)])
        .unwrap();
    assert_eq!(
        cut.standard_command("map", StandardCommand::Cut)
            .and_then(|declared| declared.shortcut),
        Some(shift_delete)
    );
    assert_eq!(
        purge.with_standard_commands("map", vec![declaring(StandardCommand::Cut, shift_delete)]),
        Err(shortcut_error("map", ShortcutProblem::Duplicate))
    );
    assert_eq!(
        cut.with_item_commands("files", vec![command("purge", Some(shift_delete))]),
        Err(shortcut_error("files", ShortcutProblem::Duplicate))
    );
    // The same keys with another modifier are no clipboard key.
    for shortcut in [
        key(ShortcutKey::Insert).with_shift().with_alt(),
        key(ShortcutKey::Delete).with_shift().with_alt(),
        key(ShortcutKey::Insert).with_primary().with_shift(),
    ] {
        assert!(
            files(Vec::new())
                .with_item_commands("files", vec![command("open", Some(shortcut))])
                .is_ok(),
            "{shortcut:?}"
        );
    }
}

#[test]
fn a_shortcut_belongs_to_one_command_or_action_of_a_screen() {
    let f2 = key(ShortcutKey::F(2));
    // Twice in one list.
    assert_eq!(
        files(Vec::new()).with_item_commands(
            "files",
            vec![command("rename", Some(f2)), command("edit", Some(f2))]
        ),
        Err(shortcut_error("files", ShortcutProblem::Duplicate))
    );
    // On another widget's command, an action or a standard command.
    assert_eq!(
        declared().with_item_commands("map", vec![command("open", Some(f2))]),
        Err(shortcut_error("map", ShortcutProblem::Duplicate))
    );
    assert_eq!(
        declared().with_shortcut("quit", f2),
        Err(shortcut_error("quit", ShortcutProblem::Duplicate))
    );
    let copy = StandardDecl {
        shortcut: Some(f2),
        ..standard(StandardCommand::Copy, true)
    };
    assert_eq!(
        declared().with_standard_commands("map", vec![copy]),
        Err(shortcut_error("map", ShortcutProblem::Duplicate))
    );
    let help = files(Vec::new()).with_shortcut("help", f2).unwrap();
    assert_eq!(
        help.with_item_commands("files", vec![command("rename", Some(f2))]),
        Err(shortcut_error("files", ShortcutProblem::Duplicate))
    );
    // The same key with another modifier is another shortcut.
    assert!(declared().with_shortcut("quit", f2.with_shift()).is_ok());
}

/// MUI-061 IA-13, condition 3: a letter or digit alone, or with Shift,
/// never gives a destructive command; Delete, Shift+Delete, Primary, Alt
/// and function keys do, and a command that is not destructive keeps its
/// letter.
#[test]
fn a_destructive_command_takes_no_letter_alone() {
    let trash = |shortcut: Option<Shortcut>| ItemCommand {
        destructive: true,
        ..command("trash", shortcut)
    };
    let declare = |item: ItemCommand| files(Vec::new()).with_item_commands("files", vec![item]);
    let bare = [
        letter('d'),
        letter('d').with_shift(),
        key(ShortcutKey::Digit(3)),
        key(ShortcutKey::Digit(3)).with_shift(),
    ];
    for shortcut in bare {
        assert_eq!(
            declare(trash(Some(shortcut))),
            Err(shortcut_error("files", ShortcutProblem::BareDestructive)),
            "{shortcut:?}"
        );
    }
    let delete = key(ShortcutKey::Delete);
    let kept = [
        delete,
        delete.with_shift(),
        letter('d').with_primary(),
        letter('d').with_alt(),
        key(ShortcutKey::F(8)),
    ];
    for shortcut in kept {
        assert!(declare(trash(Some(shortcut))).is_ok(), "{shortcut:?}");
    }
    // Without a shortcut, it is reached from the row menu.
    assert!(declare(trash(None)).is_ok());
    assert!(declare(command("delete", Some(letter('d')))).is_ok());
}

#[test]
fn only_an_action_takes_a_shortcut_and_only_one() {
    let f1 = key(ShortcutKey::F(1));
    let root = Widget::Group {
        id: "body".into(),
        label: String::new(),
        children: vec![choice("fr"), choice("back")],
    };
    let language = Document::new("language".into(), "Langue".into(), root).unwrap();
    for choice in ["fr", "missing", "body"] {
        assert_eq!(
            language.clone().with_shortcut(choice, f1),
            Err(shortcut_error(choice, ShortcutProblem::Target))
        );
    }
    let back = language
        .with_action("back")
        .unwrap()
        .with_shortcut("back", f1)
        .unwrap();
    assert_eq!(back.shortcut("back"), Some(f1));
    assert_eq!(
        back.with_shortcut("back", key(ShortcutKey::F(2))),
        Err(shortcut_error("back", ShortcutProblem::Target))
    );
    // Reserved and invalid keys are refused for actions too.
    assert_eq!(
        files(Vec::new()).with_shortcut("quit", letter('q').with_primary()),
        Err(DocumentError::ReservedShortcut {
            widget: "quit".into()
        })
    );
    assert_eq!(
        files(Vec::new()).with_shortcut("quit", letter('Q')),
        Err(shortcut_error("quit", ShortcutProblem::Case))
    );
}

#[test]
fn standard_commands_are_declared_once_each() {
    assert_eq!(
        files(Vec::new()).with_standard_commands(
            "files",
            vec![
                standard(StandardCommand::Copy, true),
                standard(StandardCommand::Copy, false)
            ]
        ),
        Err(DocumentError::InvalidStandard {
            widget: "files".into(),
            problem: StandardProblem::Duplicate,
        })
    );
    assert_eq!(
        declared().with_standard_commands("files", vec![standard(StandardCommand::Cut, true)]),
        Err(DocumentError::InvalidStandard {
            widget: "files".into(),
            problem: StandardProblem::Repeated,
        })
    );
    // No widget is multiselectable before MUI-069.
    assert_eq!(
        files(Vec::new())
            .with_standard_commands("files", vec![standard(StandardCommand::SelectAll, true)]),
        Err(DocumentError::InvalidStandard {
            widget: "files".into(),
            problem: StandardProblem::SelectAll,
        })
    );
    // Every other one, on a tree, a table or tiles.
    let all = [
        StandardCommand::Copy,
        StandardCommand::Cut,
        StandardCommand::Paste,
        StandardCommand::Undo,
        StandardCommand::Back,
        StandardCommand::Forward,
    ]
    .map(|command| standard(command, true));
    for (document, widget) in [
        (files(Vec::new()), "files"),
        (files(Vec::new()), "map"),
        (no_table(), "files"),
    ] {
        let marked = document
            .with_standard_commands(widget, all.to_vec())
            .unwrap();
        assert_eq!(marked.standard_commands(widget), all);
    }
    // A host's own key is checked as any shortcut.
    let copy = StandardDecl {
        shortcut: Some(key(ShortcutKey::Insert).with_primary()),
        ..standard(StandardCommand::Copy, true)
    };
    assert!(files(Vec::new())
        .with_standard_commands("files", vec![copy])
        .is_ok());
    let reserved = StandardDecl {
        shortcut: Some(letter('c').with_primary()),
        ..copy
    };
    assert_eq!(
        files(Vec::new()).with_standard_commands("files", vec![reserved]),
        Err(DocumentError::ReservedShortcut {
            widget: "files".into()
        })
    );
}

#[test]
fn a_secret_screen_has_no_command_shortcut_or_menu() {
    let rename = || vec![command("rename", None)];
    let copy = || vec![standard(StandardCommand::Copy, true)];
    let f1 = key(ShortcutKey::F(1));
    // A secret entry in the body.
    let body = files(vec![secret()]);
    assert_eq!(
        body.clone().with_item_commands("files", rename()),
        Err(DocumentError::CommandWithSecretEntry)
    );
    assert_eq!(
        body.clone().with_standard_commands("files", copy()),
        Err(DocumentError::CommandWithSecretEntry)
    );
    assert_eq!(
        body.clone().with_shortcut("quit", f1),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
    // Declaring nothing is not refused.
    assert!(body.with_item_commands("files", Vec::new()).is_ok());
    // A secret entry in the footer, before or after the marks.
    let footer = files(Vec::new()).with_footer(vec![secret()]).unwrap();
    assert_eq!(
        footer.clone().with_item_commands("files", rename()),
        Err(DocumentError::CommandWithSecretEntry)
    );
    assert_eq!(
        footer.with_shortcut("quit", f1),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
    let hint = Widget::Text {
        id: "hint".into(),
        text: "F2: rename".into(),
    };
    let nested = Widget::Group {
        id: "entry".into(),
        label: String::new(),
        children: vec![secret()],
    };
    for marked in [
        files(Vec::new()).with_item_commands("files", rename()),
        files(Vec::new()).with_standard_commands("map", copy()),
    ] {
        let marked = marked.unwrap();
        assert!(marked.clone().with_footer(vec![hint.clone()]).is_ok());
        assert_eq!(
            marked.clone().with_footer(vec![secret()]),
            Err(DocumentError::CommandWithSecretEntry)
        );
        assert_eq!(
            marked.with_footer(vec![nested.clone()]),
            Err(DocumentError::CommandWithSecretEntry)
        );
    }
    let action = files(Vec::new()).with_shortcut("quit", f1).unwrap();
    assert_eq!(
        action.with_footer(vec![secret()]),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
}

#[test]
fn a_private_view_has_no_command_shortcut_or_menu() {
    let view = |document: Document| {
        PrivateView::new(
            document,
            vec![("key".into(), OnScreen::text("ABCD-EFGH".into()))],
        )
    };
    let slot = Widget::Slot { id: "key".into() };
    let plain = files(vec![slot]);
    assert!(view(plain.clone()).is_ok());
    for (marked, widget) in [
        (
            plain
                .clone()
                .with_item_commands("map", vec![command("open", None)]),
            "map",
        ),
        (
            plain.clone().with_shortcut("help", key(ShortcutKey::F(1))),
            "help",
        ),
        (
            plain
                .clone()
                .with_standard_commands("files", vec![standard(StandardCommand::Copy, false)]),
            "files",
        ),
    ] {
        assert_eq!(
            view(marked.unwrap()).unwrap_err(),
            OnScreenError::ShortcutInPrivateView {
                widget: widget.into()
            }
        );
    }
}

fn intent(target: CommandTarget, command: CommandName) -> CommandIntent {
    CommandIntent {
        screen_id: "folder".into(),
        revision: Some(4),
        widget: "files".into(),
        target,
        command,
    }
}

fn item(id: &str) -> CommandTarget {
    CommandTarget::Item(id.into())
}

fn host(id: &str) -> CommandName {
    CommandName::Host(id.into())
}

#[test]
fn a_declared_enabled_command_on_a_held_item_passes() {
    let document = declared();
    for intent in [
        intent(item("a1"), host("rename")),
        intent(item("b7"), host("rename")),
        intent(item("a1"), CommandName::Standard(StandardCommand::Copy)),
        intent(
            CommandTarget::Widget,
            CommandName::Standard(StandardCommand::Paste),
        ),
    ] {
        assert_eq!(document.check_command_intent(&intent), Ok(()), "{intent:?}");
    }
    let tiles = files(Vec::new())
        .with_item_commands("map", vec![command("open", None)])
        .unwrap();
    let open = CommandIntent {
        widget: "map".into(),
        revision: Some(4),
        ..intent(item("a1"), host("open"))
    };
    assert_eq!(tiles.check_command_intent(&open), Ok(()));
}

#[test]
fn another_screen_or_revision_is_stale() {
    let document = declared();
    let other = CommandIntent {
        screen_id: "other".into(),
        ..intent(item("a1"), host("rename"))
    };
    assert_eq!(
        document.check_command_intent(&other),
        Err(IntentError::StaleScreen)
    );
    for revision in [Some(3), Some(5), None] {
        let old = CommandIntent {
            revision,
            ..intent(item("a1"), host("rename"))
        };
        assert_eq!(
            document.check_command_intent(&old),
            Err(IntentError::StaleRevision)
        );
    }
}

#[test]
fn widgets_commands_and_targets_must_match_the_document() {
    let document = declared();
    let on = |widget: &str| CommandIntent {
        widget: widget.into(),
        ..intent(item("a1"), host("rename"))
    };
    for (intent, error) in [
        (on("note"), IntentError::UnknownWidget),
        (on("quit"), IntentError::UnknownWidget),
        (on("missing"), IntentError::UnknownWidget),
        // Declared on the table, not the tiles.
        (on("map"), IntentError::UnknownCommand),
        (
            intent(item("a1"), host("open")),
            IntentError::UnknownCommand,
        ),
        (intent(item("a1"), host("")), IntentError::UnknownCommand),
        (intent(item("a1"), host("trash")), IntentError::Disabled),
        (intent(item("c3"), host("rename")), IntentError::UnknownItem),
        (
            intent(CommandTarget::Widget, host("rename")),
            IntentError::UnsupportedTarget,
        ),
        (
            intent(item("a1"), CommandName::Standard(StandardCommand::Cut)),
            IntentError::StandardNotDeclared,
        ),
        // Declared disabled: one meaning per error.
        (
            intent(
                CommandTarget::Widget,
                CommandName::Standard(StandardCommand::Undo),
            ),
            IntentError::Disabled,
        ),
        (
            intent(
                CommandTarget::Widget,
                CommandName::Standard(StandardCommand::Copy),
            ),
            IntentError::UnsupportedTarget,
        ),
        (
            intent(item("c3"), CommandName::Standard(StandardCommand::Copy)),
            IntentError::UnknownItem,
        ),
        (
            intent(item("a1"), CommandName::Standard(StandardCommand::Paste)),
            IntentError::UnsupportedTarget,
        ),
        // Back is an item intent, never a command intent.
        (
            intent(
                CommandTarget::Widget,
                CommandName::Standard(StandardCommand::Back),
            ),
            IntentError::UnsupportedAction,
        ),
    ] {
        assert_eq!(
            document.check_command_intent(&intent),
            Err(error),
            "{intent:?}"
        );
    }
    // Without any mark, every command is unknown.
    assert_eq!(
        files(Vec::new()).check_command_intent(&intent(item("a1"), host("rename"))),
        Err(IntentError::UnknownCommand)
    );
}

#[test]
fn back_and_forward_follow_the_standard_marks() {
    let back = |widget: &str, action| ItemIntent {
        screen_id: "folder".into(),
        revision: Some(4),
        widget: widget.into(),
        action,
    };
    // Without the marks, as before: tiles take Back, a table neither.
    let plain = files(Vec::new());
    assert_eq!(
        plain.check_item_intent(&back("map", ItemAction::Back)),
        Ok(())
    );
    for (widget, action) in [
        ("files", ItemAction::Back),
        ("files", ItemAction::Forward),
        ("map", ItemAction::Forward),
    ] {
        assert_eq!(
            plain.check_item_intent(&back(widget, action)),
            Err(IntentError::UnsupportedAction)
        );
    }
    // Declared and enabled, they pass; declared disabled, they are refused.
    let marked = plain
        .with_standard_commands(
            "files",
            vec![
                standard(StandardCommand::Back, true),
                standard(StandardCommand::Forward, true),
            ],
        )
        .unwrap()
        .with_standard_commands(
            "map",
            vec![
                standard(StandardCommand::Back, false),
                standard(StandardCommand::Forward, false),
            ],
        )
        .unwrap();
    for action in [ItemAction::Back, ItemAction::Forward] {
        assert_eq!(
            marked.check_item_intent(&back("files", action.clone())),
            Ok(())
        );
        assert_eq!(
            marked.check_item_intent(&back("map", action)),
            Err(IntentError::Disabled)
        );
    }
    // Stale intents stay stale.
    let old = ItemIntent {
        revision: Some(3),
        ..back("files", ItemAction::Forward)
    };
    assert_eq!(
        marked.check_item_intent(&old),
        Err(IntentError::StaleRevision)
    );
}

fn set_error(widget: &str, item: &str, problem: CommandSetProblem) -> DocumentError {
    DocumentError::InvalidCommandSet {
        widget: widget.into(),
        item: item.into(),
        problem,
    }
}

/// The declared file list, where `a1` takes only rename and `b7`, such as
/// a `..` row, no command.
fn restricted() -> Document {
    declared()
        .with_item_command_set("files", "a1", &["rename"])
        .unwrap()
        .with_item_command_set("files", "b7", &[])
        .unwrap()
}

fn ids(commands: Vec<&ItemCommand>) -> Vec<&str> {
    commands
        .into_iter()
        .map(|command| command.id.as_str())
        .collect()
}

#[test]
fn a_set_says_which_commands_apply_to_an_item() {
    let nothing: &[String] = &[];
    // Without a set, every command applies, disabled ones listed too.
    let all = declared();
    assert_eq!(all.item_command_set("files", "a1"), None);
    assert_eq!(
        ids(all.applicable_commands("files", "a1")),
        ["rename", "trash"]
    );
    assert!(all.command_applies("files", "a1", "trash"));
    // With one, only the commands it names, in the host's order.
    let document = restricted();
    assert_eq!(
        document.item_command_set("files", "a1"),
        Some(&["rename".to_owned()][..])
    );
    assert_eq!(document.item_command_set("files", "b7"), Some(nothing));
    assert_eq!(ids(document.applicable_commands("files", "a1")), ["rename"]);
    assert!(document.applicable_commands("files", "b7").is_empty());
    assert!(document.command_applies("files", "a1", "rename"));
    assert!(!document.command_applies("files", "a1", "trash"));
    assert!(!document.command_applies("files", "b7", "rename"));
    // Another widget, or a widget without commands, has no set.
    assert_eq!(document.item_command_set("map", "a1"), None);
    assert!(document.applicable_commands("map", "a1").is_empty());
    let both = declared()
        .with_item_command_set("files", "a1", &["trash", "rename"])
        .unwrap();
    assert_eq!(
        ids(both.applicable_commands("files", "a1")),
        ["rename", "trash"]
    );
    assert_eq!(
        both.item_command_set("files", "a1"),
        Some(&["trash".to_owned(), "rename".to_owned()][..])
    );
    // Kept by widget, then by item, in the order declared.
    let marks = document.item_command_set_marks();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].0, "files");
    let items: Vec<&str> = marks[0].1.iter().map(|set| set.item.as_str()).collect();
    assert_eq!(items, ["a1", "b7"]);
    // Shown in `Debug` only when set, and kept by the other marks.
    assert_ne!(document, all);
    assert!(format!("{document:?}").contains("item_command_sets"));
    assert!(!format!("{all:?}").contains("item_command_sets"));
    let kept = document
        .clone()
        .with_ok()
        .with_back()
        .with_revision(5)
        .with_footer(vec![Widget::Text {
            id: "hint".into(),
            text: "F2: rename".into(),
        }])
        .unwrap()
        .with_shortcut("quit", key(ShortcutKey::F(9)))
        .unwrap();
    assert_eq!(
        kept.item_command_set_marks(),
        document.item_command_set_marks()
    );
}

#[test]
fn sets_go_on_tiles_too() {
    let tiles = files(Vec::new())
        .with_item_commands("map", vec![command("open", None)])
        .unwrap()
        .with_item_command_set("map", "a1", &["open"])
        .unwrap();
    assert_eq!(ids(tiles.applicable_commands("map", "a1")), ["open"]);
    // An empty set on a widget without commands declares that none applies.
    let empty = no_table()
        .with_item_command_set("files", "a1", &[])
        .unwrap();
    let nothing: &[String] = &[];
    assert_eq!(empty.item_command_set("files", "a1"), Some(nothing));
}

#[test]
fn invalid_sets_are_refused() {
    let none: &[&str] = &[];
    for widget in ["note", "quit", "body", "missing"] {
        assert_eq!(
            declared().with_item_command_set(widget, "a1", &[]),
            Err(set_error(widget, "a1", CommandSetProblem::Widget))
        );
    }
    for (item, commands, problem) in [
        // Not held by the table: a tile's ID is the tiles'.
        ("c3", &["rename"][..], CommandSetProblem::Item),
        ("", none, CommandSetProblem::Item),
        // Not declared by the table.
        ("a1", &["open"][..], CommandSetProblem::Unknown),
        ("a1", &["rename", ""][..], CommandSetProblem::Unknown),
        ("a1", &["Rename"][..], CommandSetProblem::Unknown),
        (
            "a1",
            &["rename", "rename"][..],
            CommandSetProblem::Duplicate,
        ),
    ] {
        assert_eq!(
            declared().with_item_command_set("files", item, commands),
            Err(set_error("files", item, problem)),
            "{item:?} {commands:?}"
        );
    }
    // The tiles' own command is not the table's.
    let map = declared()
        .with_item_commands("map", vec![command("open", None)])
        .unwrap();
    assert_eq!(
        map.with_item_command_set("files", "a1", &["open"]),
        Err(set_error("files", "a1", CommandSetProblem::Unknown))
    );
    // A widget without commands takes only an empty set.
    assert_eq!(
        no_table().with_item_command_set("files", "a1", &["open"]),
        Err(set_error("files", "a1", CommandSetProblem::Unknown))
    );
    // Declared once per item, even with the same commands or none.
    for commands in [&["rename"][..], none, &["trash"][..]] {
        assert_eq!(
            restricted().with_item_command_set("files", "a1", commands),
            Err(set_error("files", "a1", CommandSetProblem::Repeated))
        );
        assert_eq!(
            restricted().with_item_command_set("files", "b7", commands),
            Err(set_error("files", "b7", CommandSetProblem::Repeated))
        );
    }
    // The same item of another widget is another item.
    let tiles = restricted()
        .with_item_commands("map", vec![command("open", None)])
        .unwrap()
        .with_item_command_set("map", "a1", &[]);
    assert!(tiles.is_ok());
}

#[test]
fn a_secret_screen_or_private_view_has_no_set() {
    let body = files(vec![secret()]);
    let none: &[&str] = &[];
    for commands in [none, &["rename"][..]] {
        assert_eq!(
            body.clone().with_item_command_set("files", "a1", commands),
            Err(DocumentError::CommandWithSecretEntry)
        );
    }
    // A secret entry in the footer, before or after the set.
    let footer = files(Vec::new()).with_footer(vec![secret()]).unwrap();
    assert_eq!(
        footer.with_item_command_set("files", "a1", &[]),
        Err(DocumentError::CommandWithSecretEntry)
    );
    let set = files(Vec::new())
        .with_item_command_set("files", "a1", &[])
        .unwrap();
    assert_eq!(
        set.with_footer(vec![secret()]),
        Err(DocumentError::CommandWithSecretEntry)
    );
    // A private view, even with only an empty set.
    let slot = Widget::Slot { id: "key".into() };
    let marked = files(vec![slot])
        .with_item_command_set("map", "a1", &[])
        .unwrap();
    let view = PrivateView::new(
        marked,
        vec![("key".into(), OnScreen::text("ABCD-EFGH".into()))],
    );
    assert_eq!(
        view.unwrap_err(),
        OnScreenError::ShortcutInPrivateView {
            widget: "map".into()
        }
    );
}

#[test]
fn a_command_outside_the_items_set_is_not_applicable() {
    let document = restricted();
    assert_eq!(
        document.check_command_intent(&intent(item("a1"), host("rename"))),
        Ok(())
    );
    for (intent, error) in [
        (
            intent(item("b7"), host("rename")),
            IntentError::NotApplicable,
        ),
        // Disabled is said first, as without a set.
        (intent(item("b7"), host("trash")), IntentError::Disabled),
        (intent(item("c3"), host("rename")), IntentError::UnknownItem),
        (
            intent(item("b7"), host("open")),
            IntentError::UnknownCommand,
        ),
    ] {
        assert_eq!(
            document.check_command_intent(&intent),
            Err(error),
            "{intent:?}"
        );
    }
    // Enabled, the command is still refused outside the set.
    let enabled = files(Vec::new())
        .with_item_commands(
            "files",
            vec![command("rename", None), command("trash", None)],
        )
        .unwrap()
        .with_item_command_set("files", "a1", &["rename"])
        .unwrap();
    assert_eq!(
        enabled.check_command_intent(&intent(item("a1"), host("trash"))),
        Err(IntentError::NotApplicable)
    );
    assert_eq!(
        enabled.check_command_intent(&intent(item("b7"), host("trash"))),
        Ok(())
    );
    // Standard and widget-targeted commands have no set.
    for intent in [
        intent(item("b7"), CommandName::Standard(StandardCommand::Copy)),
        intent(
            CommandTarget::Widget,
            CommandName::Standard(StandardCommand::Paste),
        ),
    ] {
        assert_eq!(document.check_command_intent(&intent), Ok(()), "{intent:?}");
    }
    assert_eq!(
        document.check_command_intent(&intent(CommandTarget::Widget, host("rename"))),
        Err(IntentError::UnsupportedTarget)
    );
}

fn primary_enter() -> Shortcut {
    key(ShortcutKey::Enter).with_primary()
}

/// MUI-068 MK-07c, MK-07c-5, IA-11 as amended: Enter is taken only as
/// Primary+Enter, with no other modifier, and only by an action.
#[test]
fn primary_enter_is_an_actions_key_only() {
    let send = files(Vec::new())
        .with_shortcut("quit", primary_enter())
        .unwrap();
    assert_eq!(send.shortcut("quit"), Some(primary_enter()));
    assert_eq!(send.validate(), Ok(()));
    assert!(!primary_enter().is_reserved(None, true));
    // Enter alone, and with any other modifiers, stays the gate's (IA-11).
    let enter = key(ShortcutKey::Enter);
    for shortcut in [
        enter,
        enter.with_shift(),
        enter.with_alt(),
        enter.with_alt().with_shift(),
        primary_enter().with_shift(),
        primary_enter().with_alt(),
        primary_enter().with_alt().with_shift(),
    ] {
        assert_eq!(
            files(Vec::new()).with_shortcut("quit", shortcut),
            Err(DocumentError::ReservedShortcut {
                widget: "quit".into()
            }),
            "{shortcut:?}"
        );
        assert!(shortcut.is_reserved(None, false), "{shortcut:?}");
        assert_eq!(
            files(Vec::new()).with_item_commands("files", vec![command("open", Some(shortcut))]),
            Err(DocumentError::ReservedShortcut {
                widget: "files".into()
            }),
            "{shortcut:?}"
        );
    }
    // Only on an action (MK-07c-5): an item command and a standard command
    // refuse it as a key they cannot take.
    assert_eq!(
        files(Vec::new()).with_item_commands("files", vec![command("open", Some(primary_enter()))]),
        Err(shortcut_error("files", ShortcutProblem::Key))
    );
    for standard in [
        StandardCommand::Copy,
        StandardCommand::Cut,
        StandardCommand::Paste,
        StandardCommand::Undo,
        StandardCommand::Back,
        StandardCommand::Forward,
    ] {
        let declared = StandardDecl {
            command: standard,
            enabled: true,
            shortcut: Some(primary_enter()),
        };
        assert_eq!(
            files(Vec::new()).with_standard_commands("files", vec![declared]),
            Err(shortcut_error("files", ShortcutProblem::Key)),
            "{standard:?}"
        );
    }
    // Unique on the screen, as every shortcut is (IA-12).
    assert_eq!(
        send.with_shortcut("help", primary_enter()),
        Err(shortcut_error("help", ShortcutProblem::Duplicate))
    );
}

/// MUI-068 MK-07c-2: a screen marked OK refuses Primary+Enter as an
/// action's shortcut, whichever of `with_ok` and `with_shortcut` comes
/// first, and the core's binding rule leaves the key to OK.
#[test]
fn a_screen_marked_ok_refuses_primary_enter_whatever_the_order() {
    let reserved = DocumentError::ReservedShortcut {
        widget: "quit".into(),
    };
    // OK first: the builder refuses.
    let ok_first = files(Vec::new())
        .with_ok()
        .with_shortcut("quit", primary_enter());
    assert_eq!(ok_first, Err(reserved.clone()));
    // OK after: `with_ok` cannot refuse, so validation does.
    let ok_after = files(Vec::new())
        .with_shortcut("quit", primary_enter())
        .unwrap()
        .with_ok();
    assert!(ok_after.has_ok());
    assert_eq!(ok_after.validate(), Err(reserved.clone()));
    // And it is never bound nor routed there: OK wins.
    assert!(crate::ok_takes_shortcut(&ok_after, &primary_enter()));
    let bindings = crate::ShortcutBindings::new(&ok_after, |_| None);
    for focus in [crate::ShortcutFocus::Elsewhere, crate::ShortcutFocus::Entry] {
        assert!(!bindings.binds(focus, &primary_enter()));
        assert_eq!(
            crate::route_shortcut(&ok_after, focus, &primary_enter(), |_| None),
            None
        );
    }
    // A later builder refuses it too, naming the action.
    assert_eq!(
        ok_after.with_shortcut("help", key(ShortcutKey::F(1))),
        Err(reserved)
    );
    // Another key is kept on a screen marked OK, in either order.
    let f2 = key(ShortcutKey::F(2));
    let before = files(Vec::new())
        .with_ok()
        .with_shortcut("quit", f2)
        .unwrap();
    let after = files(Vec::new())
        .with_shortcut("quit", f2)
        .unwrap()
        .with_ok();
    assert_eq!(before, after);
    assert_eq!(after.validate(), Ok(()));
    assert!(!crate::ok_takes_shortcut(&after, &f2));
    // Without OK, nothing takes it from the action.
    let send = files(Vec::new())
        .with_shortcut("quit", primary_enter())
        .unwrap();
    assert!(!crate::ok_takes_shortcut(&send, &primary_enter()));
}

/// MUI-068 MK-07c-3, MK-05: no shortcut at all with a secret entry,
/// Primary+Enter included.
#[test]
fn primary_enter_is_refused_with_a_secret_entry() {
    assert_eq!(
        files(vec![secret()]).with_shortcut("quit", primary_enter()),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
}

fn ctrl(letter: char) -> Shortcut {
    self::letter(letter).with_primary()
}

fn text_entry(id: &str, enabled: bool) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: "Search".into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled,
        error: None,
    }
}

fn text_area(id: &str) -> Widget {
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

fn folders() -> Widget {
    Widget::Tree {
        id: "folders".into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        rows: vec![crate::TreeRow {
            id: "home".into(),
            depth: 0,
            expandable: false,
            expanded: false,
            cells: vec!["home".into()],
        }],
        window: None,
        ancestors: Vec::new(),
        focused: None,
    }
}

/// [`files`] with a search entry, a message area and a folder tree.
fn focusable() -> Document {
    files(vec![
        text_entry("search", true),
        text_area("message"),
        folders(),
    ])
}

fn target_error(widget: &str) -> DocumentError {
    shortcut_error(widget, ShortcutProblem::Target)
}

/// MUI-061 IA-18: a focus shortcut on a text entry, a text area, a tree,
/// a table or tiles of the body, as a document mark by widget ID, one per
/// widget, kept in the order given and shown only when set.
#[test]
fn a_focus_shortcut_goes_on_an_entry_area_tree_table_or_tiles() {
    let plain = focusable();
    assert!(plain.focus_shortcuts().is_empty());
    assert!(!format!("{plain:?}").contains("focus_shortcuts"));
    let marked = plain
        .clone()
        .with_focus_shortcut("search", ctrl('f'))
        .unwrap()
        .with_focus_shortcut("message", ctrl('m'))
        .unwrap()
        .with_focus_shortcut("folders", key(ShortcutKey::F(3)))
        .unwrap()
        .with_focus_shortcut("files", ctrl('l'))
        .unwrap()
        .with_focus_shortcut("map", letter('t').with_alt())
        .unwrap();
    assert_eq!(marked.focus_shortcut("search"), Some(ctrl('f')));
    assert_eq!(marked.focus_shortcut("map"), Some(letter('t').with_alt()));
    assert_eq!(marked.focus_shortcut("note"), None);
    let ids: Vec<&str> = marked
        .focus_shortcuts()
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(ids, ["search", "message", "folders", "files", "map"]);
    assert!(format!("{marked:?}").contains("focus_shortcuts"));
    assert_ne!(marked, plain);
    // A widget ID is never read as a choice ID, nor the other way round.
    assert_eq!(marked.shortcut("search"), None);
    assert_eq!(marked.validate(), Ok(()));
    // At most one per widget.
    assert_eq!(
        marked.with_focus_shortcut("search", key(ShortcutKey::F(4))),
        Err(target_error("search"))
    );
}

/// MUI-061 IA-18a: refused on an ID that names no widget, a widget of
/// another kind, and a widget of the footer.
#[test]
fn a_focus_shortcut_is_refused_on_a_widget_that_takes_no_focus() {
    let drawing = Widget::Drawing {
        id: "sketch".into(),
        name: "Sketch".into(),
        text: "empty".into(),
        strokes: Vec::new(),
    };
    let field = Widget::Field {
        id: "size".into(),
        label: "Size".into(),
        value: crate::FieldValue::Known("4 KiB".into()),
    };
    let document = files(vec![drawing, field]);
    for widget in ["missing", "note", "quit", "body", "sketch", "size", ""] {
        assert_eq!(
            document.clone().with_focus_shortcut(widget, ctrl('f')),
            Err(target_error(widget)),
            "{widget:?}"
        );
    }
    // A text entry of the footer.
    let footer = files(Vec::new())
        .with_footer(vec![text_entry("filter", true)])
        .unwrap();
    assert_eq!(
        footer.with_focus_shortcut("filter", ctrl('f')),
        Err(target_error("filter"))
    );
    // A secret entry takes no focus shortcut, nor any shortcut (MK-05).
    let secret_screen = files(vec![secret(), text_entry("search", true)]);
    assert_eq!(
        secret_screen
            .clone()
            .with_focus_shortcut("passphrase", ctrl('f')),
        Err(target_error("passphrase"))
    );
    assert_eq!(
        secret_screen.with_focus_shortcut("search", ctrl('f')),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
    // A secret entry added to the footer afterwards is refused too.
    let marked = focusable()
        .with_focus_shortcut("search", ctrl('f'))
        .unwrap();
    assert_eq!(
        marked.with_footer(vec![secret()]),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
}

/// MUI-061 IA-18b: a focus shortcut is a key that acts in a text entry,
/// as `acts_in_entry` decides it; every other check of a shortcut applies
/// as for actions (IA-11, MK-07, MK-08, MK-10, MK-07c-5).
#[test]
fn a_focus_shortcut_is_a_key_that_acts_in_a_text_entry() {
    let accepted = [
        ctrl('f'),
        ctrl('f').with_shift(),
        letter('s').with_alt(),
        key(ShortcutKey::F(5)),
        key(ShortcutKey::F(5)).with_primary(),
        key(ShortcutKey::Delete).with_alt(),
        key(ShortcutKey::Digit(1)).with_primary(),
    ];
    for shortcut in accepted {
        assert!(crate::acts_in_entry(&shortcut), "{shortcut:?}");
        let marked = focusable().with_focus_shortcut("search", shortcut);
        assert_eq!(marked.unwrap().focus_shortcut("search"), Some(shortcut));
    }
    let focus_key = [
        letter('r'),
        letter('r').with_shift(),
        key(ShortcutKey::Digit(1)),
        key(ShortcutKey::Delete),
        key(ShortcutKey::Delete).with_shift(),
        key(ShortcutKey::Insert),
        // A function key with Shift alone is the entry's (IA-14, MK-17).
        key(ShortcutKey::F(5)).with_shift(),
    ];
    for shortcut in focus_key {
        assert!(!crate::acts_in_entry(&shortcut), "{shortcut:?}");
        assert_eq!(
            focusable().with_focus_shortcut("search", shortcut),
            Err(shortcut_error("search", ShortcutProblem::FocusKey)),
            "{shortcut:?}"
        );
    }
    let reserved = DocumentError::ReservedShortcut {
        widget: "search".into(),
    };
    for shortcut in [
        ctrl('c'),
        ctrl('v'),
        letter('b'),
        key(ShortcutKey::F(10)),
        key(ShortcutKey::F(6)),
        key(ShortcutKey::F(1)).with_alt(),
        ctrl('r').with_alt(),
        key(ShortcutKey::Enter),
    ] {
        assert_eq!(
            focusable().with_focus_shortcut("search", shortcut),
            Err(reserved.clone()),
            "{shortcut:?}"
        );
    }
    // Primary+Enter is an action's only (MK-07c-5), though it acts in an
    // entry.
    let primary_enter = key(ShortcutKey::Enter).with_primary();
    assert!(crate::acts_in_entry(&primary_enter));
    assert_eq!(
        focusable().with_focus_shortcut("search", primary_enter),
        Err(shortcut_error("search", ShortcutProblem::Key))
    );
    assert_eq!(
        focusable().with_focus_shortcut("search", letter('F').with_primary()),
        Err(shortcut_error("search", ShortcutProblem::Case))
    );
    assert_eq!(
        focusable().with_focus_shortcut("search", key(ShortcutKey::F(13))),
        Err(shortcut_error("search", ShortcutProblem::Key))
    );
}

/// MUI-061 IA-12, IA-18a: a shortcut is unique across the screen's
/// actions, item commands, standard commands and focus shortcuts, in
/// whichever order they are declared.
#[test]
fn a_focus_shortcut_is_unique_across_the_screen() {
    let f = ctrl('f');
    let duplicate = |widget: &str| Err(shortcut_error(widget, ShortcutProblem::Duplicate));
    let with_action = focusable().with_shortcut("quit", f).unwrap();
    assert_eq!(
        with_action.with_focus_shortcut("search", f),
        duplicate("search")
    );
    let with_focus = focusable().with_focus_shortcut("search", f).unwrap();
    assert_eq!(
        with_focus.clone().with_shortcut("quit", f),
        duplicate("quit")
    );
    assert_eq!(
        with_focus
            .clone()
            .with_item_commands("files", vec![command("open", Some(f))]),
        duplicate("files")
    );
    let copy = StandardDecl {
        command: StandardCommand::Copy,
        enabled: true,
        shortcut: Some(f),
    };
    assert_eq!(
        with_focus
            .clone()
            .with_standard_commands("files", vec![copy]),
        duplicate("files")
    );
    assert_eq!(
        with_focus.with_focus_shortcut("message", f),
        duplicate("message")
    );
    let with_command = focusable()
        .with_item_commands("files", vec![command("open", Some(f))])
        .unwrap();
    assert_eq!(
        with_command.with_focus_shortcut("search", f),
        duplicate("search")
    );
}

/// MUI-068 MK-04: a private view takes no focus shortcut. It takes no
/// entry either, so the shortcut goes on a tree.
#[test]
fn a_private_view_has_no_focus_shortcut() {
    let slot = Widget::Slot { id: "key".into() };
    let marked = files(vec![slot, folders()])
        .with_focus_shortcut("folders", ctrl('f'))
        .unwrap();
    let view = PrivateView::new(
        marked,
        vec![("key".into(), OnScreen::text("ABCD-EFGH".into()))],
    );
    assert_eq!(
        view.unwrap_err(),
        OnScreenError::ShortcutInPrivateView {
            widget: "folders".into()
        }
    );
}
