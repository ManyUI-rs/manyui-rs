//! Keys act only on the frame actually on screen (MUI-029): a CPU draw is
//! not an acknowledgement, and a late or foreign acknowledgement never
//! restores older state (an AI agent's reviews of 2f107b1 and 347c85e).

use manyui_cells::{
    CellFont, CellIssue, CellRenderer, ControllerGate, DrawError, FrameToken, GateError, Palette,
    PublicImage, PublicPixels, Rgb, TargetError, TerminusSize,
};
use manyui_core::{Align, Choice, Column, Document, ItemAction, Labels, TableRow, Widget};
use manyui_tui::{DocumentController, DocumentKey, Outcome, Presentation};

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 768;
const ROWS: usize = 60;

/// A table taller than one page; the last row's text is `last`.
fn table(last: &str) -> Document {
    let rows = (0..ROWS)
        .map(|index| TableRow {
            id: format!("row-{index}"),
            cells: vec![if index == ROWS - 1 {
                last.to_owned()
            } else {
                format!("Fichier {index}")
            }],
        })
        .collect();
    Document::new(
        "files".into(),
        "Fichiers".into(),
        Widget::Table {
            id: "table".into(),
            columns: vec![Column {
                header: "Nom".into(),
                align: Align::Start,
            }],
            sort: None,
            rows,
            window: None,
            focused: None,
        },
    )
    .unwrap()
}

fn choices(title: &str) -> Document {
    let choice = |id: &str| {
        Widget::Choice(Choice {
            id: id.into(),
            label: id.to_uppercase(),
            enabled: true,
        })
    };
    Document::new(
        "pick".into(),
        title.into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: vec![choice("keep"), choice("erase")],
        },
    )
    .unwrap()
}

fn renderer() -> CellRenderer {
    let font = CellFont::terminus(TerminusSize::for_display(WIDTH, HEIGHT));
    CellRenderer::new(font, Palette::vga(), WIDTH, HEIGHT).unwrap()
}

fn image() -> PublicImage {
    PublicImage::new(WIDTH, HEIGHT, (WIDTH * HEIGHT) as usize).unwrap()
}

fn english() -> Presentation<'static> {
    Presentation::new(Labels::english())
}

/// A controller outside any gate, drawn in a terminal as the TUI would:
/// rendering marks its focus as shown.
fn bare_draw(bare: &mut DocumentController, doc: &Document) {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(85, 32)).unwrap();
    terminal
        .draw(|frame| {
            bare.render_with(frame, frame.area(), doc, &english())
                .unwrap();
        })
        .unwrap();
}

fn draw(renderer: &mut CellRenderer, gate: &mut ControllerGate) -> FrameToken {
    renderer.draw(gate, &english(), &mut image()).unwrap()
}

fn activates(outcome: &Result<Outcome, GateError>, item: &str) -> bool {
    matches!(outcome, Ok(Outcome::Intent(intent))
        if intent.action == ItemAction::Activate(item.to_owned()))
}

fn selects_choice(outcome: &Result<Outcome, GateError>, choice: &str) -> bool {
    matches!(outcome, Ok(Outcome::Select(select)) if select.choice_id == choice)
}

/// Present the first page, then move focus to the last, off-page row.
fn presented_then_moved(doc: &Document, renderer: &mut CellRenderer) -> ControllerGate {
    let mut gate = ControllerGate::new(doc.clone()).unwrap();
    assert_eq!(
        gate.handle(DocumentKey::Bottom),
        Err(GateError::NotOnScreen)
    );
    let first = draw(renderer, &mut gate);
    gate.presented(first).unwrap();
    assert_eq!(gate.page().unwrap().offset, 0);
    // Focus reaching a row is host state (Select), not an activation.
    let outcome = gate.handle(DocumentKey::Bottom).unwrap();
    assert!(
        matches!(&outcome, Outcome::Intent(intent)
            if intent.action == ItemAction::Select("row-59".into())),
        "{outcome:?}"
    );
    assert_eq!(gate.focused_item(), Some(("table", "row-59")));
    gate
}

