// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The row menu of the TUI (MUI-068 §7, stage 3b): what it holds, how it
//! opens, what its keys do, what it draws, and what a revision does to it.
use super::*;
use manyui_core::{
    Align, Choice, Column, DocumentError, ItemAction, ItemCommand, ShortcutKey, ShortcutProblem,
    StandardDecl, TableRow,
};
use ratatui::{backend::TestBackend, Terminal};

const DELETE: Shortcut = Shortcut::new(ShortcutKey::Delete);
const INSERT: Shortcut = Shortcut::new(ShortcutKey::Insert);

fn letter(letter: char) -> Shortcut {
    Shortcut::new(ShortcutKey::Letter(letter))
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

fn screen(children: Vec<Widget>) -> Document {
    let root = Widget::Group {
        id: "root".into(),
        label: String::new(),
        children,
    };
    Document::new("files".into(), "Files".into(), root).unwrap()
}

/// A command labelled as its ID in capitals, on `shortcut` if given.
fn command_on(id: &str, shortcut: Option<Shortcut>) -> ItemCommand {
    ItemCommand {
        shortcut,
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

/// A file list and two choices, `reload` an action; no command.
fn plain_files() -> Document {
    let children = vec![
        table("files", &["..", "a", "b"]),
        choice("reload"),
        choice("close"),
    ];
    screen(children).with_action("reload").unwrap()
}

/// [`plain_files`] with commands: TRASH (Delete) and PURGE (Shift+Delete)
/// destructive, declared first; RENAME on F2, OPEN on `o`, SHARE on F4,
/// disabled; `..` takes none and `b` only RENAME (IA-02); Copy on
/// Ctrl+Insert, Paste on the renderer's Ctrl+V, and Back, which is no
/// entry (SC-11).
fn files() -> Document {
    let destructive = |id: &str, shortcut| ItemCommand {
        destructive: true,
        ..command_on(id, Some(shortcut))
    };
    let share = ItemCommand {
        enabled: false,
        ..command_on("share", Some(f(4)))
    };
    let commands = vec![
        destructive("trash", DELETE),
        destructive("purge", DELETE.with_shift()),
        command_on("rename", Some(f(2))),
        command_on("open", Some(letter('o'))),
        share,
    ];
    let standards = vec![
        standard(StandardCommand::Back, None),
        standard(StandardCommand::Copy, Some(INSERT.with_primary())),
        standard(StandardCommand::Paste, None),
    ];
    plain_files()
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

/// Draw `doc` with the controller in `width` by `height` cells, as a frame
/// shown; its text, or the error.
fn draw_in(
    c: &mut DocumentController,
    doc: &Document,
    width: u16,
    height: u16,
) -> Result<String, RenderError> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut result = Ok(());
    terminal
        .draw(|frame| {
            let labels = Labels::english();
            result = c.render(frame, frame.area(), doc, &labels).map(|_| ());
        })
        .unwrap();
    result.map(|()| text(&terminal))
}

fn draw(c: &mut DocumentController, doc: &Document) -> String {
    draw_in(c, doc, 60, 20).unwrap()
}

fn key(c: &mut DocumentController, doc: &Document, key: DocumentKey) -> Outcome {
    c.handle(doc, key).unwrap()
}

fn intent(target: CommandTarget, command: CommandName, revision: Option<u64>) -> Outcome {
    Outcome::Command(CommandIntent {
        screen_id: "files".into(),
        revision,
        widget: "files".into(),
        target,
        command,
    })
}

/// The command `name` on the row `item`.
fn on(item: &str, name: CommandName) -> Outcome {
    intent(CommandTarget::Item(item.into()), name, None)
}

fn host(id: &str) -> CommandName {
    CommandName::Host(id.into())
}

/// A controller on `doc` with its row `a` focused and drawn, and its menu
/// open and drawn.
fn opened(doc: &Document) -> DocumentController {
    let mut c = DocumentController::new(doc);
    draw(&mut c, doc);
    key(&mut c, doc, DocumentKey::Next);
    draw(&mut c, doc);
    assert_eq!(key(&mut c, doc, DocumentKey::Menu), Outcome::Continue);
    assert_eq!(c.menu_target(), Some(("files", "a")));
    draw(&mut c, doc);
    c
}

/// The line of `text` holding `needle`.
fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not in\n{text}"))
}

/// MUI-068 CM-01, CM-07, CM-15, SC-11, IA-24: Copy and Paste first, the
/// host's commands that apply in its order, then the destructive ones
/// after a separator; a disabled one marked; each with its hint on the
/// right when it is received; the row in the title; the menu's hints in
/// the footer.
#[test]
fn the_menu_lists_the_rows_commands_in_order() {
    let doc = files();
    let c = &mut opened(&doc);
    let text = draw(c, &doc);
    let order = [
        "> Copy", "Paste", "RENAME", "OPEN", "SHARE", "TRASH", "PURGE",
    ];
    let lines = order.map(|needle| line_of(&text, needle));
    assert!(lines.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
    // Back is no entry (SC-11).
    assert!(!text.contains("Back"), "{text}");
    // Separators between the standard, host and destructive entries.
    let separator = "-".repeat(10);
    let separators: Vec<usize> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains(&separator))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(separators, [lines[1] + 1, lines[4] + 1], "{text}");
    assert!(text.contains("SHARE [unavailable]"), "{text}");
    // Hints on the right, for keys this input receives.
    let row = |needle: &str| text.lines().nth(line_of(&text, needle)).unwrap();
    assert!(row("Paste").contains("Ctrl+V"), "{text}");
    assert!(row("RENAME").contains("F2"), "{text}");
    assert!(row("TRASH").contains("Del"), "{text}");
    assert!(row("OPEN").contains("o\u{2502}"), "{text}");
    assert!(!text.contains("Ctrl+Ins"), "{text}");
    assert!(!text.contains("Shift+Del"), "{text}");
    // The title names the row, above the entries.
    let title = text.lines().nth(lines[0] - 1).unwrap();
    assert!(title.contains("\u{2502}a "), "{text}");
    assert!(text.contains("Enter choose, Esc close"), "{text}");
    // With xterm's parameters, Ctrl+Insert and Shift+Delete are received.
    c.set_key_input(KeyInput::LegacyXterm);
    let text = draw(c, &doc);
    assert!(text.contains("Ctrl+Ins"), "{text}");
    assert!(text.contains("Shift+Del"), "{text}");
}

/// MUI-068 CM-05, CM-06, IA-02: the menu opens on a row drawn focused,
/// with an entry; never before the frame, and never on a row or screen
/// without one.
#[test]
fn the_menu_opens_only_on_a_drawn_row_with_commands() {
    let doc = files();
    let mut c = DocumentController::new(&doc);
    assert_eq!(key(&mut c, &doc, DocumentKey::Menu), Outcome::Continue);
    assert_eq!(c.menu_target(), None);
    draw(&mut c, &doc);
    // `..` takes no host command, but Copy and Paste.
    key(&mut c, &doc, DocumentKey::Menu);
    assert_eq!(c.menu_target(), Some(("files", "..")));
    let text = draw(&mut c, &doc);
    assert!(text.contains("> Copy"), "{text}");
    assert!(!text.contains("RENAME"), "{text}");
    key(&mut c, &doc, DocumentKey::Cancel);
    // Down, not drawn yet: nothing opens.
    key(&mut c, &doc, DocumentKey::Next);
    key(&mut c, &doc, DocumentKey::Menu);
    assert_eq!(c.menu_target(), None);
    // Without Copy and Paste, `..` has no entry: no menu (CM-06).
    let commands = vec![command_on("rename", Some(f(2)))];
    let bare = plain_files()
        .with_item_commands("files", commands)
        .unwrap()
        .with_item_command_set("files", "..", &[])
        .unwrap();
    let mut c = DocumentController::new(&bare);
    draw(&mut c, &bare);
    key(&mut c, &bare, DocumentKey::Menu);
    assert_eq!(c.menu_target(), None);
    // A screen without commands has none, and on the choices none opens.
    let plain = plain_files();
    let mut c = DocumentController::new(&plain);
    draw(&mut c, &plain);
    key(&mut c, &plain, DocumentKey::Menu);
    assert_eq!(c.menu_target(), None);
    let mut c = DocumentController::new(&doc);
    key(&mut c, &doc, DocumentKey::NextZone);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Menu);
    assert_eq!(c.menu_target(), None);
}

/// MUI-068 CM-02, CM-07, CM-09, CM-10: Up and Down skip a disabled entry
/// without wrapping, Home and End go to the ends, and Enter gives the
/// entry's checked intent, the one its shortcut gives, only once a frame
/// has shown it focused; the menu then closes on its row.
#[test]
fn an_entry_acts_once_drawn_focused_and_gives_its_shortcuts_intent() {
    let doc = files();
    let mut c = opened(&doc);
    // Copy, on the row.
    let copy = CommandName::Standard(StandardCommand::Copy);
    assert_eq!(key(&mut c, &doc, DocumentKey::Activate), on("a", copy));
    assert_eq!(c.menu_target(), None);
    assert_eq!(c.focused_item(), Some(("files", "a")));
    // Paste, on the widget.
    key(&mut c, &doc, DocumentKey::Menu);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Next);
    // Not drawn focused yet (CM-10).
    assert_eq!(key(&mut c, &doc, DocumentKey::Activate), Outcome::Continue);
    assert_eq!(c.menu_target(), Some(("files", "a")));
    draw(&mut c, &doc);
    let paste = CommandName::Standard(StandardCommand::Paste);
    let widget = intent(CommandTarget::Widget, paste, None);
    assert_eq!(key(&mut c, &doc, DocumentKey::Activate), widget);
    // RENAME, then OPEN; SHARE is skipped, then TRASH and PURGE, the
    // last: Down stays there.
    key(&mut c, &doc, DocumentKey::Menu);
    for _ in 0..3 {
        key(&mut c, &doc, DocumentKey::Next);
    }
    let text = draw(&mut c, &doc);
    assert!(text.contains("> OPEN"), "{text}");
    key(&mut c, &doc, DocumentKey::Next);
    let text = draw(&mut c, &doc);
    assert!(text.contains("> TRASH"), "{text}");
    key(&mut c, &doc, DocumentKey::Previous);
    let text = draw(&mut c, &doc);
    assert!(text.contains("> OPEN"), "{text}");
    key(&mut c, &doc, DocumentKey::Bottom);
    key(&mut c, &doc, DocumentKey::Next);
    let text = draw(&mut c, &doc);
    assert!(text.contains("> PURGE"), "{text}");
    let purge = key(&mut c, &doc, DocumentKey::Activate);
    assert_eq!(purge, on("a", host("purge")));
    key(&mut c, &doc, DocumentKey::Menu);
    key(&mut c, &doc, DocumentKey::Bottom);
    key(&mut c, &doc, DocumentKey::Top);
    let text = draw(&mut c, &doc);
    assert!(text.contains("> Copy"), "{text}");
}

