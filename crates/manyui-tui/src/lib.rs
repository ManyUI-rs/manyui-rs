//! Ratatui projection and toolkit-independent keyboard navigation.
//!
//! Public text in both directions (MUI-057): each text field is drawn as
//! an isolate, its controls as visible escapes (`<U+0007>`) and, for
//! literal and untrusted text, its bidirectional formatting characters too;
//! each line is reordered to visual order with the Unicode Bidirectional
//! Algorithm, and its bidirectional formatting characters, once applied,
//! are never sent to the terminal ([`Presentation::terminal_bidi`] leaves
//! the ordering to a terminal that reorders). A right-to-left document is
//! mirrored (UT-20): each line is a right-to-left paragraph drawn against
//! the right edge, so that a label stands right of its value, a marker
//! right of its text, tree indentation grows leftwards and columns aligned
//! at the start go right. The console profile shows
//! each run of a right-to-left script as a placeholder such as
//! `[Arabic, 12]`, writes each character its font cannot draw as an
//! escape such as `<U+7167>` ([`MissingGlyphs::Escape`]), or refuses it
//! ([`MissingGlyphs::Refuse`]). Text shown on
//! screen only, and every text of a private view, are still refused when
//! they hold a control or a bidirectional formatting character (UT-15).
//!
//! Shortcuts (MUI-068, stage 3): [`DocumentController`] decodes the
//! shortcuts a document binds to its actions, item commands and standard
//! commands, as far as a terminal without a keyboard protocol tells them
//! apart ([`KeyInput`], [`DocumentController::receivable`]), gives each as
//! a checked intent ([`Outcome::Command`]), and draws the hint of each
//! receivable action shortcut beside its action, with the key names of
//! the [`Labels`] (`key_ctrl`, `key_shift`…). The free `decode_key` and the
//! free rendering functions decode and draw none, so a host that does not
//! use the controller sees no change. Ctrl with a letter reaches the TUI
//! only in raw mode, with `ISIG` and `IEXTEN` off.
//!
//! The row menu (MUI-068 §7): F10, Shift+F10 or the Menu key
//! ([`DocumentKey::Menu`]) opens the commands of the focused row or tile
//! in an overlay box, with their hints, and an entry chosen gives the
//! [`Outcome::Command`] its shortcut gives.
//!
//! The kitty keyboard protocol (MUI-068 MK-15, MK-15a): with the
//! `crossterm` feature, `KeyboardProtocol::enter` queries the terminal and
//! pushes the protocol's disambiguation mode only if it answers, so that
//! Alt with a letter, Ctrl with I, M, H and J, Ctrl with Shift on a
//! function key, Delete or Insert, and Alt+Left and Alt+Right for Back and
//! Forward ([`DocumentKey::Standard`]) are received ([`KeyInput::Kitty`]);
//! it pops the mode on drop, on a panic, before a private view and on
//! suspend. A terminal that does not answer keeps its legacy mode and is
//! never asked again. After `enter`, key events come through
//! `KeyboardProtocol::read_event`, or `KeyboardProtocol::is_late_answer`,
//! which drop an answer that comes after the wait (MK-15b).
//!
//! Copying public text (MUI-068 TC-01 to TC-10): a host's "Copy path"
//! sends the text to the terminal's clipboard with OSC 52 through
//! [`TerminalClipboard::copy_text`], public text only (MUI-018), up to
//! [`OSC52_MAX_TEXT`] bytes, never while a private view is shown, and
//! never where the terminal is not known to take it. `Ok` means sent,
//! never copied: the terminal may ignore it.
//!
//! Layout regions (MUI-070, step 3): [`DocumentController`] draws a
//! document with regions side by side from 100 columns (`Navigation`,
//! `Main` at least 40 columns, `Aside`, mirrored in a right-to-left
//! document), one region at a time from 80, the one that holds the focus,
//! and stacked below, as groups are drawn. `Toolbar` stays on top and the
//! footer below; the regions not drawn are named in a region bar
//! (`F6 Places | Preview`), and the region that holds the focus has its
//! title between brackets in reverse video. A region that holds the
//! focus, a warning, a destructive command or literal text is never
//! collapsed: where it cannot be drawn beside `Main`, the regions are
//! stacked. F6 ([`DocumentKey::NextRegion`]) moves the focus to the next
//! region, Shift+F6 where the terminal reports it, and F16 on the Linux
//! console ([`DocumentController::set_linux_console`]), to the previous
//! one ([`DocumentKey::PreviousRegion`]); Tab goes through every region.
//! One at a time, F6 also shows a region without a focus zone that the
//! bar names, such as a text preview, read-only, with no focus anywhere.
//! A key acts in a region only once a frame has shown it there. A split
//! hint's `cells` gives a sidebar's width, clamped; splits are not resized
//! in the TUI. A screen without regions draws as before.
mod area;
mod copy;
mod input;
mod keys;
#[cfg(feature = "crossterm")]
mod kitty;
mod menu;
mod paging;
mod present;
mod private;
mod regions;
mod tiles;
#[cfg(test)]
mod visible_tests;

