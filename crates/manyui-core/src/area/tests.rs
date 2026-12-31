use alloc::{format, string::String, vec, vec::Vec};

use super::*;
use crate::{Document, DocumentError, EntryIntent, IntentError, Widget, MAX_INSERT_BYTES};

fn area(value: &str, caret: u32) -> Widget {
    Widget::TextArea {
        id: "body".into(),
        label: "Message".into(),
        value: value.into(),
        caret,
        anchor: caret,
        max_length: 1000,
        max_lines: 20,
        enabled: true,
        error: None,
        marks: Vec::new(),
    }
}

fn with(value: &str, caret: u32, change: impl FnOnce(&mut Widget)) -> Widget {
    let mut widget = area(value, caret);
    change(&mut widget);
    widget
}

fn fields(widget: &mut Widget) -> AreaFields<'_> {
    let Widget::TextArea {
        label,
        anchor,
        max_length,
        max_lines,
        enabled,
        error,
        marks,
        ..
    } = widget
    else {
        unreachable!()
    };
    AreaFields {
        label,
        anchor,
        max_length,
        max_lines,
        enabled,
        error,
        marks,
    }
}

struct AreaFields<'a> {
    label: &'a mut String,
    anchor: &'a mut u32,
    max_length: &'a mut u32,
    max_lines: &'a mut u32,
    enabled: &'a mut bool,
    error: &'a mut Option<String>,
    marks: &'a mut Vec<TextMark>,
}

fn document(widget: Widget) -> Result<Document, DocumentError> {
    Ok(Document::new("reply".into(), "Reply".into(), widget)?.with_revision(4))
}

fn problem(widget: Widget) -> Option<AreaProblem> {
    match document(widget) {
        Err(DocumentError::InvalidArea { widget, problem }) => {
            assert_eq!(widget, "body");
            Some(problem)
        }
        Err(other) => panic!("{other:?}"),
        Ok(_) => None,
    }
}

fn intent(revision: Option<u64>, edit: TextEdit) -> EntryIntent {
    EntryIntent {
        screen_id: "reply".into(),
        revision,
        widget: "body".into(),
        edit,
    }
}

fn mark(start: u32, end: u32) -> TextMark {
    TextMark {
        start,
        end,
        kind: MarkKind::Spelling,
        note: Some("Unknown word".into()),
    }
}

#[test]
fn a_valid_area_is_accepted() {
    assert_eq!(problem(area("", 0)), None);
    assert_eq!(problem(area("Hello\n\nworld", 12)), None);
    assert_eq!(problem(area("\n", 1)), None);
    // Controls other than a line break are accepted, and drawn escaped.
    assert_eq!(problem(area("a\tb\u{7}", 0)), None);
    let document = document(area("Hi", 2)).unwrap();
    assert!(document.has_text_area());
    assert!(!document.has_entry());
    assert!(document.choice_screen().choices.is_empty());
}

#[test]
fn lf_is_the_only_line_break() {
    for value in [
        "a\rb",
        "a\r\nb",
        "a\u{B}b",
        "a\u{C}b",
        "a\u{85}b",
        "a\u{2028}b",
        "a\u{2029}b",
    ] {
        assert_eq!(
            problem(area(value, 0)),
            Some(AreaProblem::Value),
            "{value:?}"
        );
    }
}

#[test]
fn each_problem_is_named() {
    let cases: Vec<(Widget, AreaProblem)> = vec![
        (
            with("a", 0, |w| fields(w).label.clear()),
            AreaProblem::Label,
        ),
        (
            with("a", 0, |w| *fields(w).label = "x".repeat(1025)),
            AreaProblem::Label,
        ),
        (
            with("a", 0, |w| *fields(w).max_length = 0),
            AreaProblem::MaxLength,
        ),
        (
            with("a", 0, |w| *fields(w).max_length = MAX_AREA_LENGTH + 1),
            AreaProblem::MaxLength,
        ),
        (
            with("a", 0, |w| *fields(w).max_lines = 0),
            AreaProblem::MaxLines,
        ),
        (
            with("a", 0, |w| *fields(w).max_lines = MAX_AREA_LINES + 1),
            AreaProblem::MaxLines,
        ),
        (
            with("abc", 0, |w| *fields(w).max_length = 2),
            AreaProblem::TooLong,
        ),
        (
            with("a\nb\nc", 0, |w| *fields(w).max_lines = 2),
            AreaProblem::TooManyLines,
        ),
        (area("ab", 3), AreaProblem::Caret),
        // Inside "e" and its combining accent.
        (area("e\u{301}", 1), AreaProblem::Caret),
        (
            with("ab", 0, |w| *fields(w).anchor = 2),
            AreaProblem::Selection,
        ),
        (
            with("a", 0, |w| *fields(w).error = Some(String::new())),
            AreaProblem::Error,
        ),
    ];
    for (widget, expected) in cases {
        assert_eq!(problem(widget.clone()), Some(expected), "{widget:?}");
    }
    // `max_lines` lines exactly is accepted.
    assert_eq!(problem(with("a\nb", 0, |w| *fields(w).max_lines = 2)), None);
    assert_eq!(problem(with("ab", 1, |w| *fields(w).enabled = false)), None);
}