/// MUI-068 CM-02: an entry gives exactly what its shortcut gives.
#[test]
fn an_entry_gives_what_its_shortcut_gives() {
    let doc = files();
    let mut c = opened(&doc);
    for _ in 0..2 {
        key(&mut c, &doc, DocumentKey::Next);
    }
    draw(&mut c, &doc);
    let chosen = key(&mut c, &doc, DocumentKey::Activate);
    assert_eq!(chosen, on("a", host("rename")));
    // A controller of its own: a choice holds shortcuts back (CM-10).
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Next);
    draw(&mut c, &doc);
    let pressed = key(&mut c, &doc, DocumentKey::Shortcut(f(2)));
    assert_eq!(pressed, chosen);
}

/// MUI-061 IA-13, condition 3: the core refuses a letter alone on a
/// destructive command, which is reached from the menu or by Delete; its
/// entry still gives its command.
#[test]
fn a_destructive_command_without_a_letter_is_chosen_from_the_menu() {
    let destructive = |id: &str, shortcut| ItemCommand {
        destructive: true,
        ..command_on(id, shortcut)
    };
    let lettered = vec![destructive("shred", Some(letter('d')))];
    let problem = match plain_files().with_item_commands("files", lettered) {
        Err(DocumentError::InvalidShortcut { problem, .. }) => Some(problem),
        _ => None,
    };
    assert_eq!(problem, Some(ShortcutProblem::BareDestructive));
    let commands = vec![
        destructive("trash", Some(DELETE)),
        destructive("shred", None),
    ];
    let doc = plain_files().with_item_commands("files", commands).unwrap();
    let mut c = opened(&doc);
    key(&mut c, &doc, DocumentKey::Bottom);
    let text = draw(&mut c, &doc);
    assert!(text.contains("> SHRED"), "{text}");
    let chosen = key(&mut c, &doc, DocumentKey::Activate);
    assert_eq!(chosen, on("a", host("shred")));
    // Delete gives the other, as its entry does.
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Next);
    draw(&mut c, &doc);
    let pressed = key(&mut c, &doc, DocumentKey::Shortcut(DELETE));
    assert_eq!(pressed, on("a", host("trash")));
}