pub use copy::{CopyError, CopySent, TerminalClipboard, OSC52_MAX_TEXT};
#[cfg(feature = "crossterm")]
pub use input::decode_key;
pub use input::{DocumentController, DocumentKey, FocusError, Outcome};
pub use keys::{shortcut_hint, KeyInput};
#[cfg(feature = "crossterm")]
pub use kitty::{KeyboardProtocol, KITTY_LATE_WINDOW, KITTY_QUERY_TIMEOUT};
pub use paging::{
    render_document_complete, render_document_complete_with, render_document_paged,
    render_document_paged_focus, render_document_paged_with, render_private_view, tiles_size,
    PageInfo,
};
pub use present::{console_safe, nearest, Focus, MissingGlyphs, Presentation, Theme};
pub use private::PrivateTerminal;

use manyui_core::{Document, Labels, Screen, Select};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame,
};

/// The navigation operations understood by the prototype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Previous,
    Next,
    Activate,
}

/// A navigation event was presented for a different screen instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaleScreen;

/// Focus for one screen. Terminal acquisition and key decoding stay outside it.
#[derive(Clone, Debug)]
pub struct Navigation {
    screen_id: String,
    focused: Option<usize>,
}

impl Navigation {
    pub fn new(screen: &Screen) -> Self {
        Self {
            screen_id: screen.id.clone(),
            focused: screen.choices.iter().position(|choice| choice.enabled),
        }
    }

    pub fn focused(&self) -> Option<usize> {
        self.focused
    }

    /// Move focus or return a selection event; this does not execute the intent.
    ///
    /// With no focused choice (a host's `None`), `Next` focuses the first
    /// enabled choice and `Previous` the last one, so that the choices are
    /// reached from the keyboard (WCAG 2.1.1); `Activate` selects nothing.
    pub fn handle(&mut self, screen: &Screen, key: Key) -> Result<Option<Select>, StaleScreen> {
        if self.screen_id != screen.id {
            return Err(StaleScreen);
        }
        let Some(current) = self.focused else {
            self.focused = match key {
                Key::Next => screen.choices.iter().position(|choice| choice.enabled),
                Key::Previous => screen.choices.iter().rposition(|choice| choice.enabled),
                Key::Activate => None,
            };
            return Ok(None);
        };
        match key {
            Key::Previous => {
                if let Some(index) = (0..current).rev().find(|&index| {
                    screen
                        .choices
                        .get(index)
                        .is_some_and(|choice| choice.enabled)
                }) {
                    self.focused = Some(index);
                }
            }
            Key::Next => {
                if let Some(index) =
                    (current.saturating_add(1)..screen.choices.len()).find(|&index| {
                        screen
                            .choices
                            .get(index)
                            .is_some_and(|choice| choice.enabled)
                    })
                {
                    self.focused = Some(index);
                }
            }
            Key::Activate => {
                if let Some(choice) = screen.choices.get(current).filter(|choice| choice.enabled) {
                    return Ok(Some(Select {
                        screen_id: screen.id.clone(),
                        choice_id: choice.id.clone(),
                    }));
                }
            }
        }
        Ok(None)
    }
}

/// A terminal area cannot display the requested view without hiding focus.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderError {
    AreaTooSmall,
    InvalidFocus,
    FocusedChoiceTooWide,
    /// A document that must be drawn whole does not fit: through
    /// `render_document_complete`, a private view, a document marked
    /// full-view (MUI-072), or `render_document`, which neither scrolls nor
    /// wraps. Nothing is drawn.
    ContentDoesNotFit,
    /// Control characters or bidirectional formatting characters in a
    /// private view (UT-15), which has no safe representation for them;
    /// public text shows them escaped or applies them (MUI-057).
    UnsupportedControl,
    /// A grapheme is wider than the available content area.
    GraphemeTooWide,
    /// The document is a different screen instance from the controller's.
    StaleScreen,
    /// The document has a slot for on-screen-only content; render it through
    /// `render_private_view` with its `PrivateView`.
    OnScreenOnly,
    /// On-screen-only text that cannot be drawn exactly (control characters,
    /// or characters outside the console font); it is never altered.
    UnsupportedOnScreenText,
    /// A widget this renderer does not draw yet (a tree, table or tiles);
    /// nothing is drawn, never a partial view (MUI-010).
    UnsupportedWidget,
    /// Text the console font cannot draw, while the presentation refuses
    /// it rather than replacing it (`MissingGlyphs::Refuse`, UT-14a).
    MissingGlyph,
}

