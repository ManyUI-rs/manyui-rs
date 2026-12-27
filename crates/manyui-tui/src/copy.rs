// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Public text sent to the terminal's clipboard with OSC 52 (MUI-068 §7b,
//! TC-01 to TC-10): the TUI's counterpart of `manyui-desktop`'s
//! `Surface::copy_text`. See [`TerminalClipboard`].
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use manyui_core::is_public_text;

use crate::Presentation;

/// The longest text [`TerminalClipboard::copy_text`] sends, in bytes of
/// UTF-8 before Base64 (5,464 bytes after it, 5,473 with the sequence's
/// start and end): some terminals and multiplexers drop or cut a longer
/// OSC 52 sequence, and a host would report as sent a text that never
/// arrived whole (TC-04). Linux's `PATH_MAX` is 4,096 bytes too, its
/// terminating NUL included, so any path fits.
pub const OSC52_MAX_TEXT: usize = 4096;

/// OSC, `52`, and `c`, the clipboard selection.
const OSC52_START: &[u8] = b"\x1b]52;c;";

/// ST, ECMA-48's string terminator.
const ST: &[u8] = b"\x1b\\";

/// The prefixes of the `TERM`s that are sent OSC 52, those of
/// [`crate::KeyInput::LegacyXterm`]: `xterm*` (`xterm-256color`, which
/// VTE, Konsole, Alacritty, WezTerm, foot, Terminal.app and iTerm2 report,
/// and `xterm-kitty`), `tmux*`, `alacritty`, `foot*` and `wezterm`.
const OSC52_TERMS: [&str; 5] = ["xterm", "tmux", "alacritty", "foot", "wezterm"];

/// The standard Base64 alphabet (RFC 4648 §4), which OSC 52 takes.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The sequence was written to the terminal and flushed. Whether the
/// terminal put the text in the clipboard is unknown: it may ignore OSC 52,
/// ask the person first, or drop it (TC-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopySent;

/// Why nothing was sent, each a reason a host can show. Never contains the
/// text, and nothing here logs it (MUI-018). More reasons may come: match
/// with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyError {
    /// The text holds a control character (a line break included) or a
    /// bidirectional formatting character ([`manyui_core::is_public_text`],
    /// TC-02).
    Text,
    /// The text is longer than [`OSC52_MAX_TEXT`] bytes (TC-04).
    TooLong,
    /// Standard output is not a terminal, but a pipe or a file, which would
    /// keep the text (TC-05).
    NotATerminal,
    /// The terminal is not known to take OSC 52 (TC-05): the console
    /// profile ([`Presentation::console`]), or a `TERM` of `linux`, `dumb`,
    /// `screen*` outside tmux, none, or one not known.
    Unsupported,
    /// A private view is shown (TC-06): a [`crate::PrivateTerminal`] lives,
    /// or the last frame drawn was a private view
    /// ([`crate::render_private_view`], whichever entry point drew it), and
    /// no public frame has been drawn since.
    PrivateView,
    /// Writing to the terminal failed; part of the sequence may have been
    /// written.
    Failed,
}