#[test]
fn without_the_gate_activation_would_follow_the_layout() {
    // The hazard: render_with alone marks the new focus as shown.
    let doc = table("Fichier 59");
    let mut bare = DocumentController::new(&doc);
    bare_draw(&mut bare, &doc);
    bare.handle(&doc, DocumentKey::Bottom).unwrap();
    bare_draw(&mut bare, &doc);
    let outcome = bare
        .handle(&doc, DocumentKey::Activate)
        .map_err(|_| GateError::StaleScreen);
    assert!(activates(&outcome, "row-59"), "{outcome:?}");
}

#[test]
fn an_unsupported_glyph_on_the_new_page_authorizes_nothing() {
    // One Devanagari letter: one cell wide, no Terminus glyph.
    let doc = table("\u{928}");
    let mut renderer = renderer();
    let mut gate = presented_then_moved(&doc, &mut renderer);
    let mut target = image();
    let before = target.clone();
    let error = renderer
        .draw(&mut gate, &english(), &mut target)
        .unwrap_err();
    assert!(
        matches!(
            error,
            DrawError::Cell {
                issue: CellIssue::NoGlyph,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(target, before);
    assert!(!activates(&gate.handle(DocumentKey::Activate), "row-59"));
}

/// A target that refuses every rectangle after `budget` of them.
struct Failing {
    image: PublicImage,
    budget: usize,
}

impl PublicPixels for Failing {
    fn size(&self) -> (u32, u32) {
        self.image.size()
    }
    fn fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, c: Rgb) -> Result<(), TargetError> {
        if self.budget == 0 {
            return Err(TargetError);
        }
        self.budget -= 1;
        self.image.fill_rect(x, y, w, h, c)
    }
}

#[test]
fn a_failing_target_authorizes_nothing() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = presented_then_moved(&doc, &mut renderer);
    let mut target = Failing {
        image: image(),
        budget: 100,
    };
    assert_eq!(
        renderer.draw(&mut gate, &english(), &mut target).err(),
        Some(DrawError::Target)
    );
    assert!(!activates(&gate.handle(DocumentKey::Activate), "row-59"));
}

#[test]
fn a_drawn_frame_authorizes_only_once_presented() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = presented_then_moved(&doc, &mut renderer);
    let token = draw(&mut renderer, &mut gate);
    // Drawn in a CPU buffer, not yet scanned out: still not activatable.
    // (No key is pressed here: an accepted one would discard the frame.)
    assert!(!gate.can_act());
    gate.presented(token).unwrap();
    assert!(
        gate.page().unwrap().offset > 0,
        "the last row is on a later page"
    );
    assert!(activates(&gate.handle(DocumentKey::Activate), "row-59"));
}

#[test]
fn a_key_while_in_flight_makes_the_late_acknowledgement_stale() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = presented_then_moved(&doc, &mut renderer);
    // Frame A shows row 59 focused, on the last page.
    let a = draw(&mut renderer, &mut gate);
    // State B: back to the top before A is acknowledged.
    gate.handle(DocumentKey::Top).unwrap();
    assert_eq!(gate.focused_item(), Some(("table", "row-0")));
    // A arrives late: refused, state B kept, and keys close because the
    // screen now shows A, which matches neither.
    assert_eq!(gate.presented(a), Err(GateError::StaleFrame));
    assert_eq!(gate.focused_item(), Some(("table", "row-0")));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    // A current frame reopens them, on what it shows.
    let c = draw(&mut renderer, &mut gate);
    gate.presented(c).unwrap();
    assert!(activates(&gate.handle(DocumentKey::Activate), "row-0"));
}