#[test]
fn the_limits_hold_at_their_bounds() {
    // The longest value by scalar values, and by lines.
    let long = "a".repeat(MAX_AREA_LENGTH as usize);
    let at_max = |value: &str, lines: u32| {
        with(value, 0, |w| {
            let fields = fields(w);
            *fields.max_length = MAX_AREA_LENGTH;
            *fields.max_lines = lines;
        })
    };
    assert_eq!(problem(at_max(&long, 1)), None);
    assert_eq!(
        problem(at_max(&format!("{long}a"), 1)),
        Some(AreaProblem::TooLong)
    );
    let lines = "\n".repeat(MAX_AREA_LINES as usize - 1);
    assert_eq!(problem(at_max(&lines, MAX_AREA_LINES)), None);
    assert_eq!(
        problem(at_max(&format!("{lines}\n"), MAX_AREA_LINES)),
        Some(AreaProblem::TooManyLines)
    );
    // The byte budget: 262,144 four-byte characters are exactly 1 MiB.
    let wide = "\u{1F600}".repeat(MAX_AREA_LENGTH as usize);
    assert_eq!(wide.len(), MAX_AREA_BYTES);
    assert_eq!(problem(at_max(&wide, 1)), None);
}

#[test]
fn marks_are_checked_from_stage_one() {
    let marked = |marks: Vec<TextMark>| with("Helo wrld", 0, |w| *fields(w).marks = marks);
    assert_eq!(problem(marked(vec![mark(0, 4), mark(5, 9)])), None);
    let no_note = TextMark {
        note: None,
        kind: MarkKind::Grammar,
        ..mark(0, 4)
    };
    assert_eq!(problem(marked(vec![no_note])), None);
    for marks in [
        vec![mark(5, 9), mark(0, 4)],
        vec![mark(0, 5), mark(4, 9)],
        vec![mark(3, 3)],
        vec![mark(0, 10)],
        vec![TextMark {
            note: Some(String::new()),
            ..mark(0, 4)
        }],
        vec![TextMark {
            note: Some("x".repeat(MAX_MARK_NOTE_BYTES + 1)),
            ..mark(0, 4)
        }],
    ] {
        assert_eq!(
            problem(marked(marks.clone())),
            Some(AreaProblem::Mark),
            "{marks:?}"
        );
    }
    // On cluster boundaries only.
    let inside = with("e\u{301}x", 0, |w| *fields(w).marks = vec![mark(1, 3)]);
    assert_eq!(problem(inside), Some(AreaProblem::Mark));
    let too_many = with(&"a".repeat(MAX_MARKS + 1), 0, |w| {
        *fields(w).max_length = MAX_AREA_LENGTH;
        *fields(w).marks = (0..=MAX_MARKS as u32).map(|at| mark(at, at + 1)).collect();
    });
    assert_eq!(problem(too_many), Some(AreaProblem::Mark));
    let most = with(&"a".repeat(MAX_MARKS), 0, |w| {
        *fields(w).max_length = MAX_AREA_LENGTH;
        *fields(w).marks = (0..MAX_MARKS as u32).map(|at| mark(at, at + 1)).collect();
    });
    assert_eq!(problem(most), None);
}

#[test]
fn a_text_area_is_in_the_body_only() {
    let body = Widget::Text {
        id: "t".into(),
        text: "Reply".into(),
    };
    let in_footer = Document::new("reply".into(), "Reply".into(), body.clone())
        .unwrap()
        .with_footer(vec![area("", 0)]);
    assert_eq!(in_footer.unwrap_err(), DocumentError::AreaInFooter);
    let in_a_group = Document::new("reply".into(), "Reply".into(), body)
        .unwrap()
        .with_footer(vec![Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![area("", 0)],
        }]);
    assert_eq!(in_a_group.unwrap_err(), DocumentError::AreaInFooter);
}