/// The terminal's clipboard, reached with OSC 52 (MUI-068 TC-01), for a
/// "Copy path" or a "Copy ID" the person asks for.
///
/// The terminal owns the clipboard, the TUI only writes to it:
/// [`Self::copy_text`] writes `ESC ] 52 ; c ; <base64> ESC \` to standard
/// output and cannot know whether the terminal took the text, asked the
/// person first, or ignored it. So `Ok` means sent, never copied (TC-03):
/// a host says "Path sent to the terminal's clipboard", not "Path copied".
/// Over SSH the sequence reaches the person's own terminal, and so their
/// clipboard.
///
/// What the terminal is, a terminal or not, its `TERM` and the console
/// profile, is read once, when this is made; whether a private view is
/// shown, on each call. [`Self::available`] tells a host, before it offers
/// its command, whether a copy can be sent at all.
///
/// **Terminator.** ST, `ESC \`, ECMA-48's string terminator, never BEL.
/// Every terminal that takes OSC 52 (xterm, tmux, kitty, foot, WezTerm,
/// Alacritty, VTE, Konsole, iTerm2) accepts either, and BEL is also the
/// bell: where the sequence is not parsed as an OSC, it would ring.
///
/// **tmux.** The sequence is the plain one, never wrapped in tmux's DCS
/// passthrough (`ESC P tmux; …`). tmux passes it on to the outer terminal
/// only with `set -g set-clipboard on`: its default, `external`, drops an
/// application's OSC 52 (TC-07). GNU screen forwards it only through a
/// passthrough, so `screen*` outside tmux is [`CopyError::Unsupported`].
///
/// **Only on request.** A host calls [`Self::copy_text`] for a command the
/// person chose, never on a timer, on focus or on a new screen, and only
/// with public text (MUI-018): never a secret or on-screen-only content,
/// which would stay in the clipboard (TC-08, TC-09).
///
/// ```no_run
/// use manyui_core::Labels;
/// use manyui_tui::{CopyError, Presentation, TerminalClipboard};
///
/// let presentation = Presentation::new(Labels::english());
/// let mut clipboard = TerminalClipboard::from_env(&presentation);
/// // When the person chooses "Copy path" on a row:
/// match clipboard.copy_text("/home/me/notes.txt") {
///     Ok(_) => { /* "Path sent to the terminal's clipboard" */ }
///     Err(CopyError::Text) => { /* "This path cannot be copied" */ }
///     Err(_) => { /* "This terminal has no clipboard here" */ }
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalClipboard {
    /// Why this terminal is sent nothing, whatever the text; `None` when it
    /// is sent OSC 52.
    refusal: Option<CopyError>,
}

impl TerminalClipboard {
    /// The terminal of this process: whether standard output is a
    /// terminal, its `TERM`, whether `TMUX` is set, and whether
    /// `presentation` is the console profile, as [`Self::new`] takes them.
    pub fn from_env(presentation: &Presentation<'_>) -> Self {
        let term = std::env::var("TERM").unwrap_or_default();
        let inside_tmux = std::env::var_os("TMUX").is_some_and(|v| !v.is_empty());
        let is_terminal = io::stdout().is_terminal();
        Self::new(&term, inside_tmux, is_terminal, presentation)
    }

    /// A terminal named `term`, as in `TERM`, inside tmux or not, and a
    /// terminal or not (TC-05): for a host that writes elsewhere than to
    /// standard output, through [`Self::copy_text_to`].
    ///
    /// It is sent OSC 52 when it is a terminal, `presentation` is not the
    /// console profile (`console_font`, a Linux virtual console, where OSC
    /// 52 means nothing), and `term` starts with `xterm`, `tmux`,
    /// `alacritty`, `foot` or `wezterm`, or with `screen` inside tmux, whose
    /// default `TERM` it is. Any other `term`, `linux`, `dumb`, `vt100`, an
    /// empty or an unknown one included, is [`CopyError::Unsupported`]: a
    /// terminal that does not know the sequence may print it.
    pub fn new(
        term: &str,
        inside_tmux: bool,
        is_terminal: bool,
        presentation: &Presentation<'_>,
    ) -> Self {
        let refusal = if !is_terminal {
            Some(CopyError::NotATerminal)
        } else if presentation.console_font || !takes_osc52(term, inside_tmux) {
            Some(CopyError::Unsupported)
        } else {
            None
        };
        Self { refusal }
    }

    /// Whether a copy can be sent now, whatever the text: for a host that
    /// offers its "Copy path" command only where it can work, or tells why
    /// not.
    ///
    /// # Errors
    ///
    /// [`CopyError::PrivateView`] while a private view is shown, else
    /// [`CopyError::NotATerminal`] or [`CopyError::Unsupported`].
    pub fn available(&self) -> Result<(), CopyError> {
        if private_view_shown() {
            return Err(CopyError::PrivateView);
        }
        self.refusal.map_or(Ok(()), Err)
    }

    /// Send `text` to the terminal's clipboard with OSC 52, on standard
    /// output, as the person asked (a path, an ID). Public text only
    /// (MUI-018), and only on the person's request, never on a timer.
    ///
    /// The host passes only text the person sees as public: the check
    /// ([`manyui_core::is_public_text`]) is of form, not of secrecy, and a
    /// secret of plain characters passes it. Never a masked field's value,
    /// a secret entry's, or on-screen-only content (TC-09).
    ///
    /// `Ok` means sent: the terminal may ignore it, ask the person first,
    /// or, inside tmux without `set-clipboard on`, never get it (TC-03,
    /// TC-07).
    ///
    /// # Errors
    ///
    /// Those of [`Self::available`] first, then [`CopyError::Text`] for a
    /// control or bidirectional formatting character, [`CopyError::TooLong`]
    /// past [`OSC52_MAX_TEXT`] bytes, and [`CopyError::Failed`] when
    /// standard output refused the bytes. A refusal writes nothing.
    pub fn copy_text(&mut self, text: &str) -> Result<CopySent, CopyError> {
        self.copy_text_to(&mut io::stdout().lock(), text)
    }

