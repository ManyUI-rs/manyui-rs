// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Shortcuts in the TUI (MUI-068, stage 3): what the controller routes,
//! where, and what it draws. The decoder's table is `keys`' tests.
use super::*;
use manyui_core::{
    commands_act, Align, Choice, Column, DocumentError, ItemAction, ItemCommand, OnScreenError,
    PrivateView, ShortcutKey, StandardDecl, TableRow,
};
use ratatui::{backend::TestBackend, Terminal};

const DELETE: Shortcut = Shortcut::new(ShortcutKey::Delete);
const INSERT: Shortcut = Shortcut::new(ShortcutKey::Insert);
const INPUTS: [KeyInput; 3] = [
    KeyInput::Legacy,
    KeyInput::LegacyScreen,
    KeyInput::LegacyXterm,
];

fn letter(letter: char) -> Shortcut {
    Shortcut::new(ShortcutKey::Letter(letter))
}

fn ctrl(letter: char) -> Shortcut {
    self::letter(letter).with_primary()
}

fn f(number: u8) -> Shortcut {
    Shortcut::new(ShortcutKey::F(number))
}

fn choice(id: &str) -> Widget {
    Widget::Choice(Choice {
        id: id.into(),
        label: id.to_uppercase(),
        enabled: true,
    })
}

fn table(id: &str, rows: &[&str]) -> Widget {
    Widget::Table {
        id: id.into(),
        columns: vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: rows
            .iter()
            .map(|row| TableRow {
                id: (*row).into(),
                cells: vec![(*row).into()],
            })
            .collect(),
        window: None,
        focused: None,
    }
}

fn entry(id: &str) -> Widget {
    Widget::TextEntry {
        id: id.into(),
        label: "Name".into(),
        value: String::new(),
        caret: 0,
        max_length: 63,
        enabled: true,
        error: None,
    }
}

fn screen(children: Vec<Widget>) -> Document {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children,
    };
    Document::new("files".into(), "Files".into(), root).unwrap()
}

/// An item command bound to `shortcut`.
fn bound(id: &str, shortcut: Shortcut) -> ItemCommand {
    ItemCommand {
        shortcut: Some(shortcut),
        ..ItemCommand::new(id, id.to_uppercase())
    }
}

fn standard(command: StandardCommand, shortcut: Option<Shortcut>) -> StandardDecl {
    StandardDecl {
        command,
        enabled: true,
        shortcut,
    }
}

/// A file list and two choices, `reload` an action; no shortcut.
fn plain_files() -> Document {
    plain_files_in(&["..", "a", "b"])
}

/// [`plain_files`] with the rows `rows`.
fn plain_files_in(rows: &[&str]) -> Document {
    let children = vec![table("files", rows), choice("reload"), choice("close")];
    screen(children).with_action("reload").unwrap()
}

/// [`plain_files`] with shortcuts: Ctrl+R reloads; F2 renames, Delete
/// moves to the trash, Shift+Delete deletes for good, F4 shares, disabled,
/// and `o` opens; `..` takes no command and `b` only rename (IA-02); Copy
/// on Ctrl+Insert, Paste on the renderer's Ctrl+V, Back on Ctrl+B.
fn files() -> Document {
    files_in(&["..", "a", "b"])
}