#[test]
fn only_the_latest_of_two_pending_frames_commits() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();

    // Acknowledged in order: the superseded one closes keys, the newer
    // one, drawn from the same state, commits and reopens them.
    let mut gate = presented_then_moved(&doc, &mut renderer);
    let a = draw(&mut renderer, &mut gate);
    let b = draw(&mut renderer, &mut gate);
    assert_eq!(gate.presented(a), Err(GateError::StaleFrame));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    gate.presented(b).unwrap();
    assert!(activates(&gate.handle(DocumentKey::Activate), "row-59"));

    // Acknowledged in reverse: the newer commits, the late older one
    // then closes keys again (it is what the screen shows last).
    let mut gate = presented_then_moved(&doc, &mut renderer);
    let a = draw(&mut renderer, &mut gate);
    let b = draw(&mut renderer, &mut gate);
    gate.presented(b).unwrap();
    assert!(gate.is_on_screen());
    assert_eq!(gate.presented(a), Err(GateError::StaleFrame));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
}

#[test]
fn a_loss_before_the_acknowledgement_discards_the_frame() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = presented_then_moved(&doc, &mut renderer);
    let a = draw(&mut renderer, &mut gate);
    // VT switch, seat or surface lost, then regained.
    gate.invalidate();
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    assert_eq!(gate.presented(a), Err(GateError::StaleFrame));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    let c = draw(&mut renderer, &mut gate);
    gate.presented(c).unwrap();
    assert!(activates(&gate.handle(DocumentKey::Activate), "row-59"));
}

#[test]
fn a_new_document_with_the_same_screen_id_discards_the_frame() {
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(choices("Avant")).unwrap();
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    let a = draw(&mut renderer, &mut gate);
    gate.replace_document(choices("Après"));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    assert_eq!(gate.presented(a), Err(GateError::StaleFrame));
    let c = draw(&mut renderer, &mut gate);
    gate.presented(c).unwrap();
    assert!(selects_choice(&gate.handle(DocumentKey::Activate), "keep"));
}

#[test]
fn a_token_from_another_gate_is_refused() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut one = ControllerGate::new(doc.clone()).unwrap();
    let mut two = ControllerGate::new(doc).unwrap();
    let token = draw(&mut renderer, &mut one);
    let _pending = draw(&mut renderer, &mut two);
    assert_eq!(two.presented(token), Err(GateError::StaleFrame));
    assert!(!two.is_on_screen());
}

#[test]
fn a_choice_focus_is_not_activated_unseen() {
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(choices("Disque")).unwrap();
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    assert_eq!(gate.focused_choice(), Some("keep"));
    // Focus moves to "erase"; no frame shows it yet.
    assert_eq!(gate.handle(DocumentKey::Next).unwrap(), Outcome::Continue);
    assert_eq!(gate.focused_choice(), Some("erase"));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    // Drawn but not acknowledged: still refused.
    let token = draw(&mut renderer, &mut gate);
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    // That refusal discarded nothing (no key was applied): the frame
    // still commits, and then "erase" may be chosen.
    gate.presented(token).unwrap();
    assert!(selects_choice(&gate.handle(DocumentKey::Activate), "erase"));
}

/// Two short tables, A then B, on one page.
fn two_tables() -> Document {
    let table = |id: &str, rows: usize| Widget::Table {
        id: id.into(),
        columns: vec![Column {
            header: "Nom".into(),
            align: Align::Start,
        }],
        sort: None,
        rows: (0..rows)
            .map(|index| TableRow {
                id: format!("{id}-{index}"),
                cells: vec![format!("{id} {index}")],
            })
            .collect(),
        window: None,
        focused: None,
    };
    Document::new(
        "zones".into(),
        "Zones".into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: vec![table("a", 3), table("b", 3)],
        },
    )
    .unwrap()
}

