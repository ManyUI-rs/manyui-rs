use super::*;
use crate::DocumentError;

fn entry(value: &str, caret: u32) -> Widget {
    Widget::TextEntry {
        id: "host".into(),
        label: "Host name".into(),
        value: value.into(),
        caret,
        max_length: 63,
        enabled: true,
        error: None,
    }
}

fn document(widget: Widget) -> Result<Document, DocumentError> {
    Ok(Document::new("name".into(), "Name".into(), widget)?.with_revision(4))
}

fn problem(widget: Widget) -> Option<EntryProblem> {
    match document(widget) {
        Err(DocumentError::InvalidEntry { widget, problem }) => {
            assert_eq!(widget, "host");
            Some(problem)
        }
        Err(other) => panic!("{other:?}"),
        Ok(_) => None,
    }
}

fn intent(revision: Option<u64>, edit: TextEdit) -> EntryIntent {
    EntryIntent {
        screen_id: "name".into(),
        revision,
        widget: "host".into(),
        edit,
    }
}

#[test]
fn boundaries_follow_grapheme_clusters() {
    assert_eq!(entry_boundaries(""), vec![0]);
    assert_eq!(entry_boundaries("ab"), vec![0, 1, 2]);
    // "e" and a combining acute accent are one cluster of two scalars.
    assert_eq!(entry_boundaries("e\u{301}x"), vec![0, 2, 3]);
    // A family emoji joined by zero-width joiners is one cluster.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    assert_eq!(entry_boundaries(family), vec![0, 5]);
}

#[test]
fn a_valid_entry_is_accepted() {
    assert_eq!(problem(entry("", 0)), None);
    assert_eq!(problem(entry("node-1", 6)), None);
    assert_eq!(problem(entry("café", 2)), None);
    let document = document(entry("node-1", 0)).unwrap();
    assert!(document.has_entry());
}

#[test]
fn each_problem_is_named() {
    let with = |change: &dyn Fn(&mut Widget)| {
        let mut widget = entry("node", 4);
        change(&mut widget);
        problem(widget)
    };
    let set = |field: &'static str| {
        move |widget: &mut Widget| {
            let Widget::TextEntry {
                label,
                value,
                caret,
                max_length,
                error,
                ..
            } = widget
            else {
                unreachable!()
            };
            match field {
                "label-empty" => label.clear(),
                "label-line" => *label = "Host\nname".into(),
                "label-long" => *label = "a".repeat(MAX_ENTRY_TEXT_BYTES + 1),
                "value-line" => *value = "no\nde".into(),
                "value-bidi" => *value = "no\u{202E}de".into(),
                "value-separator" => *value = "no\u{2028}de".into(),
                "value-return" => *value = "no\rde".into(),
                "value-bell" => *value = "no\u{7}de".into(),
                "value-rtl" => *value = "\u{5D0}\u{5D1}\u{5D2}\u{5D3}".into(),
                "too-long" => *max_length = 3,
                "max-zero" => *max_length = 0,
                "max-high" => *max_length = MAX_ENTRY_LENGTH + 1,
                "caret-beyond" => *caret = 5,
                "caret-inside" => {
                    *value = "e\u{301}".into();
                    *caret = 1;
                }
                "error-empty" => *error = Some(String::new()),
                "error-line" => *error = Some("Letters\ronly".into()),
                _ => unreachable!(),
            }
        }
    };
    // Since MUI-057 an entry's texts hold any character: controls,
    // bidirectional formatting characters and right-to-left letters are
    // accepted, and renderers draw controls escaped. A value never holds a
    // line break: an entry is one line (MUI-048).
    use EntryProblem as P;
    for (field, expected) in [
        ("label-empty", Some(P::Label)),
        ("label-line", None),
        ("label-long", Some(P::Label)),
        ("value-line", Some(P::Value)),
        ("value-bidi", None),
        ("value-separator", Some(P::Value)),
        ("value-return", Some(P::Value)),
        ("value-bell", None),
        ("value-rtl", None),
        ("too-long", Some(P::TooLong)),
        ("max-zero", Some(P::MaxLength)),
        ("max-high", Some(P::MaxLength)),
        ("caret-beyond", Some(P::Caret)),
        ("caret-inside", Some(P::Caret)),
        ("error-empty", Some(P::Error)),
        ("error-line", None),
    ] {
        assert_eq!(with(&set(field)), expected, "{field}");
    }
}

