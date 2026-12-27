// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! The kitty keyboard protocol (MUI-068 MK-15, MK-15a): its query, its
//! fallback, and pushing and popping its disambiguation mode.
//!
//! The query is the kitty protocol's `CSI ? u` followed by a primary device
//! attributes request, `CSI c`, which every terminal answers. The mode is
//! pushed only if the kitty answer comes first, within
//! [`KITTY_QUERY_TIMEOUT`]; anything else, no answer, a partial or
//! malformed one, or the device attributes alone, keeps the legacy mode and
//! pushes nothing. The answers are read from the terminal byte by byte and
//! never reach the decoder: the reading stops at the end of the device
//! attributes answer, or at the first byte that is not an answer. An
//! answer the timeout cuts is read to its end, waiting at most as long
//! again, so that its rest never arrives as keys; an answer that arrives
//! whole after the timeout is read later by crossterm, which parses both
//! answers as replies, never as keys. A key pressed during the query,
//! before any frame is drawn, is lost.
//!
//! Only the disambiguation mode is pushed (`DISAMBIGUATE_ESCAPE_CODES`),
//! as MK-15 asks, not the mode that reports repeats and releases
//! (`REPORT_EVENT_TYPES`): a host that reads crossterm's events itself
//! would see every key twice. So a held key's repeats still arrive as
//! presses, and the guard of one shortcut outcome per revision stays
//! (MUI-061 IA-15); see [`crate::DocumentController::handle`].
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use std::time::Duration;

use ratatui::crossterm::{
    event::{KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags},
    ExecutableCommand,
};

use crate::KeyInput;

/// How long [`KeyboardProtocol::enter`] waits for the terminal's answers
/// (MUI-068 MK-15a, 200 ms as proposed).
pub const KITTY_QUERY_TIMEOUT: Duration = Duration::from_millis(200);

/// The kitty query, then the primary device attributes request.
#[cfg_attr(not(unix), allow(dead_code))]
const QUERY: &[u8] = b"\x1b[?u\x1b[c";

/// The most bytes read for both answers: a device attributes answer lists
/// a few parameters, and more is malformed.
#[cfg_attr(not(unix), allow(dead_code))]
const MAX_ANSWERS: usize = 128;

/// Whether the mode is pushed now, for the panic hook and private views.
static PUSHED: AtomicBool = AtomicBool::new(false);

/// The kitty keyboard protocol on the terminal of this process (MUI-068
/// MK-15), while this guard lives: its disambiguation mode is pushed only
/// if the terminal answered the query (MK-15a), and popped on drop, on a
/// panic, before a private view ([`crate::PrivateTerminal`]) and on
/// [`Self::suspend`].
///
/// Enter it once the terminal is in raw mode and on the alternate screen,
/// as `ratatui::init` leaves it, and before reading the first event; drop
/// it before `ratatui::restore`. Give its [`Self::input`] to each
/// [`crate::DocumentController`] (`set_key_input`):
///
/// ```no_run
/// use manyui_tui::{KeyInput, KeyboardProtocol};
///
/// let terminal = ratatui::init();
/// let keys = KeyboardProtocol::enter(KeyInput::from_env());
/// // controller.set_key_input(keys.input()), for each screen.
/// drop(keys);
/// drop(terminal);
/// ratatui::restore();
/// ```
///
/// The protocol asks terminals to keep a stack of modes per screen, so the
/// shell's main screen is not left in the mode even by a process that
/// exits without dropping the guard; on the alternate screen, the mode is
/// popped by the guard, and by the panic hook it installs before the hook
/// that was set, such as `ratatui::init`'s. One guard at a time.
#[derive(Debug)]
pub struct KeyboardProtocol {
    input: KeyInput,
}

impl KeyboardProtocol {
    /// Query the terminal and push the mode if it answers (MK-15, MK-15a);
    /// otherwise push nothing and keep `fallback`, the legacy mode of
    /// MK-13's table, such as [`KeyInput::from_env`]. Nothing is sent
    /// without raw mode, where the terminal would echo the answers, when
    /// standard output is not a terminal, or outside Unix.
    pub fn enter(fallback: KeyInput) -> Self {
        let kitty = query(KITTY_QUERY_TIMEOUT).unwrap_or(false);
        if kitty {
            pop_on_panic();
            if push().is_ok() {
                return Self {
                    input: KeyInput::Kitty,
                };
            }
        }
        Self { input: fallback }
    }