/// A shown with focus, then B shown with focus: each table's `seen`
/// holds its own row from its own frame.
fn a_then_b_presented(renderer: &mut CellRenderer) -> ControllerGate {
    let mut gate = ControllerGate::new(two_tables()).unwrap();
    let first = draw(renderer, &mut gate);
    gate.presented(first).unwrap();
    assert_eq!(gate.focused_item(), Some(("a", "a-0")));
    gate.handle(DocumentKey::NextZone).unwrap();
    assert_eq!(gate.focused_item(), Some(("b", "b-0")));
    let second = draw(renderer, &mut gate);
    gate.presented(second).unwrap();
    gate
}

#[test]
fn without_the_gate_an_older_zone_frame_would_authorize() {
    // The hazard: back in A without a new frame, A's `seen` from the
    // first frame still lets a bare controller activate a-0.
    let doc = two_tables();
    let mut bare = DocumentController::new(&doc);
    bare_draw(&mut bare, &doc);
    bare.handle(&doc, DocumentKey::NextZone).unwrap();
    bare_draw(&mut bare, &doc);
    bare.handle(&doc, DocumentKey::PreviousZone).unwrap();
    assert_eq!(bare.focused_item(), Some(("a", "a-0")));
    let outcome = bare
        .handle(&doc, DocumentKey::Activate)
        .map_err(|_| GateError::StaleScreen);
    assert!(activates(&outcome, "a-0"), "{outcome:?}");
}

#[test]
fn a_zone_reached_without_a_frame_is_not_activated() {
    let mut renderer = renderer();
    let mut gate = a_then_b_presented(&mut renderer);
    // The screen shows focus in B. Back to A, no frame drawn.
    gate.handle(DocumentKey::PreviousZone).unwrap();
    assert_eq!(gate.focused_item(), Some(("a", "a-0")));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    // Nothing was applied: still in A, and a frame showing it allows it.
    assert_eq!(gate.focused_item(), Some(("a", "a-0")));
    let frame = draw(&mut renderer, &mut gate);
    gate.presented(frame).unwrap();
    assert!(activates(&gate.handle(DocumentKey::Activate), "a-0"));
}

#[test]
fn a_round_trip_between_zones_without_a_frame_is_not_activated() {
    let mut renderer = renderer();
    let mut gate = a_then_b_presented(&mut renderer);
    // B → A → B: focus is back where the screen shows it, but keys were
    // accepted since that frame, so the gate does not guess.
    gate.handle(DocumentKey::PreviousZone).unwrap();
    gate.handle(DocumentKey::NextZone).unwrap();
    assert_eq!(gate.focused_item(), Some(("b", "b-0")));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    let frame = draw(&mut renderer, &mut gate);
    gate.presented(frame).unwrap();
    assert!(activates(&gate.handle(DocumentKey::Activate), "b-0"));
}

#[test]
fn a_page_turned_without_a_frame_is_not_activated() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(doc).unwrap();
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    gate.handle(DocumentKey::PageDown).unwrap();
    let focused = gate.focused_item().unwrap().1.to_owned();
    assert_ne!(focused, "row-0");
    // The row's own `seen` already withholds it (no action, Continue).
    assert!(!activates(&gate.handle(DocumentKey::Activate), &focused));
    // Back up to row-0, which the first frame showed and its `seen`
    // still names: the bare controller would act; the gate refuses.
    gate.handle(DocumentKey::PageUp).unwrap();
    assert_eq!(gate.focused_item(), Some(("table", "row-0")));
    let doc = table("Fichier 59");
    let mut bare = DocumentController::new(&doc);
    bare_draw(&mut bare, &doc);
    bare.handle(&doc, DocumentKey::PageDown).unwrap();
    bare.handle(&doc, DocumentKey::PageUp).unwrap();
    let bare_outcome = bare
        .handle(&doc, DocumentKey::Activate)
        .map_err(|_| GateError::StaleScreen);
    assert!(activates(&bare_outcome, "row-0"), "{bare_outcome:?}");
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    let frame = draw(&mut renderer, &mut gate);
    gate.presented(frame).unwrap();
    let now = gate.focused_item().unwrap().1.to_owned();
    assert!(activates(&gate.handle(DocumentKey::Activate), &now));
}

