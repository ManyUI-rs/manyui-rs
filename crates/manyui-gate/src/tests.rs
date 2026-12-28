use super::*;
use manyui_core::{Choice, Widget};

/// Focus over the enabled choices of the root group, by index.
#[derive(Clone, Debug)]
struct Fake {
    screen: String,
    choices: Vec<String>,
    focus: Option<usize>,
    /// Set by a draw on its copy; visible only once that frame commits.
    laid_out: bool,
    /// The cause of the last host focus given with one.
    cause: Option<FocusCause>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Next,
    Top,
    Activate,
    Cancel,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    Continue,
    Activate(String),
    Cancel,
    /// An outcome the gate has no rule for: an action.
    Other,
}

fn enabled_choices(document: &Document) -> Vec<String> {
    let mut found = Vec::new();
    if let Widget::Group { children, .. } = document.root() {
        for child in children {
            if let Widget::Choice(choice) = child {
                if choice.enabled {
                    found.push(choice.id.clone());
                }
            }
        }
    }
    found
}

impl Controller for Fake {
    type Key = Key;
    type Outcome = Outcome;
    type Page = u32;

    fn new(document: &Document) -> Self {
        let choices = enabled_choices(document);
        // The initial focus first (MUI-075 IF-11), as a renderer does.
        let marked = document
            .initial_focus()
            .and_then(|id| choices.iter().position(|choice| choice == id));
        let focus = marked.or((!choices.is_empty()).then_some(0));
        Self {
            screen: document.screen_id().to_owned(),
            choices,
            focus,
            laid_out: false,
            cause: None,
        }
    }

    fn handle(&mut self, document: &Document, key: Key) -> Result<Outcome, StaleScreen> {
        if document.screen_id() != self.screen {
            return Err(StaleScreen);
        }
        Ok(match key {
            Key::Next => {
                self.focus = self
                    .focus
                    .map(|focus| (focus + 1).min(self.choices.len() - 1));
                Outcome::Continue
            }
            Key::Top => {
                self.focus = self.focus.map(|_| 0);
                Outcome::Continue
            }
            Key::Activate => match self.focused_choice() {
                Some(id) => Outcome::Activate(id.to_owned()),
                None => Outcome::Continue,
            },
            Key::Cancel => Outcome::Cancel,
            Key::Unknown => Outcome::Other,
        })
    }

    fn kind(outcome: &Outcome) -> KeyKind {
        match outcome {
            Outcome::Cancel => KeyKind::Exit,
            Outcome::Continue => KeyKind::Navigation,
            _ => KeyKind::Action,
        }
    }

    fn focused_item(&self) -> Option<(&str, &str)> {
        self.laid_out.then_some(("page", "laid out"))
    }

    fn focused_choice(&self) -> Option<&str> {
        self.focus.map(|focus| self.choices[focus].as_str())
    }

    fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusRefused> {
        let choices = enabled_choices(document);
        let focus = match id {
            None => None,
            Some(id) => Some(
                choices
                    .iter()
                    .position(|choice| choice == id)
                    .ok_or(FocusRefused)?,
            ),
        };
        self.screen = document.screen_id().to_owned();
        self.choices = choices;
        self.focus = focus;
        Ok(())
    }

    fn set_focused_choice_by(
        &mut self,
        document: &Document,
        id: Option<&str>,
        cause: FocusCause,
    ) -> Result<(), FocusRefused> {
        self.set_focused_choice(document, id)?;
        self.cause = Some(cause);
        Ok(())
    }
}

type Gate = ControllerGate<Fake>;

/// [`Fake`] without `set_focused_choice_by`: the trait's default.
#[derive(Clone, Debug)]
struct Plain(Fake);

impl Controller for Plain {
    type Key = Key;
    type Outcome = Outcome;
    type Page = u32;

    fn new(document: &Document) -> Self {
        Self(Fake::new(document))
    }

    fn handle(&mut self, document: &Document, key: Key) -> Result<Outcome, StaleScreen> {
        self.0.handle(document, key)
    }

    fn kind(outcome: &Outcome) -> KeyKind {
        Fake::kind(outcome)
    }

    fn focused_item(&self) -> Option<(&str, &str)> {
        self.0.focused_item()
    }

    fn focused_choice(&self) -> Option<&str> {
        self.0.focused_choice()
    }

    fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusRefused> {
        self.0.set_focused_choice(document, id)
    }
}

