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
//! again, so that its rest never arrives as keys. An answer that arrives
//! later still is read by crossterm, which parses it whole as a reply that
//! its `read` and `poll` never return, except in two cases that
//! [`KeyboardProtocol::is_late_answer`] recognises and drops (MK-15b), up
//! to [`KITTY_LATE_WINDOW`] after the query. So, after
//! [`KeyboardProtocol::enter`], key events must come through
//! [`KeyboardProtocol::read_event`], or each be given to
//! [`KeyboardProtocol::is_late_answer`] by a host with its own loop,
//! before [`crate::DocumentController::decode_key`]. A terminal that
//! answers neither query is not asked again, on resume or after a private
//! view.
//!
//! The answers are read byte by byte, so a key typed ahead of the query,
//! before any frame is drawn, is lost: its first byte is not an answer,
//! and ends the reading as malformed, the bytes of an escape sequence up to
//! where it stops looking like an answer with it; the rest arrives as keys,
//! and the answers later, as late answers.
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
use std::time::{Duration, Instant};

use ratatui::crossterm::{
    event::{
        self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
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

/// How long after [`KeyboardProtocol::enter`] an answer to its query is
/// still recognised and dropped (MUI-068 MK-15b): ten times
/// [`KITTY_QUERY_TIMEOUT`], for a slow link. This is the bound: an answer
/// later still, on a very slow link, may arrive as keys.
pub const KITTY_LATE_WINDOW: Duration = Duration::from_secs(2);

/// How long an Escape waits for more input, to tell the start of an answer
/// that crossterm cut after its Escape from the Escape key: the rest of an
/// answer comes in the same burst. During [`KITTY_LATE_WINDOW`], a real
/// Escape followed by another key within this time is dropped, which is
/// accepted: a person rarely types that fast.
const LOOKAHEAD: Duration = Duration::from_millis(20);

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
///
/// A terminal that answers neither query falls back once the wait is over,
/// with nothing pushed, and is never asked again: [`Self::resume`] and
/// [`crate::PrivateTerminal`] push the mode again only after a query that
/// succeeded. Its answers may still arrive later: read events with
/// [`Self::read_event`], or give each key event read from crossterm to
/// [`Self::is_late_answer`] before decoding it.
#[derive(Debug)]
pub struct KeyboardProtocol {
    input: KeyInput,
    late: LateAnswers,
}

impl KeyboardProtocol {
    /// Query the terminal and push the mode if it answers (MK-15, MK-15a);
    /// otherwise push nothing and keep `fallback`, the legacy mode of
    /// MK-13's table, such as [`KeyInput::from_env`]. Nothing is sent
    /// without raw mode, where the terminal would echo the answers, when
    /// standard output is not a terminal, or outside Unix. The query is sent
    /// once: nothing here asks again.
    pub fn enter(fallback: KeyInput) -> Self {
        let answer = query(KITTY_QUERY_TIMEOUT).unwrap_or(Answer::legacy(Late::Whole));
        let late = LateAnswers::after(answer.late, Instant::now());
        if answer.kitty {
            pop_on_panic();
            if push().is_ok() {
                return Self {
                    input: KeyInput::Kitty,
                    late,
                };
            }
        }
        Self {
            input: fallback,
            late,
        }
    }

    /// The next event from crossterm within `timeout`, or `None` once it is
    /// over, without the keys of answers to the query that arrived after
    /// the wait (MK-15b); other events, a resize or the mouse, pass. Use it
    /// instead of crossterm's `poll` and `read`; see [`Self::is_late_answer`]
    /// for what is dropped.
    pub fn read_event(&mut self, timeout: Duration) -> io::Result<Option<Event>> {
        let deadline = Instant::now() + timeout;
        let source = |left: Duration| -> io::Result<Option<Event>> {
            if event::poll(left)? {
                event::read().map(Some)
            } else {
                Ok(None)
            }
        };
        let more = || event::poll(LOOKAHEAD).unwrap_or(false);
        next_event(&mut self.late, deadline, source, more)
    }

    /// Whether `event`, a key event read from crossterm, belongs to an
    /// answer to the query that arrived after the wait, and is to be
    /// dropped before decoding (MK-15b), so that none of it is typed into a
    /// text entry or acts as a shortcut: for a host that reads crossterm's
    /// events itself, instead of [`Self::read_event`].
    ///
    /// Crossterm 0.28 parses a whole kitty answer, `CSI ? flags u`, and a
    /// whole device attributes answer, `CSI ? params c`, as replies that its
    /// `read` and `poll` never return, and keeps an answer split across
    /// reads in its buffer until it ends. Two paths still leak, and are what
    /// this recognises: an Escape that ends a read with nothing after it
    /// yet, which crossterm reads as the Escape key and the rest of the
    /// answer as printable keys; and the rest of an answer that the wait cut
    /// after reading its start, which arrives without it. So, for
    /// [`KITTY_LATE_WINDOW`] after the query, and only if an answer may
    /// still arrive: an Escape followed within 20 ms by more input, then
    /// `[`, `?`, digits and `;` up to `u` or `c`; and first, after a cut
    /// answer, its rest. An Escape pressed alone is kept, since nothing
    /// follows it at once; one followed by another key within 20 ms is
    /// dropped.
    pub fn is_late_answer(&mut self, event: &KeyEvent) -> bool {
        let more = || event::poll(LOOKAHEAD).unwrap_or(false);
        self.late.drops(event, Instant::now(), more)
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
    /// the terminal back in raw mode on the alternate screen; nothing, and
    /// no new query, when the first query did not succeed.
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

/// What the query gave (MK-15a, MK-15b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Answer {
    /// The kitty answer came first, within the wait.
    kitty: bool,
    /// What of the answers may still arrive.
    late: Late,
}

impl Answer {
    /// No kitty answer within the wait.
    fn legacy(late: Late) -> Self {
        Self { kitty: false, late }
    }

    /// The kitty answer, then the device attributes answer, within the wait.
    #[cfg_attr(not(unix), allow(dead_code))]
    fn kitty() -> Self {
        Self {
            kitty: true,
            late: Late::Nothing,
        }
    }
}

/// What of the answers may still arrive once the query is over.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Late {
    /// Nothing: the device attributes answer, the last one, was read, or no
    /// query was sent.
    Nothing,
    /// Either answer, whole.
    Whole,
    /// First the rest of an answer that the wait cut, then either answer.
    Tail,
}

/// Send the query to the terminal of this process and read its answers
/// (MK-15a).
#[cfg(unix)]
fn query(timeout: Duration) -> io::Result<Answer> {
    use std::io::IsTerminal;
    use std::os::fd::AsFd;
    let stdout = io::stdout();
    if !stdout.is_terminal() || !ratatui::crossterm::terminal::is_raw_mode_enabled()? {
        return Ok(Answer::legacy(Late::Nothing));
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
fn query(_timeout: Duration) -> io::Result<Answer> {
    Ok(Answer::legacy(Late::Nothing))
}

/// Write the query to `output`, then read the answers from `input` for at
/// most `timeout`: whether the kitty answer came before the device
/// attributes answer, and what may still arrive. Nothing past the end of
/// the device attributes answer is read. Bytes are read one at a time, so
/// a key typed ahead ends the reading as malformed and is lost, and the
/// answers then arrive late ([`Late::Whole`]).
#[cfg(unix)]
fn negotiate(
    input: std::os::fd::BorrowedFd<'_>,
    output: &mut impl io::Write,
    timeout: Duration,
) -> io::Result<Answer> {
    use rustix::event::{PollFd, PollFlags};
    use rustix::io::Errno;
    output.write_all(QUERY)?;
    output.flush()?;
    let mut deadline = std::time::Instant::now() + timeout;
    let mut extended = false;
    let mut bytes = Vec::with_capacity(32);
    loop {
        match answered(&bytes) {
            // An answer read to its end after the wait is too late.
            Some(Answered::Kitty) if !extended => return Ok(Answer::kitty()),
            Some(Answered::Kitty | Answered::Attributes) => {
                return Ok(Answer::legacy(Late::Nothing));
            }
            Some(Answered::Malformed) => return Ok(Answer::legacy(Late::Whole)),
            None => {}
        }
        if bytes.len() >= MAX_ANSWERS {
            return Ok(Answer::legacy(Late::Whole));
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
            let late = if inside_reply(&bytes) {
                Late::Tail
            } else {
                Late::Whole
            };
            return Ok(Answer::legacy(late));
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
            return Ok(Answer::legacy(Late::Whole));
        }
        let mut byte = [0u8; 1];
        match rustix::io::read(input, &mut byte) {
            // The terminal is gone.
            Ok(0) => return Ok(Answer::legacy(Late::Nothing)),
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

/// What the answers read so far say (MK-15a), once they say it.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answered {
    /// A kitty answer, `CSI ? flags u`, then the device attributes answer,
    /// `CSI ? params c`.
    Kitty,
    /// The device attributes answer alone.
    Attributes,
    /// Anything else.
    Malformed,
}

/// What the bytes read so far answer: `None` while an answer is still
/// incomplete.
#[cfg_attr(not(unix), allow(dead_code))]
fn answered(bytes: &[u8]) -> Option<Answered> {
    let mut rest = bytes;
    let mut kitty = false;
    loop {
        match reply(rest) {
            Reply::Partial => return None,
            Reply::Kitty(length) if !kitty => {
                kitty = true;
                rest = &rest[length..];
            }
            Reply::Attributes if kitty => return Some(Answered::Kitty),
            Reply::Attributes => return Some(Answered::Attributes),
            Reply::Kitty(_) | Reply::Malformed => return Some(Answered::Malformed),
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

/// Recognises, among crossterm's key events, the answers to the query
/// that arrive after the wait (MK-15b); see
/// [`KeyboardProtocol::is_late_answer`].
#[derive(Debug)]
struct LateAnswers {
    /// Until when an answer may still arrive; `None` once none can.
    until: Option<Instant>,
    /// The rest of a cut answer may come first, without its start.
    tail: bool,
    /// Where in an answer the last key dropped was.
    at: Within,
}

/// A place in an answer, `ESC [ ? params u` or `ESC [ ? params c`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Within {
    Start,
    Escape,
    Bracket,
    Params,
}

impl LateAnswers {
    /// After a query that ended at `now`, leaving `late` to arrive.
    fn after(late: Late, now: Instant) -> Self {
        Self {
            until: (late != Late::Nothing).then(|| now + KITTY_LATE_WINDOW),
            tail: late == Late::Tail,
            at: Within::Start,
        }
    }

    /// Whether `event`, read at `now`, is a key of a late answer, to be
    /// dropped; `more` says whether more input follows at once, and is
    /// asked only for an Escape that may start one.
    fn drops(&mut self, event: &KeyEvent, now: Instant, more: impl FnOnce() -> bool) -> bool {
        let Some(until) = self.until else {
            return false;
        };
        if now >= until {
            self.until = None;
            return false;
        }
        let key = match event.code {
            _ if event.kind != KeyEventKind::Press => None,
            KeyCode::Esc if event.modifiers.is_empty() => Some('\u{1b}'),
            KeyCode::Char(ch) if shift_at_most(event.modifiers) => Some(ch),
            _ => None,
        };
        // Only the first key may be the rest of a cut answer.
        let tail = std::mem::take(&mut self.tail);
        let escape = self.at == Within::Start && key == Some('\u{1b}') && more();
        let next = match (self.at, key) {
            (Within::Start, Some('\u{1b}')) if escape => Within::Escape,
            (Within::Escape, Some('[')) => Within::Bracket,
            (Within::Bracket, Some('?')) => Within::Params,
            (Within::Params, Some('0'..='9' | ';')) => Within::Params,
            (Within::Params, Some('u' | 'c')) => self.ended(key),
            // The rest of a cut answer, from any of its bytes on.
            (Within::Start, Some('[')) if tail => Within::Bracket,
            (Within::Start, Some('?')) if tail => Within::Params,
            (Within::Start, Some('0'..='9' | ';')) if tail => Within::Params,
            (Within::Start, Some('u' | 'c')) if tail => self.ended(key),
            _ => {
                self.at = Within::Start;
                return false;
            }
        };
        self.at = next;
        true
    }

    /// An answer ended with `key`: after the device attributes answer, the
    /// last one, nothing more can arrive.
    fn ended(&mut self, key: Option<char>) -> Within {
        if key == Some('c') {
            self.until = None;
        }
        Within::Start
    }
}

/// The next event of `source` before `deadline`, without the keys that
/// `late` drops; `source` is given the time left, and gives `None` once it
/// is over; `more` says whether more input follows at once.
fn next_event(
    late: &mut LateAnswers,
    deadline: Instant,
    mut source: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut more: impl FnMut() -> bool,
) -> io::Result<Option<Event>> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let Some(event) = source(left)? else {
            return Ok(None);
        };
        if let Event::Key(key) = &event {
            if late.drops(key, Instant::now(), &mut more) {
                continue;
            }
        }
        return Ok(Some(event));
    }
}

/// No modifier but Shift: how crossterm reports a printable byte.
fn shift_at_most(modifiers: KeyModifiers) -> bool {
    modifiers.difference(KeyModifiers::SHIFT).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DocumentController, DocumentKey};
    use manyui_core::{Choice, Document, Shortcut, ShortcutKey, TextEdit, Widget};

    const KITTY: &[u8] = b"\x1b[?0u";
    const ATTRIBUTES: &[u8] = b"\x1b[?62;22c";

    fn joined(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    /// MK-15a: the mode only for a kitty answer before the device
    /// attributes answer; waiting while either is incomplete.
    #[test]
    fn only_a_kitty_answer_first_enters_the_protocol() {
        let kitty = Some(Answered::Kitty);
        let attributes = Some(Answered::Attributes);
        assert_eq!(answered(&joined(&[KITTY, ATTRIBUTES])), kitty);
        assert_eq!(answered(b"\x1b[?1u\x1b[?6c"), kitty);
        // The device attributes alone: tmux and screen, or any terminal
        // without the protocol.
        assert_eq!(answered(ATTRIBUTES), attributes);
        // The kitty answer after the device attributes is too late.
        assert_eq!(answered(&joined(&[ATTRIBUTES, KITTY])), attributes);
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
            assert_eq!(answered(bytes), Some(Answered::Malformed), "{bytes:?}");
        }
    }

    /// Key events as crossterm makes them of `text` when an answer's
    /// Escape ends a read: the Escape key, then printable characters.
    fn keys(text: &str) -> Vec<KeyEvent> {
        text.chars()
            .map(|ch| match ch {
                '\u{1b}' => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                ch => KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            })
            .collect()
    }

    /// The events of `burst`, which arrives at once at `now`, that the
    /// filter lets through.
    fn passed(late: &mut LateAnswers, burst: &[KeyEvent], now: Instant) -> Vec<KeyEvent> {
        let mut passed = Vec::new();
        for (index, event) in burst.iter().enumerate() {
            if !late.drops(event, now, || index + 1 < burst.len()) {
                passed.push(*event);
            }
        }
        passed
    }

    /// Both answers, as a terminal sends them.
    const LATE: &str = "\u{1b}[?0u\u{1b}[?62;22c";

    fn choice(id: &str) -> Widget {
        Widget::Choice(Choice {
            id: id.into(),
            label: id.to_uppercase(),
            enabled: true,
        })
    }

    fn screen(children: Vec<Widget>) -> Document {
        let root = Widget::Group {
            id: "root".into(),
            label: String::new(),
            children,
        };
        Document::new("late".into(), "Late".into(), root).unwrap()
    }

    /// MK-15b: answers that arrive after the wait, the Escape of each cut
    /// from the rest as crossterm may read them, then a real key: only the
    /// key reaches the controller, typed into a text entry or acting as a
    /// bare-letter shortcut, and no Escape, `u`, `c` or digit does.
    /// Crossterm's parser is private, so this tests our own layer, given
    /// the events that parser makes of such answers.
    #[test]
    fn a_late_answer_then_a_key_reaches_only_the_key() {
        let entry = Widget::TextEntry {
            id: "name".into(),
            label: "Name".into(),
            value: String::new(),
            caret: 0,
            max_length: 63,
            enabled: true,
            error: None,
        };
        let typing = screen(vec![entry, choice("go")])
            .with_action("go")
            .unwrap();
        let mut acting = screen(vec![choice("u"), choice("c"), choice("o")]);
        for id in ["u", "c", "o"] {
            let key = ShortcutKey::Letter(id.chars().next().unwrap());
            acting = acting
                .with_action(id)
                .unwrap()
                .with_shortcut(id, Shortcut::new(key))
                .unwrap();
        }
        let typed = DocumentKey::Edit(TextEdit::Insert("o".into()));
        let acted = DocumentKey::Shortcut(Shortcut::new(ShortcutKey::Letter('o')));
        for (doc, key) in [(typing, typed), (acting, acted)] {
            let c = DocumentController::new(&doc);
            let now = Instant::now();
            let mut late = LateAnswers::after(Late::Whole, now);
            let mut events = passed(&mut late, &keys(LATE), now);
            events.extend(passed(&mut late, &keys("o"), now));
            let decoded: Vec<_> = events
                .iter()
                .filter_map(|event| c.decode_key(event))
                .collect();
            assert_eq!(decoded, [key]);
        }
    }

    /// MK-15b: an Escape pressed alone passes, as does anything once no
    /// answer can arrive: the wait is long over, the device attributes
    /// answer, the last one, was dropped, or the query ended without
    /// leaving one to arrive.
    #[test]
    fn only_answers_that_may_still_arrive_are_dropped() {
        let now = Instant::now();
        let escape = keys("\u{1b}");
        let mut late = LateAnswers::after(Late::Whole, now);
        assert_eq!(passed(&mut late, &escape, now), escape);
        // The kitty answer alone keeps the filter, for the other one.
        assert!(passed(&mut late, &keys("\u{1b}[?1u"), now).is_empty());
        assert_eq!(passed(&mut late, &escape, now), escape);
        // Not an answer: what differs passes.
        let other = keys("\u{1b}[A");
        assert_eq!(passed(&mut late, &other, now), &other[2..]);
        assert!(passed(&mut late, &keys("\u{1b}[?6c"), now).is_empty());
        let answer = keys(LATE);
        assert_eq!(passed(&mut late, &answer, now), answer);
        let mut late = LateAnswers::after(Late::Whole, now);
        assert_eq!(passed(&mut late, &answer, now + KITTY_LATE_WINDOW), answer);
        let mut late = LateAnswers::after(Late::Nothing, now);
        assert_eq!(passed(&mut late, &answer, now), answer);
        // A digit or `u` typed by the person, with no answer before it.
        let mut late = LateAnswers::after(Late::Whole, now);
        let typed = keys("2u");
        assert_eq!(passed(&mut late, &typed, now), typed);
    }

    /// MK-15b: the rest of an answer that the wait cut arrives first,
    /// without its start, and is dropped with the answer after it; a key
    /// first means no rest is coming.
    #[test]
    fn the_rest_of_a_cut_answer_is_dropped() {
        let now = Instant::now();
        for rest in ["0u\u{1b}[?62;22c", "?0u\u{1b}[?6c", "2;22c", ";22c", "c"] {
            let mut late = LateAnswers::after(Late::Tail, now);
            assert!(passed(&mut late, &keys(rest), now).is_empty(), "{rest:?}");
        }
        let mut late = LateAnswers::after(Late::Tail, now);
        let typed = keys("j2c");
        assert_eq!(passed(&mut late, &typed, now), typed);
    }

    /// MK-15b: `read_event` gives the events of its source but the keys of
    /// a late answer, then `None` once the source has nothing before the
    /// deadline, as crossterm's `poll` does; a resize passes.
    #[test]
    fn read_event_skips_late_answers() {
        use std::cell::RefCell;
        use std::collections::VecDeque;
        let key = Event::Key(keys("o")[0]);
        let mut queued: VecDeque<Event> = keys(LATE).into_iter().map(Event::Key).collect();
        queued.insert(2, Event::Resize(80, 24));
        queued.push_back(key.clone());
        let queued = RefCell::new(queued);
        let timeout = Duration::from_millis(500);
        let source = |left: Duration| -> io::Result<Option<Event>> {
            assert!(left <= timeout);
            Ok(queued.borrow_mut().pop_front())
        };
        let more = || !queued.borrow().is_empty();
        let mut late = LateAnswers::after(Late::Whole, Instant::now());
        let deadline = Instant::now() + timeout;
        let mut read = Vec::new();
        while let Some(event) = next_event(&mut late, deadline, source, more).unwrap() {
            read.push(event);
        }
        assert_eq!(read, [Event::Resize(80, 24), key]);
    }

    /// MK-15b: a terminal that answers neither query is never asked again,
    /// and nothing is pushed on resume or after a private view.
    #[test]
    fn a_failed_query_pushes_nothing_later() {
        let protocol = KeyboardProtocol {
            input: KeyInput::Legacy,
            late: LateAnswers::after(Late::Whole, Instant::now()),
        };
        protocol.suspend().unwrap();
        protocol.resume().unwrap();
        assert!(!PUSHED.load(Ordering::SeqCst));
        assert!(!pause_for_private());
        resume_after_private(false);
        assert!(!PUSHED.load(Ordering::SeqCst));
    }

    #[cfg(unix)]
    mod terminal {
        use super::*;
        use std::io::{Read, Write};
        use std::os::fd::AsFd;
        use std::os::unix::net::UnixStream;

        /// Negotiate over a socket pair, the terminal having written
        /// `answers`: the result, what the terminal received, and the bytes
        /// left unread.
        fn over(answers: &[u8], timeout: Duration) -> (Answer, Vec<u8>, Vec<u8>) {
            let (mut terminal, app) = UnixStream::pair().unwrap();
            terminal.write_all(answers).unwrap();
            let mut sent = Vec::new();
            let answer = negotiate(app.as_fd(), &mut sent, timeout).unwrap();
            app.set_nonblocking(true).unwrap();
            let mut left = vec![0; 64];
            let read = (&app).read(&mut left).unwrap_or(0);
            left.truncate(read);
            (answer, sent, left)
        }

        #[test]
        fn the_query_is_sent_and_only_the_answers_are_read() {
            let answers = joined(&[KITTY, ATTRIBUTES, b"j"]);
            let (answer, sent, left) = over(&answers, KITTY_QUERY_TIMEOUT);
            assert_eq!(answer, Answer::kitty());
            assert_eq!(sent, QUERY);
            // A key after the answers is left for the decoder.
            assert_eq!(left, b"j");
            let answers = joined(&[ATTRIBUTES, KITTY]);
            let (answer, _, left) = over(&answers, KITTY_QUERY_TIMEOUT);
            assert_eq!(answer, Answer::legacy(Late::Nothing));
            // Left for crossterm, which parses it whole as a reply.
            assert_eq!(left, KITTY);
        }

        /// MK-15a, MK-15b: a terminal that never answers, or answers in
        /// part, keeps the legacy mode once the timeout is over, and its
        /// answers may still arrive; an answer the timeout cuts is waited
        /// for once more, at most as long, and then its rest may arrive.
        #[test]
        fn a_terminal_that_does_not_answer_falls_back() {
            let timeout = Duration::from_millis(30);
            let cut: &[u8] = b"\x1b[?62;";
            for (answers, waits, late) in [
                (&b""[..], 1, Late::Whole),
                (KITTY, 1, Late::Whole),
                (cut, 2, Late::Tail),
            ] {
                let start = Instant::now();
                let (answer, _, left) = over(answers, timeout);
                assert_eq!(answer, Answer::legacy(late), "{answers:?}");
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
            let answer = negotiate(app.as_fd(), &mut sent, timeout).unwrap();
            assert_eq!(answer, Answer::legacy(Late::Nothing));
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
                let (answer, _, left) = over(ATTRIBUTES, KITTY_QUERY_TIMEOUT);
                assert_eq!(answer, Answer::legacy(Late::Nothing), "{term}");
                assert!(left.is_empty(), "{term}");
                assert_eq!(KeyInput::from_term(term), input);
            }
        }
    }
}