#[test]
fn a_second_action_waits_for_the_frame_of_the_first() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(doc).unwrap();
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    assert!(activates(&gate.handle(DocumentKey::Activate), "row-0"));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
}

/// A command given by a shortcut is an action (MUI-068 MK-03, IA-15): only
/// on the presented frame, and never twice before the next one. The
/// controller itself gives one shortcut outcome per revision, so a held
/// key gives nothing more, even on a new frame of the same revision.
#[test]
fn a_shortcut_acts_only_on_the_presented_frame() {
    use manyui_core::{CommandName, CommandTarget, ItemCommand, Shortcut, ShortcutKey};
    let f2 = Shortcut::new(ShortcutKey::F(2));
    let rename = ItemCommand {
        shortcut: Some(f2),
        ..ItemCommand::new("rename", "Renommer")
    };
    let doc = table("Fichier 59")
        .with_item_commands("table", vec![rename])
        .unwrap();
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(doc).unwrap();
    assert_eq!(
        gate.handle(DocumentKey::Shortcut(f2)),
        Err(GateError::NotOnScreen)
    );
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    let outcome = gate.handle(DocumentKey::Shortcut(f2));
    assert!(
        matches!(&outcome, Ok(Outcome::Command(intent))
            if intent.target == CommandTarget::Item("row-0".into())
                && intent.command == CommandName::Host("rename".into())),
        "{outcome:?}"
    );
    // Pressed again, or repeated: nothing, accepted as navigation; and the
    // gate refuses another action before the next frame.
    let again = gate.handle(DocumentKey::Shortcut(f2));
    assert_eq!(again, Ok(Outcome::Continue));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    // A new frame of the same document: still nothing (IA-15).
    let second = draw(&mut renderer, &mut gate);
    gate.presented(second).unwrap();
    let again = gate.handle(DocumentKey::Shortcut(f2));
    assert_eq!(again, Ok(Outcome::Continue));
    // Ctrl+C is Interrupt in any state (SC-07).
    let interrupt = gate.handle(DocumentKey::Interrupt);
    assert_eq!(interrupt, Ok(Outcome::Interrupt));
    // The host's answer, a new revision, once presented: one command again.
    let answer = gate.document().clone().with_revision(1);
    gate.replace_document(answer);
    let third = draw(&mut renderer, &mut gate);
    gate.presented(third).unwrap();
    let outcome = gate.handle(DocumentKey::Shortcut(f2));
    assert!(
        matches!(&outcome, Ok(Outcome::Command(intent)) if intent.revision == Some(1)),
        "{outcome:?}"
    );
}

/// MUI-068 CM-10: a row menu's entry acts only on a presented frame that
/// shows the menu with that entry focused, and with no key since.
#[test]
fn a_menu_entry_acts_only_on_the_presented_frame_showing_it() {
    use manyui_core::{CommandName, CommandTarget, ItemCommand};
    let rename = ItemCommand::new("rename", "Renommer");
    let doc = table("Fichier 59")
        .with_item_commands("table", vec![rename])
        .unwrap();
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(doc).unwrap();
    assert_eq!(gate.handle(DocumentKey::Menu), Err(GateError::NotOnScreen));
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    // Opening is navigation, and Enter before a frame shows the menu
    // chooses nothing.
    assert_eq!(gate.handle(DocumentKey::Menu), Ok(Outcome::Continue));
    assert_eq!(gate.handle(DocumentKey::Activate), Ok(Outcome::Continue));
    let shown = draw(&mut renderer, &mut gate);
    gate.presented(shown).unwrap();
    // A key since the frame: refused.
    assert_eq!(gate.handle(DocumentKey::Next), Ok(Outcome::Continue));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    let again = draw(&mut renderer, &mut gate);
    gate.presented(again).unwrap();
    let outcome = gate.handle(DocumentKey::Activate);
    assert!(
        matches!(&outcome, Ok(Outcome::Command(intent))
            if intent.target == CommandTarget::Item("row-0".into())
                && intent.command == CommandName::Host("rename".into())),
        "{outcome:?}"
    );
    // Chosen, the menu is closed: Escape is the screen's again.
    let again = draw(&mut renderer, &mut gate);
    gate.presented(again).unwrap();
    assert_eq!(gate.handle(DocumentKey::Cancel), Ok(Outcome::Cancel));
}