/// The activation of the row `item` on the revision `revision`.
fn activates(item: &str, revision: Option<u64>) -> Outcome {
    Outcome::Intent(ItemIntent {
        screen_id: "files".into(),
        revision,
        widget: "files".into(),
        action: ItemAction::Activate(item.into()),
    })
}

/// MUI-068 CM-10, MUI-061 IA-15: without a keyboard protocol a held Enter's
/// repeats are presses. Once an entry is chosen, Enter on the row under
/// the menu and every shortcut give nothing on that revision, drawn again
/// or not; a new revision, once drawn, re-arms them.
#[test]
fn enter_after_a_choice_waits_for_a_new_revision() {
    let one = files().with_revision(1);
    let mut c = opened(&one);
    let copy = CommandName::Standard(StandardCommand::Copy);
    let item = CommandTarget::Item("a".into());
    let chosen = intent(item, copy, Some(1));
    assert_eq!(key(&mut c, &one, DocumentKey::Activate), chosen);
    assert_eq!(c.menu_target(), None);
    let repeated = key(&mut c, &one, DocumentKey::Activate);
    assert_eq!(repeated, Outcome::Continue);
    let shortcut = key(&mut c, &one, DocumentKey::Shortcut(f(2)));
    assert_eq!(shortcut, Outcome::Continue);
    draw(&mut c, &one);
    let repeated = key(&mut c, &one, DocumentKey::Activate);
    assert_eq!(repeated, Outcome::Continue);
    // The host's answer: Enter acts again once it is drawn.
    let two = files().with_revision(2);
    draw(&mut c, &two);
    let activated = key(&mut c, &two, DocumentKey::Activate);
    assert_eq!(activated, activates("a", Some(2)));
}

