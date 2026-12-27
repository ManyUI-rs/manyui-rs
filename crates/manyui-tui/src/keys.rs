// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Shortcuts in a terminal (MUI-068 §4): which declared shortcuts
//! `manyui-tui` receives (MK-12 to MK-15), how a crossterm key event names
//! one, and how its hint is written (MK-19).
//!
//! Without a keyboard protocol a terminal sends bytes, and some keys send
//! the same ones: Ctrl+I is Tab, Ctrl+M is Enter, Ctrl+H is Backspace and
//! Ctrl+J is a line feed, Ctrl+Shift+R is Ctrl+R, and Alt+R is Escape then
//! `r`. A shortcut that cannot be told apart is never decoded and its hint
//! is never shown (MK-12); it stays reachable from the menu (IA-16). With
//! the kitty keyboard protocol ([`KeyInput::Kitty`], MK-15), these keys
//! arrive as escape codes of their own.
//!
//! Ctrl with a letter reaches the TUI only while the terminal is in raw
//! mode, with `ISIG` and `IEXTEN` off, as crossterm's `enable_raw_mode`
//! sets it. Outside raw mode the terminal's line discipline takes them
//! first: Ctrl+C sends SIGINT, Ctrl+Z suspends the process, Ctrl+V quotes
//! the next key, and so on. The renderer's keys of Cut, Paste, Select all
//! and Undo, Ctrl+X, Ctrl+V, Ctrl+A and Ctrl+Z (SC-05), and every
//! Ctrl+letter shortcut of a host, need it.
use manyui_core::{Document, Labels, Shortcut, ShortcutKey, StandardCommand, Widget};

/// What the terminal's keyboard input tells apart, which decides the
/// shortcuts `manyui-tui` receives (MUI-068 MK-12, MK-13) and the hints it
/// shows. Set it with [`crate::DocumentController::set_key_input`].
///
/// Every mode assumes raw mode (see [`KeyInput::receives`]). The legacy
/// ones are without a keyboard protocol; [`KeyInput::Kitty`] is entered
/// only once the terminal has answered the protocol's query
/// (`KeyboardProtocol`, with the `crossterm` feature, MK-15, MK-15a). More
/// modes may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeyInput {
    /// A terminal that may send a function key, Delete or Insert alike
    /// with or without Shift or Ctrl: the Linux virtual console, whose
    /// keymap decides what these keys send, vt100 and serial terminals,
    /// and any terminal not known to do better. The default, so that no
    /// hint is shown for a key that may not arrive.
    #[default]
    Legacy,
    /// [`Self::Legacy`] inside GNU screen (`TERM=screen*`), whose prefix
    /// key is Ctrl+A: screen keeps it, so the renderer's Select all key
    /// (SC-05), and any Ctrl+A shortcut, is not received.
    LegacyScreen,
    /// A terminal that reports Shift and Ctrl with the function keys,
    /// Delete and Insert in xterm's modifier parameters, such as
    /// `ESC [ 3 ; 2 ~` for Shift+Delete: `xterm-256color` and the
    /// terminals that report it, and tmux.
    LegacyXterm,
    /// The kitty keyboard protocol's disambiguation mode (MUI-068 MK-15),
    /// pushed once the terminal has answered its query
    /// (`KeyboardProtocol::enter`, MK-15a), never from `TERM`: a key with
    /// Ctrl or Alt, Escape, and the function keys, Delete and Insert with
    /// any modifier arrive as escape codes of their own, so Alt with a
    /// letter, Ctrl with I, M, H and J and Ctrl with a digit are told apart.
    /// A key that types text, a letter alone or with Shift, still arrives
    /// as that text, so Shift is read from the letter's case.
    Kitty,
}

impl KeyInput {
    /// The input of a terminal named `term`, as in `TERM`, without a
    /// keyboard protocol (MK-13): [`Self::LegacyXterm`] for `xterm*`
    /// (`xterm-256color`, which Terminal.app, iTerm2, VTE, Konsole,
    /// Alacritty, WezTerm and foot report, and `xterm-kitty`), `tmux*`
    /// (tmux sends xterm's parameters, its `xterm-keys`, on by default since
    /// 2.4), `alacritty`, `foot*` and `wezterm`; [`Self::LegacyScreen`] for
    /// `screen*` (`screen`, `screen-256color`, `screen.xterm-256color`);
    /// [`Self::Legacy`] for every other name, `linux`, `vt100` and an
    /// unknown one included: a modifier is never guessed.
    pub fn from_term(term: &str) -> Self {
        const XTERM: [&str; 5] = ["xterm", "tmux", "alacritty", "foot", "wezterm"];
        if term.starts_with("screen") {
            Self::LegacyScreen
        } else if XTERM.iter().any(|prefix| term.starts_with(prefix)) {
            Self::LegacyXterm
        } else {
            Self::Legacy
        }
    }

    /// [`Self::from_term`] with the `TERM` of this process; [`Self::Legacy`]
    /// without one.
    pub fn from_env() -> Self {
        std::env::var("TERM").map_or(Self::Legacy, |term| Self::from_term(&term))
    }