#[test]
fn a_draw_that_fails_while_writing_discards_the_pending_frame() {
    let doc = table("Fichier 59");
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(doc).unwrap();
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    assert!(gate.can_act());
    let a = draw(&mut renderer, &mut gate);
    // A second draw fails after some writes: the target's pixels are no
    // longer A's, so A can never be committed.
    let mut target = Failing {
        image: image(),
        budget: 10,
    };
    assert_eq!(
        renderer.draw(&mut gate, &english(), &mut target).err(),
        Some(DrawError::Target)
    );
    assert_eq!(gate.presented(a), Err(GateError::StaleFrame));
    assert!(!gate.can_act());
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
}

#[test]
fn a_draw_refused_before_writing_keeps_the_pending_frame() {
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(table("Fichier 59")).unwrap();
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    let a = draw(&mut renderer, &mut gate);
    // Same state, smaller target: refused before any write.
    let mut small = PublicImage::new(800, 600, 1 << 20).unwrap();
    assert_eq!(
        renderer.draw(&mut gate, &english(), &mut small).err(),
        Some(DrawError::TargetResized)
    );
    gate.presented(a).unwrap();
    assert!(gate.can_act());
}

#[test]
fn on_screen_is_not_permission_to_act() {
    let mut renderer = renderer();
    let mut gate = ControllerGate::new(table("Fichier 59")).unwrap();
    assert!(!gate.can_act());
    let first = draw(&mut renderer, &mut gate);
    gate.presented(first).unwrap();
    assert!(gate.is_on_screen() && gate.can_act());
    gate.handle(DocumentKey::LineDown).unwrap();
    assert!(gate.is_on_screen());
    assert!(!gate.can_act());
}

fn pixels_of(renderer: &mut CellRenderer, gate: &mut ControllerGate) -> Vec<u32> {
    let mut target = image();
    drop(renderer.draw(gate, &english(), &mut target).unwrap());
    target.pixels().to_vec()
}

/// Installer keeps the list selection in its Session (KmsConsole, 2026-12-17):
/// the frame must show the host's choice, not the controller's first one.
#[test]
fn host_focus_is_the_drawn_and_selected_choice() {
    let doc = choices("Disque");
    let mut renderer = renderer();

    let mut by_key = ControllerGate::new(doc.clone()).unwrap();
    let token = draw(&mut renderer, &mut by_key);
    by_key.presented(token).unwrap();
    by_key.handle(DocumentKey::Next).unwrap();
    assert_eq!(by_key.focused_choice(), Some("erase"));
    let expected = pixels_of(&mut renderer, &mut by_key);

    let mut default = ControllerGate::new(doc.clone()).unwrap();
    assert_ne!(pixels_of(&mut renderer, &mut default), expected);

    let mut gate = ControllerGate::new_focused(doc.clone(), Some("erase")).unwrap();
    assert_eq!(gate.focused_choice(), Some("erase"));
    let mut target = image();
    let token = renderer.draw(&mut gate, &english(), &mut target).unwrap();
    assert_eq!(target.pixels(), &expected[..]);
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    gate.presented(token).unwrap();
    assert!(gate.can_act());
    assert!(selects_choice(&gate.handle(DocumentKey::Activate), "erase"));
}