    /// What the terminal tells apart: [`KeyInput::Kitty`] when the mode was
    /// pushed, else the fallback given to [`Self::enter`].
    pub fn input(&self) -> KeyInput {
        self.input
    }

    /// Pop the mode before the process stops itself (`SIGTSTP`) or hands
    /// the terminal to another program, as the host restores the rest of
    /// the terminal (MK-15). In raw mode Ctrl+Z sends no signal: a host
    /// suspends only on its own decision.
    pub fn suspend(&self) -> io::Result<()> {
        pop()
    }

    /// Push the mode again after [`Self::suspend`], once the host has put
    /// the terminal back in raw mode on the alternate screen; nothing
    /// without the protocol.
    pub fn resume(&self) -> io::Result<()> {
        if self.input == KeyInput::Kitty {
            push()
        } else {
            Ok(())
        }
    }
}

impl Drop for KeyboardProtocol {
    fn drop(&mut self) {
        // Nothing better can be done with an error while dropping.
        let _ = pop();
    }
}

/// Push the disambiguation mode, once.
fn push() -> io::Result<()> {
    if PUSHED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES;
    let pushed = io::stdout()
        .execute(PushKeyboardEnhancementFlags(flags))
        .map(|_| ());
    if pushed.is_err() {
        PUSHED.store(false, Ordering::SeqCst);
    }
    pushed
}

/// Pop the mode if it is pushed.
fn pop() -> io::Result<()> {
    if !PUSHED.swap(false, Ordering::SeqCst) {
        return Ok(());
    }
    io::stdout()
        .execute(PopKeyboardEnhancementFlags)
        .map(|_| ())
}

/// Pop the mode before a private view (MK-15): whether it was pushed, and
/// so is to be pushed again after the view with [`resume_after_private`].
pub(crate) fn pause_for_private() -> bool {
    PUSHED.load(Ordering::SeqCst) && pop().is_ok()
}

/// Push the mode again after a private view, if [`pause_for_private`]
/// popped it.
pub(crate) fn resume_after_private(paused: bool) {
    if paused {
        // Nothing better can be done here: the next screen draws without
        // the mode, and its decoder reads legacy keys.
        let _ = push();
    }
}

/// Install, once, a panic hook that pops the mode, then runs the hook that
/// was set before it.
fn pop_on_panic() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = pop();
            previous(info);
        }));
    });
}

/// Send the query to the terminal of this process and read its answers:
/// whether the kitty answer came first (MK-15a).
#[cfg(unix)]
fn query(timeout: Duration) -> io::Result<bool> {
    use std::io::IsTerminal;
    use std::os::fd::AsFd;
    let stdout = io::stdout();
    if !stdout.is_terminal() || !ratatui::crossterm::terminal::is_raw_mode_enabled()? {
        return Ok(false);
    }
    // Where crossterm reads its keys: standard input when it is the
    // terminal, else the controlling terminal.
    let stdin = io::stdin();
    if stdin.is_terminal() {
        negotiate(stdin.as_fd(), &mut stdout.lock(), timeout)
    } else {
        let tty = std::fs::File::options()
            .read(true)
            .write(true)
            .open("/dev/tty")?;
        negotiate(tty.as_fd(), &mut stdout.lock(), timeout)
    }
}

/// No kitty protocol outside Unix: the Windows console has none.
#[cfg(not(unix))]
fn query(_timeout: Duration) -> io::Result<bool> {
    Ok(false)
}