fn document_on(screen: &str, choices: &[&str]) -> Document {
    let choice = |id: &&str| {
        Widget::Choice(Choice {
            id: (*id).into(),
            label: (*id).into(),
            enabled: true,
        })
    };
    Document::new(
        screen.into(),
        "T".into(),
        Widget::Group {
            id: "root".into(),
            label: String::new(),
            children: choices.iter().map(choice).collect(),
        },
    )
    .unwrap()
}

fn document() -> Document {
    document_on("s", &["a", "b"])
}

/// Draw a frame without writing, laying it out on the copy.
fn draw(gate: &mut Gate) -> FrameToken {
    gate.draw(|draft| {
        draft.controller().laid_out = true;
        draft.before_writing();
        Ok::<_, ()>((7, ()))
    })
    .unwrap()
    .0
}

fn presented() -> Gate {
    let mut gate = Gate::new(document()).unwrap();
    let token = draw(&mut gate);
    gate.presented(token).unwrap();
    gate
}

#[test]
fn ids_never_wrap() {
    let counter = AtomicU32::new(u32::MAX - 1);
    assert_eq!(next_id(&counter), Some(u32::MAX - 1));
    assert_eq!(next_id(&counter), None);
    assert_eq!(next_id(&counter), None);
    assert_eq!(counter.load(Ordering::Relaxed), u32::MAX);
}

#[test]
fn exhausted_ids_refuse_every_later_gate() {
    let counter = AtomicU32::new(u32::MAX - 1);
    let mut last = Gate::counted(&counter, document()).unwrap();
    assert_eq!(last.id, u32::MAX - 1);
    for _ in 0..3 {
        assert!(matches!(
            Gate::counted(&counter, document()),
            Err(GateError::Exhausted)
        ));
    }
    // The gate made before exhaustion keeps working.
    let token = draw(&mut last);
    last.presented(token).unwrap();
    assert!(last.is_on_screen());
}

#[test]
fn keys_stay_closed_until_a_frame_is_presented() {
    let mut gate = Gate::new(document()).unwrap();
    assert!(!gate.is_on_screen());
    assert_eq!(gate.handle(Key::Next), Err(GateError::NotOnScreen));
    assert_eq!(gate.handle(Key::Activate), Err(GateError::NotOnScreen));
    let token = draw(&mut gate);
    // Drawn is not presented.
    assert_eq!(gate.handle(Key::Next), Err(GateError::NotOnScreen));
    gate.presented(token).unwrap();
    assert!(gate.can_act());
    assert_eq!(gate.page(), Some(7));
    assert_eq!(
        gate.handle(Key::Activate),
        Ok(Outcome::Activate("a".into()))
    );
}

#[test]
fn a_draft_commits_only_when_its_frame_is_presented() {
    let mut gate = Gate::new(document()).unwrap();
    let token = draw(&mut gate);
    assert_eq!(gate.focused_item(), None);
    assert_eq!(gate.page(), None);
    gate.presented(token).unwrap();
    assert_eq!(gate.focused_item(), Some(("page", "laid out")));
}

#[test]
fn an_action_after_a_key_needs_a_new_presented_frame() {
    let mut gate = presented();
    assert_eq!(gate.handle(Key::Next), Ok(Outcome::Continue));
    assert_eq!(gate.focused_choice(), Some("b"));
    assert!(!gate.can_act());
    assert_eq!(gate.handle(Key::Activate), Err(GateError::UnseenFocus));
    // An unknown outcome is an action too.
    assert_eq!(gate.handle(Key::Unknown), Err(GateError::UnseenFocus));
    // Navigation still passes while the frame is on screen.
    assert_eq!(gate.handle(Key::Top), Ok(Outcome::Continue));
    let token = draw(&mut gate);
    gate.presented(token).unwrap();
    assert_eq!(
        gate.handle(Key::Activate),
        Ok(Outcome::Activate("a".into()))
    );
}

#[test]
fn a_key_that_changes_nothing_still_counts_as_moved() {
    let mut gate = presented();
    // Already on the first choice: Top changes nothing.
    assert_eq!(gate.handle(Key::Top), Ok(Outcome::Continue));
    assert_eq!(gate.focused_choice(), Some("a"));
    assert_eq!(gate.handle(Key::Activate), Err(GateError::UnseenFocus));
}

#[test]
fn exits_pass_while_closed_and_change_nothing() {
    let mut gate = Gate::new(document()).unwrap();
    assert_eq!(gate.handle(Key::Next), Err(GateError::NotOnScreen));
    assert_eq!(gate.handle(Key::Cancel), Ok(Outcome::Cancel));
    let mut gate = presented();
    let epoch = gate.epoch;
    assert_eq!(gate.handle(Key::Cancel), Ok(Outcome::Cancel));
    assert_eq!(gate.epoch, epoch);
    assert!(!gate.moved);
    assert!(gate.can_act());
}