#[test]
fn host_focus_on_replace_keeps_keys_closed_until_presented() {
    let doc = choices("Disque");
    let mut renderer = renderer();
    let mut gate = ControllerGate::new_focused(doc.clone(), Some("keep")).unwrap();
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();

    let pending = draw(&mut renderer, &mut gate);
    gate.replace_document_focused(doc.clone(), Some("erase"))
        .unwrap();
    assert_eq!(gate.presented(pending), Err(GateError::StaleFrame));
    assert_eq!(gate.focused_choice(), Some("erase"));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    assert!(selects_choice(&gate.handle(DocumentKey::Activate), "erase"));
}

#[test]
fn host_focus_on_an_unknown_or_disabled_choice_draws_nothing() {
    let doc = choices("Disque");
    let disabled = Document::new(
        "pick".into(),
        "Disque".into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: vec![
                Widget::Choice(Choice {
                    id: "keep".into(),
                    label: "KEEP".into(),
                    enabled: true,
                }),
                Widget::Choice(Choice {
                    id: "erase".into(),
                    label: "ERASE".into(),
                    enabled: false,
                }),
            ],
        },
    )
    .unwrap()
    .with_revision(2);
    assert_eq!(
        ControllerGate::new_focused(doc.clone(), Some("missing")).err(),
        Some(GateError::UnknownChoice)
    );
    assert_eq!(
        ControllerGate::new_focused(disabled.clone(), Some("erase")).err(),
        Some(GateError::UnknownChoice)
    );

    let mut renderer = renderer();
    let mut gate = ControllerGate::new_focused(doc.clone(), Some("keep")).unwrap();
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    assert_eq!(
        gate.replace_document_focused(disabled.clone(), Some("erase")),
        Err(GateError::UnknownChoice)
    );
    assert!(!gate.is_on_screen());
    let mut target = image();
    let before = target.pixels().to_vec();
    assert_eq!(
        renderer.draw(&mut gate, &english(), &mut target).err(),
        Some(DrawError::FocusRefused)
    );
    assert_eq!(target.pixels(), &before[..], "nothing written");
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::NotOnScreen)
    );
    assert_eq!(gate.handle(DocumentKey::Cancel), Ok(Outcome::Cancel));

    gate.replace_document_focused(disabled, Some("keep"))
        .unwrap();
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    assert!(selects_choice(&gate.handle(DocumentKey::Activate), "keep"));
}

#[test]
fn host_without_a_focused_choice_selects_nothing() {
    let mut renderer = renderer();
    let mut gate = ControllerGate::new_focused(choices("Disque"), None).unwrap();
    assert_eq!(gate.focused_choice(), None);
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    assert_eq!(gate.handle(DocumentKey::Activate), Ok(Outcome::Continue));
}

#[test]
fn host_without_a_focused_choice_reaches_the_choices_from_the_keyboard() {
    let mut renderer = renderer();
    let mut gate = ControllerGate::new_focused(choices("Disque"), None).unwrap();
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    // Down focuses the first choice (WCAG 2.1.1); Enter does not act on it
    // before a frame shows it.
    assert_eq!(gate.handle(DocumentKey::Next), Ok(Outcome::Continue));
    assert_eq!(gate.focused_choice(), Some("keep"));
    assert_eq!(
        gate.handle(DocumentKey::Activate),
        Err(GateError::UnseenFocus)
    );
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    assert!(selects_choice(&gate.handle(DocumentKey::Activate), "keep"));
    // Up focuses the last one.
    let mut gate = ControllerGate::new_focused(choices("Disque"), None).unwrap();
    let token = draw(&mut renderer, &mut gate);
    gate.presented(token).unwrap();
    assert_eq!(gate.handle(DocumentKey::Previous), Ok(Outcome::Continue));
    assert_eq!(gate.focused_choice(), Some("erase"));
}