    /// [`Self::copy_text`], written to `output` rather than standard output:
    /// the terminal's own writer, such as a backend writing to standard
    /// error or a web terminal's. The sequence is written whole, in one
    /// call, then flushed, so that no frame is drawn in its middle.
    ///
    /// # Errors
    ///
    /// As [`Self::copy_text`].
    pub fn copy_text_to(
        &mut self,
        output: &mut impl Write,
        text: &str,
    ) -> Result<CopySent, CopyError> {
        self.available()?;
        let sequence = osc52(text)?;
        let written = output.write_all(&sequence).and_then(|()| output.flush());
        written.map(|()| CopySent).map_err(|_| CopyError::Failed)
    }
}

/// Whether a terminal named `term` is sent OSC 52 (TC-05).
fn takes_osc52(term: &str, inside_tmux: bool) -> bool {
    if term.starts_with("screen") {
        // tmux's default `TERM`; GNU screen itself would need a
        // passthrough, which is never sent.
        inside_tmux
    } else {
        OSC52_TERMS.iter().any(|prefix| term.starts_with(prefix))
    }
}

/// The OSC 52 sequence that sends `text` to the clipboard, or why not.
fn osc52(text: &str) -> Result<Vec<u8>, CopyError> {
    if !is_public_text(text) {
        return Err(CopyError::Text);
    }
    if text.len() > OSC52_MAX_TEXT {
        return Err(CopyError::TooLong);
    }
    let encoded = text.len().div_ceil(3) * 4;
    let mut sequence = Vec::with_capacity(OSC52_START.len() + encoded + ST.len());
    sequence.extend_from_slice(OSC52_START);
    base64(text.as_bytes(), &mut sequence);
    sequence.extend_from_slice(ST);
    Ok(sequence)
}