    /// Whether `manyui-tui` receives `shortcut` with this input (MUI-068
    /// MK-12 to MK-14): a key that arrives as itself, and never as another
    /// key's bytes. Without a keyboard protocol:
    ///
    /// - Ctrl with a letter, except I, M, H and J, which send Tab, Enter,
    ///   Backspace and a line feed; C, which is Interrupt (SC-07); and S and
    ///   Q, XOFF and XON, which a serial link with flow control keeps;
    /// - a letter alone, or with Shift as an upper-case character, and a
    ///   digit alone;
    /// - F1 to F12, Delete and Insert alone, and with Shift or Ctrl only
    ///   in [`Self::LegacyXterm`]; never Shift+Insert, which the terminal
    ///   takes for its own paste (MK-10a);
    /// - never Alt (MK-14), never Ctrl with Shift, and never Ctrl or Shift
    ///   with a digit;
    /// - in [`Self::LegacyScreen`], never Ctrl+A, GNU screen's prefix key.
    ///
    /// With the kitty protocol ([`Self::Kitty`], MK-15), every shortcut of
    /// the vocabulary, the reserved ones aside, which the core refuses,
    /// but:
    ///
    /// - Ctrl+C, Interrupt (SC-07), and Ctrl+S and Ctrl+Q, never received by
    ///   `manyui-tui` (MK-12);
    /// - Ctrl with Shift on a letter or a digit (MK-15b): terminal emulators
    ///   keep, or let the person bind, more of these keys than those MK-12
    ///   names, such as T, N, W and F, and an unknowable set counts as not
    ///   received; Ctrl with Shift on a function key, Delete or Insert is;
    /// - Shift with a digit, which types another character, sent as text;
    /// - Shift+Insert, and Alt+Shift+Insert, which the terminal takes for its
    ///   own paste (MK-10a).
    ///
    /// This assumes raw mode, with `ISIG` and `IEXTEN` off, as crossterm's
    /// `enable_raw_mode` sets it: outside it Ctrl+C sends SIGINT, Ctrl+Z
    /// suspends, Ctrl+V quotes the next key, and Ctrl+X, Ctrl+V, Ctrl+A
    /// and Ctrl+Z (SC-05), like any Ctrl+letter shortcut, may never reach
    /// the TUI.
    ///
    /// Whether a document may bind the key is the core's check
    /// ([`manyui_core::DocumentError::ReservedShortcut`]).
    pub fn receives(self, shortcut: &Shortcut) -> bool {
        match self {
            Self::Legacy => legacy_receives(shortcut, false),
            Self::LegacyScreen => {
                let prefix = shortcut.primary && shortcut.key == ShortcutKey::Letter('a');
                !prefix && legacy_receives(shortcut, false)
            }
            Self::LegacyXterm => legacy_receives(shortcut, true),
            Self::Kitty => kitty_receives(shortcut),
        }
    }

    /// Whether Shift on a letter is read from the character's case, as in
    /// every mode without a keyboard protocol (MUI-068 MK-12): Caps Lock
    /// then sends `X` for `x` and `x` for Shift+X, so a screen that binds
    /// both a letter alone and the letter with Shift receives neither (see
    /// [`case_pairs`]), and Shift with a letter that is alone one of the
    /// TUI's own scroll keys, such as Shift+B, is never received (see
    /// [`case_swapped`]). Ctrl with a letter sends one control byte whatever
    /// the case, so Caps Lock changes nothing there, and Ctrl with Shift is
    /// never received (MK-13).
    ///
    /// The kitty protocol's disambiguation mode ([`Self::Kitty`]) changes
    /// nothing here: a key that types text, a letter alone or with Shift,
    /// still arrives as that text, `X` with Shift or with Caps Lock alike.
    /// It reports the real Shift, and Caps Lock apart, only on the keys it
    /// sends as escape codes, with Ctrl or Alt, which this rule does not
    /// cover. Only its mode that reports every key as an escape code would
    /// tell them apart, and that mode would also send text keys as key
    /// codes, which a text entry cannot take without the text they type.
    pub(crate) fn shift_from_case(self) -> bool {
        match self {
            Self::Legacy | Self::LegacyScreen | Self::LegacyXterm | Self::Kitty => true,
        }
    }
}

/// [`KeyInput::receives`] without a keyboard protocol; `parameters` says
/// whether the terminal reports modifiers with the function keys, Delete
/// and Insert.
fn legacy_receives(shortcut: &Shortcut, parameters: bool) -> bool {
    let Shortcut {
        primary,
        shift,
        alt,
        key,
    } = *shortcut;
    // Alt+X is Escape then X (MK-14), and Ctrl+Shift+X sends what Ctrl+X
    // sends (MK-13).
    if alt || (primary && shift) {
        return false;
    }
    match key {
        ShortcutKey::Letter(letter) if letter.is_ascii_lowercase() => {
            !primary || !matches!(letter, 'i' | 'm' | 'h' | 'j' | 'c' | 's' | 'q')
        }
        // With Shift a digit types another character, and Ctrl with a
        // digit sends nothing or what another key sends.
        ShortcutKey::Digit(digit) => digit <= 9 && !primary && !shift,
        ShortcutKey::F(number) if (1..=12).contains(&number) => parameters || !(primary || shift),
        ShortcutKey::Delete => parameters || !(primary || shift),
        ShortcutKey::Insert => !shift && (parameters || !primary),
        _ => false,
    }
}