/// Draw without focus. The caller owns terminal lifetime and input handling.
pub fn render(frame: &mut Frame<'_>, area: Rect, screen: &Screen) -> Result<(), RenderError> {
    render_focused(frame, area, screen, None)
}

/// Draw a viewport containing the focused choice or report that it cannot fit.
pub fn render_focused(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: &Screen,
    focused: Option<usize>,
) -> Result<(), RenderError> {
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    if let Some(index) = focused {
        let choice = screen.choices.get(index).ok_or(RenderError::InvalidFocus)?;
        let suffix = if choice.enabled { "" } else { " [unavailable]" };
        let line = Line::from(format!("{} ({}){}", choice.label, choice.id, suffix));
        if line.width() > usize::from(area.width - 2) {
            return Err(RenderError::FocusedChoiceTooWide);
        }
    }
    let rows = usize::from(area.height.saturating_sub(2));
    let start = focused
        .filter(|&index| index < screen.choices.len())
        .map_or(0, |index| index.saturating_add(1).saturating_sub(rows));
    let lines: Vec<Line<'_>> = screen
        .choices
        .iter()
        .enumerate()
        .skip(start)
        .take(rows)
        .map(|(index, choice)| {
            let suffix = if choice.enabled { "" } else { " [unavailable]" };
            let mut style = if choice.enabled {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::DIM)
            };
            if Some(index) == focused {
                style = style.add_modifier(Modifier::REVERSED);
            }
            Line::styled(format!("{} ({}){}", choice.label, choice.id, suffix), style)
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(screen.title.as_str()),
        ),
        area,
    );
    // A public frame replaces any private one (MUI-068 TC-06).
    copy::public_frame_drawn();
    Ok(())
}

/// Render a document in preorder, keeping the focused choice visible.
/// Input navigation can use `Navigation` with `document.choice_screen()`.
pub fn render_document(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
) -> Result<(), RenderError> {
    render_document_with_labels(frame, area, document, focused_choice, &Labels::english())
}