/// CM-10 without revisions: another document of the screen, drawn,
/// re-arms Enter; the same one drawn again does not.
#[test]
fn without_revisions_another_document_drawn_re_arms_enter() {
    let doc = files();
    let mut c = opened(&doc);
    let copy = CommandName::Standard(StandardCommand::Copy);
    assert_eq!(key(&mut c, &doc, DocumentKey::Activate), on("a", copy));
    draw(&mut c, &doc);
    let repeated = key(&mut c, &doc, DocumentKey::Activate);
    assert_eq!(repeated, Outcome::Continue);
    let commands = vec![command_on("rename", Some(f(2)))];
    let after = plain_files().with_item_commands("files", commands).unwrap();
    draw(&mut c, &after);
    let activated = key(&mut c, &after, DocumentKey::Activate);
    assert_eq!(activated, activates("a", None));
}

/// CM-10: where no entry was chosen, Enter is unaffected: a menu opened
/// and closed leaves Enter on the row as it was.
#[test]
fn enter_is_unaffected_where_no_entry_was_chosen() {
    let doc = files().with_revision(1);
    let mut c = opened(&doc);
    assert_eq!(key(&mut c, &doc, DocumentKey::Cancel), Outcome::Continue);
    let activated = key(&mut c, &doc, DocumentKey::Activate);
    assert_eq!(activated, activates("a", Some(1)));
}