#[test]
fn right_to_left_entries_are_accepted() {
    // Hebrew and Arabic, with a caret on each cluster boundary (UT-06).
    let hebrew = "\u{5E9}\u{5DC}\u{5D5}\u{5DD}";
    for caret in 0..=4 {
        assert_eq!(problem(entry(hebrew, caret)), None, "{caret}");
    }
    // Arabic with a combining mark (fatha): one cluster of two scalars.
    let arabic = "\u{645}\u{64E}\u{631}\u{62D}\u{628}\u{627}";
    assert_eq!(entry_boundaries(arabic), vec![0, 2, 3, 4, 5, 6]);
    assert_eq!(problem(entry(arabic, 2)), None);
    assert_eq!(problem(entry(arabic, 1)), Some(EntryProblem::Caret));
    // Mixed directions, a mark and an embedding left open.
    assert_eq!(
        problem(entry("disk \u{5D0}\u{5D1} 2\u{200F}\u{202B}x", 3)),
        None
    );
    let mut widget = entry(hebrew, 4);
    if let Widget::TextEntry { label, error, .. } = &mut widget {
        *label = "\u{5E9}\u{5DD}".into();
        *error = Some("\u{627}\u{644}\u{627}".into());
    }
    let document = document(widget).unwrap();
    // Typed right-to-left text and marks are accepted edits.
    for text in ["\u{5D0}", "\u{627}\u{644}", "\u{200F}", "\u{202E}"] {
        assert_eq!(
            document.check_entry_intent(&intent(Some(4), TextEdit::Insert(text.into()))),
            Ok(()),
            "{text:?}"
        );
    }
    // The caret stays logical: Left goes to the previous cluster in the
    // value's order, whatever its direction.
    let applied = TextEdit::Caret(CaretMove::Left).apply(hebrew, 4, 63);
    assert_eq!(applied.caret, 3);
    let applied = TextEdit::Insert("\u{5D0}".into()).apply(hebrew, 0, 63);
    assert_eq!(applied.value, "\u{5D0}\u{5E9}\u{5DC}\u{5D5}\u{5DD}");
    assert_eq!(applied.caret, 1);
}

#[test]
fn the_longest_value_fits_the_byte_budget() {
    // A scalar is at most four bytes, so MAX_ENTRY_LENGTH scalars always
    // fit MAX_ENTRY_BYTES: the longest value of the widest characters is
    // accepted.
    assert_eq!(MAX_ENTRY_LENGTH as usize * 4, MAX_ENTRY_BYTES);
    let value = "\u{1F600}".repeat(MAX_ENTRY_LENGTH as usize);
    let widget = Widget::TextEntry {
        id: "host".into(),
        label: "Host name".into(),
        value,
        caret: 0,
        max_length: MAX_ENTRY_LENGTH,
        enabled: true,
        error: None,
    };
    assert_eq!(problem(widget), None);
}

#[test]
fn a_text_entry_is_the_only_entry_of_its_footer() {
    let secret = Widget::SecretEntry {
        id: "pass".into(),
        label: "Passphrase".into(),
        repeat: None,
        length: 0,
        cursor: true,
    };
    let body = || Widget::Text {
        id: "t".into(),
        text: "Name the machine".into(),
    };
    let one = Document::new("name".into(), "Name".into(), body())
        .unwrap()
        .with_footer(vec![entry("", 0)]);
    assert!(one.is_ok_and(|document| document.has_entry()));
    let beside_secret = Document::new("name".into(), "Name".into(), body())
        .unwrap()
        .with_footer(vec![entry("", 0), secret.clone()]);
    assert_eq!(beside_secret.unwrap_err(), DocumentError::EntriesInFooter);
    let mut second = entry("", 0);
    if let Widget::TextEntry { id, .. } = &mut second {
        *id = "domain".into();
    }
    let two = Document::new("name".into(), "Name".into(), body())
        .unwrap()
        .with_footer(vec![entry("", 0), second]);
    assert_eq!(two.unwrap_err(), DocumentError::EntriesInFooter);
    // Secret entries alone keep their rule: a passphrase typed twice.
    let mut confirmation = secret.clone();
    if let Widget::SecretEntry { id, .. } = &mut confirmation {
        *id = "again".into();
    }
    let secrets = Document::new("name".into(), "Name".into(), body())
        .unwrap()
        .with_footer(vec![secret, confirmation]);
    assert!(secrets.is_ok());
}

#[test]
fn a_text_entry_is_never_a_choice() {
    let document = document(entry("node", 4)).unwrap();
    assert!(document.choice_screen().choices.is_empty());
}