/// [`KeyInput::receives`] with the kitty keyboard protocol (MK-15).
fn kitty_receives(shortcut: &Shortcut) -> bool {
    let Shortcut {
        primary,
        shift,
        alt,
        key,
    } = *shortcut;
    match key {
        ShortcutKey::Letter(letter) if letter.is_ascii_lowercase() => {
            // Interrupt, XOFF and XON (SC-07, MK-12), and Ctrl with Shift,
            // which terminal emulators keep or let the person bind (MK-15b).
            !primary || !(shift || matches!(letter, 'c' | 's' | 'q'))
        }
        // With Shift alone a digit types another character, and Ctrl with
        // Shift is the emulator's (MK-15b).
        ShortcutKey::Digit(digit) => digit <= 9 && (!shift || (alt && !primary)),
        ShortcutKey::F(number) => (1..=12).contains(&number),
        ShortcutKey::Delete => true,
        // Shift+Insert is the terminal's paste (MK-10a).
        ShortcutKey::Insert => !shift || primary,
        _ => false,
    }
}

/// The shortcut a crossterm key event names, before [`KeyInput::receives`]
/// says whether it can be told apart: Ctrl, Alt and Shift with a letter, a
/// digit, F1 to F12, Delete or Insert. The character typed tells Shift on
/// a letter, since some terminals report Shift with an upper-case
/// character and some do not; Ctrl or Alt with Shift keeps it, since the
/// kitty protocol reports the letter in lower case with Shift. A key with
/// Super, Hyper or Meta, and every other key, names none. Never a raw key
/// for the host: only a shortcut that the screen binds goes further
/// (MK-01).
#[cfg(feature = "crossterm")]
pub(crate) fn decode_shortcut(event: &ratatui::crossterm::event::KeyEvent) -> Option<Shortcut> {
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    let modifiers = event.modifiers;
    if !(KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT).contains(modifiers) {
        return None;
    }
    let primary = modifiers.contains(KeyModifiers::CONTROL);
    let alt = modifiers.contains(KeyModifiers::ALT);
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    let (key, shift) = match event.code {
        KeyCode::Char(ch) if ch.is_ascii_alphabetic() => (
            ShortcutKey::Letter(ch.to_ascii_lowercase()),
            ch.is_ascii_uppercase() || (shift && (primary || alt)),
        ),
        KeyCode::Char(ch) if ch.is_ascii_digit() => (ShortcutKey::Digit(ch as u8 - b'0'), shift),
        KeyCode::F(number) if (1..=12).contains(&number) => (ShortcutKey::F(number), shift),
        KeyCode::Delete => (ShortcutKey::Delete, shift),
        KeyCode::Insert => (ShortcutKey::Insert, shift),
        _ => return None,
    };
    Some(Shortcut {
        primary,
        shift,
        alt,
        key,
    })
}

/// A shortcut's hint as `manyui-tui` writes it (MUI-068 MK-19), with the
/// key names of `labels` joined by `+`: with [`Labels::english`], in
/// ASCII, `Ctrl+R`, `Shift+F2`, `Del`, `Ins`, and a letter alone as typed,
/// `r`; with French names, `Maj+F2` and `Suppr`. The modifiers come in the
/// order Ctrl, Alt, Shift. `None` for a key this renderer cannot name,
/// which it never receives either.
pub fn shortcut_hint(shortcut: &Shortcut, labels: &Labels<'_>) -> Option<String> {
    let modified = shortcut.primary || shortcut.alt || shortcut.shift;
    let key = match shortcut.key {
        ShortcutKey::Letter(letter) if letter.is_ascii_alphabetic() => {
            if modified {
                letter.to_ascii_uppercase().to_string()
            } else {
                letter.to_string()
            }
        }
        ShortcutKey::Digit(digit) if digit <= 9 => digit.to_string(),
        ShortcutKey::F(number) if (1..=12).contains(&number) => {
            format!("{}{number}", labels.key_function)
        }
        ShortcutKey::Delete => labels.key_delete.to_owned(),
        ShortcutKey::Insert => labels.key_insert.to_owned(),
        _ => return None,
    };
    let mut hint = String::new();
    for (on, name) in [
        (shortcut.primary, labels.key_ctrl),
        (shortcut.alt, labels.key_alt),
        (shortcut.shift, labels.key_shift),
    ] {
        if on {
            hint.push_str(name);
            hint.push('+');
        }
    }
    hint.push_str(&key);
    Some(hint)
}