/// Write the query to `output`, then read the answers from `input` for at
/// most `timeout`: whether the kitty answer came before the device
/// attributes answer. Nothing past the end of the device attributes answer
/// is read.
#[cfg(unix)]
fn negotiate(
    input: std::os::fd::BorrowedFd<'_>,
    output: &mut impl io::Write,
    timeout: Duration,
) -> io::Result<bool> {
    use rustix::event::{PollFd, PollFlags};
    use rustix::io::Errno;
    output.write_all(QUERY)?;
    output.flush()?;
    let mut deadline = std::time::Instant::now() + timeout;
    let mut extended = false;
    let mut bytes = Vec::with_capacity(32);
    loop {
        if let Some(kitty) = answered(&bytes) {
            // An answer read to its end after the timeout is too late.
            return Ok(kitty && !extended);
        }
        if bytes.len() >= MAX_ANSWERS {
            return Ok(false);
        }
        let mut left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() && !extended && inside_reply(&bytes) {
            // Read the rest of a cut answer, which would otherwise arrive
            // as keys; the mode is not pushed for it.
            extended = true;
            deadline = std::time::Instant::now() + timeout;
            left = timeout;
        }
        if left.is_zero() {
            return Ok(false);
        }
        let millis = i32::try_from(left.as_millis()).unwrap_or(i32::MAX).max(1);
        let mut fds = [PollFd::new(&input, PollFlags::IN)];
        match rustix::event::poll(&mut fds, millis) {
            // The deadline, checked again above.
            Ok(0) | Err(Errno::INTR) => continue,
            Ok(_) => {}
            Err(error) => return Err(error.into()),
        }
        // A terminal that cannot be polled, as macOS reports a device with
        // `POLLNVAL`, is never read, which could block: legacy mode.
        if !fds[0].revents().contains(PollFlags::IN) {
            return Ok(false);
        }
        let mut byte = [0u8; 1];
        match rustix::io::read(input, &mut byte) {
            Ok(0) => return Ok(false),
            Ok(_) => bytes.push(byte[0]),
            Err(Errno::INTR | Errno::AGAIN) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// Whether `bytes`, which answer nothing yet, end inside a reply: a
/// started device attributes answer, or a started kitty one, so that the
/// rest of it, read later by crossterm, would be keys.
#[cfg_attr(not(unix), allow(dead_code))]
fn inside_reply(bytes: &[u8]) -> bool {
    let rest = match reply(bytes) {
        Reply::Kitty(length) => &bytes[length..],
        _ => bytes,
    };
    !rest.is_empty()
}

/// What the bytes read so far answer (MK-15a): `None` while an answer is
/// still incomplete, `Some(true)` once a kitty answer, `CSI ? flags u`, is
/// followed by the device attributes answer, `CSI ? params c`, and
/// `Some(false)` for the device attributes answer alone or anything
/// malformed.
#[cfg_attr(not(unix), allow(dead_code))]
fn answered(bytes: &[u8]) -> Option<bool> {
    let mut rest = bytes;
    let mut kitty = false;
    loop {
        match reply(rest) {
            Reply::Partial => return None,
            Reply::Kitty(length) if !kitty => {
                kitty = true;
                rest = &rest[length..];
            }
            Reply::Attributes => return Some(kitty),
            Reply::Kitty(_) | Reply::Malformed => return Some(false),
        }
    }
}

/// The reply at the start of `bytes`.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Debug, PartialEq, Eq)]
enum Reply {
    /// Its start so far, or nothing yet.
    Partial,
    /// The kitty answer, this many bytes long.
    Kitty(usize),
    /// The device attributes answer, the last one.
    Attributes,
    Malformed,
}

#[cfg_attr(not(unix), allow(dead_code))]
fn reply(bytes: &[u8]) -> Reply {
    const START: &[u8] = b"\x1b[?";
    let start = bytes.len().min(START.len());
    if bytes[..start] != START[..start] {
        return Reply::Malformed;
    }
    for (index, &byte) in bytes.iter().enumerate().skip(START.len()) {
        let params = &bytes[START.len()..index];
        let flags = !params.is_empty() && !params.contains(&b';');
        match byte {
            b'0'..=b'9' | b';' => {}
            b'u' if flags => return Reply::Kitty(index + 1),
            b'c' if !params.is_empty() => return Reply::Attributes,
            _ => return Reply::Malformed,
        }
    }
    Reply::Partial
}

#[cfg(test)]
mod tests {
    use super::*;

    const KITTY: &[u8] = b"\x1b[?0u";
    const ATTRIBUTES: &[u8] = b"\x1b[?62;22c";

    fn joined(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    /// MK-15a: the mode only for a kitty answer before the device
    /// attributes answer; waiting while either is incomplete.
    #[test]
    fn only_a_kitty_answer_first_enters_the_protocol() {
        assert_eq!(answered(&joined(&[KITTY, ATTRIBUTES])), Some(true));
        assert_eq!(answered(b"\x1b[?1u\x1b[?6c"), Some(true));
        // The device attributes alone: tmux and screen, or any terminal
        // without the protocol.
        assert_eq!(answered(ATTRIBUTES), Some(false));
        // The kitty answer after the device attributes is too late.
        assert_eq!(answered(&joined(&[ATTRIBUTES, KITTY])), Some(false));
        // Incomplete: still waiting, until the timeout.
        let both = joined(&[KITTY, ATTRIBUTES]);
        for cut in 0..both.len() {
            assert_eq!(answered(&both[..cut]), None, "{cut}");
        }
        // Malformed.
        for bytes in [
            &b"x"[..],
            b"\x1b[u",
            b"\x1b[?u\x1b[?6c",
            b"\x1b[?1;2u\x1b[?6c",
            b"\x1b[?c",
            b"\x1b[?1u\x1b[?1u\x1b[?6c",
            b"\x1b[?1ux",
            b"\x1b[?6;x",
            b"\x1b\x1b",
        ] {
            assert_eq!(answered(bytes), Some(false), "{bytes:?}");
        }
    }

    #[cfg(unix)]
    mod terminal {
        use super::*;
        use std::io::{Read, Write};
        use std::os::fd::AsFd;
        use std::os::unix::net::UnixStream;
        use std::time::Instant;

        /// Negotiate over a socket pair, the terminal having written
        /// `answers`: the result, what the terminal received, and the bytes
        /// left unread.
        fn over(answers: &[u8], timeout: Duration) -> (bool, Vec<u8>, Vec<u8>) {
            let (mut terminal, app) = UnixStream::pair().unwrap();
            terminal.write_all(answers).unwrap();
            let mut sent = Vec::new();
            let kitty = negotiate(app.as_fd(), &mut sent, timeout).unwrap();
            app.set_nonblocking(true).unwrap();
            let mut left = vec![0; 64];
            let read = (&app).read(&mut left).unwrap_or(0);
            left.truncate(read);
            (kitty, sent, left)
        }

        #[test]
        fn the_query_is_sent_and_only_the_answers_are_read() {
            let answers = joined(&[KITTY, ATTRIBUTES, b"j"]);
            let (kitty, sent, left) = over(&answers, KITTY_QUERY_TIMEOUT);
            assert!(kitty);
            assert_eq!(sent, QUERY);
            // A key after the answers is left for the decoder.
            assert_eq!(left, b"j");
            let answers = joined(&[ATTRIBUTES, KITTY]);
            let (kitty, _, left) = over(&answers, KITTY_QUERY_TIMEOUT);
            assert!(!kitty);
            // Left for crossterm, which parses it as a reply.
            assert_eq!(left, KITTY);
        }

        /// MK-15a: a terminal that never answers, or answers in part,
        /// keeps the legacy mode once the timeout is over; an answer the
        /// timeout cuts is waited for once more, at most as long.
        #[test]
        fn a_terminal_that_does_not_answer_falls_back() {
            let timeout = Duration::from_millis(30);
            let cut: &[u8] = b"\x1b[?62;";
            for (answers, waits) in [(&b""[..], 1), (KITTY, 1), (cut, 2)] {
                let start = Instant::now();
                let (kitty, _, left) = over(answers, timeout);
                assert!(!kitty, "{answers:?}");
                assert!(left.is_empty(), "{answers:?}");
                assert!(start.elapsed() >= timeout * waits, "{answers:?}");
            }
        }

        /// MK-15a: an answer completed after the timeout is read to its
        /// end, so that none of it arrives as keys, and is too late to
        /// enter the protocol.
        #[test]
        fn a_late_answer_is_read_and_refused() {
            let timeout = Duration::from_millis(100);
            let (mut terminal, app) = UnixStream::pair().unwrap();
            terminal.write_all(b"\x1b[?0u\x1b[?6").unwrap();
            let late = std::thread::spawn(move || {
                std::thread::sleep(timeout * 3 / 2);
                terminal.write_all(b"2c").unwrap();
                terminal
            });
            let mut sent = Vec::new();
            assert!(!negotiate(app.as_fd(), &mut sent, timeout).unwrap());
            let _terminal = late.join().unwrap();
            app.set_nonblocking(true).unwrap();
            let mut left = [0; 8];
            assert!((&app).read(&mut left).is_err(), "{left:?}");
        }

        /// MK-13, MK-15a: tmux and GNU screen answer the device attributes
        /// themselves, and keep their legacy rows of MK-13's table.
        #[test]
        fn tmux_and_screen_keep_their_legacy_rows() {
            for (term, input) in [
                ("tmux-256color", KeyInput::LegacyXterm),
                ("screen-256color", KeyInput::LegacyScreen),
                ("vt100", KeyInput::Legacy),
            ] {
                let (kitty, _, left) = over(ATTRIBUTES, KITTY_QUERY_TIMEOUT);
                assert!(!kitty && left.is_empty(), "{term}");
                assert_eq!(KeyInput::from_term(term), input);
            }
        }
    }
}