/// Append `bytes` in standard Base64, padded with `=` (RFC 4648 §4).
fn base64(bytes: &[u8], output: &mut Vec<u8>) {
    for chunk in bytes.chunks(3) {
        let mut group = [0u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let bits = (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
        // One byte gives two characters, two give three, three give four.
        for index in 0..4 {
            if index <= chunk.len() {
                let sextet = (bits >> (18 - 6 * index)) & 0x3f;
                output.push(BASE64[sextet as usize]);
            } else {
                output.push(b'=');
            }
        }
    }
}

/// Whether a private view is shown (TC-06): how many
/// [`crate::PrivateTerminal`]s are alive, and whether the last frame drawn
/// was a private view, whichever entry point drew it.
struct Private {
    /// [`crate::PrivateTerminal`]s alive.
    views: AtomicUsize,
    /// A private view was drawn ([`crate::render_private_view`]) and no
    /// public frame since.
    frame: AtomicBool,
}

impl Private {
    const fn new() -> Self {
        Self {
            views: AtomicUsize::new(0),
            frame: AtomicBool::new(false),
        }
    }
}

/// One state for the process, since the terminal is; in this crate's unit
/// tests, one per thread, so that tests running side by side do not see
/// each other's views.
#[cfg(not(test))]
static PRIVATE: Private = Private::new();

#[cfg(test)]
thread_local! {
    static PRIVATE: Private = const { Private::new() };
}

/// Run `f` on whether a private view is shown.
fn private<T>(f: impl FnOnce(&Private) -> T) -> T {
    #[cfg(not(test))]
    {
        f(&PRIVATE)
    }
    #[cfg(test)]
    {
        PRIVATE.with(f)
    }
}

/// A [`crate::PrivateTerminal`] lives, until [`private_view_closed`].
pub(crate) fn private_view_opened() {
    private(|state| state.views.fetch_add(1, Ordering::SeqCst));
}

/// A [`crate::PrivateTerminal`] counted by [`private_view_opened`] is gone.
pub(crate) fn private_view_closed() {
    private(|state| {
        // Never below zero: a wrapped count would come back to zero while
        // a view is shown.
        // A compare-exchange loop rather than `fetch_update`, which newer
        // toolchains deprecate and the minimum supported Rust lacks a
        // replacement for.
        let views = &state.views;
        let mut current = views.load(Ordering::SeqCst);
        while let Some(next) = current.checked_sub(1) {
            match views.compare_exchange(current, next, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
    });
}

/// A private view is being drawn, before anything of it is: marked even
/// when the frame is then refused, since the terminal may still show an
/// earlier one.
pub(crate) fn private_frame_drawn() {
    private(|state| state.frame.store(true, Ordering::SeqCst));
}

/// A public frame was drawn without error: no private view is on screen,
/// unless a [`crate::PrivateTerminal`] still lives.
pub(crate) fn public_frame_drawn() {
    private(|state| state.frame.store(false, Ordering::SeqCst));
}

/// Whether a private view is shown: a [`crate::PrivateTerminal`] lives, or
/// the last frame drawn was a private view.
fn private_view_shown() -> bool {
    private(|state| {
        let views = state.views.load(Ordering::SeqCst);
        views > 0 || state.frame.load(Ordering::SeqCst)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        render_document, render_document_complete, render_document_paged, render_private_view,
        DocumentController, PrivateTerminal, RenderError, Theme,
    };
    use manyui_core::{Choice, Document, Labels, OnScreen, PrivateView, Widget};
    use ratatui::{backend::TestBackend, layout::Rect, Frame, Terminal};

    /// What copying gives, and the bytes written.
    type Copied = (Result<CopySent, CopyError>, Vec<u8>);

    /// A terminal named `term`, outside tmux, with the default profile.
    fn named(term: &str) -> TerminalClipboard {
        fresh();
        TerminalClipboard::new(term, false, true, &Presentation::new(Labels::english()))
    }

    /// No private frame left by a test that ran before on this thread.
    fn fresh() {
        public_frame_drawn();
    }

    fn copy(clipboard: &mut TerminalClipboard, text: &str) -> Copied {
        let mut output = Vec::new();
        let result = clipboard.copy_text_to(&mut output, text);
        (result, output)
    }

    /// Refused, with nothing written.
    fn refused(error: CopyError) -> Copied {
        (Err(error), Vec::new())
    }

    fn encoded(bytes: &[u8]) -> String {
        let mut output = Vec::new();
        base64(bytes, &mut output);
        String::from_utf8(output).unwrap()
    }

    #[test]
    fn base64_matches_rfc_4648() {
        for (bytes, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encoded(bytes.as_bytes()), expected, "{bytes:?}");
        }
        assert_eq!(encoded(&[0xff, 0xfe, 0x00]), "//4A");
        assert_eq!(encoded(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn a_known_text_is_sent_as_one_osc_52_sequence_ended_by_st() {
        let mut clipboard = named("xterm-256color");
        assert_eq!(clipboard.available(), Ok(()));
        let (result, output) = copy(&mut clipboard, "/home/me/été.txt");
        assert_eq!(result, Ok(CopySent));
        assert_eq!(output, b"\x1b]52;c;L2hvbWUvbWUvw6l0w6kudHh0\x1b\\");
        let (result, output) = copy(&mut clipboard, "");
        assert_eq!(result, Ok(CopySent));
        assert_eq!(output, b"\x1b]52;c;\x1b\\");
    }

    #[test]
    fn the_length_cap_counts_bytes_before_base64() {
        let mut clipboard = named("xterm-256color");
        let (result, output) = copy(&mut clipboard, &"a".repeat(OSC52_MAX_TEXT));
        assert_eq!(result, Ok(CopySent));
        assert_eq!(output.len(), 7 + 5464 + 2);
        assert!(output.starts_with(OSC52_START) && output.ends_with(ST));
        // One byte more, or one character of two bytes at the end.
        let too_long = [
            "a".repeat(OSC52_MAX_TEXT + 1),
            format!("{}é", "a".repeat(OSC52_MAX_TEXT - 1)),
        ];
        for text in too_long {
            let copied = copy(&mut clipboard, &text);
            assert_eq!(copied, refused(CopyError::TooLong));
        }
    }

    #[test]
    fn controls_and_bidirectional_formatting_characters_are_refused() {
        let mut clipboard = named("xterm-256color");
        for text in [
            "a\nb",
            "a\r",
            "a\tb",
            "\u{7}",
            "\u{1b}\\",
            "a\u{9c}b",
            "\u{202e}txt.exe",
            "a\u{2067}b",
            "\u{200e}",
        ] {
            let copied = copy(&mut clipboard, text);
            assert_eq!(copied, refused(CopyError::Text), "{text:?}");
        }
        // Right-to-left letters are text.
        assert_eq!(copy(&mut clipboard, "سجل").0, Ok(CopySent));
    }

    #[test]
    fn terminals_not_known_to_take_osc_52_are_refused() {
        let unsupported = Err(CopyError::Unsupported);
        for term in [
            "linux",
            "dumb",
            "",
            "vt100",
            "vt220",
            "screen",
            "screen-256color",
            "rxvt",
        ] {
            let mut clipboard = named(term);
            assert_eq!(clipboard.available(), unsupported, "{term:?}");
            // Before the text is looked at.
            for text in ["/home/me", "a\nb"] {
                let copied = copy(&mut clipboard, text);
                assert_eq!(copied, refused(CopyError::Unsupported), "{term:?}");
            }
        }
    }

    #[test]
    fn known_terminals_and_screen_inside_tmux_are_sent() {
        fresh();
        let default = Presentation::new(Labels::english());
        for term in [
            "xterm",
            "xterm-256color",
            "xterm-kitty",
            "tmux-256color",
            "alacritty",
            "foot",
            "foot-extra",
            "wezterm",
        ] {
            assert_eq!(named(term).available(), Ok(()), "{term:?}");
        }
        for term in ["screen", "screen-256color", "screen.xterm-256color"] {
            let mut clipboard = TerminalClipboard::new(term, true, true, &default);
            assert_eq!(clipboard.available(), Ok(()), "{term:?}");
            assert_eq!(copy(&mut clipboard, "id-42").0, Ok(CopySent));
        }
    }

    #[test]
    fn the_console_profile_is_refused() {
        fresh();
        let console = Presentation::console(Labels::english(), Theme::plain());
        for term in ["linux", "xterm-256color"] {
            let mut clipboard = TerminalClipboard::new(term, false, true, &console);
            assert_eq!(clipboard.available(), Err(CopyError::Unsupported));
            let copied = copy(&mut clipboard, "/home/me");
            assert_eq!(copied, refused(CopyError::Unsupported));
        }
    }

    #[test]
    fn standard_output_that_is_not_a_terminal_is_refused() {
        fresh();
        let default = Presentation::new(Labels::english());
        for term in ["xterm-256color", "linux"] {
            let mut clipboard = TerminalClipboard::new(term, false, false, &default);
            assert_eq!(clipboard.available(), Err(CopyError::NotATerminal));
            let copied = copy(&mut clipboard, "/home/me");
            assert_eq!(copied, refused(CopyError::NotATerminal));
        }
    }

    #[test]
    fn nothing_is_sent_while_a_private_view_is_shown() {
        let mut clipboard = named("xterm-256color");
        let mut terminal = Terminal::new(TestBackend::new(20, 4)).unwrap();
        {
            let _private = PrivateTerminal::new(&mut terminal);
            assert_eq!(clipboard.available(), Err(CopyError::PrivateView));
            let copied = copy(&mut clipboard, "/home/me");
            assert_eq!(copied, refused(CopyError::PrivateView));
        }
        assert_eq!(copy(&mut clipboard, "/home/me").0, Ok(CopySent));
        let private = PrivateTerminal::new(&mut terminal);
        assert_eq!(clipboard.available(), Err(CopyError::PrivateView));
        private.finish().unwrap();
        assert_eq!(clipboard.available(), Ok(()));
        // Before the terminal's own refusal.
        let mut console = named("linux");
        let _private = PrivateTerminal::new(&mut terminal);
        assert_eq!(console.available(), Err(CopyError::PrivateView));
        let copied = copy(&mut console, "/home/me");
        assert_eq!(copied, refused(CopyError::PrivateView));
    }

    #[test]
    fn a_write_that_fails_is_failed() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("closed"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut clipboard = named("xterm-256color");
        let sent = clipboard.copy_text_to(&mut Closed, "/home/me");
        assert_eq!(sent, Err(CopyError::Failed));
    }

    /// A screen whose body holds `first`, then a list of one choice.
    fn document(id: &str, first: Widget) -> Document {
        let list = Widget::Group {
            id: "list".into(),
            label: String::new(),
            children: vec![Widget::Choice(Choice {
                id: "ack".into(),
                label: "Done".into(),
                enabled: true,
            })],
        };
        let body = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![first, list],
        };
        Document::new(id.into(), "Title".into(), body).unwrap()
    }

    fn public() -> Document {
        let text = Widget::Text {
            id: "path".into(),
            text: "/home/me".into(),
        };
        document("files", text)
    }

    fn private_view() -> PrivateView {
        let document = document("notice", Widget::Slot { id: "key".into() });
        let key = OnScreen::text("ABCD-1234".into());
        PrivateView::new(document, vec![("key".into(), key)]).unwrap()
    }

    /// Draw a private view with `render_private_view`, without a
    /// `PrivateTerminal`, as Installer does.
    fn draw_private(terminal: &mut Terminal<TestBackend>) {
        let (view, presentation) = (private_view(), Presentation::new(Labels::english()));
        terminal
            .draw(|frame| {
                let area = frame.area();
                let drawn = render_private_view(frame, area, &view, None, &presentation);
                drawn.unwrap();
            })
            .unwrap();
    }

    /// After a private view drawn directly, copies are refused until `draw`
    /// draws a public frame (TC-06).
    fn cleared_by(draw: impl FnOnce(&mut Frame<'_>, Rect, &Document)) {
        let mut clipboard = named("xterm-256color");
        let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
        draw_private(&mut terminal);
        assert_eq!(clipboard.available(), Err(CopyError::PrivateView));
        let copied = copy(&mut clipboard, "/home/me");
        assert_eq!(copied, refused(CopyError::PrivateView));
        let document = public();
        terminal
            .draw(|frame| {
                let area = frame.area();
                draw(frame, area, &document);
            })
            .unwrap();
        assert_eq!(clipboard.available(), Ok(()));
        assert_eq!(copy(&mut clipboard, "/home/me").0, Ok(CopySent));
    }

    #[test]
    fn render_document_clears_the_private_frame() {
        cleared_by(|frame, area, document| {
            render_document(frame, area, document, None).unwrap();
        });
    }

    #[test]
    fn render_clears_the_private_frame() {
        cleared_by(|frame, area, document| {
            let screen = document.choice_screen();
            crate::render(frame, area, &screen).unwrap();
        });
    }

    #[test]
    fn render_document_paged_clears_the_private_frame() {
        cleared_by(|frame, area, document| {
            let labels = Labels::english();
            let drawn = render_document_paged(frame, area, document, None, 0, &labels);
            drawn.unwrap();
        });
    }

    #[test]
    fn render_document_complete_clears_the_private_frame() {
        cleared_by(|frame, area, document| {
            let labels = Labels::english();
            let drawn = render_document_complete(frame, area, document, None, &labels);
            drawn.unwrap();
        });
    }

    #[test]
    fn the_controller_clears_the_private_frame() {
        cleared_by(|frame, area, document| {
            let mut controller = DocumentController::new(document);
            let drawn = controller.render(frame, area, document, &Labels::english());
            drawn.unwrap();
        });
    }

    #[test]
    fn a_refused_private_frame_counts_and_a_refused_public_frame_clears_nothing() {
        let mut clipboard = named("xterm-256color");
        let mut terminal = Terminal::new(TestBackend::new(2, 2)).unwrap();
        let (view, document) = (private_view(), public());
        let labels = Labels::english();
        let presentation = Presentation::new(labels);
        terminal
            .draw(|frame| {
                let area = frame.area();
                let drawn = render_private_view(frame, area, &view, None, &presentation);
                assert_eq!(drawn.err(), Some(RenderError::AreaTooSmall));
                let drawn = render_document_paged(frame, area, &document, None, 0, &labels);
                assert_eq!(drawn.err(), Some(RenderError::AreaTooSmall));
                let drawn = render_document(frame, area, &document, None);
                assert_eq!(drawn.err(), Some(RenderError::AreaTooSmall));
            })
            .unwrap();
        assert_eq!(clipboard.available(), Err(CopyError::PrivateView));
        let copied = copy(&mut clipboard, "/home/me");
        assert_eq!(copied, refused(CopyError::PrivateView));
    }
}
