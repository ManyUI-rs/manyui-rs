//! Clearing the terminal after content shown on screen only.
use std::io;

use ratatui::{backend::Backend, CompletedFrame, Frame, Terminal};

/// Borrows the terminal while a screen with on-screen-only content is shown,
/// and clears it when dropped: on a screen change, on a normal exit and while
/// unwinding from a panic. `Terminal::clear` erases the screen and resets
/// ratatui's buffers, so the next frame is a full redraw.
///
/// Limits: a process that aborts instead of unwinding does not run this; the
/// terminal restore hook must then leave the alternate screen. A Linux virtual
/// console has no alternate screen, and a serial or remote terminal keeps its
/// own scrollback of whatever was drawn. Memory that held the drawn cells is
/// overwritten, not zeroized.
///
/// With the `crossterm` feature, it pops the kitty keyboard protocol's mode
/// while it lives, if `KeyboardProtocol` pushed it, and pushes it again
/// when dropped or finished (MUI-068 MK-15): a private view takes no
/// shortcut (MK-04), and its keys arrive as legacy ones.
///
/// While one lives, [`crate::TerminalClipboard`] sends nothing to the
/// terminal's clipboard ([`crate::CopyError::PrivateView`], MUI-068 TC-06).
pub struct PrivateTerminal<'a, B: Backend> {
    terminal: &'a mut Terminal<B>,
    cleared: bool,
    /// Whether the kitty protocol's mode was popped for this view.
    #[cfg(feature = "crossterm")]
    keys_paused: bool,
}

impl<'a, B: Backend> PrivateTerminal<'a, B> {
    pub fn new(terminal: &'a mut Terminal<B>) -> Self {
        crate::copy::private_view_opened();
        Self {
            terminal,
            cleared: false,
            #[cfg(feature = "crossterm")]
            keys_paused: crate::kitty::pause_for_private(),
        }
    }

    /// Draw a frame; use `render_private_view` inside it.
    pub fn draw<F>(&mut self, render: F) -> io::Result<CompletedFrame<'_>>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.cleared = false;
        self.terminal.draw(render)
    }

    /// Clear now and report a failure, instead of waiting for the drop.
    pub fn finish(mut self) -> io::Result<()> {
        self.cleared = true;
        self.terminal.clear()
    }
}