/// The key `manyui-tui` itself gives the standard command `command`
/// without a keyboard protocol (MUI-068 SC-05), on a tree, table or tiles
/// that declares it: Ctrl+X, Ctrl+V, Ctrl+A and Ctrl+Z for Cut, Paste,
/// Select all and Undo. Copy has none, since Ctrl+C stays Interrupt
/// (SC-07): it comes from the menu and from a shortcut the host gives it
/// in its [`manyui_core::StandardDecl`], such as Ctrl+Insert. Back and
/// Forward are Alt+Left and Alt+Right, which are outside
/// [`ShortcutKey`]'s vocabulary and are received only with the kitty
/// protocol (MK-14, MK-15): they have none here, and come as
/// [`crate::DocumentKey::Standard`] there, and from a host's shortcut.
pub(crate) fn standard_key(command: StandardCommand) -> Option<Shortcut> {
    let letter = match command {
        StandardCommand::Cut => 'x',
        StandardCommand::Paste => 'v',
        StandardCommand::SelectAll => 'a',
        StandardCommand::Undo => 'z',
        _ => return None,
    };
    Some(Shortcut::new(ShortcutKey::Letter(letter)).with_primary())
}

/// Whether any shortcut may act on `document` (MUI-068 MK-06): never on a
/// screen holding a secret entry, nor on a private view's, which holds a
/// slot, whatever it declares. The core already refuses shortcuts and
/// commands on both (MK-04, MK-05, MK-05a); this is defence in depth.
pub(crate) fn keys_allowed(document: &Document) -> bool {
    let private = holds(document, |widget| matches!(widget, Widget::Slot { .. }));
    !document.has_secret_entry() && !private
}

/// Whether the body or the footer of `document` holds a widget for which
/// `test` is true, at any depth.
fn holds(document: &Document, test: impl Fn(&Widget) -> bool) -> bool {
    let mut pending: Vec<&Widget> = vec![document.root()];
    pending.extend(document.footer());
    while let Some(widget) = pending.pop() {
        if test(widget) {
            return true;
        }
        if let Widget::Group { children, .. } = widget {
            pending.extend(children);
        }
    }
    false
}

/// Whether `shortcut` is a letter or digit alone, or with Shift (MUI-061
/// IA-13), which the six conditions of IA-13 govern.
pub(crate) fn bare(shortcut: &Shortcut) -> bool {
    !shortcut.primary
        && !shortcut.alt
        && matches!(shortcut.key, ShortcutKey::Letter(_) | ShortcutKey::Digit(_))
}

/// MUI-061 IA-13, condition 3: a letter or digit alone, or with Shift, never
/// acts on a screen holding text marked literal (UT-13) or untrusted
/// (MUI-043), where what a person types may be read off the screen. The
/// other part of the condition, never on a destructive command, is the
/// core's: [`Document::with_item_commands`] refuses such a binding
/// ([`manyui_core::ShortcutProblem::BareDestructive`]), so no document
/// holds one to test here.
fn bare_refused(document: &Document, shortcut: &Shortcut) -> bool {
    let marked = !document.literals().is_empty()
        || !document.literal_columns().is_empty()
        || !document.untrusted_columns().is_empty()
        || holds(document, |widget| {
            matches!(widget, Widget::Untrusted { .. })
        });
    bare(shortcut) && marked
}

/// The letter of `shortcut` when it is a letter alone or with Shift, without
/// Primary or Alt: the keys whose Shift Caps Lock swaps (MK-12).
fn plain_letter(shortcut: &Shortcut) -> Option<char> {
    match shortcut.key {
        ShortcutKey::Letter(letter) if !shortcut.primary && !shortcut.alt => Some(letter),
        _ => None,
    }
}