#[test]
fn edits_name_a_text_area_and_compose_across_revisions() {
    let document = document(area("Hi\nthere", 2)).unwrap();
    for edit in [
        TextEdit::Insert("a\nb".into()),
        TextEdit::Insert("\n".into()),
        TextEdit::Backspace,
        TextEdit::Delete,
        TextEdit::Caret(CaretMove::Left),
        TextEdit::Caret(CaretMove::Right),
        TextEdit::Caret(CaretMove::Home),
        TextEdit::Caret(CaretMove::End),
    ] {
        for revision in [Some(4), Some(3), None] {
            let intent = intent(revision, edit.clone());
            assert_eq!(document.check_entry_intent(&intent), Ok(()), "{intent:?}");
        }
    }
    // Up, Down and the visual line's ends are `To(n)`, bound to the
    // revision shown (TA-21).
    let to = TextEdit::Caret(CaretMove::To(5));
    assert_eq!(
        document.check_entry_intent(&intent(Some(4), to.clone())),
        Ok(())
    );
    assert_eq!(
        document.check_entry_intent(&intent(Some(3), to)),
        Err(IntentError::StaleRevision)
    );
}

#[test]
fn inserts_into_an_area_are_checked() {
    let document = document(area("e\u{301}", 2)).unwrap();
    for (edit, error) in [
        (TextEdit::Insert(String::new()), IntentError::InvalidText),
        (TextEdit::Insert("a\r\nb".into()), IntentError::InvalidText),
        (TextEdit::Insert("a\rb".into()), IntentError::InvalidText),
        (TextEdit::Insert("\u{85}".into()), IntentError::InvalidText),
        (
            TextEdit::Insert("a\u{2028}b".into()),
            IntentError::InvalidText,
        ),
        (
            TextEdit::Insert("a\u{2029}b".into()),
            IntentError::InvalidText,
        ),
        (TextEdit::Insert("\t".into()), IntentError::InvalidText),
        (TextEdit::Insert("\u{7}".into()), IntentError::InvalidText),
        (
            TextEdit::Insert("a".repeat(MAX_AREA_INSERT_BYTES + 1)),
            IntentError::InvalidText,
        ),
        (TextEdit::Caret(CaretMove::To(1)), IntentError::InvalidCaret),
        (TextEdit::Caret(CaretMove::To(3)), IntentError::InvalidCaret),
    ] {
        assert_eq!(
            document.check_entry_intent(&intent(Some(4), edit.clone())),
            Err(error),
            "{edit:?}"
        );
    }
    // An area takes 65,536 bytes an insert, more than an entry's 1024.
    let large = TextEdit::Insert("a".repeat(MAX_AREA_INSERT_BYTES));
    const { assert!(MAX_AREA_INSERT_BYTES > MAX_INSERT_BYTES) };
    assert_eq!(document.check_entry_intent(&intent(Some(4), large)), Ok(()));
    let disabled = self::document(with("ab", 0, |w| *fields(w).enabled = false)).unwrap();
    assert_eq!(
        disabled.check_entry_intent(&intent(Some(4), TextEdit::Backspace)),
        Err(IntentError::Disabled)
    );
}

#[test]
fn the_edits_of_stage_two_are_refused_in_an_area_and_an_entry() {
    let stage_two = [
        TextEdit::Undo,
        TextEdit::Redo,
        TextEdit::Caret(CaretMove::ExtendLeft),
        TextEdit::Caret(CaretMove::ExtendRight),
        TextEdit::Caret(CaretMove::ExtendHome),
        TextEdit::Caret(CaretMove::ExtendEnd),
        TextEdit::Caret(CaretMove::ExtendTo(1)),
        TextEdit::Caret(CaretMove::SelectAll),
    ];
    let entry = Widget::TextEntry {
        id: "body".into(),
        label: "Subject".into(),
        value: "Hi".into(),
        caret: 0,
        max_length: 63,
        enabled: true,
        error: None,
    };
    for widget in [area("Hi", 0), entry] {
        let document = document(widget).unwrap();
        for edit in &stage_two {
            assert!(edit.is_stage_two());
            assert_eq!(
                document.check_entry_intent(&intent(Some(4), edit.clone())),
                Err(IntentError::NotYetSupported),
                "{edit:?}"
            );
        }
    }
    assert!(!TextEdit::Caret(CaretMove::To(0)).is_stage_two());
    assert!(!TextEdit::Insert("a".into()).is_stage_two());
}