/// Render public information using labels supplied by the application.
pub fn render_document_with_labels(
    frame: &mut Frame<'_>,
    area: Rect,
    document: &Document,
    focused_choice: Option<&str>,
    labels: &Labels<'_>,
) -> Result<(), RenderError> {
    if area.height < 3 || area.width < 3 {
        return Err(RenderError::AreaTooSmall);
    }
    let presentation = Presentation::new(*labels);
    // Public text, one line per row: a line feed is escaped (MUI-057).
    let shown = present::Shown::new(document, None, &presentation, false);
    let entries = document.display_entries();
    let footer_entries = document.footer_entries();
    let focus = focused_choice.map(Focus::Choice);
    let columns = usize::from(area.width - 2);
    let untrusted = document.untrusted_columns();
    let mut rows = present::shown_rows(
        &entries,
        &presentation,
        focus,
        None,
        columns,
        untrusted,
        &shown,
    )?;
    rows.extend(present::shown_rows(
        &footer_entries,
        &presentation,
        focus,
        None,
        columns,
        untrusted,
        &shown,
    )?);
    // Tiles and text areas need a paged view (`render_document_paged_focus`).
    if rows.iter().any(|row| {
        matches!(
            row.kind,
            present::RowKind::Tiles { .. } | present::RowKind::Area { .. }
        )
    }) {
        return Err(RenderError::UnsupportedWidget);
    }
    let focus_index = present::focus_index(&rows, focus)?;
    if let Some(index) = focus_index {
        if present::drawn_width(&rows[index].text) > usize::from(area.width - 2) {
            return Err(RenderError::FocusedChoiceTooWide);
        }
    }
    let height = usize::from(area.height - 2);
    let width = usize::from(area.width - 2);
    let title = shown.title(document.title(), false);
    // Escaped already: what remains is a bug, refused.
    if title.chars().any(char::is_control)
        || rows
            .iter()
            .any(|row| row.text.chars().any(char::is_control))
    {
        return Err(RenderError::UnsupportedControl);
    }
    let title = shown.drawn(&title, 0..title.len()).into_owned();
    if rows.len() > height
        || present::drawn_width(&title) > width
        || rows
            .iter()
            .any(|row| present::drawn_width(&row.text) > width)
    {
        return Err(RenderError::ContentDoesNotFit);
    }
    let start = focus_index.map_or(0, |index| index.saturating_add(1).saturating_sub(height));
    let lines: Vec<Line<'_>> = rows
        .iter()
        .enumerate()
        .skip(start)
        .take(height)
        .map(|(index, row)| {
            let line = Line::styled(
                shown.drawn(&row.text, 0..row.text.len()).into_owned(),
                row.style(&presentation, Some(index) == focus_index),
            );
            // Against the right edge in a right-to-left document (UT-20).
            paging::aligned(&shown, line)
        })
        .collect();
    let block = Block::default().borders(Borders::ALL);
    frame.render_widget(
        Paragraph::new(lines).block(paging::titled(&shown, block, title)),
        area,
    );
    // A public frame replaces any private one (MUI-068 TC-06).
    copy::public_frame_drawn();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::{CheckState, Choice, FieldValue, Interaction, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn screen() -> Screen {
        Screen {
            id: "sample".into(),
            title: "Choose".into(),
            choices: vec![
                Choice {
                    id: "a".into(),
                    label: "First".into(),
                    enabled: true,
                },
                Choice {
                    id: "b".into(),
                    label: "Second".into(),
                    enabled: false,
                },
                Choice {
                    id: "c".into(),
                    label: "Third".into(),
                    enabled: true,
                },
            ],
        }
    }

    #[test]
    fn navigation_skips_disabled_and_core_accepts_selection() {
        let screen = screen();
        let mut nav = Navigation::new(&screen);
        assert_eq!(nav.focused(), Some(0));
        assert_eq!(nav.handle(&screen, Key::Next), Ok(None));
        assert_eq!(nav.focused(), Some(2));
        let event = nav.handle(&screen, Key::Activate).unwrap().unwrap();
        assert_eq!(
            Interaction::new(screen.clone())
                .unwrap()
                .select(&event)
                .unwrap()
                .choice_id,
            "c"
        );
        assert_eq!(nav.handle(&screen, Key::Previous), Ok(None));
        assert_eq!(nav.focused(), Some(0));
        let mut other = screen.clone();
        other.id = "another-instance".into();
        assert_eq!(nav.handle(&other, Key::Activate), Err(StaleScreen));
    }

    #[test]
    fn without_a_focused_choice_next_and_previous_focus_the_ends() {
        let screen = screen();
        let unfocused = || Navigation {
            screen_id: screen.id.clone(),
            focused: None,
        };
        let mut nav = unfocused();
        assert_eq!(nav.handle(&screen, Key::Activate), Ok(None));
        assert_eq!(nav.focused(), None);
        assert_eq!(nav.handle(&screen, Key::Next), Ok(None));
        assert_eq!(nav.focused(), Some(0));
        let mut nav = unfocused();
        assert_eq!(nav.handle(&screen, Key::Previous), Ok(None));
        assert_eq!(nav.focused(), Some(2));
        // Without an enabled choice, nothing is focused.
        let mut disabled = screen.clone();
        disabled.choices.iter_mut().for_each(|c| c.enabled = false);
        let mut nav = Navigation::new(&disabled);
        for key in [Key::Next, Key::Previous, Key::Activate] {
            assert_eq!(nav.handle(&disabled, key), Ok(None), "{key:?}");
            assert_eq!(nav.focused(), None);
        }
    }

    #[test]
    fn all_disabled_choices_produce_no_event() {
        let mut screen = screen();
        screen.choices.iter_mut().for_each(|c| c.enabled = false);
        let mut nav = Navigation::new(&screen);
        assert_eq!(nav.focused(), None);
        assert_eq!(nav.handle(&screen, Key::Activate), Ok(None));
    }

    #[test]
    fn cli_and_tui_produce_the_same_event() {
        let screen = screen();
        let mut nav = Navigation::new(&screen);
        nav.handle(&screen, Key::Next).unwrap();
        let tui_event = nav.handle(&screen, Key::Activate).unwrap().unwrap();
        let cli = manyui_cli::parse(&screen, &["c".into()]).unwrap();
        assert_eq!(cli, manyui_cli::Input::Select(tui_event));
    }

    #[test]
    fn document_projection_preserves_order_and_same_choice_event() {
        let document = Document::new(
            "screen".into(),
            "Title".into(),
            Widget::Group {
                id: "root".into(),
                label: "Group".into(),
                children: vec![
                    Widget::Text {
                        id: "help".into(),
                        text: "Details".into(),
                    },
                    Widget::Choice(Choice {
                        id: "a".into(),
                        label: "First".into(),
                        enabled: true,
                    }),
                    Widget::Choice(Choice {
                        id: "b".into(),
                        label: "Second".into(),
                        enabled: false,
                    }),
                ],
            },
        )
        .unwrap();
        let screen = document.choice_screen();
        let mut nav = Navigation::new(&screen);
        let event = nav.handle(&screen, Key::Activate).unwrap().unwrap();
        assert_eq!(
            manyui_cli::parse(&screen, &["a".into()]),
            Ok(manyui_cli::Input::Select(event))
        );
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| render_document(frame, frame.area(), &document, Some("a")).unwrap())
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..40).map(|x| buffer[(x, 3)].symbol()).collect();
        assert!(row.contains("First (a)"), "{row}");
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document(frame, frame.area(), &document, Some("b")),
                    Err(RenderError::InvalidFocus)
                )
            })
            .unwrap();
    }

    #[test]
    fn public_information_and_skipped_checks_have_localized_output() {
        let labels = Labels {
            unknown: "inconnu",
            not_provided: "absent",
            passed: "réussi",
            failed: "échoué",
            skipped: "ignoré",
            pending: "en attente",
            unavailable: "indisponible",
            warning: "Attention",
            caution: "à surveiller",
            critical: "critique",
            untrusted: "non vérifié",
            masked_field: "champ masqué",
            first_of_two: "1 sur 2",
            confirmation: "confirmation",
            empty: "vide",
            character: "caractère",
            characters: "caractères",
            cleared: "tout effacé",
            // A plain colon keeps this output unchanged (MUI-049).
            separator: ": ",
            ok: "OK",
            back: "Retour",
            key_ctrl: "Ctrl",
            key_shift: "Maj",
            key_alt: "Alt",
            key_delete: "Suppr",
            key_insert: "Inser",
            key_function: "F",
            key_enter: "Entrée",
            copy: "Copier",
            cut: "Couper",
            paste: "Coller",
            menu_hints: "Entrée choisir, Échap fermer",
            menu_closed: "Menu fermé : l’écran a changé",
            regions: "Régions",
            status: "État",
            icons: manyui_core::IconLabels {
                folder: "dossier",
                file: "fichier",
                text: "texte",
                document: "document",
                image: "image",
                audio: "audio",
                video: "vidéo",
                archive: "archive",
                code: "code",
                executable: "exécutable",
                link: "lien",
                home: "dossier personnel",
                desktop: "bureau",
                downloads: "téléchargements",
                computer: "ordinateur",
                drive: "disque",
                removable: "disque amovible",
                network: "réseau",
                trash: "corbeille",
                unknown: "inconnu",
            },
        };
        let doc = Document::new(
            "screen".into(),
            "Informations".into(),
            Widget::Group {
                id: "root".into(),
                label: "Contrôles".into(),
                children: vec![
                    Widget::Field {
                        id: "revision".into(),
                        label: "Révision".into(),
                        value: FieldValue::Unknown,
                    },
                    Widget::Check {
                        id: "verify".into(),
                        label: "Vérification".into(),
                        state: CheckState::Skipped,
                    },
                ],
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| {
                render_document_with_labels(frame, frame.area(), &doc, None, &labels).unwrap()
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let revision: String = (0..40).map(|x| buffer[(x, 2)].symbol()).collect();
        let check: String = (0..40).map(|x| buffer[(x, 3)].symbol()).collect();
        assert!(revision.contains("Révision: inconnu"), "{revision}");
        assert!(check.contains("Vérification: ignoré"), "{check}");
    }

    #[test]
    fn the_separator_joins_every_label_to_its_value() {
        // A marker separator (MUI-049): it appears wherever a label meets
        // its value, and no other colon is written but the time's.
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let doc = Document::new(
            "screen".into(),
            "Title".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Field {
                        id: "f".into(),
                        label: "Disk".into(),
                        value: FieldValue::Known("sda".into()),
                    },
                    Widget::Check {
                        id: "c".into(),
                        label: "Network".into(),
                        state: CheckState::Passed,
                    },
                    Widget::Warning {
                        id: "w".into(),
                        text: "Erases".into(),
                    },
                    Widget::Status {
                        id: "s".into(),
                        label: "Phase".into(),
                        value: "Ready".into(),
                        tone: manyui_core::StatusTone::Neutral,
                    },
                    Widget::Elapsed {
                        id: "e".into(),
                        label: "Time".into(),
                        seconds: 65,
                        running: false,
                        frame: 0,
                    },
                    Widget::SecretEntry {
                        id: "p".into(),
                        label: "Passphrase".into(),
                        repeat: None,
                        length: 3,
                        cursor: false,
                    },
                    Widget::Untrusted {
                        id: "u".into(),
                        label: "Log".into(),
                        lines: vec!["x".into()],
                    },
                ],
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(60, 16)).unwrap();
        terminal
            .draw(|frame| {
                render_document_with_labels(frame, frame.area(), &doc, None, &labels).unwrap()
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..16)
            .map(|y| (0..60).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        let screen = rows.join("\n");
        for joined in [
            "Disk => sda",
            "Network => passed",
            "Warning => Erases",
            "Phase => Ready",
            "Time => 1:05",
            "Passphrase => ***",
            "Log (unverified) =>",
        ] {
            assert!(screen.contains(joined), "{joined}\n{screen}");
        }
        assert!(!screen.contains(": "), "{screen}");
    }

    #[test]
    fn document_overflow_is_reported_and_controls_are_escaped() {
        let doc = Document::new(
            "screen".into(),
            "Title".into(),
            Widget::Group {
                id: "root".into(),
                label: "Group".into(),
                children: vec![
                    Widget::Text {
                        id: "one".into(),
                        text: "Line one".into(),
                    },
                    Widget::Text {
                        id: "two".into(),
                        text: "Line two".into(),
                    },
                ],
            },
        )
        .unwrap();
        let unsafe_doc = Document::new(
            "other".into(),
            "Title".into(),
            Widget::Text {
                id: "bad".into(),
                text: "line\nother".into(),
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_document(frame, Rect::new(0, 0, 30, 4), &doc, None),
                    Err(RenderError::ContentDoesNotFit)
                );
                assert_eq!(
                    render_document(frame, Rect::new(0, 0, 6, 6), &doc, None),
                    Err(RenderError::ContentDoesNotFit)
                );
                // One line per row here: the line feed is escaped
                // (MUI-057).
                assert_eq!(
                    render_document(frame, frame.area(), &unsafe_doc, None),
                    Ok(())
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (1..29).map(|x| buffer[(x, 1)].symbol()).collect();
        assert_eq!(row.trim_end(), "line<LF>other");
    }

    #[test]
    fn viewport_shows_focus_on_a_small_terminal() {
        let screen = screen();
        let mut terminal = Terminal::new(TestBackend::new(30, 4)).unwrap();
        terminal
            .draw(|frame| render_focused(frame, frame.area(), &screen, Some(2)).unwrap())
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..30).map(|x| buffer[(x, 2)].symbol()).collect();
        assert!(row.contains("Third (c)"), "{row}");
        terminal
            .draw(|frame| {
                assert_eq!(
                    render_focused(frame, Rect::new(0, 0, 0, 0), &screen, Some(2)),
                    Err(RenderError::AreaTooSmall)
                );
                assert_eq!(
                    render_focused(frame, Rect::new(0, 0, 6, 4), &screen, Some(2)),
                    Err(RenderError::FocusedChoiceTooWide)
                );
            })
            .unwrap();
    }

    /// One document per console widget (MUI-046), and one with an
    /// untrusted column.
    fn console_documents() -> Vec<Document> {
        use manyui_core::{Align, Column, FilterOption, LinkTarget, StatusTone, TableRow, Widget};
        let table = || Widget::Table {
            id: "t".into(),
            columns: vec![Column {
                header: "Secret header".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "r".into(),
                cells: vec!["secret cell".into()],
            }],
            window: None,
            focused: None,
        };
        let with = |widget: Widget| {
            Document::new(
                "s".into(),
                "T".into(),
                Widget::Group {
                    id: "g".into(),
                    label: String::new(),
                    children: vec![table(), widget],
                },
            )
            .unwrap()
        };
        vec![
            with(Widget::Link {
                id: "l".into(),
                label: "secret".into(),
                target: LinkTarget::Route("x".into()),
            }),
            with(Widget::Status {
                id: "st".into(),
                label: "secret".into(),
                value: "v".into(),
                tone: StatusTone::Neutral,
            }),
            with(Widget::Filter {
                id: "f".into(),
                applies_to: "t".into(),
                label: "secret".into(),
                options: vec![FilterOption {
                    id: "o".into(),
                    label: "O".into(),
                }],
                selected: None,
            }),
            with(Widget::Pager {
                id: "p".into(),
                applies_to: "t".into(),
                label: "secret".into(),
                previous: false,
                next: true,
            }),
            with(Widget::Untrusted {
                id: "u".into(),
                label: "secret".into(),
                lines: vec!["x".into()],
            }),
            Document::new("s".into(), "T".into(), table())
                .unwrap()
                .with_untrusted_column("t", 0)
                .unwrap(),
        ]
    }

    #[test]
    fn console_widgets_are_drawn() {
        for document in console_documents() {
            let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
            let mut result = Err(RenderError::AreaTooSmall);
            terminal
                .draw(|frame| result = render_document(frame, frame.area(), &document, None))
                .unwrap();
            assert_eq!(result, Ok(()));
        }
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::*;
    use manyui_core::{drawing_text, Stroke, StrokePoint, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(widget: Widget) -> Document {
        Document::new("pen".into(), "Tablet".into(), widget).unwrap()
    }

    fn rows(doc: &Document) -> String {
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal
            .draw(|frame| {
                render_document_with_labels(frame, frame.area(), doc, None, &Labels::english())
                    .unwrap()
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..8)
            .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// MUI-055: the TUI shows the text equivalent, exactly as a text
    /// holding it, and nothing of the strokes.
    #[test]
    fn a_drawing_shows_its_text_equivalent_only() {
        let drawing = screen(Widget::Drawing {
            id: "pad".into(),
            name: "Test area".into(),
            text: "2 strokes".into(),
            strokes: vec![
                Stroke {
                    points: vec![StrokePoint {
                        x: 0.0,
                        y: 1.0,
                        width: 0.5,
                    }],
                };
                2
            ],
        });
        let text = screen(Widget::Text {
            id: "pad".into(),
            text: drawing_text(&Labels::english(), "Test area", "2 strokes"),
        });
        let shown = rows(&drawing);
        assert!(shown.contains("Test area: 2 strokes"), "{shown}");
        assert_eq!(shown, rows(&text));
    }
}

#[cfg(test)]
mod instrument_tests {
    use super::*;
    use manyui_core::{instrument_text, InstrumentKind, TraitValue, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(widget: Widget) -> Document {
        Document::new("plant".into(), "Plant".into(), widget).unwrap()
    }

    fn rows(doc: &Document) -> String {
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal
            .draw(|frame| {
                render_document_with_labels(frame, frame.area(), doc, None, &Labels::english())
                    .unwrap()
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..8)
            .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// MUI-056: the TUI shows the text equivalent, exactly as a text
    /// holding it, and nothing of the traits.
    #[test]
    fn an_instrument_shows_its_text_equivalent_only() {
        let tank = screen(Widget::Instrument {
            id: "tank".into(),
            kind: InstrumentKind::Tank,
            name: "Tank 1".into(),
            text: "62 %, filling".into(),
            display: None,
            ranges: Vec::new(),
            traits: vec![
                ("value".into(), TraitValue::Number(62.0)),
                ("unit".into(), TraitValue::Text("%".into())),
            ],
        });
        let text = screen(Widget::Text {
            id: "tank".into(),
            text: instrument_text(&Labels::english(), "Tank 1", "62 %, filling"),
        });
        let shown = rows(&tank);
        assert!(shown.contains("Tank 1: 62 %, filling"), "{shown}");
        assert_eq!(shown, rows(&text));
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;
    use manyui_core::{text_entry_text, Widget};
    use ratatui::{
        backend::TestBackend, buffer::Buffer, layout::Position, style::Modifier, Terminal,
    };

    fn screen(children: Vec<Widget>) -> Document {
        Document::new(
            "name".into(),
            "Name".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children,
            },
        )
        .unwrap()
    }

    fn rows(doc: &Document) -> String {
        let mut terminal = Terminal::new(TestBackend::new(50, 8)).unwrap();
        terminal
            .draw(|frame| {
                render_document_with_labels(frame, frame.area(), doc, None, &Labels::english())
                    .unwrap()
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..8)
            .map(|y| (0..50).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// MUI-048: an unfocused text entry is drawn exactly as a text holding
    /// `{label}{separator}{value}`, then its error exactly as a warning.
    #[test]
    fn a_text_entry_is_drawn_as_text_then_its_error_as_a_warning() {
        let error = "Letters, digits and hyphens only";
        let entry = screen(vec![Widget::TextEntry {
            id: "host".into(),
            label: "Host name".into(),
            value: "node_1".into(),
            caret: 6,
            max_length: 63,
            enabled: true,
            error: Some(error.into()),
        }]);
        let as_text = screen(vec![
            Widget::Text {
                id: "host".into(),
                text: text_entry_text(": ", "Host name", "node_1"),
            },
            Widget::Warning {
                id: "error".into(),
                text: error.into(),
            },
        ]);
        let shown = rows(&entry);
        assert!(shown.contains("Host name: node_1"), "{shown}");
        assert!(shown.contains("Warning: Letters"), "{shown}");
        assert_eq!(shown, rows(&as_text));
    }

    fn host(value: &str, caret: u32) -> Widget {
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

    fn ok() -> Widget {
        Widget::Choice(manyui_core::Choice {
            id: "ok".into(),
            label: "OK".into(),
            enabled: true,
        })
    }

    /// The cells drawn by a controller `width` columns wide, and where the
    /// terminal's cursor is: at the origin when it was never placed.
    fn drawn(doc: &Document, c: &mut DocumentController, width: u16) -> (Buffer, Position) {
        let mut terminal = Terminal::new(TestBackend::new(width, 6)).unwrap();
        terminal
            .draw(|frame| {
                c.render(frame, frame.area(), doc, &Labels::english())
                    .unwrap();
            })
            .unwrap();
        let cursor = terminal.get_cursor_position().unwrap();
        (terminal.backend().buffer().clone(), cursor)
    }

    fn line(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    }

    fn reversed(buffer: &Buffer, x: u16, y: u16) -> bool {
        buffer[(x, y)].modifier.contains(Modifier::REVERSED)
    }

    /// MUI-048: the focused entry is drawn as when unfocused, but for the
    /// cell at the caret in reverse video, where the terminal's cursor is
    /// placed; without the focus, the cursor is not placed.
    #[test]
    fn the_focused_entry_marks_its_caret_and_places_the_cursor() {
        let doc = screen(vec![host("abc", 1), ok()]);
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_entry(), Some("host"));
        let (focused, cursor) = drawn(&doc, &mut c, 40);
        // "Host name: a" is 12 columns, after the frame's border.
        assert_eq!(focused[(13, 1)].symbol(), "b");
        assert!(reversed(&focused, 13, 1));
        assert!(!reversed(&focused, 12, 1) && !reversed(&focused, 14, 1));
        assert_eq!(cursor, Position::new(13, 1));
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("ok"));
        let (unfocused, cursor) = drawn(&doc, &mut c, 40);
        assert_eq!(cursor, Position::ORIGIN);
        assert!(!reversed(&unfocused, 13, 1));
        assert!(line(&focused, 1).contains("Host name: abc"));
        assert_eq!(line(&focused, 1), line(&unfocused, 1));
    }

    #[test]
    fn a_caret_at_the_end_marks_a_space_after_the_value() {
        let doc = screen(vec![host("abc", 3), ok()]);
        let mut c = DocumentController::new(&doc);
        let (buffer, cursor) = drawn(&doc, &mut c, 40);
        assert_eq!(buffer[(15, 1)].symbol(), " ");
        assert!(reversed(&buffer, 15, 1));
        assert_eq!(cursor, Position::new(15, 1));
    }

    /// MUI-057: a right-to-left value is drawn in visual order, and its
    /// caret on its character as drawn.
    #[test]
    fn the_caret_stays_on_its_character_in_visual_order() {
        let doc = screen(vec![host("\u{5E9}\u{5DC}\u{5D5}\u{5DD}", 1), ok()]);
        let mut c = DocumentController::new(&doc);
        let (buffer, cursor) = drawn(&doc, &mut c, 40);
        // "Host name: " is 11 columns, then the value from right to left:
        // its second character is the third cell.
        assert!(
            line(&buffer, 1).starts_with("\u{2502}Host name: \u{5DD}\u{5D5}\u{5DC}\u{5E9} "),
            "{}",
            line(&buffer, 1)
        );
        assert_eq!(buffer[(14, 1)].symbol(), "\u{5DC}");
        assert!(reversed(&buffer, 14, 1));
        assert!(!reversed(&buffer, 13, 1) && !reversed(&buffer, 15, 1));
        assert_eq!(cursor, Position::new(14, 1));
    }

    /// A row that wraps keeps its caret on the line that holds it.
    #[test]
    fn a_wrapped_entry_marks_the_caret_on_its_line() {
        let doc = screen(vec![host("abcdef", 2), ok()]);
        let mut c = DocumentController::new(&doc);
        // 14 columns inside the frame: "Host name:", then "abcdef".
        let (buffer, cursor) = drawn(&doc, &mut c, 16);
        assert_eq!(line(&buffer, 2), "│abcdef        │");
        assert_eq!(buffer[(3, 2)].symbol(), "c");
        assert!(reversed(&buffer, 3, 2));
        assert_eq!(cursor, Position::new(3, 2));
    }

    #[test]
    fn a_focused_entry_in_the_footer_places_the_cursor_there() {
        let doc = screen(vec![ok()]).with_footer(vec![host("ab", 0)]).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_entry(), Some("host"));
        // The footer is the frame's last inner line.
        let (buffer, cursor) = drawn(&doc, &mut c, 40);
        assert_eq!(buffer[(12, 4)].symbol(), "a");
        assert!(reversed(&buffer, 12, 4));
        assert_eq!(cursor, Position::new(12, 4));
    }

    #[test]
    fn an_entry_focus_must_be_drawn() {
        let doc = screen(vec![host("ab", 2), ok()]);
        let presentation = Presentation::new(Labels::english());
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| {
                let focus = Some(Focus::Entry("missing"));
                let result =
                    render_document_paged_focus(frame, frame.area(), &doc, focus, 0, &presentation);
                assert_eq!(result, Err(RenderError::InvalidFocus));
            })
            .unwrap();
    }
}