#[test]
fn relative_edits_compose_across_revisions_of_the_screen() {
    let document = document(entry("node", 4)).unwrap();
    for edit in [
        TextEdit::Insert("-1".into()),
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
    // An absolute caret is bound to the revision shown.
    let to = TextEdit::Caret(CaretMove::To(2));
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
fn edits_are_checked() {
    let document = document(entry("e\u{301}", 2)).unwrap();
    let mut other = intent(Some(4), TextEdit::Backspace);
    other.screen_id = "other".into();
    assert_eq!(
        document.check_entry_intent(&other),
        Err(IntentError::StaleScreen)
    );
    let mut unknown = intent(Some(4), TextEdit::Backspace);
    unknown.widget = "nothing".into();
    assert_eq!(
        document.check_entry_intent(&unknown),
        Err(IntentError::UnknownWidget)
    );
    for (edit, error) in [
        (TextEdit::Insert(String::new()), IntentError::InvalidText),
        (TextEdit::Insert("a\nb".into()), IntentError::InvalidText),
        (
            TextEdit::Insert("a\u{2028}b".into()),
            IntentError::InvalidText,
        ),
        (TextEdit::Insert("\u{7}".into()), IntentError::InvalidText),
        (TextEdit::Insert("\u{85}".into()), IntentError::InvalidText),
        (
            TextEdit::Insert("a".repeat(MAX_INSERT_BYTES + 1)),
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
    let mut disabled = entry("node", 4);
    if let Widget::TextEntry { enabled, .. } = &mut disabled {
        *enabled = false;
    }
    let disabled = self::document(disabled).unwrap();
    assert_eq!(
        disabled.check_entry_intent(&intent(Some(4), TextEdit::Backspace)),
        Err(IntentError::Disabled)
    );
}

#[test]
fn an_entry_in_the_footer_takes_edits() {
    let document = Document::new(
        "name".into(),
        "Name".into(),
        Widget::Text {
            id: "t".into(),
            text: "Name the machine".into(),
        },
    )
    .unwrap()
    .with_footer(vec![entry("", 0)])
    .unwrap();
    let intent = intent(None, TextEdit::Insert("a".into()));
    assert_eq!(document.check_entry_intent(&intent), Ok(()));
}

#[test]
fn edits_apply_by_grapheme_cluster() {
    let apply = |edit: TextEdit, value: &str, caret: u32| {
        let applied = edit.apply(value, caret, 63);
        (applied.value, applied.caret, applied.clipped)
    };
    let insert = |text: &str| TextEdit::Insert(text.into());
    assert_eq!(apply(insert("-1"), "node", 4), ("node-1".into(), 6, false));
    assert_eq!(apply(insert("x"), "node", 0), ("xnode".into(), 1, false));
    // Backspace and Delete remove a whole cluster.
    let accented = "cafe\u{301}s";
    assert_eq!(
        apply(TextEdit::Backspace, accented, 5),
        ("cafs".into(), 3, false)
    );
    assert_eq!(
        apply(TextEdit::Delete, accented, 3),
        ("cafs".into(), 3, false)
    );
    assert_eq!(apply(TextEdit::Backspace, "ab", 0), ("ab".into(), 0, false));
    assert_eq!(apply(TextEdit::Delete, "ab", 2), ("ab".into(), 2, false));
    // Caret moves by cluster.
    let caret = TextEdit::Caret;
    assert_eq!(apply(caret(CaretMove::Left), accented, 5).1, 3);
    assert_eq!(apply(caret(CaretMove::Right), accented, 3).1, 5);
    assert_eq!(apply(caret(CaretMove::Left), accented, 0).1, 0);
    assert_eq!(apply(caret(CaretMove::Right), accented, 6).1, 6);
    assert_eq!(apply(caret(CaretMove::Home), accented, 5).1, 0);
    assert_eq!(apply(caret(CaretMove::End), accented, 0).1, 6);
    assert_eq!(apply(caret(CaretMove::To(4)), accented, 0).1, 3);
    // A combining mark typed before a letter joins the cluster before the
    // caret; the caret stays on a boundary.
    let (value, caret, _) = apply(insert("\u{301}"), "e", 1);
    assert_eq!(value, "e\u{301}");
    assert!(entry_boundaries(&value).contains(&caret));
}

#[test]
fn an_insert_is_cut_to_fit_between_clusters() {
    let applied = TextEdit::Insert("abe\u{301}".into()).apply("xy", 2, 5);
    assert_eq!(applied.value, "xyab");
    assert_eq!(applied.caret, 4);
    assert!(applied.clipped);
    let full = TextEdit::Insert("z".into()).apply("abc", 3, 3);
    assert_eq!(
        (full.value.as_str(), full.caret, full.clipped),
        ("abc", 3, true)
    );
}

#[test]
fn right_to_left_blocks() {
    for c in [
        '\u{5D0}', '\u{627}', '\u{660}', '\u{710}', '\u{7C0}', '\u{FB1D}', '\u{FEFC}',
    ] {
        assert!(is_right_to_left(c), "{c:?}");
    }
    for c in ['a', 'é', '\u{4E2D}', '1', '\u{1F600}'] {
        assert!(!is_right_to_left(c), "{c:?}");
    }
}

#[test]
fn the_text_form() {
    assert_eq!(
        text_entry_text(": ", "Host name", "node-1"),
        "Host name: node-1"
    );
}

#[test]
fn errors_name_no_value() {
    let error = DocumentError::InvalidEntry {
        widget: "host".into(),
        problem: EntryProblem::Value,
    };
    assert_eq!(
        format!("{error:?}"),
        "InvalidEntry { widget: \"host\", problem: Value }"
    );
}