#[test]
fn the_apply_functions_change_nothing_on_stage_two_edits() {
    let value: Arc<str> = "Hi\nthere".into();
    for edit in [
        TextEdit::Undo,
        TextEdit::Redo,
        TextEdit::Caret(CaretMove::ExtendLeft),
        TextEdit::Caret(CaretMove::ExtendTo(1)),
        TextEdit::Caret(CaretMove::SelectAll),
    ] {
        let applied = edit.apply_area(&value, 3, 5, 100, 10);
        assert!(Arc::ptr_eq(&applied.value, &value), "{edit:?}");
        assert_eq!(
            (applied.caret, applied.anchor, applied.clipped),
            (3, 5, false)
        );
        let entry = edit.apply("Hi", 1, 63);
        assert_eq!((entry.value.as_str(), entry.caret), ("Hi", 1), "{edit:?}");
    }
}

#[test]
fn edits_apply_to_an_area_by_grapheme_cluster() {
    let value: Arc<str> = "ab\ncd".into();
    let apply = |edit: TextEdit, caret| {
        let applied = edit.apply_area(&value, caret, caret, 100, 10);
        (String::from(&*applied.value), applied.caret, applied.anchor)
    };
    assert_eq!(
        apply(TextEdit::Insert("\n".into()), 1),
        ("a\nb\ncd".into(), 2, 2)
    );
    assert_eq!(apply(TextEdit::Backspace, 3), ("abcd".into(), 2, 2));
    assert_eq!(apply(TextEdit::Delete, 2), ("abcd".into(), 2, 2));
    // Home and End are the value's ends; Left and Right cross the LF.
    assert_eq!(
        apply(TextEdit::Caret(CaretMove::Home), 4),
        ("ab\ncd".into(), 0, 0)
    );
    assert_eq!(
        apply(TextEdit::Caret(CaretMove::End), 1),
        ("ab\ncd".into(), 5, 5)
    );
    assert_eq!(
        apply(TextEdit::Caret(CaretMove::Right), 2),
        ("ab\ncd".into(), 3, 3)
    );
    assert_eq!(
        apply(TextEdit::Caret(CaretMove::To(4)), 0),
        ("ab\ncd".into(), 4, 4)
    );
    // A move shares the value.
    let moved = TextEdit::Caret(CaretMove::Left).apply_area(&value, 3, 3, 100, 10);
    assert!(Arc::ptr_eq(&moved.value, &value));
    // In stage 1 an edit collapses whatever anchor it is given.
    let collapsed = TextEdit::Caret(CaretMove::Left).apply_area(&value, 3, 0, 100, 10);
    assert_eq!((collapsed.caret, collapsed.anchor), (2, 2));
}

#[test]
fn an_insert_is_cut_to_fit_the_length_and_the_lines() {
    let value: Arc<str> = "ab".into();
    // Two lines at most: the second LF does not fit, nor what follows it.
    let applied = TextEdit::Insert("x\ny\nz".into()).apply_area(&value, 2, 2, 100, 2);
    assert_eq!(
        (&*applied.value, applied.caret, applied.clipped),
        ("abx\ny", 5, true)
    );
    // Four scalar values at most, cut between clusters.
    let applied = TextEdit::Insert("e\u{301}f".into()).apply_area(&value, 2, 2, 4, 10);
    assert_eq!(
        (&*applied.value, applied.caret, applied.clipped),
        ("abe\u{301}", 4, true)
    );
    let applied = TextEdit::Insert("e\u{301}f".into()).apply_area(&value, 2, 2, 3, 10);
    assert_eq!((&*applied.value, applied.clipped), ("ab", true));
    assert!(Arc::ptr_eq(&applied.value, &value));
    // A large insert within the limits goes in whole.
    let text = "line\n".repeat(1000);
    let applied = TextEdit::Insert(text.clone()).apply_area(&value, 0, 0, 10_000, 1001);
    assert_eq!(applied.value.len(), text.len() + 2);
    assert!(!applied.clipped);
}

#[test]
fn a_document_without_a_text_area_is_unchanged() {
    // CR-01, CR-07: nothing new in the Debug of a document without one.
    let document = Document::new(
        "s".into(),
        "S".into(),
        Widget::Text {
            id: "t".into(),
            text: "x".into(),
        },
    )
    .unwrap();
    let debug = format!("{document:?}");
    assert!(
        !debug.contains("TextArea") && !debug.contains("anchor"),
        "{debug}"
    );
    assert!(!document.has_text_area());
}

#[test]
fn errors_name_no_value() {
    let error = document(area("ab", 3)).unwrap_err();
    let debug = format!("{error:?}");
    assert!(
        debug.contains("InvalidArea") && debug.contains("Caret"),
        "{debug}"
    );
    assert!(!debug.contains("ab\""), "{debug}");
}