/// MUI-068 MK-05a, MK-06: no menu on a screen holding a secret entry, which
/// declares no command, or a slot, whose commands never act.
#[test]
fn no_menu_on_a_secret_screen_or_with_a_slot() {
    let secret_entry = Widget::SecretEntry {
        id: "passphrase".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let secret = screen(vec![table("files", &["a"]), secret_entry]);
    let commands = vec![command_on("rename", None)];
    assert!(secret.with_item_commands("files", commands).is_err());
    let slot = Widget::Slot { id: "key".into() };
    let private = screen(vec![table("files", &["a"]), slot])
        .with_item_commands("files", vec![command_on("rename", None)])
        .unwrap();
    assert!(!has_menus(&private));
    assert!(menu_entries(&private, "files", "a").is_empty());
    let mut c = DocumentController::new(&private);
    key(&mut c, &private, DocumentKey::Menu);
    assert_eq!(c.menu_target(), None);
}

/// MUI-068 MK-12, MK-19: an entry's hint goes through the check that
/// routes its key: Shift+B, which Caps Lock makes `b`, the TUI's Page Up,
/// has none and never acts, and Shift+R keeps its own.
#[test]
fn a_shift_scroll_letter_has_no_hint_in_the_menu() {
    let commands = vec![
        command_on("back", Some(letter('b').with_shift())),
        command_on("refresh", Some(letter('r').with_shift())),
    ];
    let doc = plain_files().with_item_commands("files", commands).unwrap();
    for input in [KeyInput::Legacy, KeyInput::LegacyXterm] {
        let mut c = opened(&doc);
        c.set_key_input(input);
        let text = draw(&mut c, &doc);
        let row = |needle: &str| text.lines().nth(line_of(&text, needle)).unwrap();
        assert!(!row("> BACK").contains("Shift+B"), "{text}");
        assert!(row("REFRESH").contains("Shift+R"), "{text}");
        assert!(!c.receivable(&letter('b').with_shift()));
        key(&mut c, &doc, DocumentKey::Cancel);
        let shift_b = DocumentKey::Shortcut(letter('b').with_shift());
        assert_eq!(key(&mut c, &doc, shift_b), Outcome::Continue);
    }
}

/// MUI-068 CM-07: a menu whose entries are all disabled opens, and Enter
/// chooses nothing.
#[test]
fn a_disabled_entry_is_never_chosen() {
    let share = ItemCommand {
        enabled: false,
        ..command_on("share", None)
    };
    let doc = plain_files()
        .with_item_commands("files", vec![share])
        .unwrap();
    let mut c = opened(&doc);
    let text = draw(&mut c, &doc);
    assert!(text.contains("  SHARE [unavailable]"), "{text}");
    for k in [
        DocumentKey::Next,
        DocumentKey::Bottom,
        DocumentKey::Activate,
    ] {
        assert_eq!(key(&mut c, &doc, k), Outcome::Continue);
    }
    assert_eq!(c.menu_target(), Some(("files", "a")));
}

/// MUI-068 CM-09, CM-11, CM-12, CM-17: Escape and Tab close the menu and
/// give nothing, never the screen's Cancel; Ctrl+C closes it and is still
/// Interrupt; the focus stays on the row; keys under the menu do nothing.
#[test]
fn escape_closes_the_menu_and_keys_under_it_do_nothing() {
    let doc = files();
    let mut c = opened(&doc);
    let offset = c.offset();
    for k in [
        DocumentKey::Left,
        DocumentKey::Right,
        DocumentKey::SortNext,
        DocumentKey::PageDown,
        DocumentKey::LineDown,
        DocumentKey::Back,
        DocumentKey::Shortcut(f(2)),
        DocumentKey::Shortcut(letter('o')),
        DocumentKey::Edit(TextEdit::Insert("x".into())),
        DocumentKey::Menu,
    ] {
        let outcome = key(&mut c, &doc, k.clone());
        assert_eq!(outcome, Outcome::Continue, "{k:?}");
    }
    assert_eq!(c.menu_target(), Some(("files", "a")));
    assert_eq!(c.focused_item(), Some(("files", "a")));
    assert_eq!(c.offset(), offset);
    for close in [
        DocumentKey::Cancel,
        DocumentKey::NextZone,
        DocumentKey::PreviousZone,
    ] {
        key(&mut c, &doc, DocumentKey::Menu);
        assert_eq!(c.menu_target(), Some(("files", "a")));
        assert_eq!(key(&mut c, &doc, close), Outcome::Continue);
        assert_eq!(c.menu_target(), None);
        assert_eq!(c.focused_item(), Some(("files", "a")));
    }
    key(&mut c, &doc, DocumentKey::Menu);
    let interrupt = key(&mut c, &doc, DocumentKey::Interrupt);
    assert_eq!(interrupt, Outcome::Interrupt);
    assert_eq!(c.menu_target(), None);
    // One Escape leaves one level: the next is the screen's.
    assert_eq!(key(&mut c, &doc, DocumentKey::Cancel), Outcome::Cancel);
}

/// MUI-068 CM-13, CM-13a: a revision with the same row and entries keeps
/// the menu, whose entry acts only once a frame of that revision has shown
/// it, on that revision; any other closes it, gives nothing for the key
/// that came with it, and says so once.
#[test]
fn a_revision_keeps_the_menu_only_with_the_same_entries() {
    let one = files().with_revision(1);
    let mut c = opened(&one);
    let two = files().with_revision(2);
    assert_eq!(key(&mut c, &two, DocumentKey::Activate), Outcome::Continue);
    assert_eq!(c.menu_target(), Some(("files", "a")));
    draw(&mut c, &two);
    let copy = CommandName::Standard(StandardCommand::Copy);
    let item = CommandTarget::Item("a".into());
    let on_two = intent(item, copy, Some(2));
    assert_eq!(key(&mut c, &two, DocumentKey::Activate), on_two);
    // RENAME disabled in revision 3: the menu closes.
    key(&mut c, &two, DocumentKey::Menu);
    draw(&mut c, &two);
    let rename = ItemCommand {
        enabled: false,
        ..command_on("rename", Some(f(2)))
    };
    let three = plain_files()
        .with_item_commands("files", vec![rename])
        .unwrap()
        .with_revision(3);
    let late = key(&mut c, &three, DocumentKey::Activate);
    assert_eq!(late, Outcome::Continue);
    assert_eq!(c.menu_target(), None);
    assert_eq!(c.focused_item(), Some(("files", "a")));
    let text = draw(&mut c, &three);
    assert!(text.contains("Menu closed: the screen changed"), "{text}");
    let text = draw(&mut c, &three);
    assert!(!text.contains("Menu closed"), "{text}");
    // A revision without the row closes it too.
    key(&mut c, &three, DocumentKey::Menu);
    draw(&mut c, &three);
    let gone = screen(vec![table("files", &["..", "b"]), choice("close")])
        .with_item_commands("files", vec![command_on("rename", None)])
        .unwrap()
        .with_revision(4);
    key(&mut c, &gone, DocumentKey::Next);
    assert_eq!(c.menu_target(), None);
}

/// MUI-068 CM-15: the lines the box spans are cleared across the frame:
/// under the box and beside it, no part of a row under it shows, such as
/// the tail of the action's hint `[Ctrl+R]`.
#[test]
fn no_text_of_the_rows_under_the_box_shows_beside_it() {
    let doc = files()
        .with_shortcut("reload", letter('r').with_primary())
        .unwrap();
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Next);
    let before = draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Menu);
    let text = draw(&mut c, &doc);
    let cells: Vec<Vec<char>> = text.lines().map(|line| line.chars().collect()).collect();
    // The box: its top border above the title, down to its bottom corner.
    let top = line_of(&text, "> Copy") - 2;
    assert_eq!(cells[top][1], '\u{250c}', "{text}");
    let right = cells[top]
        .iter()
        .position(|&cell| cell == '\u{2510}')
        .unwrap();
    let corner = |y: &usize| cells[*y].get(1) == Some(&'\u{2514}');
    let bottom = (top + 1..cells.len()).find(corner).unwrap();
    // The box spans the action, its hint reaching past the box's edge.
    let before: Vec<&str> = before.lines().collect();
    let hinted = before[top..=bottom]
        .iter()
        .any(|line| line.contains("[Ctrl+R]"));
    assert!(hinted, "{before:?}\n{text}");
    for line in &cells[top..=bottom] {
        // Blank from the box's edge to the frame's border.
        let beside = &line[right + 1..line.len() - 1];
        assert!(beside.iter().all(|&cell| cell == ' '), "{text}");
        let line: String = line.iter().collect();
        assert!(!line.contains("RELOAD") && !line.contains("+R]"), "{text}");
    }
}