impl<B: Backend> Drop for PrivateTerminal<'_, B> {
    fn drop(&mut self) {
        if !self.cleared {
            // Nothing better can be done with an error while dropping.
            let _ = self.terminal.clear();
        }
        // After the clear, so that the next screen has the mode again;
        // never while unwinding, once the panic hook has restored the
        // terminal.
        #[cfg(feature = "crossterm")]
        crate::kitty::resume_after_private(self.keys_paused && !std::thread::panicking());
        crate::copy::private_view_closed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        render_document_complete, render_document_paged, render_document_paged_with,
        render_private_view, MissingGlyphs, Presentation, RenderError, Theme,
    };
    use manyui_core::{Choice, Document, Labels, OnScreen, PrivateView, Widget};
    use ratatui::{backend::TestBackend, buffer::Buffer, style::Modifier};

    const KEY: &str = "EXAMPLE-RECOVERY-KEY";

    fn view(key: &str, qr_width: usize) -> PrivateView {
        let document = Document::new(
            "notice".into(),
            "Recovery key".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![
                    Widget::Text {
                        id: "intro".into(),
                        text: "Write this key down.".into(),
                    },
                    Widget::Slot { id: "key".into() },
                    Widget::Slot { id: "qr".into() },
                    Widget::Group {
                        id: "list".into(),
                        label: String::new(),
                        children: vec![Widget::Choice(Choice {
                            id: "ack".into(),
                            label: "I have written it down".into(),
                            enabled: true,
                        })],
                    },
                ],
            },
        )
        .unwrap();
        // A checkerboard stands in for real QR modules.
        let modules = (0..qr_width * qr_width)
            .map(|i| (i / qr_width + i) % 2 == 0)
            .collect();
        PrivateView::new(
            document,
            vec![
                ("key".into(), OnScreen::text(key.into())),
                (
                    "qr".into(),
                    OnScreen::matrix(
                        qr_width,
                        modules,
                        "QR code too large for this screen".into(),
                    )
                    .unwrap(),
                ),
            ],
        )
        .unwrap()
    }

    fn rows(buffer: &Buffer) -> Vec<String> {
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    fn presentation() -> Presentation<'static> {
        Presentation::console(Labels::english(), Theme::plain())
    }

    #[test]
    fn key_and_qr_are_drawn_completely_and_bold() {
        let view = view(KEY, 21);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let page =
                    render_private_view(frame, frame.area(), &view, Some("ack"), &presentation())
                        .unwrap();
                assert_eq!(page.max_offset, 0);
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let rows = rows(&buffer);
        let y = rows
            .iter()
            .position(|r| r.contains(KEY))
            .expect("key shown");
        let x = rows[y].chars().position(|c| c == 'E').unwrap();
        assert!(buffer[(x as u16, y as u16)]
            .modifier
            .contains(Modifier::BOLD));
        let qr_rows: Vec<_> = rows
            .iter()
            .filter(|r| r.contains(['\u{2588}', '\u{2580}', '\u{2584}']))
            .collect();
        // 21 modules + 2 * 2 quiet zone = 25, in half blocks: 13 rows.
        assert_eq!(qr_rows.len(), 13, "{rows:#?}");
        let first = qr_rows[0].trim_matches(|c| c == '\u{2502}');
        let left = first.chars().take_while(|c| *c == ' ').count();
        let right = first.chars().rev().take_while(|c| *c == ' ').count();
        assert!(left.abs_diff(right) <= 1, "centred: {left} vs {right}");
        assert!(rows.iter().any(|r| r.contains("> I have written it down")));
    }

    #[test]
    fn qr_falls_back_to_dim_text_when_it_does_not_fit() {
        let view = view(KEY, 41);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                render_private_view(frame, frame.area(), &view, Some("ack"), &presentation())
                    .unwrap();
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let rows = rows(&buffer);
        assert!(!rows.iter().any(|r| r.contains('\u{2588}')), "no blocks");
        let y = rows
            .iter()
            .position(|r| r.contains("QR code too large"))
            .expect("fallback shown");
        assert!(buffer[(1, y as u16)].modifier.contains(Modifier::DIM));
        assert!(rows.iter().any(|r| r.contains(KEY)), "key still shown");
    }

    #[test]
    fn public_renderers_refuse_slots_and_text_is_never_altered() {
        let view = view(KEY, 21);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                assert_eq!(
                    render_document_paged(
                        frame,
                        area,
                        view.document(),
                        None,
                        0,
                        &Labels::english()
                    ),
                    Err(RenderError::OnScreenOnly)
                );
                assert_eq!(
                    render_document_complete(
                        frame,
                        area,
                        view.document(),
                        None,
                        &Labels::english()
                    ),
                    Err(RenderError::OnScreenOnly)
                );
                for key in ["KEY\u{2013}WITH-DASH", "KEY\nTWO"] {
                    assert_eq!(
                        render_private_view(
                            frame,
                            area,
                            &self::view(key, 21),
                            None,
                            &presentation()
                        ),
                        Err(RenderError::UnsupportedOnScreenText),
                        "{key:?}"
                    );
                }
                // Too small even without the QR: refused, nothing partial.
                assert_eq!(
                    render_private_view(
                        frame,
                        ratatui::layout::Rect::new(0, 0, 80, 5),
                        &view,
                        Some("ack"),
                        &presentation()
                    ),
                    Err(RenderError::ContentDoesNotFit)
                );
            })
            .unwrap();
        assert!(!rows(terminal.backend().buffer()).concat().contains(KEY));
    }

    /// UT-15: on-screen content, and every text of a private view, keep
    /// refusing controls and bidirectional formatting characters; MUI-057
    /// applies to public text only.
    #[test]
    fn a_private_view_still_refuses_controls_and_bidirectional_characters() {
        let notice = |intro: &str| {
            let document = Document::new(
                "notice".into(),
                "Recovery key".into(),
                Widget::Group {
                    id: "body".into(),
                    label: String::new(),
                    children: vec![
                        Widget::Text {
                            id: "intro".into(),
                            text: intro.into(),
                        },
                        Widget::Slot { id: "key".into() },
                    ],
                },
            )
            .unwrap();
            PrivateView::new(document, vec![("key".into(), OnScreen::text(KEY.into()))]).unwrap()
        };
        let english = Labels::english();
        let plain = Presentation::new(english);
        let public = Document::new(
            "public".into(),
            "Notice".into(),
            Widget::Text {
                id: "intro".into(),
                text: "Write\u{7}this".into(),
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                for key in ["KEY\u{202E}1", "KEY\u{2067}1", "KEY\u{7}1"] {
                    assert_eq!(
                        render_private_view(frame, area, &view(key, 21), None, &plain),
                        Err(RenderError::UnsupportedOnScreenText),
                        "{key:?}"
                    );
                }
                for intro in ["Write \u{202E}this", "Write \u{2066}this", "Write\u{7}this"] {
                    assert_eq!(
                        render_private_view(frame, area, &notice(intro), None, &plain),
                        Err(RenderError::UnsupportedControl),
                        "{intro:?}"
                    );
                }
                // The same text in a public document is drawn, escaped.
                let page = render_document_paged(frame, area, &public, None, 0, &english);
                assert!(page.is_ok());
            })
            .unwrap();
        let drawn = rows(terminal.backend().buffer()).concat();
        assert!(drawn.contains("Write<U+0007>this"), "{drawn}");
        assert!(!drawn.contains(KEY));
    }

    /// UT-15, Installer's review: in a private view, a character the
    /// console font cannot draw refuses the frame even when the
    /// presentation replaces it elsewhere, and no script placeholder is
    /// drawn; a public document still replaces it.
    #[test]
    fn a_private_view_refuses_what_the_console_font_cannot_draw() {
        let notice = |intro: &str| {
            let document = Document::new(
                "notice".into(),
                "Recovery key".into(),
                Widget::Group {
                    id: "body".into(),
                    label: String::new(),
                    children: vec![
                        Widget::Text {
                            id: "intro".into(),
                            text: intro.into(),
                        },
                        Widget::Slot { id: "key".into() },
                    ],
                },
            )
            .unwrap();
            PrivateView::new(document, vec![("key".into(), OnScreen::text(KEY.into()))]).unwrap()
        };
        let english = Labels::english();
        // The console replaces by default (MissingGlyphs::Replace).
        let console = Presentation::console(english, Theme::plain());
        let public = Document::new(
            "public".into(),
            "Notice".into(),
            Widget::Text {
                id: "intro".into(),
                text: "Keep it \u{2603} safe".into(),
            },
        )
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                // Nor escapes it (UT-14b).
                let escape = Presentation {
                    missing_glyphs: MissingGlyphs::Escape,
                    ..console
                };
                for presentation in [&console, &escape] {
                    for intro in ["Keep it \u{2603} safe", "Keep it \u{5D0}\u{5D1} safe"] {
                        assert_eq!(
                            render_private_view(frame, area, &notice(intro), None, presentation),
                            Err(RenderError::MissingGlyph),
                            "{intro:?}"
                        );
                    }
                }
                // Text the font draws is drawn as before.
                assert!(
                    render_private_view(frame, area, &notice("Keep it safe"), None, &console)
                        .is_ok()
                );
            })
            .unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                let page = render_document_paged_with(frame, area, &public, None, 0, &console);
                assert!(page.is_ok());
            })
            .unwrap();
        let drawn = rows(terminal.backend().buffer()).concat();
        assert!(drawn.contains("Keep it ? safe"), "{drawn}");
        assert!(!drawn.contains('\u{FFFD}'), "{drawn}");
    }

    #[test]
    fn the_guard_clears_on_drop_and_while_unwinding() {
        let view = view(KEY, 21);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        {
            let mut private = PrivateTerminal::new(&mut terminal);
            private
                .draw(|frame| {
                    render_private_view(frame, frame.area(), &view, Some("ack"), &presentation())
                        .unwrap();
                })
                .unwrap();
        }
        assert!(!rows(terminal.backend().buffer()).concat().contains(KEY));

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut private = PrivateTerminal::new(&mut terminal);
            private
                .draw(|frame| {
                    render_private_view(frame, frame.area(), &view, Some("ack"), &presentation())
                        .unwrap();
                })
                .unwrap();
            assert!(rows(private.terminal.backend().buffer())
                .concat()
                .contains(KEY));
            panic!("simulated failure while the key is shown");
        }));
        assert!(result.is_err());
        assert!(!rows(terminal.backend().buffer()).concat().contains(KEY));

        let mut private = PrivateTerminal::new(&mut terminal);
        private
            .draw(|frame| {
                render_private_view(frame, frame.area(), &view, Some("ack"), &presentation())
                    .unwrap();
            })
            .unwrap();
        private.finish().unwrap();
        assert!(!rows(terminal.backend().buffer()).concat().contains(KEY));
    }

    #[test]
    fn the_first_draw_after_the_guard_is_a_full_redraw() {
        let view = view(KEY, 21);
        let public = Document::new(
            "next".into(),
            "Next".into(),
            Widget::Text {
                id: "t".into(),
                text: "Done.".into(),
            },
        )
        .unwrap();
        let draw_public = |terminal: &mut Terminal<TestBackend>| {
            terminal
                .draw(|frame| {
                    render_document_complete(
                        frame,
                        frame.area(),
                        &public,
                        None,
                        &Labels::english(),
                    )
                    .unwrap();
                })
                .unwrap();
            terminal.backend().buffer().clone()
        };
        let expected = draw_public(&mut Terminal::new(TestBackend::new(80, 24)).unwrap());

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        {
            let mut private = PrivateTerminal::new(&mut terminal);
            private
                .draw(|frame| {
                    render_private_view(frame, frame.area(), &view, Some("ack"), &presentation())
                        .unwrap();
                })
                .unwrap();
        }
        // Same cells as on a fresh terminal: nothing of the key survives the
        // diff against the frame drawn before the clear.
        assert_eq!(draw_public(&mut terminal), expected);
    }
}