#[test]
fn every_accepted_key_and_change_advances_the_epoch() {
    let mut gate = presented();
    let start = gate.epoch;
    gate.handle(Key::Next).unwrap();
    assert_eq!(gate.epoch, start + 1);
    gate.invalidate();
    assert_eq!(gate.epoch, start + 2);
    gate.replace_document(document());
    assert_eq!(gate.epoch, start + 3);
    // Refused keys change nothing.
    assert_eq!(gate.handle(Key::Next), Err(GateError::NotOnScreen));
    assert_eq!(gate.epoch, start + 3);
}

#[test]
fn a_frame_drawn_before_a_key_is_stale() {
    let mut gate = presented();
    let old = draw(&mut gate);
    gate.handle(Key::Next).unwrap();
    assert_eq!(gate.presented(old), Err(GateError::StaleFrame));
    assert!(!gate.is_on_screen());
    assert_eq!(gate.handle(Key::Next), Err(GateError::NotOnScreen));
}

#[test]
fn a_superseded_frame_is_stale_but_the_newer_one_still_commits() {
    let mut gate = Gate::new(document()).unwrap();
    let first = draw(&mut gate);
    let second = draw(&mut gate);
    assert_eq!(gate.presented(first), Err(GateError::StaleFrame));
    gate.presented(second).unwrap();
    assert!(gate.can_act());
}

#[test]
fn a_frame_from_another_gate_is_stale() {
    let mut one = Gate::new(document()).unwrap();
    let mut two = Gate::new(document()).unwrap();
    let token = draw(&mut one);
    let _ = draw(&mut two);
    assert_eq!(two.presented(token), Err(GateError::StaleFrame));
    assert!(!two.is_on_screen());
}

#[test]
fn a_loss_or_new_document_makes_the_pending_frame_stale() {
    let mut gate = presented();
    let token = draw(&mut gate);
    gate.invalidate();
    assert_eq!(gate.presented(token), Err(GateError::StaleFrame));
    let mut gate = presented();
    let token = draw(&mut gate);
    // Same screen ID, new revision: still another document.
    gate.replace_document(document());
    assert_eq!(gate.presented(token), Err(GateError::StaleFrame));
}

#[test]
fn writing_discards_the_pending_frame_even_when_the_draw_fails() {
    let mut gate = Gate::new(document()).unwrap();
    let token = draw(&mut gate);
    let failed = gate.draw(|draft| {
        draft.before_writing();
        Err::<(u32, ()), _>("target refused a rectangle")
    });
    assert_eq!(
        failed.err(),
        Some(DrawFailure::Draw("target refused a rectangle"))
    );
    assert_eq!(gate.presented(token), Err(GateError::StaleFrame));
}

#[test]
fn a_draw_that_fails_before_writing_leaves_the_gate_as_it_was() {
    let mut gate = Gate::new(document()).unwrap();
    let token = draw(&mut gate);
    let failed = gate.draw(|draft| {
        draft.controller().focus = None;
        Err::<(u32, ()), _>("area too small")
    });
    assert!(failed.is_err());
    gate.presented(token).unwrap();
    assert_eq!(gate.focused_choice(), Some("a"));
}

#[test]
fn host_focus_sets_the_focused_choice() {
    let gate = Gate::new_focused(document(), Some("b")).unwrap();
    assert_eq!(gate.focused_choice(), Some("b"));
    let gate = Gate::new_focused(document(), None).unwrap();
    assert_eq!(gate.focused_choice(), None);
    assert_eq!(
        Gate::new_focused(document(), Some("z")).err(),
        Some(GateError::UnknownChoice)
    );
}

#[test]
fn host_focus_refused_draws_nothing_until_a_document_is_accepted() {
    let mut gate = presented();
    let token = draw(&mut gate);
    assert_eq!(
        gate.replace_document_focused(document_on("t", &["c"]), Some("z")),
        Err(GateError::UnknownChoice)
    );
    // Nothing was replaced, keys closed and the pending frame is stale.
    assert_eq!(gate.document().screen_id(), "s");
    assert_eq!(gate.presented(token), Err(GateError::StaleFrame));
    assert_eq!(gate.handle(Key::Next), Err(GateError::NotOnScreen));
    let refused = gate.draw(|_| Ok::<_, ()>((1, ())));
    assert_eq!(
        refused.err(),
        Some(DrawFailure::Gate(GateError::UnknownChoice))
    );
    gate.replace_document_focused(document_on("t", &["c"]), Some("c"))
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("c"));
    let token = draw(&mut gate);
    gate.presented(token).unwrap();
    assert!(gate.can_act());
}