/// MUI-068 CM-12, IA-13: a menu closed leaves the screen drawn exactly as
/// before it opened, and a screen without commands draws as before.
#[test]
fn a_closed_menu_leaves_the_screen_as_it_was() {
    let doc = files();
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Next);
    let before = draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Menu);
    let open = draw(&mut c, &doc);
    assert_ne!(open, before);
    key(&mut c, &doc, DocumentKey::Cancel);
    assert_eq!(draw(&mut c, &doc), before);
}

/// MUI-068 CM-16: a menu taller than the page is paged around its focused
/// entry, the lines out of view marked; a small or empty area is refused,
/// never cut and never a panic.
#[test]
fn a_tall_menu_is_paged_and_a_small_area_is_safe() {
    let commands = (0..20)
        .map(|index| command_on(&format!("c{index:02}"), None))
        .collect();
    let doc = plain_files().with_item_commands("files", commands).unwrap();
    let mut c = opened(&doc);
    let text = draw_in(&mut c, &doc, 60, 12).unwrap();
    assert!(text.contains("> C00") && !text.contains("C19"), "{text}");
    assert!(text.contains(" v "), "{text}");
    key(&mut c, &doc, DocumentKey::Bottom);
    let text = draw_in(&mut c, &doc, 60, 12).unwrap();
    assert!(text.contains("> C19") && !text.contains("C00"), "{text}");
    assert!(text.contains(" ^ "), "{text}");
    // The page fits, its menu does not: refused.
    let small = draw_in(&mut c, &doc, 60, 5);
    assert_eq!(small, Err(RenderError::AreaTooSmall));
    // Smaller still, down to nothing: refused, never a panic.
    let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
    for (width, height) in [(0, 0), (1, 1), (3, 3), (10, 4)] {
        terminal
            .draw(|frame| {
                let area = Rect::new(0, 0, width, height);
                let labels = Labels::english();
                assert!(c.render(frame, area, &doc, &labels).is_err());
            })
            .unwrap();
    }
}