/// The letters `document` binds both alone and with Shift, to any action,
/// item command or standard command, whatever their targets (MUI-068
/// MK-12), sorted, each once. Where Shift is read from the character's
/// case ([`KeyInput::shift_from_case`]), Caps Lock swaps the two keys, so
/// neither is received there: their hints are hidden, they are never
/// routed, and both stay reachable from the row menu (IA-16). A screen
/// that binds only one of the two keeps it.
pub(crate) fn case_pairs(document: &Document) -> Vec<char> {
    let mut bound: Vec<Shortcut> = document
        .shortcuts()
        .iter()
        .map(|(_, shortcut)| *shortcut)
        .collect();
    for (_, commands) in document.item_command_marks() {
        bound.extend(commands.iter().filter_map(|command| command.shortcut));
    }
    for (_, declarations) in document.standard_command_marks() {
        bound.extend(declarations.iter().filter_map(|declared| declared.shortcut));
    }
    let alone = |letter: &char| bound.contains(&Shortcut::new(ShortcutKey::Letter(*letter)));
    let mut pairs: Vec<char> = bound
        .iter()
        .filter(|shortcut| shortcut.shift)
        .filter_map(plain_letter)
        .filter(alone)
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// Whether `shortcut` is a letter that Caps Lock swaps with another key,
/// so that `input` does not receive it (MUI-068 MK-12): one the screen
/// binds in the other case, `pairs` being its [`case_pairs`], or Shift with
/// a letter that is alone one of the TUI's own printable scroll keys
/// ([`manyui_core::SCROLL_KEYS`]), which pairs with that key whatever the
/// screen binds: with Caps Lock on, `b` (Page Up) arrives as `B`, so
/// Shift+B, Shift+J and Shift+K are never received where Shift is read from
/// the character's case. The bare keys keep scrolling, and the core already
/// refuses Shift with `g` and, on a table, with `s`.
pub(crate) fn case_swapped(input: KeyInput, pairs: &[char], shortcut: &Shortcut) -> bool {
    let Some(letter) = plain_letter(shortcut) else {
        return false;
    };
    let scrolls = shortcut.shift && manyui_core::scroll_key(letter).is_some();
    input.shift_from_case() && (scrolls || pairs.contains(&letter))
}

/// Whether the shortcut `shortcut`, declared by `document`, acts there with
/// `input`, and so whether its hint is shown (MUI-068 MK-12, IA-16): never
/// a letter that the screen also binds with the other case
/// ([`case_pairs`]) where Caps Lock swaps them.
pub(crate) fn acts(input: KeyInput, document: &Document, shortcut: &Shortcut) -> bool {
    // The pairs are looked for only for a letter alone or with Shift.
    let swapped =
        plain_letter(shortcut).is_some() && case_swapped(input, &case_pairs(document), shortcut);
    keys_allowed(document)
        && input.receives(shortcut)
        && !swapped
        && !bare_refused(document, shortcut)
}

/// Whether `shortcut` acts while a text entry has the focus (MUI-061
/// IA-14, MUI-068 MK-17): one with Primary or Alt, or a function key alone.
/// Delete, Insert, letters and digits alone, and every other key, are the
/// entry's. `manyui-tui` sees no input method's composition, which the
/// terminal does.
pub(crate) fn acts_in_entry(shortcut: &Shortcut) -> bool {
    shortcut.primary
        || shortcut.alt
        || (matches!(shortcut.key, ShortcutKey::F(_)) && !shortcut.shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(letter: char) -> Shortcut {
        Shortcut::new(ShortcutKey::Letter(letter))
    }

    fn ctrl(letter: char) -> Shortcut {
        self::letter(letter).with_primary()
    }

    /// MK-13's table, by terminal: what is received without a keyboard
    /// protocol, `(shortcut, Legacy, LegacyXterm)`. `LegacyScreen` is
    /// `Legacy` without Ctrl+A.
    fn table() -> Vec<(Shortcut, bool, bool)> {
        let f = |number| Shortcut::new(ShortcutKey::F(number));
        let delete = Shortcut::new(ShortcutKey::Delete);
        let insert = Shortcut::new(ShortcutKey::Insert);
        let digit = |digit| Shortcut::new(ShortcutKey::Digit(digit));
        vec![
            (ctrl('r'), true, true),
            (ctrl('l'), true, true),
            // Tab, Enter, Backspace and a line feed (MK-12).
            (ctrl('i'), false, false),
            (ctrl('m'), false, false),
            (ctrl('h'), false, false),
            (ctrl('j'), false, false),
            // Interrupt (SC-07), XOFF and XON (MK-12).
            (ctrl('c'), false, false),
            (ctrl('s'), false, false),
            (ctrl('q'), false, false),
            // The renderer's keys of Cut, Paste, Select all, Undo (SC-05).
            (ctrl('x'), true, true),
            (ctrl('v'), true, true),
            (ctrl('a'), true, true),
            (ctrl('z'), true, true),
            // No Ctrl with Shift, no Alt (MK-13, MK-14).
            (ctrl('n').with_shift(), false, false),
            (letter('r').with_alt(), false, false),
            (letter('r').with_alt().with_shift(), false, false),
            (letter('r'), true, true),
            (letter('r').with_shift(), true, true),
            (digit(1), true, true),
            (digit(1).with_primary(), false, false),
            (digit(1).with_shift(), false, false),
            (digit(1).with_alt(), false, false),
            (f(1), true, true),
            (f(2), true, true),
            (f(12), true, true),
            (f(13), false, false),
            (f(0), false, false),
            (f(2).with_shift(), false, true),
            (f(5).with_primary(), false, true),
            (f(5).with_primary().with_shift(), false, false),
            (f(1).with_alt(), false, false),
            (delete, true, true),
            (delete.with_shift(), false, true),
            (delete.with_primary(), false, true),
            (insert, true, true),
            // The terminal's own paste (MK-10a).
            (insert.with_shift(), false, false),
            (insert.with_primary(), false, true),
        ]
    }

    #[test]
    fn the_legacy_table_by_terminal() {
        for (term, input) in [
            ("linux", KeyInput::Legacy),
            ("vt100", KeyInput::Legacy),
            ("vt220", KeyInput::Legacy),
            ("screen", KeyInput::LegacyScreen),
            ("screen-256color", KeyInput::LegacyScreen),
            ("screen.xterm-256color", KeyInput::LegacyScreen),
            ("dumb", KeyInput::Legacy),
            ("", KeyInput::Legacy),
            ("xterm-256color", KeyInput::LegacyXterm),
            ("xterm", KeyInput::LegacyXterm),
            ("xterm-kitty", KeyInput::LegacyXterm),
            ("tmux-256color", KeyInput::LegacyXterm),
            ("alacritty", KeyInput::LegacyXterm),
            ("foot", KeyInput::LegacyXterm),
            ("wezterm", KeyInput::LegacyXterm),
        ] {
            assert_eq!(KeyInput::from_term(term), input, "{term:?}");
        }
        assert_eq!(KeyInput::default(), KeyInput::Legacy);
        const INPUTS: [KeyInput; 3] = [
            KeyInput::Legacy,
            KeyInput::LegacyScreen,
            KeyInput::LegacyXterm,
        ];
        for (shortcut, legacy, xterm) in table() {
            let received = INPUTS.map(|input| input.receives(&shortcut));
            let screen = legacy && shortcut != ctrl('a');
            assert_eq!(received, [legacy, screen, xterm], "{shortcut:?}");
        }
    }

    #[test]
    fn gnu_screen_keeps_its_prefix_key() {
        let screen = KeyInput::from_term("screen-256color");
        assert!(!screen.receives(&ctrl('a')));
        assert!(KeyInput::Legacy.receives(&ctrl('a')));
        // Its other keys are the console's.
        for shortcut in [ctrl('x'), ctrl('v'), ctrl('z'), letter('a')] {
            assert!(screen.receives(&shortcut), "{shortcut:?}");
        }
        let f2 = Shortcut::new(ShortcutKey::F(2)).with_shift();
        assert!(!screen.receives(&f2));
    }

    /// MK-15, MK-15b: with the kitty protocol, every shortcut of the
    /// vocabulary is received, every legacy mode's included, but Ctrl+C,
    /// Ctrl+S and Ctrl+Q, Ctrl with Shift on a letter or a digit, Shift with
    /// a digit and Shift+Insert; and Shift on a letter is still read from
    /// its case.
    #[test]
    fn the_kitty_table() {
        let f = |number| Shortcut::new(ShortcutKey::F(number));
        let delete = Shortcut::new(ShortcutKey::Delete);
        let insert = Shortcut::new(ShortcutKey::Insert);
        let digit = |digit| Shortcut::new(ShortcutKey::Digit(digit));
        let kitty = KeyInput::Kitty;
        let received = [
            // Tab, Enter, Backspace and a line feed are keys of their own.
            ctrl('i'),
            ctrl('m'),
            ctrl('h'),
            ctrl('j'),
            letter('r').with_alt(),
            letter('r').with_alt().with_shift(),
            digit(1).with_primary(),
            digit(1).with_alt(),
            digit(1).with_alt().with_shift(),
            // Ctrl with Shift, on a function key, Delete or Insert (MK-15b).
            f(5).with_primary().with_shift(),
            delete.with_shift().with_primary(),
            insert.with_shift().with_primary(),
        ];
        for shortcut in received {
            assert!(kitty.receives(&shortcut), "{shortcut:?}");
        }
        let never = [
            ctrl('c'),
            ctrl('s'),
            ctrl('q'),
            // Ctrl with Shift on a letter or a digit (MK-15b).
            ctrl('t').with_shift(),
            ctrl('n').with_shift(),
            ctrl('r').with_shift(),
            ctrl('h').with_shift(),
            digit(1).with_primary().with_shift(),
            digit(1).with_shift(),
            insert.with_shift(),
            insert.with_shift().with_alt(),
            f(13),
            f(0),
        ];
        for shortcut in never {
            assert!(!kitty.receives(&shortcut), "{shortcut:?}");
        }
        for (shortcut, legacy, xterm) in table() {
            if legacy || xterm {
                assert!(kitty.receives(&shortcut), "{shortcut:?}");
            }
        }
        assert!(kitty.shift_from_case());
        assert!(case_swapped(kitty, &[], &letter('b').with_shift()));
        let alt_b = letter('b').with_alt().with_shift();
        assert!(!case_swapped(kitty, &[], &alt_b));
    }

    /// MK-12: Shift with a letter that is alone a printable scroll key of
    /// [`manyui_core::SCROLL_KEYS`] pairs with that key in every legacy mode,
    /// whatever the screen binds; the bare key, Ctrl with it and Shift with
    /// another letter do not.
    #[test]
    fn shift_with_a_scroll_letter_is_swapped_by_caps_lock() {
        const INPUTS: [KeyInput; 3] = [
            KeyInput::Legacy,
            KeyInput::LegacyScreen,
            KeyInput::LegacyXterm,
        ];
        for input in INPUTS {
            for (key, _) in manyui_core::SCROLL_KEYS {
                if !key.is_ascii_lowercase() {
                    continue;
                }
                let shifted = letter(key).with_shift();
                assert!(case_swapped(input, &[], &shifted), "{shifted:?}");
                assert!(!case_swapped(input, &[], &letter(key)), "{key}");
                assert!(!case_swapped(input, &[], &ctrl(key)), "{key}");
            }
            for key in ['b', 'j', 'k'] {
                assert!(case_swapped(input, &[], &letter(key).with_shift()));
            }
            assert!(!case_swapped(input, &[], &letter('n').with_shift()));
            assert!(case_swapped(input, &['n'], &letter('n').with_shift()));
            assert!(case_swapped(input, &['n'], &letter('n')));
        }
    }

    #[test]
    fn hints_are_ascii() {
        let english = Labels::english();
        let f = |number| Shortcut::new(ShortcutKey::F(number));
        let delete = Shortcut::new(ShortcutKey::Delete);
        let insert = Shortcut::new(ShortcutKey::Insert);
        for (shortcut, hint) in [
            (ctrl('r'), "Ctrl+R"),
            (f(2).with_shift(), "Shift+F2"),
            (f(5).with_primary(), "Ctrl+F5"),
            (delete, "Del"),
            (delete.with_shift(), "Shift+Del"),
            (insert.with_primary(), "Ctrl+Ins"),
            (letter('r'), "r"),
            (letter('r').with_shift(), "Shift+R"),
            (ctrl('n').with_shift(), "Ctrl+Shift+N"),
            (letter('x').with_alt(), "Alt+X"),
            (Shortcut::new(ShortcutKey::Digit(3)), "3"),
        ] {
            assert_eq!(shortcut_hint(&shortcut, &english).as_deref(), Some(hint));
        }
        assert_eq!(shortcut_hint(&f(13), &english), None);
    }

    #[test]
    fn hints_take_their_key_names_from_the_labels() {
        let french = Labels {
            key_shift: "Maj",
            key_delete: "Suppr",
            key_insert: "Inser",
            ..Labels::english()
        };
        let f = |number| Shortcut::new(ShortcutKey::F(number));
        let delete = Shortcut::new(ShortcutKey::Delete);
        let insert = Shortcut::new(ShortcutKey::Insert);
        for (shortcut, hint) in [
            (ctrl('r'), "Ctrl+R"),
            (f(2).with_shift(), "Maj+F2"),
            (delete, "Suppr"),
            (delete.with_shift(), "Maj+Suppr"),
            (insert.with_primary(), "Ctrl+Inser"),
            (ctrl('n').with_shift(), "Ctrl+Maj+N"),
            (letter('x').with_alt(), "Alt+X"),
            (letter('r'), "r"),
        ] {
            assert_eq!(shortcut_hint(&shortcut, &french).as_deref(), Some(hint));
        }
        let german = Labels {
            key_ctrl: "Strg",
            key_shift: "Umschalt",
            key_delete: "Entf",
            key_insert: "Einfg",
            ..Labels::english()
        };
        let hint = shortcut_hint(&insert.with_primary(), &german);
        assert_eq!(hint.as_deref(), Some("Strg+Einfg"));
    }

    #[test]
    fn the_renderer_keys_of_standard_commands() {
        assert_eq!(standard_key(StandardCommand::Cut), Some(ctrl('x')));
        assert_eq!(standard_key(StandardCommand::Paste), Some(ctrl('v')));
        assert_eq!(standard_key(StandardCommand::SelectAll), Some(ctrl('a')));
        assert_eq!(standard_key(StandardCommand::Undo), Some(ctrl('z')));
        // Ctrl+C stays Interrupt (SC-07); Alt+Left and Alt+Right need a
        // keyboard protocol.
        for command in [
            StandardCommand::Copy,
            StandardCommand::Back,
            StandardCommand::Forward,
        ] {
            assert_eq!(standard_key(command), None, "{command:?}");
        }
    }

    #[test]
    fn in_a_text_entry_only_primary_alt_and_function_keys_alone_act() {
        let f2 = Shortcut::new(ShortcutKey::F(2));
        assert!(acts_in_entry(&ctrl('r')));
        assert!(acts_in_entry(&letter('r').with_alt()));
        assert!(acts_in_entry(&f2));
        assert!(acts_in_entry(&f2.with_primary()));
        for shortcut in [
            letter('r'),
            letter('r').with_shift(),
            Shortcut::new(ShortcutKey::Digit(1)),
            Shortcut::new(ShortcutKey::Delete),
            Shortcut::new(ShortcutKey::Delete).with_shift(),
            Shortcut::new(ShortcutKey::Insert),
            f2.with_shift(),
        ] {
            assert!(!acts_in_entry(&shortcut), "{shortcut:?}");
        }
    }

    /// Crossterm's events, as it parses each terminal's bytes, and the
    /// shortcut each names before [`KeyInput::receives`].
    #[cfg(feature = "crossterm")]
    #[test]
    fn crossterm_events_name_shortcuts() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let none = KeyModifiers::NONE;
        let shift = KeyModifiers::SHIFT;
        let control = KeyModifiers::CONTROL;
        let alt = KeyModifiers::ALT;
        let f = |number| Shortcut::new(ShortcutKey::F(number));
        let delete = Shortcut::new(ShortcutKey::Delete);
        let insert = Shortcut::new(ShortcutKey::Insert);
        for (code, modifiers, expected) in [
            // Byte 0x12 on every terminal.
            (KeyCode::Char('r'), control, Some(ctrl('r'))),
            // Bytes 0x08 and 0x0A in raw mode, which crossterm reports as
            // Ctrl+H and Ctrl+J: named here, never received (MK-12).
            (KeyCode::Char('h'), control, Some(ctrl('h'))),
            (KeyCode::Char('j'), control, Some(ctrl('j'))),
            (KeyCode::Char('r'), none, Some(letter('r'))),
            // An upper-case letter is Shift, reported or not.
            (KeyCode::Char('R'), shift, Some(letter('r').with_shift())),
            (KeyCode::Char('R'), none, Some(letter('r').with_shift())),
            (KeyCode::Char('r'), shift, Some(letter('r'))),
            (
                KeyCode::Char('r'),
                control | shift,
                Some(ctrl('r').with_shift()),
            ),
            // Escape then `r` in one read.
            (KeyCode::Char('r'), alt, Some(letter('r').with_alt())),
            (
                KeyCode::Char('1'),
                none,
                Some(Shortcut::new(ShortcutKey::Digit(1))),
            ),
            // Ctrl+4 sends 0x1C, which crossterm reports as Ctrl+4.
            (
                KeyCode::Char('4'),
                control,
                Some(Shortcut::new(ShortcutKey::Digit(4)).with_primary()),
            ),
            (KeyCode::Char('!'), none, None),
            (KeyCode::Char('\u{e9}'), none, None),
            (KeyCode::Char(' '), none, None),
            // `ESC O Q` or `ESC [ [ B` (the Linux console) for F2.
            (KeyCode::F(2), none, Some(f(2))),
            // `ESC [ 1 ; 2 Q`, from xterm only.
            (KeyCode::F(2), shift, Some(f(2).with_shift())),
            (KeyCode::F(5), control, Some(f(5).with_primary())),
            // The Linux console's Shift+F2 is `ESC [ 2 6 ~`, F14: no
            // shortcut, never guessed as Shift+F2.
            (KeyCode::F(14), none, None),
            (KeyCode::F(13), shift, None),
            // `ESC [ 3 ~` is Delete, with or without Shift.
            (KeyCode::Delete, none, Some(delete)),
            // `ESC [ 3 ; 2 ~` only.
            (KeyCode::Delete, shift, Some(delete.with_shift())),
            (KeyCode::Insert, none, Some(insert)),
            (KeyCode::Insert, control, Some(insert.with_primary())),
            (KeyCode::Enter, none, None),
            (KeyCode::Tab, none, None),
            (KeyCode::Backspace, none, None),
            (KeyCode::Esc, none, None),
            (KeyCode::Up, none, None),
            (KeyCode::Char('r'), KeyModifiers::SUPER, None),
            (KeyCode::Char('r'), control | KeyModifiers::META, None),
        ] {
            let event = KeyEvent::new(code, modifiers);
            assert_eq!(decode_shortcut(&event), expected, "{event:?}");
        }
    }

    /// The kitty protocol's escape codes, as crossterm parses them (MK-15):
    /// `CSI 105 ; 5 u` is Ctrl+I, apart from Tab, and `CSI 114 ; 4 u`
    /// Alt+Shift+R, its letter in lower case with Shift; `CSI 114 ; 67 u`
    /// is Alt+R with Caps Lock, which crossterm reports as a state.
    #[cfg(feature = "crossterm")]
    #[test]
    fn kitty_events_name_shortcuts() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventState, KeyModifiers};
        let shift = KeyModifiers::SHIFT;
        let control = KeyModifiers::CONTROL;
        let alt = KeyModifiers::ALT;
        let digit = |digit| Shortcut::new(ShortcutKey::Digit(digit));
        for (code, modifiers, expected) in [
            (KeyCode::Char('i'), control, ctrl('i')),
            (KeyCode::Char('m'), control, ctrl('m')),
            (KeyCode::Char('h'), control, ctrl('h')),
            (KeyCode::Char('j'), control, ctrl('j')),
            (KeyCode::Char('r'), alt, letter('r').with_alt()),
            (
                KeyCode::Char('r'),
                alt | shift,
                letter('r').with_alt().with_shift(),
            ),
            (KeyCode::Char('r'), control | shift, ctrl('r').with_shift()),
            (KeyCode::Char('1'), control, digit(1).with_primary()),
            (KeyCode::Char('1'), alt, digit(1).with_alt()),
        ] {
            let event = KeyEvent::new(code, modifiers);
            assert_eq!(decode_shortcut(&event), Some(expected), "{event:?}");
        }
        let mut caps = KeyEvent::new(KeyCode::Char('r'), alt);
        caps.state = KeyEventState::CAPS_LOCK;
        assert_eq!(decode_shortcut(&caps), Some(letter('r').with_alt()));
    }
}
