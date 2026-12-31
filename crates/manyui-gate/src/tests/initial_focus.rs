// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The initial focus through the gate (MUI-075 IF-11 to IF-14, IF-19,
//! IF-31), with [`Fake`] focusing the mark when it is built, as a
//! renderer's controller does.
use super::*;

/// Screen `screen`, revision `revision`, its initial focus on `mark`.
fn marked(screen: &str, revision: u64, mark: Option<&str>) -> Document {
    let document = document_on(screen, &["a", "b", "c"]).with_revision(revision);
    match mark {
        Some(id) => document.with_initial_focus(id).unwrap(),
        None => document,
    }
}

fn present(gate: &mut Gate) {
    let token = draw(gate);
    gate.presented(token).unwrap();
}

/// IF-11: a new screen with the mark starts on it: the gate's first
/// document, and a document with another screen ID.
#[test]
fn a_new_screen_starts_on_the_mark() {
    let gate = Gate::new(marked("browser-1", 1, Some("b"))).unwrap();
    assert_eq!(gate.focused_choice(), Some("b"));
    let mut gate = presented();
    assert_eq!(gate.focused_choice(), Some("a"));
    gate.replace_document(marked("browser-2", 1, Some("c")));
    assert_eq!(gate.focused_choice(), Some("c"));
    // Without the mark, the renderer's own first focus, as before.
    gate.replace_document(marked("browser-3", 1, None));
    assert_eq!(gate.focused_choice(), Some("a"));
}

/// IF-12: a revision of the screen on display, with the mark changed,
/// removed, or kept, never moves the focus.
#[test]
fn a_revision_never_moves_the_focus_to_the_mark() {
    let mut gate = Gate::new(marked("browser", 1, Some("a"))).unwrap();
    present(&mut gate);
    assert_eq!(gate.handle(Key::Next), Ok(Outcome::Continue));
    assert_eq!(gate.focused_choice(), Some("b"));
    for (revision, mark) in [(2, Some("c")), (3, None), (4, Some("a"))] {
        gate.replace_document(marked("browser", revision, mark));
        assert_eq!(gate.focused_choice(), Some("b"), "{revision}");
        present(&mut gate);
    }
    // Nor with the host's focus on the same screen: `None` keeps its
    // meaning there, no choice.
    gate.replace_document_focused(marked("browser", 5, Some("c")), None)
        .unwrap();
    assert_eq!(gate.focused_choice(), None);
}

/// IF-12, IF-14: a gate built again on the same screen, with a focused
/// choice other than the mark, takes that choice; without one, it starts
/// again from the mark.
#[test]
fn a_gate_rebuilt_on_the_same_screen_takes_the_host_focus() {
    let document = marked("browser", 7, Some("a"));
    let gate = Gate::new_focused(document.clone(), Some("c")).unwrap();
    assert_eq!(gate.focused_choice(), Some("c"));
    let gate = Gate::new_focused(document, None).unwrap();
    assert_eq!(gate.focused_choice(), Some("a"));
}

/// IF-14: `None` is no choice from the host: it leaves the mark on a
/// marked document, and focuses no choice on an unmarked one, as before;
/// `Some(id)` wins over the mark, and is checked as before.
#[test]
fn none_leaves_the_mark_and_some_wins_over_it() {
    let gate = Gate::new_focused(marked("s", 1, Some("b")), None).unwrap();
    assert_eq!(gate.focused_choice(), Some("b"));
    let gate = Gate::new_focused(marked("s", 1, None), None).unwrap();
    assert_eq!(gate.focused_choice(), None);
    let gate = Gate::new_focused(marked("s", 1, Some("b")), Some("c")).unwrap();
    assert_eq!(gate.focused_choice(), Some("c"));
    assert_eq!(
        Gate::new_focused(marked("s", 1, Some("b")), Some("z")).err(),
        Some(GateError::UnknownChoice)
    );
    // Replacing with another screen, with and without the cause.
    let mut gate = presented();
    gate.replace_document_focused(marked("t", 1, Some("c")), None)
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("c"));
    gate.replace_document_focused_by(marked("u", 1, Some("c")), None, FocusCause::Person)
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("c"));
    gate.replace_document_focused(marked("v", 1, None), None)
        .unwrap();
    assert_eq!(gate.focused_choice(), None);
    gate.replace_document_focused(marked("w", 1, Some("c")), Some("a"))
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("a"));
    assert_eq!(
        gate.replace_document_focused(marked("x", 1, Some("c")), Some("z")),
        Err(GateError::UnknownChoice)
    );
}

/// IF-19: arriving on the mark gives nothing, and Enter acts on it only
/// once a frame showing it is presented.
#[test]
fn enter_acts_on_the_mark_only_once_presented() {
    let mut gate = presented();
    gate.replace_document(marked("browser", 1, Some("b")));
    assert_eq!(gate.handle(Key::Activate), Err(GateError::NotOnScreen));
    // Drawn but not yet presented.
    let token = draw(&mut gate);
    assert_eq!(gate.handle(Key::Activate), Err(GateError::NotOnScreen));
    gate.presented(token).unwrap();
    assert_eq!(
        gate.handle(Key::Activate),
        Ok(Outcome::Activate("b".into()))
    );
    // A new gate on a marked screen is closed until its first frame.
    let mut gate = Gate::new(marked("browser", 1, Some("c"))).unwrap();
    assert_eq!(gate.handle(Key::Activate), Err(GateError::NotOnScreen));
    present(&mut gate);
    assert_eq!(
        gate.handle(Key::Activate),
        Ok(Outcome::Activate("c".into()))
    );
}