/// MUI-061 IA-13, condition 4: an item command's letter alone acts on the
/// row drawn focused, its hint drawn in the menu; never on a screen with
/// literal text (condition 3), where its hint is not drawn either.
#[test]
fn a_letter_alone_acts_on_an_item_command() {
    let doc = files();
    let mut c = DocumentController::new(&doc);
    draw(&mut c, &doc);
    key(&mut c, &doc, DocumentKey::Next);
    draw(&mut c, &doc);
    let open = key(&mut c, &doc, DocumentKey::Shortcut(letter('o')));
    assert_eq!(open, on("a", host("open")));
    let literal = files().with_literal("files").unwrap();
    let mut c = opened(&literal);
    let text = draw(&mut c, &literal);
    let row = text.lines().nth(line_of(&text, "OPEN")).unwrap();
    assert!(!row.contains("o\u{2502}"), "{text}");
    key(&mut c, &literal, DocumentKey::Cancel);
    let open = key(&mut c, &literal, DocumentKey::Shortcut(letter('o')));
    assert_eq!(open, Outcome::Continue);
}

#[cfg(feature = "crossterm")]
mod decoding {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    const CONTROL: KeyModifiers = KeyModifiers::CONTROL;

    fn decode(
        c: &DocumentController,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<DocumentKey> {
        c.decode_key(&KeyEvent::new(code, modifiers))
    }

    /// MUI-068 CM-03: F10, Shift+F10 and the Menu key open the menu on a
    /// list of a screen with commands; elsewhere they decode as before.
    #[test]
    fn f10_shift_f10_and_the_menu_key_open_the_menu() {
        let doc = files();
        let mut c = DocumentController::new(&doc);
        let menu = Some(DocumentKey::Menu);
        assert_eq!(decode(&c, KeyCode::F(10), NONE), menu);
        assert_eq!(decode(&c, KeyCode::F(10), SHIFT), menu);
        assert_eq!(decode(&c, KeyCode::Menu, NONE), menu);
        assert_eq!(decode(&c, KeyCode::F(10), CONTROL), None);
        let mut release = KeyEvent::new(KeyCode::F(10), NONE);
        release.kind = KeyEventKind::Release;
        assert_eq!(c.decode_key(&release), None);
        // On the choices, and on a screen without commands, as before.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        let event = KeyEvent::new(KeyCode::F(10), NONE);
        assert_eq!(c.decode_key(&event), decode_key(&event));
        let plain = plain_files();
        let c = DocumentController::new(&plain);
        assert_eq!(c.decode_key(&event), decode_key(&event));
    }

    /// MUI-068 CM-09, CM-10: in the menu, the arrows, Home, End, Enter,
    /// Escape and Tab; no printable key, no shortcut, no repeated Enter.
    #[test]
    fn in_the_menu_only_its_keys_are_decoded() {
        let doc = files();
        let c = opened(&doc);
        assert_eq!(decode(&c, KeyCode::Up, NONE), Some(DocumentKey::Previous));
        assert_eq!(decode(&c, KeyCode::Down, NONE), Some(DocumentKey::Next));
        assert_eq!(decode(&c, KeyCode::Home, NONE), Some(DocumentKey::Top));
        assert_eq!(decode(&c, KeyCode::End, NONE), Some(DocumentKey::Bottom));
        let enter = decode(&c, KeyCode::Enter, NONE);
        assert_eq!(enter, Some(DocumentKey::Activate));
        assert_eq!(decode(&c, KeyCode::Esc, NONE), Some(DocumentKey::Cancel));
        assert_eq!(decode(&c, KeyCode::Tab, NONE), Some(DocumentKey::NextZone));
        let interrupt = decode(&c, KeyCode::Char('c'), CONTROL);
        assert_eq!(interrupt, Some(DocumentKey::Interrupt));
        let mut repeat = KeyEvent::new(KeyCode::Enter, NONE);
        repeat.kind = KeyEventKind::Repeat;
        assert_eq!(c.decode_key(&repeat), None);
        for (code, modifiers) in [
            (KeyCode::Char('o'), NONE),
            (KeyCode::Char('j'), NONE),
            (KeyCode::Char('g'), NONE),
            (KeyCode::Char(' '), NONE),
            (KeyCode::Char('1'), NONE),
            (KeyCode::F(2), NONE),
            (KeyCode::F(10), NONE),
            (KeyCode::Delete, NONE),
            (KeyCode::PageDown, NONE),
            (KeyCode::Char('v'), CONTROL),
        ] {
            assert_eq!(decode(&c, code, modifiers), None, "{code:?}");
        }
    }
}