/// [`files`] with the rows `rows`, which hold `..` and `b`.
fn files_in(rows: &[&str]) -> Document {
    let share = ItemCommand {
        enabled: false,
        ..bound("share", f(4))
    };
    let commands = vec![
        bound("rename", f(2)),
        bound("trash", DELETE),
        bound("purge", DELETE.with_shift()),
        share,
        bound("open", letter('o')),
    ];
    let standards = vec![
        standard(StandardCommand::Copy, Some(INSERT.with_primary())),
        standard(StandardCommand::Paste, None),
        standard(StandardCommand::Back, Some(ctrl('b'))),
    ];
    plain_files_in(rows)
        .with_shortcut("reload", ctrl('r'))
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

fn text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

/// Draw `doc` with the controller, as a frame shown; its text.
fn draw(c: &mut DocumentController, doc: &Document) -> String {
    let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
    terminal
        .draw(|frame| {
            c.render(frame, frame.area(), doc, &Labels::english())
                .unwrap();
        })
        .unwrap();
    text(&terminal)
}

/// A press of its own: the guard against a held key's repeats (IA-15) is
/// lifted first, as a new revision would lift it, so that the tests of
/// routing see each press alone. The guard's own tests use [`repeat`].
fn press(c: &mut DocumentController, doc: &Document, shortcut: Shortcut) -> Outcome {
    c.given = None;
    repeat(c, doc, shortcut)
}

/// A press as crossterm reports one without a keyboard protocol, where a
/// held key's repeats are presses too: the guard against them stays.
fn repeat(c: &mut DocumentController, doc: &Document, shortcut: Shortcut) -> Outcome {
    c.handle(doc, DocumentKey::Shortcut(shortcut)).unwrap()
}

fn select(choice: &str) -> Outcome {
    Outcome::Select(Select {
        screen_id: "files".into(),
        choice_id: choice.into(),
    })
}

fn command(target: CommandTarget, command: CommandName) -> Outcome {
    Outcome::Command(CommandIntent {
        screen_id: "files".into(),
        revision: None,
        widget: "files".into(),
        target,
        command,
    })
}

/// The command `name` on the row `item`.
fn on(item: &str, name: CommandName) -> Outcome {
    command(CommandTarget::Item(item.into()), name)
}

/// [`on`], on the revision `revision`.
fn on_revision(revision: u64, item: &str, name: CommandName) -> Outcome {
    let Outcome::Command(intent) = on(item, name) else {
        unreachable!("`on` gives a command");
    };
    Outcome::Command(CommandIntent {
        revision: Some(revision),
        ..intent
    })
}

fn host(id: &str) -> CommandName {
    CommandName::Host(id.into())
}

/// Focus the next row, and draw it.
fn down(c: &mut DocumentController, doc: &Document) {
    c.handle(doc, DocumentKey::Next).unwrap();
    draw(c, doc);
}

#[test]
fn a_shortcut_gives_what_the_screen_binds_to_it() {
    let doc = files();
    let mut c = DocumentController::new(&doc);
    assert_eq!(c.focused_item(), Some(("files", "..")));
    // Nothing before the screen is drawn (IA-15).
    assert_eq!(press(&mut c, &doc, ctrl('r')), Outcome::Continue);
    draw(&mut c, &doc);
    // An action's: its selection, as activating it gives (MK-02).
    assert_eq!(press(&mut c, &doc, ctrl('r')), select("reload"));
    // Down, not drawn yet: nothing; drawn: the commands on `a`.
    c.handle(&doc, DocumentKey::Next).unwrap();
    assert_eq!(press(&mut c, &doc, f(2)), Outcome::Continue);
    draw(&mut c, &doc);
    assert_eq!(press(&mut c, &doc, f(2)), on("a", host("rename")));
    assert_eq!(press(&mut c, &doc, DELETE), on("a", host("trash")));
    // Copy on its host key, Paste on the renderer's, Back as its item
    // action (SC-03, SC-05).
    let copy = CommandName::Standard(StandardCommand::Copy);
    let paste = CommandName::Standard(StandardCommand::Paste);
    // Ctrl+Insert is received only where xterm's parameters report it.
    let ctrl_insert = INSERT.with_primary();
    assert_eq!(press(&mut c, &doc, ctrl_insert), Outcome::Continue);
    c.set_key_input(KeyInput::LegacyXterm);
    assert_eq!(press(&mut c, &doc, ctrl_insert), on("a", copy));
    assert_eq!(
        press(&mut c, &doc, ctrl('v')),
        command(CommandTarget::Widget, paste)
    );
    let back = ItemIntent {
        screen_id: "files".into(),
        revision: None,
        widget: "files".into(),
        action: ItemAction::Back,
    };
    assert_eq!(press(&mut c, &doc, ctrl('b')), Outcome::Intent(back));
    // Cut and Undo are not declared, and Ctrl+T and F3 are bound to
    // nothing.
    for shortcut in [ctrl('x'), ctrl('z'), ctrl('t'), f(3)] {
        let outcome = press(&mut c, &doc, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    // A letter alone acts on a row, beside its hint in the row menu (IA-13,
    // condition 4).
    assert_eq!(press(&mut c, &doc, letter('o')), on("a", host("open")));
    // On the choices, item and standard commands give nothing; the
    // action's shortcut still does.
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("reload"));
    for shortcut in [f(2), DELETE, INSERT.with_primary(), ctrl('v'), ctrl('b')] {
        let outcome = press(&mut c, &doc, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    assert_eq!(press(&mut c, &doc, ctrl('r')), select("reload"));
}

/// MUI-061 IA-02: a command outside the focused item's set is not
/// applicable, and a disabled one never acts (CM-07).
#[test]
fn commands_outside_the_items_set_or_disabled_give_nothing() {
    let doc = files();
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    // `..` takes none.
    for shortcut in [f(2), DELETE, f(4)] {
        let outcome = press(&mut c, &doc, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    // `a` takes every command, but `share` is disabled.
    down(&mut c, &doc);
    assert_eq!(press(&mut c, &doc, f(2)), on("a", host("rename")));
    assert_eq!(press(&mut c, &doc, f(4)), Outcome::Continue);
    // `b` takes only rename.
    down(&mut c, &doc);
    assert_eq!(c.focused_item(), Some(("files", "b")));
    assert_eq!(press(&mut c, &doc, f(2)), on("b", host("rename")));
    assert_eq!(press(&mut c, &doc, DELETE), Outcome::Continue);
    // The standard commands have no set (SC-03).
    let copy = CommandName::Standard(StandardCommand::Copy);
    c.set_key_input(KeyInput::LegacyXterm);
    assert_eq!(press(&mut c, &doc, INSERT.with_primary()), on("b", copy));
}

/// MK-12: Ctrl with I, M, H and J are accepted by the core, and never
/// received without a keyboard protocol.
#[test]
fn ctrl_i_m_h_j_are_never_shortcuts() {
    let commands = vec![
        bound("info", ctrl('i')),
        bound("mark", ctrl('m')),
        bound("hide", ctrl('h')),
        bound("jump", ctrl('j')),
    ];
    let doc = screen(vec![table("files", &["a"]), choice("back")])
        .with_item_commands("files", commands)
        .unwrap();
    for input in INPUTS {
        let mut c = DocumentController::new(&doc).with_key_input(input);
        draw(&mut c, &doc);
        for letter in ['i', 'm', 'h', 'j'] {
            assert!(!c.receivable(&ctrl(letter)), "{letter}");
            assert_eq!(press(&mut c, &doc, ctrl(letter)), Outcome::Continue);
        }
    }
}

/// MK-12, MK-14: Alt with a letter and Primary+S are never received
/// without a keyboard protocol, and their hints are not drawn.
#[test]
fn alt_letters_and_primary_s_are_not_receivable() {
    let doc = screen(vec![choice("save"), choice("next"), choice("find")])
        .with_action("save")
        .unwrap()
        .with_shortcut("save", ctrl('s'))
        .unwrap()
        .with_action("next")
        .unwrap()
        .with_shortcut("next", letter('n').with_alt())
        .unwrap()
        .with_action("find")
        .unwrap()
        .with_shortcut("find", ctrl('f'))
        .unwrap();
    for input in INPUTS {
        let mut c = DocumentController::new(&doc).with_key_input(input);
        assert!(!c.receivable(&ctrl('s')));
        assert!(!c.receivable(&letter('n').with_alt()));
        let text = draw(&mut c, &doc);
        assert!(text.contains("FIND (find) [Ctrl+F]"), "{text}");
        assert!(!text.contains("Ctrl+S"), "{text}");
        assert!(!text.contains("Alt+N"), "{text}");
        assert_eq!(press(&mut c, &doc, ctrl('s')), Outcome::Continue);
        let alt = letter('n').with_alt();
        assert_eq!(press(&mut c, &doc, alt), Outcome::Continue);
        assert_eq!(press(&mut c, &doc, ctrl('f')), select("find"));
    }
}

/// MK-12, MK-13: Shift+Delete only where the terminal encodes the
/// modifier; elsewhere Delete is Delete, never guessed as Shift+Delete.
#[test]
fn shift_delete_is_received_only_with_its_modifier() {
    let doc = files();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::from_term("xterm-256color"));
    assert!(c.receivable(&DELETE.with_shift()));
    draw(&mut c, &doc);
    down(&mut c, &doc);
    let purge = press(&mut c, &doc, DELETE.with_shift());
    assert_eq!(purge, on("a", host("purge")));
    assert_eq!(press(&mut c, &doc, DELETE), on("a", host("trash")));
    for term in ["linux", "vt100"] {
        let input = KeyInput::from_term(term);
        let mut c = DocumentController::new(&doc).with_key_input(input);
        assert!(!c.receivable(&DELETE.with_shift()), "{term}");
        assert!(c.receivable(&DELETE), "{term}");
        draw(&mut c, &doc);
        down(&mut c, &doc);
        let purge = press(&mut c, &doc, DELETE.with_shift());
        assert_eq!(purge, Outcome::Continue, "{term}");
        assert_eq!(press(&mut c, &doc, DELETE), on("a", host("trash")));
    }
}

/// GNU screen keeps Ctrl+A, its prefix key (`TERM=screen*`): the
/// renderer's Select all key (SC-05) is not received there, so it is never
/// drawn as a hint nor routed; its other keys are the console's.
#[test]
fn ctrl_a_is_not_receivable_under_gnu_screen() {
    let doc = files();
    for term in ["screen", "screen-256color", "screen.xterm-256color"] {
        let input = KeyInput::from_term(term);
        assert_eq!(input, KeyInput::LegacyScreen, "{term}");
        let mut c = DocumentController::new(&doc).with_key_input(input);
        assert!(!c.receivable(&ctrl('a')), "{term}");
        assert!(c.receivable(&ctrl('v')), "{term}");
        assert!(c.receivable(&DELETE), "{term}");
        assert!(!c.receivable(&DELETE.with_shift()), "{term}");
        let text = draw(&mut c, &doc);
        assert!(!text.contains("Ctrl+A"), "{text}");
        assert!(text.contains("[Ctrl+R]"), "{text}");
        let outcome = press(&mut c, &doc, ctrl('a'));
        assert_eq!(outcome, Outcome::Continue, "{term}");
        assert_eq!(press(&mut c, &doc, ctrl('r')), select("reload"));
    }
    let c = DocumentController::new(&doc);
    assert!(c.receivable(&ctrl('a')));
}

/// MUI-061 IA-17, MUI-068 MK-19: a hint's key names are the labels';
/// English ones give the ASCII hints.
#[test]
fn hints_are_drawn_with_the_key_names_of_the_labels() {
    let doc = screen(vec![choice("rename"), choice("remove")])
        .with_action("rename")
        .unwrap()
        .with_shortcut("rename", f(2).with_shift())
        .unwrap()
        .with_action("remove")
        .unwrap()
        .with_shortcut("remove", DELETE)
        .unwrap();
    let french = Labels {
        key_ctrl: "Ctrl",
        key_shift: "Maj",
        key_alt: "Alt",
        key_delete: "Suppr",
        key_insert: "Inser",
        ..Labels::english()
    };
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::LegacyXterm);
    let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
    terminal
        .draw(|frame| {
            c.render(frame, frame.area(), &doc, &french).unwrap();
        })
        .unwrap();
    let text = text(&terminal);
    assert!(text.contains("RENAME (rename) [Maj+F2]"), "{text}");
    assert!(text.contains("REMOVE (remove) [Suppr]"), "{text}");
    let text = draw(&mut c, &doc);
    assert!(text.contains("RENAME (rename) [Shift+F2]"), "{text}");
    assert!(text.contains("REMOVE (remove) [Del]"), "{text}");
}

/// A screen with a table, a text entry and OK; the table declares Copy on
/// Ctrl+Insert.
fn copy_form(revision: u64) -> Document {
    let copy = standard(StandardCommand::Copy, Some(INSERT.with_primary()));
    screen(vec![table("files", &["a"]), entry("name"), choice("ok")])
        .with_standard_commands("files", vec![copy])
        .unwrap()
        .with_revision(revision)
}

/// MUI-068 SC-08: on a screen declaring an enabled Copy, with the focus on
/// its widget, Ctrl+C is Interrupt and no command, on the presented frame
/// as with edits in flight.
#[test]
fn ctrl_c_is_interrupt_on_a_screen_declaring_copy() {
    let doc = copy_form(1);
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::LegacyXterm);
    assert!(!c.receivable(&ctrl('c')));
    draw(&mut c, &doc);
    assert_eq!(c.focused_item(), Some(("files", "a")));
    // Copy itself is there, on its host's key.
    let copied = press(&mut c, &doc, INSERT.with_primary());
    assert!(matches!(copied, Outcome::Command(_)), "{copied:?}");
    let interrupt = c.handle(&doc, DocumentKey::Interrupt);
    assert_eq!(interrupt, Ok(Outcome::Interrupt));
    // An edit in flight, then back on the table: Copy is held, Interrupt
    // never is (MK-03).
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    let typed = c.handle(&doc, DocumentKey::Edit(TextEdit::Insert("x".into())));
    assert!(matches!(typed, Ok(Outcome::Entry(_))), "{typed:?}");
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_item(), Some(("files", "a")));
    let held = press(&mut c, &doc, INSERT.with_primary());
    assert_eq!(held, Outcome::Continue);
    let interrupt = c.handle(&doc, DocumentKey::Interrupt);
    assert_eq!(interrupt, Ok(Outcome::Interrupt));
}

/// MUI-068 MK-03: a shortcut is held while an edit is in flight, and given
/// once the answer has been drawn; on a revision not drawn yet, nothing.
#[test]
fn a_shortcut_is_held_while_an_edit_is_in_flight() {
    let form = |revision| {
        screen(vec![entry("name"), choice("go")])
            .with_action("go")
            .unwrap()
            .with_shortcut("go", ctrl('g'))
            .unwrap()
            .with_revision(revision)
    };
    let first = form(1);
    let mut c = DocumentController::new(&first);
    assert_eq!(c.focused_entry(), Some("name"));
    draw(&mut c, &first);
    let typed = c.handle(&first, DocumentKey::Edit(TextEdit::Insert("x".into())));
    assert!(matches!(typed, Ok(Outcome::Entry(_))), "{typed:?}");
    assert_eq!(press(&mut c, &first, ctrl('g')), Outcome::Continue);
    assert_eq!(c.held_key(), Some(&DocumentKey::Shortcut(ctrl('g'))));
    let second = form(2);
    draw(&mut c, &second);
    assert_eq!(c.release(&second), Ok(select("go")));
    // A new revision, not drawn yet: nothing until it is.
    let third = form(3);
    assert_eq!(press(&mut c, &third, ctrl('g')), Outcome::Continue);
    draw(&mut c, &third);
    assert_eq!(press(&mut c, &third, ctrl('g')), select("go"));
}

/// MUI-061 IA-14, MUI-068 MK-17: while a text entry has the focus, only an
/// action's shortcut with Primary or Alt, or on a function key alone, acts.
#[test]
fn in_a_text_entry_only_primary_and_function_keys_act() {
    let commands = vec![bound("trash", DELETE), bound("rename", f(2))];
    let children = vec![
        table("files", &["a"]),
        entry("name"),
        choice("go"),
        choice("next"),
        choice("help"),
    ];
    let doc = screen(children)
        .with_item_commands("files", commands)
        .unwrap()
        .with_action("go")
        .unwrap()
        .with_shortcut("go", ctrl('g'))
        .unwrap()
        .with_action("next")
        .unwrap()
        .with_shortcut("next", letter('n'))
        .unwrap()
        .with_action("help")
        .unwrap()
        .with_shortcut("help", f(1))
        .unwrap();
    let mut c = DocumentController::new(&doc);
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("name"));
    draw(&mut c, &doc);
    assert_eq!(press(&mut c, &doc, ctrl('g')), select("go"));
    assert_eq!(press(&mut c, &doc, f(1)), select("help"));
    // A letter alone and Delete are the entry's; item commands need the
    // focus on their table.
    for shortcut in [letter('n'), DELETE, f(2)] {
        let outcome = press(&mut c, &doc, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    // Off the entry, the letter acts (IA-13).
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_choice(), Some("go"));
    assert_eq!(press(&mut c, &doc, letter('n')), select("next"));
}

/// MUI-068 MK-04 to MK-06: the core refuses shortcuts and commands on a
/// secret screen and in a private view, and the controller routes none
/// there, whatever key it is handed.
#[test]
fn no_shortcut_on_a_secret_screen_or_in_a_private_view() {
    let secret_entry = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let secret = screen(vec![table("files", &["a"]), secret_entry, choice("ok")])
        .with_action("ok")
        .unwrap();
    assert_eq!(
        secret.clone().with_shortcut("ok", f(5)),
        Err(DocumentError::ShortcutWithSecretEntry)
    );
    assert_eq!(
        secret
            .clone()
            .with_item_commands("files", vec![bound("rename", f(2))]),
        Err(DocumentError::CommandWithSecretEntry)
    );
    assert!(!commands_act(&secret));
    let mut c = DocumentController::new(&secret).with_key_input(KeyInput::LegacyXterm);
    assert!(c.bindings.is_empty());
    draw(&mut c, &secret);
    for shortcut in [f(2), f(5), DELETE, ctrl('r'), ctrl('v'), letter('n')] {
        let outcome = press(&mut c, &secret, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    // A private view's document: refused with any mark; and a document
    // with a slot binds nothing in the controller.
    let slot = Widget::Slot { id: "key".into() };
    let private = screen(vec![table("files", &["a"]), slot])
        .with_item_commands("files", vec![bound("rename", f(2))])
        .unwrap();
    assert!(matches!(
        PrivateView::new(private.clone(), Vec::new()),
        Err(OnScreenError::ShortcutInPrivateView { .. })
    ));
    assert!(!commands_act(&private));
    let c = DocumentController::new(&private);
    assert!(c.bindings.is_empty());
}

/// MUI-061 IA-13, condition 3: a letter alone never acts on a screen
/// holding literal or untrusted text, and its hint is not drawn there.
#[test]
fn a_letter_alone_never_acts_on_literal_or_untrusted_text() {
    let with = |widget: Widget| {
        screen(vec![widget, choice("next")])
            .with_action("next")
            .unwrap()
            .with_shortcut("next", letter('n'))
            .unwrap()
    };
    let model = Widget::Text {
        id: "model".into(),
        text: "Disk".into(),
    };
    let plain = with(model);
    let mut c = DocumentController::new(&plain);
    let text = draw(&mut c, &plain);
    assert!(text.contains("NEXT (next) [n]"), "{text}");
    assert_eq!(press(&mut c, &plain, letter('n')), select("next"));
    let untrusted = Widget::Untrusted {
        id: "log".into(),
        label: "Log".into(),
        lines: vec!["n".into()],
    };
    for doc in [plain.with_literal("model").unwrap(), with(untrusted)] {
        let mut c = DocumentController::new(&doc);
        let text = draw(&mut c, &doc);
        assert!(text.contains("NEXT (next)"), "{text}");
        assert!(!text.contains("[n]"), "{text}");
        assert_eq!(press(&mut c, &doc, letter('n')), Outcome::Continue);
    }
}

/// MUI-061 IA-16, MUI-068 MK-12, MK-19: a hint only for a shortcut that is
/// received, in ASCII, beside its action.
#[test]
fn hints_are_drawn_only_for_receivable_shortcuts() {
    let mut doc = screen(vec![
        choice("find"),
        choice("hide"),
        choice("rename"),
        choice("remove"),
    ]);
    for (id, shortcut) in [
        ("find", ctrl('f')),
        ("hide", ctrl('h')),
        ("rename", f(2).with_shift()),
        ("remove", DELETE),
    ] {
        doc = doc
            .with_action(id)
            .unwrap()
            .with_shortcut(id, shortcut)
            .unwrap();
    }
    let mut c = DocumentController::new(&doc);
    let text = draw(&mut c, &doc);
    assert!(text.contains("FIND (find) [Ctrl+F]"), "{text}");
    assert!(text.contains("REMOVE (remove) [Del]"), "{text}");
    assert!(!text.contains("Ctrl+H"), "{text}");
    assert!(!text.contains("Shift+F2"), "{text}");
    c.set_key_input(KeyInput::LegacyXterm);
    let text = draw(&mut c, &doc);
    assert!(text.contains("RENAME (rename) [Shift+F2]"), "{text}");
    assert!(!text.contains("Ctrl+H"), "{text}");
}

/// A screen without shortcuts draws as before through the controller, and
/// a screen with shortcuts draws without hints through the free functions,
/// which decode none.
#[test]
fn screens_draw_as_before_without_shortcuts_or_without_the_controller() {
    let free = |doc: &Document| {
        let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
        terminal
            .draw(|frame| {
                let focus = Some(Focus::Item {
                    widget: "files",
                    item: "..",
                });
                let english = Presentation::new(Labels::english());
                crate::render_document_paged_focus(frame, frame.area(), doc, focus, 0, &english)
                    .unwrap();
            })
            .unwrap();
        text(&terminal)
    };
    let plain = plain_files();
    let marked = files();
    let mut c = DocumentController::new(&plain);
    assert_eq!(draw(&mut c, &plain), free(&plain));
    assert_eq!(free(&marked), free(&plain));
    let mut c = DocumentController::new(&marked);
    let hinted = draw(&mut c, &marked);
    assert!(hinted.contains("RELOAD (reload) [Ctrl+R]"), "{hinted}");
    assert_eq!(hinted.replace(" [Ctrl+R]", "         "), free(&plain));
}

/// MUI-061 IA-15: without a keyboard protocol crossterm reports a held
/// Delete as a run of presses; it gives one command per revision, and a
/// new revision, once drawn, gives one again.
#[test]
fn a_held_shortcut_gives_one_outcome_per_revision() {
    let doc = files().with_revision(1);
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    down(&mut c, &doc);
    assert_eq!(c.focused_item(), Some(("files", "a")));
    let trash = on_revision(1, "a", host("trash"));
    assert_eq!(repeat(&mut c, &doc, DELETE), trash);
    assert_eq!(repeat(&mut c, &doc, DELETE), Outcome::Continue);
    // Nor another shortcut, nor the same revision drawn again.
    for shortcut in [f(2), ctrl('r'), DELETE] {
        let outcome = repeat(&mut c, &doc, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    draw(&mut c, &doc);
    assert_eq!(repeat(&mut c, &doc, DELETE), Outcome::Continue);
    // The next revision: nothing before it is drawn, then one command.
    let next = files().with_revision(2);
    assert_eq!(repeat(&mut c, &next, DELETE), Outcome::Continue);
    draw(&mut c, &next);
    let trash = on_revision(2, "a", host("trash"));
    assert_eq!(repeat(&mut c, &next, DELETE), trash);
    assert_eq!(repeat(&mut c, &next, DELETE), Outcome::Continue);
}

/// IA-15: once a shortcut has given an outcome, the navigation keys still
/// move the focus and Enter still acts on the same revision, but no
/// shortcut gives anything until the next one.
#[test]
fn after_a_shortcut_navigation_keys_lift_nothing() {
    let doc = files().with_revision(1);
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    assert_eq!(repeat(&mut c, &doc, ctrl('r')), select("reload"));
    assert_eq!(repeat(&mut c, &doc, ctrl('r')), Outcome::Continue);
    // Down to `a`, drawn: its commands give nothing on this revision.
    down(&mut c, &doc);
    assert_eq!(c.focused_item(), Some(("files", "a")));
    for shortcut in [f(2), DELETE, ctrl('v'), ctrl('b')] {
        let outcome = repeat(&mut c, &doc, shortcut);
        assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
    }
    // Enter is not a shortcut: it activates the row.
    let activate = ItemIntent {
        screen_id: "files".into(),
        revision: Some(1),
        widget: "files".into(),
        action: ItemAction::Activate("a".into()),
    };
    let activated = c.handle(&doc, DocumentKey::Activate);
    assert_eq!(activated, Ok(Outcome::Intent(activate)));
    // On the choices, the action's key gives nothing either.
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    draw(&mut c, &doc);
    assert_eq!(c.focused_choice(), Some("reload"));
    assert_eq!(repeat(&mut c, &doc, ctrl('r')), Outcome::Continue);
    let next = files().with_revision(2);
    draw(&mut c, &next);
    assert_eq!(repeat(&mut c, &next, ctrl('r')), select("reload"));
}

/// IA-15 on documents without revisions: the guard lasts until another
/// document of the screen is drawn; the same document drawn again, or
/// another one not drawn yet, lifts nothing.
#[test]
fn without_revisions_another_document_drawn_lifts_the_guard() {
    let doc = files();
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    down(&mut c, &doc);
    assert_eq!(repeat(&mut c, &doc, DELETE), on("a", host("trash")));
    assert_eq!(repeat(&mut c, &doc, DELETE), Outcome::Continue);
    draw(&mut c, &doc);
    assert_eq!(repeat(&mut c, &doc, DELETE), Outcome::Continue);
    // The host's answer: a file `c` appeared.
    let after = files_in(&["..", "a", "b", "c"]);
    assert_eq!(repeat(&mut c, &after, DELETE), Outcome::Continue);
    draw(&mut c, &after);
    assert_eq!(c.focused_item(), Some(("files", "a")));
    assert_eq!(repeat(&mut c, &after, DELETE), on("a", host("trash")));
    assert_eq!(repeat(&mut c, &after, DELETE), Outcome::Continue);
}

/// MUI-068 MK-12: without a keyboard protocol Shift on a letter is read
/// from the character's case, so Caps Lock swaps `n` and Shift+N. On a
/// screen binding both, to any actions or commands, neither is received:
/// no hint, no routing. A letter bound in one case only, and Ctrl with a
/// letter, are received.
#[test]
fn a_letter_bound_alone_and_with_shift_is_not_receivable() {
    let children = vec![
        table("files", &["a"]),
        choice("next"),
        choice("new"),
        choice("done"),
        choice("open"),
        choice("find"),
    ];
    // `d` on an action, Shift+D on the table's command.
    let commands = vec![bound("discard", letter('d').with_shift())];
    let mut doc = screen(children)
        .with_item_commands("files", commands)
        .unwrap();
    for (id, shortcut) in [
        ("next", letter('n')),
        ("new", letter('n').with_shift()),
        ("done", letter('d')),
        ("open", letter('o')),
        ("find", ctrl('n')),
    ] {
        doc = doc
            .with_action(id)
            .unwrap()
            .with_shortcut(id, shortcut)
            .unwrap();
    }
    assert_eq!(keys::case_pairs(&doc), ['d', 'n']);
    for input in INPUTS {
        let mut c = DocumentController::new(&doc).with_key_input(input);
        for shortcut in [
            letter('n'),
            letter('n').with_shift(),
            letter('d'),
            letter('d').with_shift(),
        ] {
            assert!(!c.receivable(&shortcut), "{shortcut:?}");
            assert!(input.receives(&shortcut), "{shortcut:?}");
        }
        assert!(c.receivable(&letter('o')));
        assert!(c.receivable(&ctrl('n')));
        assert!(!c.receivable(&ctrl('n').with_shift()));
        let text = draw(&mut c, &doc);
        assert!(text.contains("OPEN (open) [o]"), "{text}");
        assert!(text.contains("FIND (find) [Ctrl+N]"), "{text}");
        for hint in ["[n]", "[Shift+N]", "[d]"] {
            assert!(!text.contains(hint), "{hint}: {text}");
        }
        for shortcut in [letter('n'), letter('n').with_shift(), letter('d')] {
            let outcome = press(&mut c, &doc, shortcut);
            assert_eq!(outcome, Outcome::Continue, "{shortcut:?}");
        }
        assert_eq!(press(&mut c, &doc, letter('o')), select("open"));
        assert_eq!(press(&mut c, &doc, ctrl('n')), select("find"));
    }
}

/// MK-12: a letter bound in one case only stays receivable, and a new
/// revision that binds the other case too makes both unreceivable once
/// followed.
#[test]
fn a_letter_bound_in_one_case_is_receivable() {
    let single = screen(vec![choice("new"), choice("close")])
        .with_action("new")
        .unwrap()
        .with_shortcut("new", letter('n').with_shift())
        .unwrap();
    assert!(keys::case_pairs(&single).is_empty());
    for input in INPUTS {
        let mut c = DocumentController::new(&single).with_key_input(input);
        assert!(c.receivable(&letter('n').with_shift()));
        let text = draw(&mut c, &single);
        assert!(text.contains("NEW (new) [Shift+N]"), "{text}");
        let outcome = press(&mut c, &single, letter('n').with_shift());
        assert_eq!(outcome, select("new"));
    }
    let first = single.clone().with_revision(1);
    let second = single
        .with_action("close")
        .unwrap()
        .with_shortcut("close", letter('n'))
        .unwrap()
        .with_revision(2);
    let mut c = DocumentController::new(&first);
    assert!(c.receivable(&letter('n').with_shift()));
    let text = draw(&mut c, &second);
    assert!(!c.receivable(&letter('n').with_shift()));
    assert!(!c.receivable(&letter('n')));
    assert!(!text.contains("[Shift+N]"), "{text}");
    assert!(!text.contains("[n]"), "{text}");
    let outcome = press(&mut c, &second, letter('n').with_shift());
    assert_eq!(outcome, Outcome::Continue);
}

/// MK-12: with Caps Lock on, `b`, the TUI's Page Up, arrives as `B`, so
/// Shift+B, Shift+J and Shift+K, bound alone, are never received in a
/// legacy mode: no hint, no routing. Shift with another letter is.
#[test]
fn shift_with_a_scroll_letter_is_not_receivable() {
    let mut doc = screen(vec![
        choice("bottom"),
        choice("join"),
        choice("keep"),
        choice("next"),
    ]);
    for (id, shortcut) in [
        ("bottom", letter('b').with_shift()),
        ("join", letter('j').with_shift()),
        ("keep", letter('k').with_shift()),
        ("next", letter('n').with_shift()),
    ] {
        doc = doc
            .with_action(id)
            .unwrap()
            .with_shortcut(id, shortcut)
            .unwrap();
    }
    assert!(keys::case_pairs(&doc).is_empty());
    for input in INPUTS {
        let mut c = DocumentController::new(&doc).with_key_input(input);
        for key in ['b', 'j', 'k'] {
            let shortcut = letter(key).with_shift();
            assert!(input.receives(&shortcut), "{shortcut:?}");
            assert!(!c.receivable(&shortcut), "{shortcut:?}");
        }
        assert!(c.receivable(&letter('n').with_shift()));
        let text = draw(&mut c, &doc);
        assert!(text.contains("NEXT (next) [Shift+N]"), "{text}");
        for hint in ["[Shift+B]", "[Shift+J]", "[Shift+K]"] {
            assert!(!text.contains(hint), "{hint}: {text}");
        }
        for key in ['b', 'j', 'k'] {
            let outcome = press(&mut c, &doc, letter(key).with_shift());
            assert_eq!(outcome, Outcome::Continue, "{key}");
        }
        let outcome = press(&mut c, &doc, letter('n').with_shift());
        assert_eq!(outcome, select("next"));
    }
}

/// MK-12 to MK-15: what the controller receives, by mode: the three
/// legacy rows of MK-13's table and the kitty protocol's.
#[test]
fn the_receivable_table_by_mode() {
    const MODES: [KeyInput; 4] = [
        KeyInput::Legacy,
        KeyInput::LegacyScreen,
        KeyInput::LegacyXterm,
        KeyInput::Kitty,
    ];
    let doc = plain_files();
    let kitty = [false, false, false, true];
    let ctrl_shift_f5 = f(5).with_primary().with_shift();
    for (shortcut, expected) in [
        (ctrl('r'), [true; 4]),
        (ctrl('a'), [true, false, true, true]),
        (ctrl('i'), kitty),
        (ctrl('m'), kitty),
        (letter('r').with_alt(), kitty),
        (ctrl_shift_f5, kitty),
        (DELETE.with_shift(), [false, false, true, true]),
        (letter('r').with_shift(), [true; 4]),
        // Never: Interrupt, XOFF, Ctrl with Shift on a letter, which an
        // emulator may keep (MK-15b), the terminal's paste, and Shift+B,
        // which Caps Lock sends for `b` (MK-12).
        (ctrl('c'), [false; 4]),
        (ctrl('s'), [false; 4]),
        (ctrl('t').with_shift(), [false; 4]),
        (ctrl('r').with_shift(), [false; 4]),
        (INSERT.with_shift(), [false; 4]),
        (letter('b').with_shift(), [false; 4]),
    ] {
        let received = MODES.map(|input| {
            let c = DocumentController::new(&doc).with_key_input(input);
            c.receivable(&shortcut)
        });
        assert_eq!(received, expected, "{shortcut:?}");
    }
}

/// MK-12, MK-15: with the kitty protocol, Alt with a letter and Ctrl with
/// I, M, H and J are received, their hints drawn, and they act; Ctrl+S
/// still is not. No legacy mode receives them.
#[test]
fn with_kitty_alt_letters_and_ctrl_i_act() {
    let commands = vec![bound("info", ctrl('i')), bound("hide", ctrl('h'))];
    let doc = screen(vec![table("files", &["a"]), choice("save"), choice("next")])
        .with_item_commands("files", commands)
        .unwrap()
        .with_action("save")
        .unwrap()
        .with_shortcut("save", ctrl('s'))
        .unwrap()
        .with_action("next")
        .unwrap()
        .with_shortcut("next", letter('n').with_alt())
        .unwrap();
    let alt = letter('n').with_alt();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    assert!(c.receivable(&ctrl('i')));
    assert!(c.receivable(&alt));
    assert!(!c.receivable(&ctrl('s')));
    let text = draw(&mut c, &doc);
    assert!(text.contains("NEXT (next) [Alt+N]"), "{text}");
    assert!(!text.contains("Ctrl+S"), "{text}");
    assert_eq!(press(&mut c, &doc, ctrl('i')), on("a", host("info")));
    assert_eq!(press(&mut c, &doc, ctrl('h')), on("a", host("hide")));
    assert_eq!(press(&mut c, &doc, alt), select("next"));
    assert_eq!(press(&mut c, &doc, ctrl('s')), Outcome::Continue);
    for input in INPUTS {
        c.set_key_input(input);
        let text = draw(&mut c, &doc);
        assert!(!text.contains("Alt+N"), "{text}");
        assert_eq!(press(&mut c, &doc, ctrl('i')), Outcome::Continue);
        assert_eq!(press(&mut c, &doc, alt), Outcome::Continue);
    }
}

/// The item action `action` on the widget `files`.
fn files_action(action: ItemAction) -> Outcome {
    Outcome::Intent(ItemIntent {
        screen_id: "files".into(),
        revision: None,
        widget: "files".into(),
        action,
    })
}

/// A table that declares Back and Forward, a text entry and a choice.
fn browser() -> Document {
    let standards = vec![
        standard(StandardCommand::Back, None),
        standard(StandardCommand::Forward, None),
    ];
    screen(vec![table("files", &["a"]), entry("name"), choice("go")])
        .with_standard_commands("files", standards)
        .unwrap()
}

/// SC-05, SC-09, MK-15: the renderer's Alt+Left and Alt+Right give Back
/// and Forward on the focused widget that declares them, once drawn, and
/// are guarded as a shortcut is (IA-15); never in a text entry.
#[test]
fn alt_arrows_give_back_and_forward() {
    let doc = browser();
    let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
    let key = |c: &mut DocumentController, command| {
        c.handle(&doc, DocumentKey::Standard(command)).unwrap()
    };
    let (back, forward) = (StandardCommand::Back, StandardCommand::Forward);
    // Nothing before the screen is drawn (IA-15).
    assert_eq!(key(&mut c, back), Outcome::Continue);
    draw(&mut c, &doc);
    assert_eq!(key(&mut c, back), files_action(ItemAction::Back));
    // One outcome per revision (IA-15).
    assert_eq!(key(&mut c, forward), Outcome::Continue);
    c.given = None;
    assert_eq!(key(&mut c, forward), files_action(ItemAction::Forward));
    // Neither while the text entry has the focus (SC-09).
    c.given = None;
    c.handle(&doc, DocumentKey::NextZone).unwrap();
    assert_eq!(c.focused_entry(), Some("name"));
    assert_eq!(key(&mut c, back), Outcome::Continue);
    // Nor on a widget that does not declare them.
    let plain = plain_files();
    let mut c = DocumentController::new(&plain).with_key_input(KeyInput::Kitty);
    draw(&mut c, &plain);
    let outcome = c.handle(&plain, DocumentKey::Standard(back)).unwrap();
    assert_eq!(outcome, Outcome::Continue);
}

#[cfg(feature = "crossterm")]
mod decoding {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    const CONTROL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;

    fn decode(
        c: &DocumentController,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<DocumentKey> {
        c.decode_key(&KeyEvent::new(code, modifiers))
    }

    fn shortcut(shortcut: Shortcut) -> Option<DocumentKey> {
        Some(DocumentKey::Shortcut(shortcut))
    }

    /// Keys of every kind, as crossterm reports them.
    fn events() -> Vec<KeyEvent> {
        let mut events = Vec::new();
        for ch in ['r', 'v', 'x', 'z', 'a', 'c', 'h', 'j', 's', 'b', '4'] {
            events.push(KeyEvent::new(KeyCode::Char(ch), CONTROL));
        }
        for ch in ['r', 'R', 'n', '1', 'j', 'k', 'g', 'G', 's', 'S', ' ', '.'] {
            events.push(KeyEvent::new(KeyCode::Char(ch), NONE));
        }
        events.push(KeyEvent::new(KeyCode::Char('R'), SHIFT));
        events.push(KeyEvent::new(KeyCode::Char('r'), ALT));
        events.push(KeyEvent::new(KeyCode::Left, ALT));
        events.push(KeyEvent::new(KeyCode::Right, ALT));
        for code in [
            KeyCode::F(1),
            KeyCode::F(2),
            KeyCode::F(10),
            KeyCode::F(14),
            KeyCode::Delete,
            KeyCode::Insert,
        ] {
            for modifiers in [NONE, SHIFT, CONTROL, ALT] {
                events.push(KeyEvent::new(code, modifiers));
            }
        }
        for code in [
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Backspace,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
        ] {
            events.push(KeyEvent::new(code, NONE));
        }
        events
    }

    /// MUI-061 IA-13, condition 1: a document without shortcuts decodes
    /// exactly as before, whatever the input.
    #[test]
    fn a_screen_without_shortcuts_decodes_as_before() {
        for doc in [plain_files(), screen(vec![choice("ok")])] {
            for input in INPUTS.into_iter().chain([KeyInput::Kitty]) {
                let c = DocumentController::new(&doc).with_key_input(input);
                for event in events() {
                    assert_eq!(c.decode_key(&event), decode_key(&event), "{event:?}");
                }
            }
        }
    }

    #[test]
    fn only_bound_and_receivable_shortcuts_are_decoded() {
        let doc = files();
        let c = DocumentController::new(&doc);
        let ctrl_r = decode(&c, KeyCode::Char('r'), CONTROL);
        assert_eq!(ctrl_r, shortcut(ctrl('r')));
        assert_eq!(decode(&c, KeyCode::F(2), NONE), shortcut(f(2)));
        assert_eq!(decode(&c, KeyCode::Delete, NONE), shortcut(DELETE));
        // Paste is declared, on the renderer's Ctrl+V; Cut is not.
        let ctrl_v = decode(&c, KeyCode::Char('v'), CONTROL);
        assert_eq!(ctrl_v, shortcut(ctrl('v')));
        assert_eq!(decode(&c, KeyCode::Char('x'), CONTROL), None);
        // Not reported on a Linux console: not decoded.
        assert_eq!(decode(&c, KeyCode::Insert, CONTROL), None);
        assert_eq!(decode(&c, KeyCode::Delete, SHIFT), None);
        // Keys the screen does not bind decode as before.
        for (code, modifiers) in [
            (KeyCode::Char('t'), CONTROL),
            (KeyCode::F(3), NONE),
            (KeyCode::Insert, NONE),
            (KeyCode::Char('r'), NONE),
            (KeyCode::Char('j'), NONE),
        ] {
            let event = KeyEvent::new(code, modifiers);
            assert_eq!(c.decode_key(&event), decode_key(&event), "{event:?}");
        }
        // An item command's letter alone, its hint in the row menu (IA-13,
        // condition 4).
        let open = decode(&c, KeyCode::Char('o'), NONE);
        assert_eq!(open, shortcut(letter('o')));
        // Never on auto-repeat (IA-15).
        let mut repeat = KeyEvent::new(KeyCode::F(2), NONE);
        repeat.kind = KeyEventKind::Repeat;
        assert_eq!(c.decode_key(&repeat), None);
        // With xterm's modifier parameters.
        let c = DocumentController::new(&doc).with_key_input(KeyInput::LegacyXterm);
        let copy = decode(&c, KeyCode::Insert, CONTROL);
        assert_eq!(copy, shortcut(INSERT.with_primary()));
        let purge = decode(&c, KeyCode::Delete, SHIFT);
        assert_eq!(purge, shortcut(DELETE.with_shift()));
    }

    /// MK-12, MK-13: `ESC [ 3 ; 2 ~` is Shift+Delete, `ESC [ 3 ~` is
    /// Delete, on every terminal.
    #[test]
    fn shift_delete_is_decoded_only_from_its_parameter() {
        let doc = files();
        for (term, received) in [
            ("xterm-256color", true),
            ("tmux-256color", true),
            ("linux", false),
            ("vt100", false),
            ("screen-256color", false),
            ("screen", false),
        ] {
            let input = KeyInput::from_term(term);
            let c = DocumentController::new(&doc).with_key_input(input);
            let expected = if received {
                shortcut(DELETE.with_shift())
            } else {
                None
            };
            assert_eq!(decode(&c, KeyCode::Delete, SHIFT), expected, "{term}");
            let delete = decode(&c, KeyCode::Delete, NONE);
            assert_eq!(delete, shortcut(DELETE), "{term}");
        }
    }

    /// MK-12: the bytes of Tab, Enter, Backspace and a line feed are those
    /// keys, never Ctrl+I, M, H or J, which the core accepts.
    #[test]
    fn ctrl_i_m_h_j_are_never_decoded_as_shortcuts() {
        let commands = vec![
            bound("info", ctrl('i')),
            bound("mark", ctrl('m')),
            bound("hide", ctrl('h')),
            bound("jump", ctrl('j')),
        ];
        let doc = screen(vec![table("files", &["a"]), choice("back")])
            .with_item_commands("files", commands)
            .unwrap();
        for input in INPUTS {
            let c = DocumentController::new(&doc).with_key_input(input);
            let tab = decode(&c, KeyCode::Tab, NONE);
            assert_eq!(tab, Some(DocumentKey::NextZone));
            let enter = decode(&c, KeyCode::Enter, NONE);
            assert_eq!(enter, Some(DocumentKey::Activate));
            let backspace = decode(&c, KeyCode::Backspace, NONE);
            assert_eq!(backspace, Some(DocumentKey::Back));
            // Bytes 0x08 and 0x0A in raw mode; and Ctrl+I and Ctrl+M as a
            // keyboard protocol would report them.
            for letter in ['h', 'j', 'i', 'm'] {
                let decoded = decode(&c, KeyCode::Char(letter), CONTROL);
                assert_eq!(decoded, None, "{letter}");
            }
        }
    }

    /// MK-12, MK-14: Escape then a letter, and Ctrl+S, never decode as a
    /// shortcut.
    #[test]
    fn alt_letters_and_primary_s_are_not_decoded() {
        let doc = screen(vec![choice("save"), choice("next")])
            .with_action("save")
            .unwrap()
            .with_shortcut("save", ctrl('s'))
            .unwrap()
            .with_action("next")
            .unwrap()
            .with_shortcut("next", letter('n').with_alt())
            .unwrap();
        for input in INPUTS {
            let c = DocumentController::new(&doc).with_key_input(input);
            assert_eq!(decode(&c, KeyCode::Char('s'), CONTROL), None);
            assert_eq!(decode(&c, KeyCode::Char('n'), ALT), None);
        }
    }

    /// MUI-068 SC-07, SC-08: Ctrl+C is Interrupt, checked first, on a
    /// screen declaring Copy, on its widget and in a text entry.
    #[test]
    fn ctrl_c_decodes_as_interrupt_on_a_screen_declaring_copy() {
        let doc = copy_form(1);
        let mut c = DocumentController::new(&doc).with_key_input(KeyInput::LegacyXterm);
        assert_eq!(c.focused_item(), Some(("files", "a")));
        let interrupt = Some(DocumentKey::Interrupt);
        assert_eq!(decode(&c, KeyCode::Char('c'), CONTROL), interrupt);
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("name"));
        assert_eq!(decode(&c, KeyCode::Char('c'), CONTROL), interrupt);
    }

    /// MUI-061 IA-14, MUI-068 MK-17, SC-09: in a text entry, letters,
    /// Delete and the renderer's standard keys are the entry's.
    #[test]
    fn in_a_text_entry_keys_are_the_entrys() {
        let commands = vec![bound("trash", DELETE), bound("rename", f(2))];
        let doc = screen(vec![table("files", &["a"]), entry("name"), choice("go")])
            .with_item_commands("files", commands)
            .unwrap()
            .with_action("go")
            .unwrap()
            .with_shortcut("go", f(1))
            .unwrap()
            .with_standard_commands("files", vec![standard(StandardCommand::Paste, None)])
            .unwrap();
        let mut c = DocumentController::new(&doc);
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("name"));
        let n = decode(&c, KeyCode::Char('n'), NONE);
        assert_eq!(n, Some(DocumentKey::Edit(TextEdit::Insert("n".into()))));
        let delete = decode(&c, KeyCode::Delete, NONE);
        assert_eq!(delete, Some(DocumentKey::Edit(TextEdit::Delete)));
        assert_eq!(decode(&c, KeyCode::Char('v'), CONTROL), None);
        assert_eq!(decode(&c, KeyCode::F(2), NONE), None);
        // A function key alone acts there (MK-17).
        assert_eq!(decode(&c, KeyCode::F(1), NONE), shortcut(f(1)));
    }

    /// MK-12: on a screen binding both `n` and Shift+N, which Caps Lock
    /// swaps, neither character decodes as a shortcut; `o`, bound in one
    /// case only, does.
    #[test]
    fn a_letter_bound_in_both_cases_is_not_decoded() {
        let mut doc = screen(vec![choice("next"), choice("new"), choice("open")]);
        for (id, shortcut) in [
            ("next", letter('n')),
            ("new", letter('n').with_shift()),
            ("open", letter('o')),
        ] {
            doc = doc
                .with_action(id)
                .unwrap()
                .with_shortcut(id, shortcut)
                .unwrap();
        }
        for input in INPUTS {
            let c = DocumentController::new(&doc).with_key_input(input);
            for (ch, modifiers) in [('n', NONE), ('N', NONE), ('N', SHIFT), ('n', SHIFT)] {
                let event = KeyEvent::new(KeyCode::Char(ch), modifiers);
                assert_eq!(c.decode_key(&event), decode_key(&event), "{event:?}");
            }
            let o = decode(&c, KeyCode::Char('o'), NONE);
            assert_eq!(o, shortcut(letter('o')));
        }
    }

    /// MK-12: on a screen binding Shift+B, `B` never decodes as that
    /// shortcut in a legacy mode, reported with Shift or not, since Caps
    /// Lock sends it for `b`; and `b` still pages up.
    #[test]
    fn shift_with_a_scroll_letter_is_not_decoded() {
        let doc = screen(vec![choice("bottom"), choice("next")])
            .with_action("bottom")
            .unwrap()
            .with_shortcut("bottom", letter('b').with_shift())
            .unwrap()
            .with_action("next")
            .unwrap()
            .with_shortcut("next", letter('n').with_shift())
            .unwrap();
        for input in INPUTS {
            let c = DocumentController::new(&doc).with_key_input(input);
            for (ch, modifiers) in [('B', NONE), ('B', SHIFT), ('b', NONE)] {
                let event = KeyEvent::new(KeyCode::Char(ch), modifiers);
                assert_eq!(c.decode_key(&event), decode_key(&event), "{event:?}");
            }
            let b = decode(&c, KeyCode::Char('b'), NONE);
            assert_eq!(b, Some(DocumentKey::PageUp));
            assert_eq!(decode(&c, KeyCode::Char('B'), SHIFT), None);
            let n = decode(&c, KeyCode::Char('N'), SHIFT);
            assert_eq!(n, shortcut(letter('n').with_shift()));
        }
    }

    /// MK-12, MK-15, MK-15b: with the kitty protocol, Ctrl with I, M, H and
    /// J, Alt with a letter and Ctrl with Shift on a function key decode as
    /// the shortcuts they are, while Tab, Enter and Backspace stay those
    /// keys; Ctrl with Shift on a letter does not; never on a repeat or a
    /// release, and never in a legacy mode.
    #[test]
    fn kitty_decodes_alt_letters_and_ctrl_i_m_h_j() {
        let commands = vec![
            bound("info", ctrl('i')),
            bound("mark", ctrl('m')),
            bound("hide", ctrl('h')),
            bound("jump", ctrl('j')),
            bound("redo", ctrl('r').with_shift()),
            bound("refresh", f(5).with_primary().with_shift()),
        ];
        let doc = screen(vec![table("files", &["a"]), choice("next")])
            .with_item_commands("files", commands)
            .unwrap()
            .with_action("next")
            .unwrap()
            .with_shortcut("next", letter('n').with_alt())
            .unwrap();
        let c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
        for letter in ['i', 'm', 'h', 'j'] {
            let decoded = decode(&c, KeyCode::Char(letter), CONTROL);
            assert_eq!(decoded, shortcut(ctrl(letter)), "{letter}");
        }
        let tab = decode(&c, KeyCode::Tab, NONE);
        assert_eq!(tab, Some(DocumentKey::NextZone));
        let enter = decode(&c, KeyCode::Enter, NONE);
        assert_eq!(enter, Some(DocumentKey::Activate));
        let backspace = decode(&c, KeyCode::Backspace, NONE);
        assert_eq!(backspace, Some(DocumentKey::Back));
        let alt_n = decode(&c, KeyCode::Char('n'), ALT);
        assert_eq!(alt_n, shortcut(letter('n').with_alt()));
        let refresh = decode(&c, KeyCode::F(5), CONTROL | SHIFT);
        assert_eq!(refresh, shortcut(f(5).with_primary().with_shift()));
        assert_eq!(decode(&c, KeyCode::Char('r'), CONTROL | SHIFT), None);
        for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
            let mut event = KeyEvent::new(KeyCode::Char('n'), ALT);
            event.kind = kind;
            assert_eq!(c.decode_key(&event), None, "{kind:?}");
        }
        for input in INPUTS {
            let c = DocumentController::new(&doc).with_key_input(input);
            assert_eq!(decode(&c, KeyCode::Char('i'), CONTROL), None);
            assert_eq!(decode(&c, KeyCode::Char('n'), ALT), None);
        }
    }

    /// SC-05, SC-09, MK-15: Alt+Left and Alt+Right decode as Back and
    /// Forward with the kitty protocol only, while a widget that declares
    /// them has the focus; never repeated, nor in a text entry.
    #[test]
    fn alt_arrows_decode_only_with_kitty() {
        let doc = browser();
        let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
        let back = Some(DocumentKey::Standard(StandardCommand::Back));
        let forward = Some(DocumentKey::Standard(StandardCommand::Forward));
        assert_eq!(decode(&c, KeyCode::Left, ALT), back);
        assert_eq!(decode(&c, KeyCode::Right, ALT), forward);
        // The arrows alone or with other modifiers decode as before.
        for modifiers in [NONE, ALT | SHIFT, CONTROL] {
            let event = KeyEvent::new(KeyCode::Left, modifiers);
            assert_eq!(c.decode_key(&event), decode_key(&event), "{modifiers:?}");
        }
        let mut held = KeyEvent::new(KeyCode::Left, ALT);
        held.kind = KeyEventKind::Repeat;
        assert_eq!(c.decode_key(&held), None);
        for input in INPUTS {
            let legacy = DocumentController::new(&doc).with_key_input(input);
            assert_eq!(decode(&legacy, KeyCode::Left, ALT), None);
        }
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("name"));
        assert_eq!(decode(&c, KeyCode::Left, ALT), None);
    }

    /// MK-16a, SC-05, SC-09: Alt+Left and Alt+Right are bound for the
    /// whole screen once a widget declares Back or Forward: on a focused
    /// tree that does not declare them they decode as Back and Forward and
    /// give nothing, so the tree never reads them as Left or Right, which
    /// would collapse or expand a row.
    #[test]
    fn alt_arrows_on_an_undeclaring_tree_neither_collapse_nor_go_back() {
        let row = |id: &str, depth| manyui_core::TreeRow {
            id: id.into(),
            depth,
            expandable: depth == 0,
            expanded: depth == 0,
            cells: vec![id.into()],
        };
        let places = Widget::Tree {
            id: "places".into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            rows: vec![row("home", 0), row("docs", 1)],
            window: None,
            ancestors: Vec::new(),
            focused: Some("home".into()),
        };
        let standards = vec![
            standard(StandardCommand::Back, None),
            standard(StandardCommand::Forward, None),
        ];
        let doc = screen(vec![places, table("files", &["a"]), choice("go")])
            .with_standard_commands("files", standards)
            .unwrap();
        let mut c = DocumentController::new(&doc).with_key_input(KeyInput::Kitty);
        draw(&mut c, &doc);
        assert_eq!(c.focused_item(), Some(("places", "home")));
        for (code, command) in [
            (KeyCode::Left, StandardCommand::Back),
            (KeyCode::Right, StandardCommand::Forward),
        ] {
            let decoded = decode(&c, code, ALT);
            assert_eq!(decoded, Some(DocumentKey::Standard(command)));
            let outcome = c.handle(&doc, decoded.unwrap()).unwrap();
            assert_eq!(outcome, Outcome::Continue, "{command:?}");
            assert_eq!(c.focused_item(), Some(("places", "home")));
        }
        // Left alone still collapses the row.
        assert_eq!(decode(&c, KeyCode::Left, NONE), Some(DocumentKey::Left));
        let left = c.handle(&doc, DocumentKey::Left).unwrap();
        let Outcome::Intent(intent) = left else {
            panic!("{left:?}");
        };
        assert_eq!(intent.action, ItemAction::Toggle("home".into()));
        // On `files`, which declares it, Alt+Left goes back.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        draw(&mut c, &doc);
        let decoded = decode(&c, KeyCode::Left, ALT).unwrap();
        let back = c.handle(&doc, decoded).unwrap();
        assert_eq!(back, files_action(ItemAction::Back));
    }
}