#[test]
fn a_plain_replace_clears_a_refused_host_focus() {
    let mut gate = presented();
    let _ = gate.replace_document_focused(document(), Some("z"));
    gate.replace_document(document());
    let token = draw(&mut gate);
    gate.presented(token).unwrap();
}

#[test]
fn host_focus_on_the_same_screen_keeps_the_rest_of_the_state() {
    let mut gate = presented();
    assert_eq!(gate.focused_item(), Some(("page", "laid out")));
    gate.replace_document_focused(document(), Some("b"))
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("b"));
    assert_eq!(gate.focused_item(), Some(("page", "laid out")));
    gate.replace_document_focused(document_on("t", &["a"]), Some("a"))
        .unwrap();
    assert_eq!(gate.focused_item(), None);
}

#[test]
fn the_host_focus_cause_reaches_the_controller_on_the_same_screen() {
    let mut gate = presented();
    // Without a cause: a revision, the safe default.
    gate.replace_document_focused(document(), Some("b"))
        .unwrap();
    assert_eq!(gate.controller.cause, Some(FocusCause::Revision));
    assert!(!gate.can_act());
    gate.replace_document_focused_by(document(), Some("a"), FocusCause::Person)
        .unwrap();
    assert_eq!(gate.controller.cause, Some(FocusCause::Person));
    assert_eq!(gate.focused_choice(), Some("a"));
    assert!(!gate.can_act());
    let token = draw(&mut gate);
    gate.presented(token).unwrap();
    assert!(gate.can_act());
    // A new screen has no earlier focus: nothing moved, no cause given.
    gate.replace_document_focused_by(document_on("t", &["c"]), Some("c"), FocusCause::Revision)
        .unwrap();
    assert_eq!(gate.controller.cause, None);
    assert_eq!(gate.focused_choice(), Some("c"));
    // A refused focus is refused whatever the cause, and changes nothing.
    assert_eq!(
        gate.replace_document_focused_by(document_on("t", &["c"]), Some("z"), FocusCause::Person),
        Err(GateError::UnknownChoice)
    );
    assert_eq!(gate.controller.cause, None);
}

#[test]
fn a_controller_without_causes_takes_the_host_focus_as_before() {
    let mut gate = ControllerGate::<Plain>::new(document()).unwrap();
    gate.replace_document_focused_by(document(), Some("b"), FocusCause::Person)
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("b"));
    gate.replace_document_focused_by(document(), Some("a"), FocusCause::Revision)
        .unwrap();
    assert_eq!(gate.focused_choice(), Some("a"));
    assert_eq!(
        gate.replace_document_focused_by(document(), Some("z"), FocusCause::Revision),
        Err(GateError::UnknownChoice)
    );
}

#[test]
fn an_exhausted_epoch_closes_the_gate_for_good() {
    let mut gate = presented();
    gate.epoch = u64::MAX;
    assert_eq!(gate.handle(Key::Next), Err(GateError::Exhausted));
    // The key was not applied.
    assert_eq!(gate.focused_choice(), Some("a"));
    assert_eq!(gate.handle(Key::Activate), Err(GateError::Exhausted));
    assert_eq!(
        gate.draw(|_| Ok::<_, ()>((1, ()))).err(),
        Some(DrawFailure::Gate(GateError::Exhausted))
    );
    // Exits still pass, changing nothing.
    assert_eq!(gate.handle(Key::Cancel), Ok(Outcome::Cancel));
    assert!(!gate.is_on_screen());
}

#[test]
fn an_exhausted_epoch_on_loss_closes_the_gate() {
    let mut gate = presented();
    gate.epoch = u64::MAX;
    gate.invalidate();
    assert_eq!(gate.handle(Key::Next), Err(GateError::Exhausted));
    let mut gate = presented();
    gate.epoch = u64::MAX;
    gate.replace_document(document());
    assert_eq!(gate.handle(Key::Next), Err(GateError::Exhausted));
}

#[test]
fn an_exhausted_frame_counter_closes_the_gate() {
    let mut gate = presented();
    gate.next_frame = u64::MAX - 1;
    let last = draw(&mut gate);
    assert_eq!(
        gate.draw(|_| Ok::<_, ()>((1, ()))).err(),
        Some(DrawFailure::Gate(GateError::Exhausted))
    );
    // The frame drawn before exhaustion can no longer commit either.
    assert_eq!(gate.presented(last), Err(GateError::Exhausted));
    assert_eq!(gate.handle(Key::Activate), Err(GateError::Exhausted));
}

mod initial_focus;
