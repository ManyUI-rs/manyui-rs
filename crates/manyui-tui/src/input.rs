//! Toolkit-independent key handling for paged documents (MUI-022).
use crate::area::Moves;
use crate::{
    keys,
    menu::{self, Menu},
    paging::{render_document_paged_hints, Drawn, RegionState},
    regions::{self, Arrangement, Place, Region},
    Focus, Key, KeyInput, Navigation, PageInfo, Presentation, RenderError, StaleScreen,
};
use manyui_core::{
    has_menus, menu_entries, route_shortcut, route_standard, CaretMove, CommandIntent, CommandName,
    CommandTarget, Document, EntryIntent, ItemIntent, Labels, ListFocus, ListKey, RegionRole,
    Screen, ScrollAction, Select, Shortcut, ShortcutBindings, ShortcutFocus, ShortcutRoute,
    StandardCommand, StandardSource, TextEdit, TileFocus, TileKey, Widget,
};
use ratatui::{layout::Rect, Frame};

/// Abstract keys for a paged document. Decoding terminal input is separate.
///
/// Not `Copy`, since an edit holds its text. More variants may come: match
/// with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentKey {
    /// Focus the previous enabled choice, or scroll one row without choices.
    /// With no focused choice, focus the last enabled one. In a text area
    /// (MUI-059), the caret one row up, at the column it keeps (TA-21).
    Previous,
    /// Focus the next enabled choice, or scroll one row without choices.
    /// With no focused choice, focus the first enabled one. In a text area,
    /// the caret one row down.
    Next,
    LineUp,
    LineDown,
    /// Scroll a page up; in a text area, the caret as many rows up as the
    /// area shows (TA-21).
    PageUp,
    /// Scroll a page down; in a text area, the caret a page of rows down.
    PageDown,
    /// Scroll to the top; in a text entry, the caret to its start; in a
    /// text area, to the start of its visual line, Home (TA-21).
    Top,
    /// Scroll to the bottom; in a text entry, the caret to its end; in a
    /// text area, to the end of its visual line, End.
    Bottom,
    /// Return a selection event for the focused enabled choice, or activate
    /// the focused row once it has been drawn. In a text entry, the screen's
    /// Enter, only on a screen marked OK (MUI-052): the selection of its
    /// first choice when that choice is enabled and not an action, else
    /// nothing, never a later choice; see [`DocumentController::handle`].
    /// In a text area (MUI-059), a line break, as
    /// `Edit(TextEdit::Insert("\n"))` (TA-22).
    Activate,
    /// Move focus to the next zone: the next tree, table or tiles, then each
    /// enabled text entry, then the choices. Without any of them, the same
    /// as `Next`.
    NextZone,
    /// The previous zone; without any, the same as `Previous`.
    PreviousZone,
    /// Tree: collapse, or go to the parent. Text entry: the caret one
    /// grapheme cluster left.
    Left,
    /// Tree: expand, or go to the first child. Text entry: the caret one
    /// grapheme cluster right.
    Right,
    /// Table: sort by the next column.
    SortNext,
    /// Table: reverse the sort.
    SortReverse,
    /// Tiles: leave the current level (zoom out).
    Back,
    /// The user asked to leave this screen without choosing.
    Cancel,
    /// The user interrupted the program, for example with Ctrl+C.
    Interrupt,
    /// An edit of the focused text entry (MUI-048) or text area (MUI-059);
    /// nothing elsewhere. The edits of MUI-059's stage 2
    /// ([`TextEdit::is_stage_two`]) give nothing (TA-60).
    Edit(TextEdit),
    /// A shortcut the document may bind (MUI-061 IA-10, MUI-068 MK-02), as
    /// `DocumentController::decode_key` gives it: it gives what the
    /// screen shown binds to it, an action's selection, an item command or
    /// a standard command, checked as a click on it would be, or a focus
    /// move for a focus shortcut (MUI-061 IA-18c), and nothing otherwise.
    /// See [`DocumentController::handle`].
    Shortcut(Shortcut),
    /// Open the menu of the focused row or tile (MUI-068 CM-03), as
    /// `DocumentController::decode_key` gives F10, Shift+F10 and the Menu
    /// key on a screen that declares commands: nothing on a row without
    /// one (CM-06), nor elsewhere. See [`DocumentController::handle`].
    Menu,
    /// The renderer's own key of a standard command outside the shortcut
    /// vocabulary (MUI-068 SC-05), as `DocumentController::decode_key`
    /// gives it with the kitty keyboard protocol only (MK-14, MK-15):
    /// Alt+Left for [`StandardCommand::Back`] and Alt+Right for
    /// [`StandardCommand::Forward`], while a tree, table or tiles that
    /// declares it has the focus. It gives that command's
    /// [`Outcome::Intent`], held as a shortcut is; see
    /// [`DocumentController::handle`].
    Standard(StandardCommand),
    /// Move the focus to the next layout region that has a focus zone, in
    /// document order, the footer last, wrapping around (MUI-070 LR-18),
    /// as `DocumentController::decode_key` gives F6 on a screen with
    /// regions. A focus move only: it activates nothing (LR-22). A region
    /// with no focus zone that the region bar names, one at a time, is
    /// shown read-only, with no focus anywhere (LR-18). Nothing on a
    /// screen without regions.
    NextRegion,
    /// The previous region (LR-18), as `DocumentController::decode_key`
    /// gives Shift+F6 where the terminal reports it, and F16 on the Linux
    /// console (LR-18a, LR-18b).
    PreviousRegion,
}

/// Result of one key. No outcome executes an intent.
///
/// More variants may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Focus or offset may have changed; redraw.
    Continue,
    Select(Select),
    /// An intent on a tree or table row, checked against the document shown
    /// (MUI-027). The application checks it again and decides.
    Intent(ItemIntent),
    /// An edit of the focused text entry, checked against the document shown
    /// (MUI-048). The application checks it again, applies it to its own
    /// value and answers with a new revision of the screen.
    Entry(EntryIntent),
    Cancel,
    Interrupt,
    /// An item command or a standard command given by a shortcut or by an
    /// entry of the row menu (MUI-061 IA-03, MUI-068 SC-03, CM-02), checked
    /// against the document shown with [`Document::check_command_intent`].
    /// The application checks it again and decides; it confirms a
    /// destructive one on a screen of its own (IA-04).
    Command(CommandIntent),
}

/// Why [`DocumentController::set_focused_choice`] refused a focus.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusError {
    /// The document is not this controller's screen.
    StaleScreen,
    /// The ID is not an enabled choice of the screen.
    UnknownChoice,
}

/// Focus and scroll state for one document instance.
///
/// Scroll keys are clamped to the bounds reported by the last successful
/// [`DocumentController::render`]; before that, they are ignored.
///
/// The zones, reached with `NextZone` and `PreviousZone`, are each tree,
/// table or tiles of the document the controller was made for, then each
/// enabled text entry of the body and then of the footer, in document
/// order, then the choices; the entries and the choices are those of the
/// latest revision of the screen followed (MUI-027).
///
/// Shortcuts (MUI-068) are decoded with the controller's `decode_key` and
/// handed back as [`DocumentKey::Shortcut`]. Ctrl with a letter, the
/// renderer's Ctrl+X, Ctrl+V, Ctrl+A and Ctrl+Z (SC-05) included, reaches
/// the TUI only while the terminal is in raw mode, with `ISIG` and
/// `IEXTEN` off, as crossterm's `enable_raw_mode` sets it. Outside raw mode
/// the line discipline takes them first: Ctrl+C sends SIGINT, Ctrl+Z
/// suspends the process, Ctrl+V quotes the next key, and so on.
///
/// The row menu (MUI-068 §7) lists the commands of the focused row or tile
/// in an overlay; see [`DocumentKey::Menu`] and [`Self::handle`].
#[derive(Clone, Debug)]
pub struct DocumentController {
    screen: Screen,
    navigation: Navigation,
    offset: usize,
    page: Option<PageInfo>,
    /// One focus per tree, table or tiles, in document order.
    lists: Vec<Zone>,
    /// The IDs of the enabled text entries, body then footer, in document
    /// order (MUI-048), of the revision followed.
    entries: Vec<String>,
    /// The zone that has focus, an index into the lists then the entries;
    /// `None` for the choices.
    zone: Option<usize>,
    /// The focused text entry that a revision removed or disabled, by ID,
    /// until the person or the host moves the focus (MUI-027): nothing has
    /// the focus meanwhile, the shortcuts are routed as in an entry
    /// (IA-13, IA-14), and a revision that holds it enabled again gives it
    /// the focus back.
    kept_entry: Option<String>,
    /// The same for the focused choice, or the one the choices keep while
    /// another zone has the focus: a revision that holds it enabled again
    /// focuses it again, or, while an entry, a tree, table or tiles has the
    /// focus, keeps it for the choices. Forgotten once the person lands on a choice, another
    /// region is shown read-only, or the host gives a focus; a move
    /// between entries or lists keeps it.
    kept_choice: Option<String>,
    revision: Option<u64>,
    /// Entry intents given whose answer has not been seen yet: the host
    /// answers each edit with exactly one new revision of the screen, and
    /// each new revision seen counts one off.
    edits_in_flight: u32,
    /// The one key held while an edit is in flight.
    held: Option<DocumentKey>,
    /// What the terminal's keyboard input tells apart (MUI-068 MK-12).
    key_input: KeyInput,
    /// The shortcuts the document followed binds, the renderer's own keys
    /// of the standard commands it declares included (SC-05), as the core
    /// has them ([`ShortcutBindings`]): the keys `Self::decode_key` gives
    /// as shortcuts, and Alt+Left and Alt+Right as
    /// [`DocumentKey::Standard`] with the kitty protocol, on a screen that
    /// declares Back or Forward (MK-16a). Empty on a screen where no
    /// shortcut acts (MK-06), and on one that binds none, so that it
    /// decodes exactly as before (IA-13).
    bindings: ShortcutBindings,
    /// The letters the document followed binds both alone and with Shift
    /// ([`keys::case_pairs`]), which Caps Lock swaps where Shift is read
    /// from the character's case, so that neither is received there
    /// (MK-12): computed with the bindings, when the controller is made and
    /// when [`Self::follow`] sees a new revision.
    case_pairs: Vec<char>,
    /// Set once a shortcut has given an outcome, until what lifts it
    /// (IA-15): see [`Self::handle`].
    given: Option<Given>,
    /// The list zone a row menu closed onto when its entry was chosen: until
    /// what lifts `given`, set with it, Enter there gives nothing,
    /// so that a held Enter's repeats never activate the row under the
    /// menu (CM-10).
    chosen_in: Option<usize>,
    /// Whether the revision followed has been drawn: a shortcut acts only
    /// on a drawn frame (IA-15).
    drawn: bool,
    /// The focused row or tile of the last frame drawn, widget and item:
    /// an item's shortcut acts only on a focus that was drawn (IA-15).
    drawn_item: Option<(String, String)>,
    /// Whether a widget of the document followed has a row menu: it
    /// declares item commands, or Copy, Cut or Paste (CM-01, SC-11), on a
    /// screen where commands act (MK-05a, MK-06). Only then does
    /// `Self::decode_key` give [`DocumentKey::Menu`].
    menus: bool,
    /// The open row menu, renderer state (MUI-061 IA-23).
    menu: Option<Menu>,
    /// A new revision closed the menu: the next frame says so, once
    /// (CM-13).
    menu_closed: bool,
    /// Layout regions (MUI-070): the zone that last had the focus in each
    /// region of the document, in document order, then in the footer, to
    /// go back to it (LR-19). Empty on a screen without regions.
    memory: Vec<Option<Remembered>>,
    /// Each region's offset, its scroll position when drawn apart.
    offsets: Vec<usize>,
    /// The region whose offset is [`Self::offset`], as the last frame
    /// drew it apart; `None` when the regions were stacked.
    scrolled: Option<usize>,
    /// The last arrangement drawn, with the size and revision it was drawn
    /// for: the next frame of the same size and revision keeps it while it
    /// shows the focus (LR-16).
    arrangement: Option<(Arrangement, (u16, u16), Option<u64>)>,
    /// The focus moved to another region and no frame has drawn it there
    /// yet: until one does, only moves between regions and zones, Cancel
    /// and Interrupt do anything (LR-20).
    unrevealed: bool,
    /// The focus [`Self::unrevealed`] holds was reached by the person's
    /// own move, a focus shortcut, Tab, Shift+Tab or F6, not by the host
    /// or a revision: a relative edit to a text entry or text area there is
    /// sent at once, in key order (MUI-061 IA-18c, LR-20's exception). Set
    /// by every such move while a focus waits to be shown, one the host
    /// gave in the same region included; cleared by the host's moves and a
    /// revision's, and by a frame drawn.
    reached_by_person: bool,
    /// The focus shortcuts of the last frame drawn, by widget ID (MUI-061
    /// IA-18c, IA-18d): a revision not drawn yet does not clear them, so
    /// that a focus shortcut pressed between a revision and its frame still
    /// moves, as Tab does, and the characters typed after it go to the
    /// widget it reached. Empty before the first frame and after a frame
    /// that failed.
    shown_focus: Vec<(String, Shortcut)>,
    /// The region shown read-only, by group ID: one with no focus zone that
    /// F6 reached in the region bar, one at a time (MUI-070 LR-18). While
    /// it is shown, no zone has the focus and only scroll keys, F6, Tab,
    /// Cancel and Interrupt do anything.
    viewing: Option<String>,
    /// The terminal is the Linux virtual console: F16, which its default
    /// keymap sends for Shift+F6, moves to the previous region (LR-18b).
    linux_console: bool,
    /// The screen's first choice, by ID, as the last frame drawn showed it
    /// enabled and whole in view; `None` before a frame, after a refused
    /// one, when it was disabled or when it was not drawn whole. Enter in a
    /// text entry takes the first choice only while it is this one, so that
    /// a revision that puts another choice first, or enables it, and a
    /// choice paged out of view, are drawn before Enter acts on them
    /// (MUI-052, KG-08a).
    shown_first: Option<String>,
    /// What Enter in a text entry answers on the document followed
    /// ([`answer_of`]): its first choice, by ID, when it is marked OK and
    /// that choice is enabled and not an action; else `None`.
    answer: Option<String>,
    /// A revision put another choice first while one already answered
    /// (KG-08e, the owner, 2027-01-01): a KG-08d move, so the next Enter in
    /// a text entry only shows the new first choice, and the one after
    /// acts. Only that confirming Enter lifts it (text entry §5): a later
    /// revision never does, even one after which nothing answers, so that
    /// a moved choice disabled and enabled again is still shown first.
    confirm_first: bool,
    /// Enter in a text entry found the first choice not shown: the frames
    /// page to it, rather than to the entry's caret, until the next key
    /// (KG-08a).
    reveal_first: bool,
    /// The text areas of the revision followed, by ID (MUI-059): the
    /// entries that take line breaks and the keys of TA-21.
    areas: Vec<String>,
    /// Each text area's scroll position, by widget ID, as the last frame
    /// drew it (TA-62): renderer state, never sent.
    area_scrolls: Vec<(String, usize)>,
    /// The focused text area's caret moves as the last frame drew them
    /// (TA-21), with its widget ID and the revision drawn: Up, Down, Page
    /// Up, Page Down, Home and End act only on them.
    area_moves: Option<(String, Option<u64>, Moves)>,
    /// The column Up and Down keep while they are pressed one after the
    /// other, so that the caret comes back to it past a shorter row.
    goal: Option<usize>,
}

/// The zone that last had the focus in a region (MUI-070 LR-19): a tree,
/// table, tiles or text entry by its index in the zones, or a choice by
/// its ID.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Remembered {
    Zone(usize),
    Choice(String),
}

/// A stop of Tab and F6 in a region: a tree, table, tiles or text entry by
/// its index in the zones, or the region's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Zone(usize),
    Choices,
}

/// What lifts the guard against a held shortcut's repeats (MUI-061 IA-15):
/// see [`DocumentController::handle`].
#[derive(Clone, Debug)]
enum Given {
    /// A new revision of the screen, as [`DocumentController::follow`] sees
    /// it.
    Revision,
    /// On a document without revisions, another document of the screen,
    /// drawn: this is the one the shortcut acted on.
    Document(Box<Document>),
}

impl Given {
    /// What lifts the guard set on `document`: its next revision, or,
    /// without revisions, another document drawn.
    fn on(document: &Document) -> Self {
        match document.revision() {
            Some(_) => Self::Revision,
            None => Self::Document(Box::new(document.clone())),
        }
    }
}

/// The focus of one tree, table or tiles.
#[derive(Clone, Debug)]
enum Zone {
    List(ListFocus),
    Tiles(TileFocus),
}

impl Zone {
    fn widget(&self) -> &str {
        match self {
            Self::List(focus) => focus.widget(),
            Self::Tiles(focus) => focus.widget(),
        }
    }

    fn item(&self) -> Option<&str> {
        match self {
            Self::List(focus) => focus.focused_item(),
            Self::Tiles(focus) => focus.selected(),
        }
    }

    fn shown(&mut self) {
        match self {
            Self::List(focus) => focus.shown(),
            Self::Tiles(focus) => focus.shown(),
        }
    }

    fn rebase(&mut self, document: &Document) {
        match self {
            Self::List(focus) => focus.rebase(document),
            Self::Tiles(focus) => focus.rebase(document),
        }
    }

    /// The row a person's `need` reached, not told yet
    /// ([`ListFocus::reached`]).
    fn reached(&self) -> Option<&str> {
        match self {
            Self::List(focus) => focus.reached(),
            Self::Tiles(_) => None,
        }
    }

    fn take_reached(&mut self) -> Option<String> {
        match self {
            Self::List(focus) => focus.take_reached(),
            Self::Tiles(_) => None,
        }
    }
}

/// The host's `focused` row of the tree or table `widget` in `document`.
fn host_focused<'a>(document: &'a Document, widget: &str) -> Option<&'a str> {
    document
        .entries()
        .into_iter()
        .find_map(|entry| match entry.widget {
            Widget::Tree { id, focused, .. } | Widget::Table { id, focused, .. }
                if id == widget =>
            {
                Some(focused.as_deref())
            }
            _ => None,
        })
        .flatten()
}

/// The command intent `command` on `target` of `widget`, when `document`
/// accepts it (MUI-061 IA-03): [`Outcome::Command`], else nothing.
fn checked_command(
    document: &Document,
    widget: &str,
    target: CommandTarget,
    command: CommandName,
) -> Outcome {
    let intent = CommandIntent {
        screen_id: document.screen_id().to_owned(),
        revision: document.revision(),
        widget: widget.to_owned(),
        target,
        command,
    };
    match document.check_command_intent(&intent) {
        Ok(()) => Outcome::Command(intent),
        Err(_) => Outcome::Continue,
    }
}

/// The IDs of the enabled text entries and text areas of `document`, body
/// then footer, in document order (MUI-048, MUI-059).
fn enabled_entries(document: &Document) -> Vec<String> {
    document
        .entries()
        .into_iter()
        .chain(document.footer_entries())
        .filter_map(|entry| match entry.widget {
            Widget::TextEntry {
                id, enabled: true, ..
            }
            | Widget::TextArea {
                id, enabled: true, ..
            } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// What Enter in a text entry answers on `document`, whose choices are
/// `screen`'s (MUI-052): the first choice, by ID, when the document is
/// marked OK and that choice is enabled and not an action (CA-03).
fn answer_of(document: &Document, screen: &Screen) -> Option<String> {
    screen
        .choices
        .first()
        .filter(|first| document.has_ok() && first.enabled && !document.is_action(&first.id))
        .map(|first| first.id.clone())
}

/// The IDs of the text areas of `document` (MUI-059), in the body only.
fn area_ids(document: &Document) -> Vec<String> {
    document
        .entries()
        .into_iter()
        .filter_map(|entry| match entry.widget {
            Widget::TextArea { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// Whether `key` is one of a text area's caret moves computed from the
/// frame drawn (MUI-059 TA-21), sent as `Caret(To(n))`.
fn computed_move(key: &DocumentKey) -> bool {
    matches!(
        key,
        DocumentKey::Previous
            | DocumentKey::Next
            | DocumentKey::PageUp
            | DocumentKey::PageDown
            | DocumentKey::Top
            | DocumentKey::Bottom
    )
}

impl DocumentController {
    pub fn new(document: &Document) -> Self {
        let screen = document.choice_screen();
        let mut navigation = Navigation::new(&screen);
        let lists: Vec<Zone> = document
            .entries()
            .into_iter()
            .filter_map(|entry| match entry.widget {
                Widget::Tree { .. } | Widget::Table { .. } => {
                    ListFocus::new(document, entry.widget.id()).map(Zone::List)
                }
                Widget::Tiles { .. } => {
                    TileFocus::new(document, entry.widget.id()).map(Zone::Tiles)
                }
                _ => None,
            })
            .collect();
        let entries = enabled_entries(document);
        // Focus starts in the first tree, table or tiles, the screen's
        // content, or else in the first text entry.
        let mut zone = (!lists.is_empty() || !entries.is_empty()).then_some(0);
        // The host's initial focus, the zone of a new screen (MUI-075
        // IF-11, IF-25); else, on a screen with regions, `Main`'s first
        // zone, not the region that comes first, such as a path bar
        // (MUI-070 LR-17). Within a tree or table, the row stays its
        // `focused`; the frame shows the region that holds it (IF-16).
        let marked = document.initial_focus();
        for first in marked.into_iter().chain(document.first_focus()) {
            let list = lists.iter().position(|list| list.widget() == first);
            let entry = entries.iter().position(|entry| entry == first);
            let choice = screen
                .choices
                .iter()
                .position(|choice| choice.id == first && choice.enabled);
            if let Some(index) = list.or_else(|| entry.map(|index| lists.len() + index)) {
                zone = Some(index);
                break;
            } else if let Some(index) = choice {
                zone = None;
                navigation.focused = Some(index);
                break;
            }
        }
        let menus = has_menus(document);
        let answer = answer_of(document, &screen);
        let regions = document.regions().len();
        let memory = if regions == 0 {
            Vec::new()
        } else {
            vec![None; regions + 1]
        };
        Self {
            screen,
            navigation,
            offset: 0,
            page: None,
            lists,
            entries,
            zone,
            kept_entry: None,
            kept_choice: None,
            revision: document.revision(),
            edits_in_flight: 0,
            held: None,
            key_input: KeyInput::default(),
            bindings: ShortcutBindings::new(document, keys::standard_key),
            case_pairs: keys::case_pairs(document),
            given: None,
            chosen_in: None,
            drawn: false,
            drawn_item: None,
            menus,
            menu: None,
            menu_closed: false,
            memory,
            offsets: vec![0; regions],
            scrolled: None,
            arrangement: None,
            // Arriving on the host's initial focus acts on nothing: a key
            // acts there once a frame has shown it (IF-19).
            unrevealed: marked.is_some(),
            reached_by_person: false,
            shown_focus: Vec::new(),
            viewing: None,
            linux_console: false,
            shown_first: None,
            answer,
            confirm_first: false,
            reveal_first: false,
            areas: area_ids(document),
            area_scrolls: Vec::new(),
            area_moves: None,
            goal: None,
        }
    }

    /// Say whether the terminal is the Linux virtual console (`TERM` is
    /// `linux`), whose default keymap sends Shift+F1 to Shift+F10 as F11 to
    /// F20 (MUI-070 LR-18b): there, `decode_key` gives F16 as
    /// [`DocumentKey::PreviousRegion`], the Shift+F6 it stands for. Off
    /// until set; F16 then gives nothing. F6 alone always cycles through
    /// every region (LR-18a), and no hint names F16.
    pub fn set_linux_console(&mut self, linux_console: bool) {
        self.linux_console = linux_console;
    }

    /// [`Self::set_linux_console`], as a builder.
    pub fn with_linux_console(mut self, linux_console: bool) -> Self {
        self.linux_console = linux_console;
        self
    }

    /// What the terminal's keyboard input tells apart (MUI-068 MK-12,
    /// MK-13): [`KeyInput::Legacy`] until set, so that no hint is shown for
    /// a key that may not arrive. Set it for each new controller, from
    /// [`KeyInput::from_env`] or the host's own knowledge of the terminal.
    pub fn set_key_input(&mut self, input: KeyInput) {
        self.key_input = input;
    }

    /// [`Self::set_key_input`], as a builder.
    pub fn with_key_input(mut self, input: KeyInput) -> Self {
        self.key_input = input;
        self
    }

    /// The keyboard input set for this controller.
    pub fn key_input(&self) -> KeyInput {
        self.key_input
    }

    /// Whether this controller receives `shortcut` (MUI-068 MK-12): whether
    /// `decode_key` can tell it from every other key with its
    /// keyboard input ([`KeyInput::receives`]), so that a host can test a
    /// key before binding it and choose another one. The hint of a shortcut
    /// it does not receive is never drawn, and the key never acts; the
    /// command stays reachable from the row's menu (IA-16). Ctrl with I, M,
    /// H, J, C, S or Q, every Alt shortcut, Ctrl with Shift, and Shift+Insert
    /// are never received without a keyboard protocol; Shift and Ctrl with a
    /// function key, Delete or Insert only with [`KeyInput::LegacyXterm`];
    /// Ctrl+A, GNU screen's prefix key, never with
    /// [`KeyInput::LegacyScreen`]. With the kitty keyboard protocol
    /// ([`KeyInput::Kitty`], MK-15), every shortcut of the vocabulary is
    /// received but Ctrl with C, S or Q, Ctrl with Shift on a letter or a
    /// digit (MK-15b), Shift with a digit and Shift+Insert
    /// ([`KeyInput::receives`]).
    ///
    /// The answer also depends on the screen: in every mode, the kitty
    /// protocol's included, a letter alone or with Shift arrives as the
    /// text it types, so Shift on it is read from the character's case.
    /// Caps Lock swaps `x` and Shift+X, and on a screen that binds both a
    /// letter alone and the same letter with Shift, to any actions, item
    /// commands or standard commands, neither is received. Both stay reachable from
    /// the menu. A screen that binds only one of the two keeps it. For the
    /// same reason Shift with a letter that is alone one of this renderer's
    /// printable scroll keys ([`manyui_core::SCROLL_KEYS`]), Shift+B,
    /// Shift+J and Shift+K, is never received: with Caps Lock on, `b` (Page
    /// Up) arrives as `B`. The bare keys keep scrolling. The
    /// screen is the document this controller was made for, or the latest
    /// revision it has followed (through [`Self::render`], [`Self::handle`],
    /// [`Self::release`] or [`Self::set_focused_choice`]). Ctrl with a
    /// letter does not depend on the case.
    ///
    /// This assumes raw mode, with `ISIG` and `IEXTEN` off: outside it,
    /// Ctrl+X, Ctrl+V, Ctrl+A and Ctrl+Z, like every Ctrl+letter shortcut,
    /// may be taken by the terminal's line discipline before the TUI reads
    /// them (Ctrl+Z suspends, Ctrl+V quotes the next key, Ctrl+C sends
    /// SIGINT), whatever this says.
    pub fn receivable(&self, shortcut: &Shortcut) -> bool {
        self.key_input.receives(shortcut)
            && !keys::case_swapped(self.key_input, &self.case_pairs, shortcut)
    }

    /// The focused tree, table or tiles, as an index into `lists`.
    fn list_zone(&self) -> Option<usize> {
        self.zone.filter(|&zone| zone < self.lists.len())
    }

    /// The focused text entry, as an index into `entries`.
    fn entry_zone(&self) -> Option<usize> {
        self.zone
            .and_then(|zone| zone.checked_sub(self.lists.len()))
    }

    /// The focused tree or table row, or the selected tile: its widget and
    /// item IDs.
    pub fn focused_item(&self) -> Option<(&str, &str)> {
        let zone = &self.lists[self.list_zone()?];
        Some((zone.widget(), zone.item()?))
    }

    /// The widget ID of the focused text entry (MUI-048) or text area
    /// (MUI-059).
    pub fn focused_entry(&self) -> Option<&str> {
        self.entries.get(self.entry_zone()?).map(String::as_str)
    }

    /// The widget ID of the focused text area (MUI-059).
    pub fn focused_area(&self) -> Option<&str> {
        self.focused_entry()
            .filter(|id| self.areas.iter().any(|area| area == id))
    }

    /// Follow a new revision of the same screen (MUI-027): focus by ID or
    /// position, or the host's; nothing is activated until drawn. A new
    /// revision is the host's answer to the edits in flight.
    fn follow(&mut self, document: &Document) {
        if document.revision() != self.revision {
            self.revision = document.revision();
            self.edits_in_flight = self.edits_in_flight.saturating_sub(1);
            let focused = self.list_zone();
            for (index, list) in self.lists.iter_mut().enumerate() {
                list.rebase(document);
                // A need answered after the person left its tree or table
                // is not told (MUI-026).
                if Some(index) != focused {
                    list.take_reached();
                }
            }
            self.follow_choices(document);
            self.follow_answer(document);
            self.bindings = ShortcutBindings::new(document, keys::standard_key);
            self.case_pairs = keys::case_pairs(document);
            // A new revision lifts the guard against repeats (IA-15).
            self.given = None;
            self.chosen_in = None;
            self.menus = has_menus(document);
            // Nothing of the new revision has been drawn yet.
            self.drawn = false;
            self.drawn_item = None;
            self.follow_menu(document);
            self.follow_view(document);
        }
    }

    /// The choices and the enabled text entries of a new revision (MUI-027),
    /// so that Tab and Enter reach those it adds. The focused choice, or the
    /// one the choices keep while another zone has the focus, is kept by
    /// its ID, wherever the
    /// revision moves it, and so is the focused entry, and the entry each
    /// region remembers (LR-19). A choice the revision removes or disables
    /// is focused no more, and neither is such an entry: then nothing has
    /// the focus, and the person's next key moves it as from a host's
    /// `None` ([`Self::set_focused_choice`]). The focus never goes by
    /// itself to another choice or entry, nor to a choice the revision
    /// adds, so that a revision never makes Enter act on a choice the
    /// person did not choose.
    ///
    /// The ID of what was lost is kept ([`Self::kept_entry`],
    /// [`Self::kept_choice`]), and a later revision that holds it enabled
    /// again gives the focus back to it, as long as neither the person nor
    /// the host has moved the focus in between: a field greyed during a
    /// connection and given back, or OK disabled then enabled again by live
    /// validation, is where the person left it. A move between entries,
    /// trees, tables or tiles keeps the choices' own: only landing on
    /// a choice, another region shown read-only, or the host's focus
    /// replaces it ([`Self::kept_choice`]).
    fn follow_choices(&mut self, document: &Document) {
        let screen = document.choice_screen();
        // Nothing focused: only what was kept can be given back.
        let restoring = self.zone.is_none() && self.navigation.focused().is_none();
        let choice = self
            .navigation
            .focused()
            .and_then(|index| self.screen.choices.get(index))
            .map(|choice| choice.id.clone())
            .or_else(|| self.kept_choice.take());
        let before = std::mem::replace(&mut self.entries, enabled_entries(document));
        self.areas = area_ids(document);
        let lists = self.lists.len();
        let entry = match self.zone.and_then(|zone| zone.checked_sub(lists)) {
            Some(index) => before.get(index).cloned(),
            None => self.kept_entry.take(),
        };
        // A zone: a tree, table or tiles keeps its index; an entry is
        // found again by its ID, or is gone.
        let entries = &self.entries;
        let remap = |zone: usize| match zone.checked_sub(lists) {
            None => Some(zone),
            Some(index) => {
                let id = before.get(index)?;
                let index = entries.iter().position(|entry| entry == id)?;
                Some(lists + index)
            }
        };
        for slot in &mut self.memory {
            if let Some(Remembered::Zone(zone)) = *slot {
                *slot = remap(zone).map(Remembered::Zone);
            }
        }
        if let Some(id) = entry {
            match self.entries.iter().position(|entry| *entry == id) {
                Some(index) => self.zone = Some(lists + index),
                // Gone or disabled: no focus, its ID kept.
                None => {
                    self.zone = None;
                    self.kept_entry = Some(id);
                }
            }
        }
        let index = choice.as_deref().and_then(|id| {
            screen
                .choices
                .iter()
                .position(|choice| choice.id == id && choice.enabled)
        });
        self.navigation = Navigation {
            screen_id: screen.id.clone(),
            focused: None,
        };
        self.screen = screen;
        match (choice, index) {
            // Not while the focus is on a lost entry: the choices would be
            // drawn focused.
            (Some(_), Some(index)) if self.kept_entry.is_none() => {
                self.navigation.focused = Some(index);
            }
            (Some(id), _) => self.kept_choice = Some(id),
            (None, _) => {}
        }
        // A focus given back may be in a region the frame does not show:
        // shown first (MUI-070 LR-20).
        let back = self.zone.is_some() || self.navigation.focused().is_some();
        if restoring && back && self.has_regions() {
            self.unrevealed = true;
            self.reached_by_person = false;
        }
    }

    /// What Enter in a text entry answers on a new revision (MUI-052,
    /// KG-08e, the owner, 2027-01-01), judged against the document on
    /// screen before it. When nothing answered before (the first choice
    /// disabled, an action, or no choice), a first choice the revision
    /// makes the answer is taken by the first Enter once a frame has drawn
    /// it, as MailClient's Send enabled by the text typed. When another
    /// choice answered, the revision moved the target by itself (KG-08d):
    /// the next Enter only shows it. A move not confirmed yet stays until
    /// the confirming Enter ([`Self::entry_enter`]): no revision lifts it,
    /// neither one that changes no answer, as a letter typed and echoed,
    /// nor one after which nothing answers.
    fn follow_answer(&mut self, document: &Document) {
        let answer = answer_of(document, &self.screen);
        if answer != self.answer {
            self.confirm_first |= self.answer.is_some() && answer.is_some();
            self.answer = answer;
        }
    }

    /// Forget the rows a person's `need` reached: the focus left their tree
    /// or table (MUI-026).
    fn forget_reached(&mut self) {
        for list in &mut self.lists {
            list.take_reached();
        }
    }

    /// Forget what [`Self::follow_choices`] kept: the person or the host
    /// moved the focus.
    fn forget_kept(&mut self) {
        self.kept_entry = None;
        self.kept_choice = None;
    }

    /// The region shown read-only on a new revision (MUI-070 LR-18): still
    /// shown while the revision holds it, else the focus goes back to
    /// `Main`, to the zone that last had it there, else its first.
    fn follow_view(&mut self, document: &Document) {
        if self.viewing.is_none() || self.viewing_index(document).is_some() {
            return;
        }
        self.viewing = None;
        let regions = regions::ordered(document);
        let Some(main) = regions
            .iter()
            .position(|region| region.role == RegionRole::Main)
        else {
            return;
        };
        let stops = self.region_stops(document, &regions, main);
        if let Some(stop) = self.stop_to_enter(main, &stops) {
            self.enter(document, &regions, main, stop);
            self.unrevealed = true;
            self.reached_by_person = false;
        }
    }

    /// The open menu on a new revision (MUI-068 CM-13, CM-13a): kept only
    /// when the revision still holds its row, focused, with the same
    /// entries (IDs, labels, enabled states, destructive marks,
    /// applicability, keys), and then chosen only once a frame of this
    /// revision has shown it; otherwise closed, the focus on its row as
    /// MUI-027 has it (CM-12), and the next frame says why, once.
    fn follow_menu(&mut self, document: &Document) {
        let kept = self.menu.as_ref().map(|open| {
            let target = (open.widget.as_str(), open.item.as_str());
            self.focused_item() == Some(target)
                && menu_entries(document, target.0, target.1) == open.entries
        });
        match kept {
            Some(true) => {
                if let Some(open) = &mut self.menu {
                    open.drawn = None;
                }
            }
            Some(false) => {
                self.menu = None;
                self.menu_closed = true;
            }
            None => {}
        }
    }

    /// The row or tile whose menu is open, widget and item (MUI-068 CM-04).
    pub fn menu_target(&self) -> Option<(&str, &str)> {
        let open = self.menu.as_ref()?;
        Some((open.widget.as_str(), open.item.as_str()))
    }

    /// ID of the focused enabled choice, if any; `None` while a tree, table,
    /// tiles or text entry has focus.
    pub fn focused_choice(&self) -> Option<&str> {
        if self.zone.is_some() {
            return None;
        }
        self.navigation
            .focused()
            .and_then(|index| self.screen.choices.get(index))
            .map(|choice| choice.id.as_str())
    }

    /// Set the focused choice from the host's own selection, as the paged
    /// renderers' `focused_choice` argument does: `Some(id)` focuses that
    /// enabled choice and moves focus to the choices; `None` leaves no
    /// choice focused, so `Activate` on the choices selects nothing. The
    /// choices are still reached from the keyboard: there, the first
    /// `Next` focuses the first enabled choice and the first `Previous` the
    /// last one, and `NextZone` or `PreviousZone` into the choices focuses
    /// the first one. The key that focuses a choice never selects it.
    ///
    /// An ID that is not an enabled choice of the screen is refused and
    /// nothing changes: focus is never moved to another choice instead.
    /// The next render keeps the focused choice in view.
    pub fn set_focused_choice(
        &mut self,
        document: &Document,
        id: Option<&str>,
    ) -> Result<(), FocusError> {
        if document.screen_id() != self.screen.id {
            return Err(FocusError::StaleScreen);
        }
        // The choices of this document, not of the one the controller was
        // made for: a new revision may add, remove or disable choices.
        let screen = document.choice_screen();
        let focused = match id {
            None => None,
            Some(id) => Some(
                screen
                    .choices
                    .iter()
                    .position(|choice| choice.id == id && choice.enabled)
                    .ok_or(FocusError::UnknownChoice)?,
            ),
        };
        self.follow(document);
        // The host's focus: what a revision took away is not given back.
        self.forget_kept();
        self.navigation = Navigation {
            screen_id: screen.id.clone(),
            focused,
        };
        self.screen = screen;
        if focused.is_some() {
            // The focus leaves the menu's row: the menu closes (CM-12).
            self.zone = None;
            self.menu = None;
            self.forget_reached();
            // It may be in a region the frame does not show: shown first
            // (MUI-070 LR-20).
            self.unrevealed = self.has_regions();
            self.reached_by_person = false;
            self.viewing = None;
        }
        Ok(())
    }

    /// Requested scroll offset in wrapped display rows.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Bounds from the last successful render.
    pub fn page(&self) -> Option<PageInfo> {
        self.page
    }

    /// Render the current page and record its clamped bounds.
    ///
    /// On error, the previous bounds are discarded so that scrolling cannot use
    /// a geometry that is no longer displayed.
    ///
    /// A document that must be seen whole ([`Document::requires_full_view`],
    /// MUI-072) is drawn whole or refused with
    /// [`RenderError::ContentDoesNotFit`], never paged (FV-07): its bounds
    /// have no offset, so scroll and page keys change nothing.
    pub fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        document: &Document,
        labels: &Labels<'_>,
    ) -> Result<PageInfo, RenderError> {
        self.render_with(frame, area, document, &Presentation::new(*labels))
    }

    /// [`Self::render`] with a presentation, such as the console profile
    /// (MUI-023) that `webterminal` draws with (MUI-035).
    ///
    /// A focused text entry is drawn with the cell at its caret in reverse
    /// video, and the terminal's cursor is placed on that cell (MUI-048).
    /// An entry that this document no longer holds enabled is drawn
    /// unfocused, and nothing else is focused.
    ///
    /// An open row menu is drawn over the page (MUI-068 CM-15 to CM-17): a
    /// box in the presentation's border, titled by its row, below the
    /// focused row when it fits, else above it, else over the whole page,
    /// paged around its focused entry; and its hints
    /// ([`Labels::menu_hints`]) in place of the screen's footer. A frame
    /// that cannot show it whole is refused ([`RenderError::AreaTooSmall`]).
    pub fn render_with(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        document: &Document,
        presentation: &Presentation<'_>,
    ) -> Result<PageInfo, RenderError> {
        if document.screen_id() != self.screen.id {
            self.page = None;
            return Err(RenderError::StaleScreen);
        }
        self.follow(document);
        // The offset of the region scrolled last is its own (MUI-070), and
        // an arrangement is kept only on the same size and revision (LR-16).
        if let Some(offset) = self.scrolled.and_then(|index| self.offsets.get_mut(index)) {
            *offset = self.offset;
        }
        // An entry this document no longer holds enabled is drawn unfocused.
        let shown = enabled_entries(document);
        let viewing = self.viewing_index(document);
        let focus = match (self.focused_item(), self.focused_entry()) {
            // A region shown read-only: no focus anywhere (MUI-070 LR-18).
            _ if viewing.is_some() => None,
            (Some((widget, item)), _) => Some(Focus::Item { widget, item }),
            (None, Some(entry)) if shown.iter().any(|id| id == entry) => Some(Focus::Entry(entry)),
            _ => self.focused_choice().map(Focus::Choice),
        };
        let (offset, input) = (self.offset, self.key_input);
        let size = (area.width, area.height);
        let previous = self
            .arrangement
            .as_ref()
            .filter(|(_, drawn, revision)| *drawn == size && *revision == document.revision())
            .map(|(arrangement, _, _)| arrangement);
        // A focused tree, table or tiles that holds no row or tile has no
        // row to place the focus by: its region is drawn as the focus's
        // (MUI-075 IF-06, IF-16; MUI-070 LR-21, LR-25).
        let empty = match (self.list_zone(), self.focused_item()) {
            (Some(zone), None) if viewing.is_none() => {
                let ordered = regions::ordered(document);
                match regions::place_of(document, &ordered, self.lists[zone].widget()) {
                    Place::Region(index) => Some(index),
                    _ => None,
                }
            }
            _ => None,
        };
        let state = RegionState {
            previous,
            offsets: (!self.offsets.is_empty()).then_some(self.offsets.as_slice()),
            shown: viewing.or(empty),
            reveal_first_choice: self.reveal_first,
            area_scrolls: &self.area_scrolls,
            goal: self.goal,
        };
        let rendered = render_document_paged_hints(
            frame,
            area,
            document,
            focus,
            offset,
            presentation,
            input,
            state,
        );
        let rendered = match rendered {
            Ok(drawn) => self
                .draw_menu(frame, area, document, presentation, &drawn)
                .map(|()| drawn),
            Err(error) => Err(error),
        };
        match rendered {
            Ok(drawn) => {
                let page = drawn.page;
                self.arrangement = drawn
                    .arrangement
                    .map(|arrangement| (arrangement, size, document.revision()));
                self.scrolled = drawn.scrolled;
                if let Some(offsets) = drawn.offsets {
                    self.offsets = offsets;
                }
                // The focus is shown where it moved (LR-20).
                self.unrevealed = false;
                self.reached_by_person = false;
                self.offset = page.offset;
                self.page = Some(page);
                // The focused row is now drawn, in view: Enter may act on it.
                if let Some(zone) = self.list_zone() {
                    self.lists[zone].shown();
                }
                // And so may a shortcut (IA-15); without revisions, once
                // another document is drawn than the one a shortcut acted on.
                if matches!(&self.given, Some(Given::Document(given)) if **given != *document) {
                    self.given = None;
                    self.chosen_in = None;
                }
                self.drawn = true;
                self.shown_focus = document.focus_shortcuts().to_vec();
                self.drawn_item = self
                    .focused_item()
                    .map(|(widget, item)| (widget.to_owned(), item.to_owned()));
                self.shown_first = self
                    .screen
                    .choices
                    .first()
                    .filter(|first| first.enabled && drawn.first_choice_shown)
                    .map(|first| first.id.clone());
                // Each text area's scroll position, and the focused one's
                // caret moves, as this frame laid them out (TA-21, TA-62).
                self.area_scrolls = drawn
                    .areas
                    .iter()
                    .map(|area| (area.widget.clone(), area.scroll))
                    .collect();
                self.area_moves = drawn.areas.iter().find_map(|area| {
                    let moves = area.moves.clone()?;
                    Some((area.widget.clone(), document.revision(), moves))
                });
                Ok(page)
            }
            Err(error) => {
                self.page = None;
                self.drawn = false;
                self.shown_focus.clear();
                self.drawn_item = None;
                self.shown_first = None;
                self.area_moves = None;
                if let Some(open) = &mut self.menu {
                    open.drawn = None;
                }
                Err(error)
            }
        }
    }

    /// The open menu over the frame `drawn`, or the notice that a revision
    /// closed it (CM-13), once.
    fn draw_menu(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        document: &Document,
        presentation: &Presentation<'_>,
        drawn: &Drawn,
    ) -> Result<(), RenderError> {
        if let Some(open) = &mut self.menu {
            menu::draw(
                frame,
                area,
                document,
                presentation,
                self.key_input,
                open,
                drawn,
            )?;
            // The focused entry is drawn: Enter may choose it (CM-10).
            open.drawn = open.focused;
        } else if self.menu_closed {
            menu::draw_closed(frame, area, document, presentation)?;
            self.menu_closed = false;
        }
        Ok(())
    }

    /// Apply one key to the document that is currently displayed.
    ///
    /// Holding (MUI-048): each [`Outcome::Entry`] on a document with a
    /// revision is an edit in flight until the host's answer, a new
    /// revision of the screen, is passed to this controller; the host
    /// answers each edit with exactly one new revision, never several
    /// edits in one. While edits are in flight, `Activate`, `Back` and
    /// `Shortcut`, which would confirm, select a choice, go back or give a
    /// command on a value the person has not seen, are held: they give
    /// [`Outcome::Continue`], and the latest one is kept (MUI-068 MK-03).
    /// Once every answer has arrived, [`Self::release`] gives it. An edit
    /// typed while a key is held drops it, in key order: the person went on
    /// typing and presses Enter again on the value they see. A focus move
    /// by the person (Tab, Shift+Tab, F6, an arrow that moves the focused
    /// choice or row) drops it too, so that it never acts on where the
    /// focus went; a key that moves nothing keeps it. `Cancel` and
    /// `Interrupt` are never held, and neither are edits, which compose on
    /// the host's echo of earlier ones, nor zone moves, which are local.
    /// Without revisions there is no answer to wait for, so nothing is held.
    ///
    /// Shortcuts (MUI-061 IA-10 to IA-15, MUI-068 MK-02 to MK-17,
    /// SC-03 to SC-10): a [`DocumentKey::Shortcut`] gives what the document
    /// binds to it, checked against it, once its revision has been drawn,
    /// and only when [`Self::receivable`] says so. In this order:
    ///
    /// 1. the action whose shortcut it is, wherever the focus is: its
    ///    [`Outcome::Select`], as activating it gives, when it is enabled;
    /// 2. while a tree, table or tiles has the focus, the item command of
    ///    that widget whose shortcut it is: an [`Outcome::Command`] on the
    ///    focused row or tile, once a frame has drawn it focused, checked
    ///    with [`Document::check_command_intent`], so that a disabled
    ///    command or one outside the item's set (IA-02) gives nothing;
    /// 3. then the standard command that widget declares with this key as
    ///    its shortcut or the renderer's own (Ctrl+X Cut, Ctrl+V Paste,
    ///    Ctrl+Z Undo, SC-05): Copy and Cut on the focused row or tile,
    ///    Paste and Undo on the widget, as an [`Outcome::Command`], and Back
    ///    and Forward as their [`manyui_core::ItemAction`] in an
    ///    [`Outcome::Intent`].
    ///
    /// A focus shortcut (MUI-061 IA-18 to IA-18g) is none of these: a
    /// focus move to its tree, table, tiles, text entry or text area, from
    /// anywhere, a region shown read-only included, as Tab reaching it is.
    /// It gives [`Outcome::Continue`] and no intent of its own, a tree's or
    /// table's select included, since Tab gives none here (IA-18c); it does
    /// nothing on a disabled entry or area, nor on the widget that already
    /// has the focus, which every frame keeps in view. It is never held
    /// behind edits in flight, and it drops a held key, as Tab does
    /// (IA-18d); the repeat guard below neither stops it nor counts it,
    /// since a move repeats harmlessly. Into another region, the next frame
    /// shows the region before a key acts there (LR-20), but for a
    /// relative edit of the text entry or text area reached (IA-18c), the
    /// same after Tab and F6.
    ///
    /// Shortcuts are unique on a screen (IA-12), so at most one of these is
    /// bound. A letter or digit alone, or with Shift, acts beside its drawn
    /// hint (IA-13, condition 4): an action's, drawn beside it, and an item
    /// command's, Copy's, Cut's and Paste's, drawn in the row menu; not
    /// another standard command's. Nothing is given while a text entry has
    /// the focus but an action's shortcut with Primary or Alt, or on a
    /// function key alone (IA-14, MK-17); nothing on a screen holding a
    /// secret entry or a slot (MK-06); and no letter or digit alone on a
    /// screen holding literal or untrusted text (IA-13), nor on a
    /// destructive command, whose binding the core refuses
    /// ([`manyui_core::ShortcutProblem::BareDestructive`]). Ctrl+C is
    /// [`DocumentKey::Interrupt`], whatever the screen declares (SC-07),
    /// and is never held.
    ///
    /// Repeats (IA-15): without a keyboard protocol crossterm reports every
    /// key as pressed, a held key's repeats included, so holding Delete
    /// would give a run of commands on the same row. A shortcut therefore
    /// gives at most one outcome per revision: once one has given an
    /// [`Outcome::Command`], an action's [`Outcome::Select`] or a Back or
    /// Forward [`Outcome::Intent`], every further shortcut gives
    /// [`Outcome::Continue`] until a new revision of the screen is
    /// followed. On a document without revisions, it lasts until another
    /// document of the screen is drawn ([`Self::render`]), compared with
    /// the one the shortcut acted on: the same document drawn again lifts
    /// nothing, so a host that answers a command with an unchanged screen
    /// and wants the key to act again gives its documents revisions. Other
    /// keys, the navigation keys and Enter included, are not affected. A
    /// shortcut held while edits are in flight is released on the new
    /// revision, which lifts the guard first.
    ///
    /// The guard stays with the kitty keyboard protocol ([`KeyInput::Kitty`],
    /// MK-15): its disambiguation mode, the one pushed, reports neither
    /// repeats nor releases, so a held key's repeats still arrive as
    /// presses; and a terminal that reports them, with a key event kind of
    /// repeat, gives none, as `Self::decode_key` drops every repeated
    /// shortcut (IA-15) and every release.
    ///
    /// The renderer's Alt+Left and Alt+Right, received with the kitty
    /// protocol only ([`DocumentKey::Standard`], SC-05), give Back's and
    /// Forward's [`Outcome::Intent`] on the focused tree, table or tiles
    /// that declares the command, as the host's shortcut for it would; they
    /// are held and guarded as shortcuts are, and never act while a text
    /// entry has the focus (SC-09).
    ///
    /// Host guidance: after a shortcut the shortcuts, and after a menu
    /// choice Enter in that zone and the shortcuts, stay held until a new
    /// revision, so a host should answer every [`Outcome::Command`], a
    /// refusal included, with a new revision once it has acted on it or
    /// refused it.
    ///
    /// The row menu (MUI-068 §7): [`DocumentKey::Menu`] opens the menu of
    /// the focused row or tile once a frame has drawn it focused, as Enter
    /// acts (CM-05), and only when it has an entry (CM-06); never on a
    /// screen holding a secret entry or a slot (MK-05a, MK-06). Its entries
    /// are the widget's Copy, Cut and Paste, then the host's commands that
    /// apply to the row (IA-02), in the host's order, then its destructive
    /// ones (CM-01, SC-11, IA-24). While it is open, every key is the
    /// menu's (CM-17): `Previous` and `Next` move between enabled entries
    /// without wrapping, `Top` and `Bottom` go to the first and the last
    /// (CM-09); `Activate` chooses the focused entry, enabled, once a frame
    /// of the revision followed has shown it focused (CM-07, CM-10,
    /// CM-13a), and gives the [`Outcome::Command`] its shortcut gives,
    /// checked, then closes the menu; `Cancel`, `NextZone` and
    /// `PreviousZone` close it and give nothing (CM-11); `Interrupt`
    /// closes it and is still [`Outcome::Interrupt`]; every other key does
    /// nothing. The letters drawn in the open menu, its hints included, are
    /// deliberately no accelerators inside it: CM-09 forbids access keys,
    /// so a printable key does nothing while the menu is open, and a letter
    /// alone acts only with the menu closed. The focus stays on the row
    /// (CM-12). Once an entry has been
    /// chosen, Enter on that row's widget and every shortcut give
    /// [`Outcome::Continue`] until a new revision is followed, or, without
    /// revisions, another document of the screen is drawn, as after a
    /// shortcut: without a keyboard protocol a held Enter's repeats are
    /// presses, and would activate the row under the menu (CM-10). Enter is
    /// not affected where no entry was chosen. A host that answers every
    /// outcome with a new revision therefore sees a held Enter activate the
    /// row once per revision, since a legacy terminal reports no release:
    /// each activation is on a revision the person has seen, as CM-10
    /// allows. A host that does not want this does not answer a command
    /// with a revision until it has acted on it. A new revision keeps
    /// the menu open only with the same row and entries (CM-13); a key that
    /// arrives with the revision that closes it gives nothing, and the
    /// next frame says why ([`Labels::menu_closed`]).
    ///
    /// A text area (MUI-059): Enter there is a line break, an edit, never
    /// held. Up, Down, Page Up, Page Down, Home and End are computed from
    /// the frame drawn as `Caret(To(n))` (TA-21), so while an edit is in
    /// flight they are held as Enter is, and under MUI-048's rule a key
    /// typed after a held move drops it: with a host slower than the
    /// person, `x`, Down, `y` puts `y` on the line of `x`, and Down pressed
    /// three times quickly behind an edit moves once. A host that answers
    /// each edit with a new revision at once never shows this.
    pub fn handle(
        &mut self,
        document: &Document,
        key: DocumentKey,
    ) -> Result<Outcome, StaleScreen> {
        if document.screen_id() != self.screen.id {
            return Err(StaleScreen);
        }
        let had_menu = self.menu.is_some();
        self.follow(document);
        if had_menu && self.menu.is_none() && key != DocumentKey::Interrupt {
            // Meant for the menu, which this revision closed (CM-13).
            return Ok(Outcome::Continue);
        }
        // In a text area, Enter inserts a line break (MUI-059 TA-22): an
        // edit, never held.
        let in_area = self.focused_area().is_some();
        let key = match key {
            DocumentKey::Activate if in_area => DocumentKey::Edit(TextEdit::Insert("\n".into())),
            key => key,
        };
        // A focus shortcut is a focus move, not held behind edits in flight,
        // as Tab's is not (MUI-061 IA-18d), so that the characters typed
        // after it go to the widget it reached, in key order.
        let focus_move =
            matches!(&key, DocumentKey::Shortcut(shortcut) if self.bindings.binds_focus(shortcut));
        if self.edits_in_flight == 0 {
            // Held, then not released before this key: the person has gone
            // on, so it is dropped rather than acted on late.
            self.held = None;
        } else if !focus_move
            && (matches!(
                key,
                DocumentKey::Activate
                    | DocumentKey::Back
                    | DocumentKey::Shortcut(_)
                    | DocumentKey::Standard(_)
            ) || (in_area && computed_move(&key)))
        {
            // A text area's Up, Down, Page Up, Page Down, Home and End are
            // `Caret(To(n))`, computed from the frame drawn and bound to
            // its revision: held as Enter is (TA-21).
            self.held = Some(key);
            return Ok(Outcome::Continue);
        }
        // Up and Down keep their column only one after the other.
        if !matches!(
            key,
            DocumentKey::Previous | DocumentKey::Next | DocumentKey::PageUp | DocumentKey::PageDown
        ) {
            self.goal = None;
        }
        let focus = (self.zone, self.navigation.focused(), self.viewing.clone());
        let item = self
            .focused_item()
            .map(|(w, i)| (w.to_owned(), i.to_owned()));
        // The first choice Enter paged to stays in view until another key:
        // Enter there asks for it again (KG-08a).
        self.reveal_first = false;
        let outcome = self.key_outcome(document, key)?;
        if self.held.is_some()
            && ((self.zone, self.navigation.focused(), self.viewing.clone()) != focus
                || self
                    .focused_item()
                    .map(|(w, i)| (w.to_owned(), i.to_owned()))
                    != item)
        {
            // The person moved the focus while a key was held behind an
            // edit: they have gone on, so it is dropped, as after an edit
            // (MUI-048 §4). Released, it would act on where the focus went,
            // a row or another choice, not as the key pressed. A key that
            // moves nothing keeps it.
            self.held = None;
        }
        if (self.zone, self.navigation.focused(), self.viewing.clone()) != focus {
            // Left the tree or table whose need was reached: not told. A
            // move within it clears it in the core.
            self.forget_reached();
            // The person moved the focus: the entry a revision took away is
            // not given back. The choices' own is, unless the person
            // landed on a choice or another region is shown read-only:
            // moving from one entry to the next does not replace it.
            self.kept_entry = None;
            if self.navigation.focused().is_some() || self.viewing != focus.2 {
                self.kept_choice = None;
            }
            // Off a lost entry into another zone: the choice it hid, still
            // enabled here, is again the choices' own.
            if self.zone.is_some() {
                if let Some(index) = self.kept_choice.as_deref().and_then(|id| {
                    self.screen
                        .choices
                        .iter()
                        .position(|choice| choice.id == id && choice.enabled)
                }) {
                    self.navigation.focused = Some(index);
                    self.kept_choice = None;
                }
            }
        }
        if matches!(outcome, Outcome::Entry(_)) && document.revision().is_some() {
            self.edits_in_flight = self.edits_in_flight.saturating_add(1);
            self.held = None;
        }
        Ok(outcome)
    }

    /// The key held while an edit was in flight (see [`Self::handle`]),
    /// applied to `document` once it is the host's answer, a new revision of
    /// the screen; [`Outcome::Continue`] when no key is held, or while the
    /// edit is still in flight, when the key stays held. Call it with each
    /// new document of the screen, after drawing it and before the next key:
    /// a held key not released before the next key is dropped. A new screen
    /// needs a new controller, so a held key never crosses screens.
    ///
    /// Without a held key, the select of the row a person's `need` asked
    /// for (Page Down, End, Down past the rows held), once the revision
    /// answering it has gone there (MUI-026, MUI-027,
    /// [`ListFocus::reached`]): an [`Outcome::Intent`] with
    /// [`manyui_core::ItemAction::Select`] of that row, on the revision
    /// followed, so that the host knows where the focus is without waiting
    /// for the next key. It is given once, and only once a frame of that
    /// revision has drawn the row focused ([`Self::render`]); never when
    /// the host's `focused` took the focus elsewhere or names that row, in
    /// its answer or in a later revision, nor once the person has moved
    /// the focus or left the tree or table. A key held behind edits is
    /// given first.
    pub fn release(&mut self, document: &Document) -> Result<Outcome, StaleScreen> {
        if document.screen_id() != self.screen.id {
            return Err(StaleScreen);
        }
        self.follow(document);
        if self.edits_in_flight > 0 {
            return Ok(Outcome::Continue);
        }
        match self.held.take() {
            Some(key) => self.handle(document, key),
            None => Ok(self.tell_reached(document)),
        }
    }

    /// The select of the row a person's `need` reached, once a frame of the
    /// revision followed has drawn it focused; see [`Self::release`].
    fn tell_reached(&mut self, document: &Document) -> Outcome {
        let Some(zone) = self.list_zone() else {
            return Outcome::Continue;
        };
        let list = &mut self.lists[zone];
        let Some(item) = list.reached() else {
            return Outcome::Continue;
        };
        let widget = list.widget();
        if host_focused(document, widget) == Some(item) {
            // The host knows: checked again on sending.
            list.take_reached();
            return Outcome::Continue;
        }
        let shown = self.drawn
            && self
                .drawn_item
                .as_ref()
                .is_some_and(|(drawn, row)| drawn == widget && row == item);
        if !shown {
            // Told once a frame shows it.
            return Outcome::Continue;
        }
        let intent = ItemIntent {
            screen_id: document.screen_id().to_owned(),
            revision: document.revision(),
            widget: widget.to_owned(),
            action: manyui_core::ItemAction::Select(item.to_owned()),
        };
        list.take_reached();
        match document.check_item_intent(&intent) {
            Ok(()) => Outcome::Intent(intent),
            Err(_) => Outcome::Continue,
        }
    }

    /// The key held while an edit is in flight, if any.
    pub fn held_key(&self) -> Option<&DocumentKey> {
        self.held.as_ref()
    }

    fn key_outcome(
        &mut self,
        document: &Document,
        key: DocumentKey,
    ) -> Result<Outcome, StaleScreen> {
        if self.menu.is_some() {
            return Ok(self.menu_key(document, key));
        }
        // A focus shortcut (MUI-061 IA-18c): a focus move, as Tab is, from
        // anywhere, a region shown read-only and a focus not shown yet
        // included; neither guarded against repeats nor using the guard up,
        // since it is idempotent (MK-12a, IA-18d).
        if let DocumentKey::Shortcut(shortcut) = &key {
            if self.bindings.binds_focus(shortcut) {
                return Ok(self.focus_shortcut(document, *shortcut));
            }
        }
        // Moved to a region no frame has shown it in: a key that would act
        // there acts on nothing until one has (MUI-070 LR-20), but a
        // relative edit to a text entry or text area the person's own move
        // reached, which commits nothing and is sent in key order (MUI-061
        // IA-18c).
        let moves = matches!(
            key,
            DocumentKey::NextRegion
                | DocumentKey::PreviousRegion
                | DocumentKey::NextZone
                | DocumentKey::PreviousZone
                | DocumentKey::Cancel
                | DocumentKey::Interrupt
        );
        let relative = self.reached_by_person && self.relative_edit(&key);
        if self.unrevealed && !moves && !relative {
            return Ok(Outcome::Continue);
        }
        // A region shown read-only: F6, Tab, scrolling, Cancel and
        // Interrupt only (MUI-070 LR-18).
        if let Some(shown) = self.viewing_index(document) {
            return Ok(self.viewing_key(document, shown, key));
        }
        if matches!(key, DocumentKey::NextRegion | DocumentKey::PreviousRegion) {
            self.next_region(document, key == DocumentKey::NextRegion);
            return Ok(Outcome::Continue);
        }
        if key == DocumentKey::Menu {
            return Ok(self.open_menu(document));
        }
        if matches!(key, DocumentKey::Shortcut(_) | DocumentKey::Standard(_)) {
            // One shortcut outcome per revision (IA-15): crossterm reports
            // each legacy key as pressed, a held key's repeats included,
            // and so does the kitty protocol's disambiguation mode.
            if self.given.is_some() {
                return Ok(Outcome::Continue);
            }
            let outcome = match &key {
                DocumentKey::Shortcut(shortcut) => self.shortcut_outcome(document, *shortcut),
                DocumentKey::Standard(command) => self.standard_outcome(document, *command),
                _ => Outcome::Continue,
            };
            if outcome != Outcome::Continue {
                self.given = Some(Given::on(document));
            }
            return Ok(outcome);
        }
        // Enter after a menu's entry was chosen, in the zone it closed onto,
        // until a new revision (CM-10): a held Enter's repeat.
        let repeat = self.chosen_in.is_some() && self.chosen_in == self.zone;
        if key == DocumentKey::Activate && repeat {
            return Ok(Outcome::Continue);
        }
        if matches!(key, DocumentKey::NextZone | DocumentKey::PreviousZone)
            && self.region_tab(document, key == DocumentKey::NextZone)
        {
            return Ok(Outcome::Continue);
        }
        if matches!(key, DocumentKey::NextZone | DocumentKey::PreviousZone)
            && !(self.lists.is_empty() && self.entries.is_empty())
        {
            self.next_zone(key == DocumentKey::NextZone);
            // The person's own move, while a focus no frame has shown yet
            // waits, the host's initial focus included (IA-18c).
            if self.unrevealed {
                self.reached_by_person = true;
            }
            return Ok(Outcome::Continue);
        }
        if let Some(index) = self.entry_zone() {
            return self.entry_key(document, index, key);
        }
        if let Some(Zone::Tiles(tiles)) = self.list_zone().map(|zone| &mut self.lists[zone]) {
            let tile_key = match key {
                DocumentKey::Previous => TileKey::Up,
                DocumentKey::Next => TileKey::Down,
                DocumentKey::Left => TileKey::Left,
                DocumentKey::Right => TileKey::Right,
                DocumentKey::Activate => TileKey::Activate,
                DocumentKey::Back => TileKey::Back,
                DocumentKey::Cancel => return Ok(Outcome::Cancel),
                DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
                DocumentKey::LineUp | DocumentKey::PageUp | DocumentKey::Top => {
                    return Ok(self.scroll_key(true));
                }
                DocumentKey::LineDown | DocumentKey::PageDown | DocumentKey::Bottom => {
                    return Ok(self.scroll_key(false));
                }
                _ => return Ok(Outcome::Continue),
            };
            return Ok(match tiles.handle(document, tile_key) {
                Some(intent) => Outcome::Intent(intent),
                None => Outcome::Continue,
            });
        }
        if let Some(zone) = self.list_zone() {
            let page = self
                .page
                .map_or(1, |page| page.visible_content_rows.max(1) as u64);
            let list_key = match key {
                DocumentKey::Previous => ListKey::Up,
                DocumentKey::Next => ListKey::Down,
                DocumentKey::PageUp => ListKey::PageUp,
                DocumentKey::PageDown => ListKey::PageDown,
                DocumentKey::Top => ListKey::Home,
                DocumentKey::Bottom => ListKey::End,
                DocumentKey::Left => ListKey::Left,
                DocumentKey::Right => ListKey::Right,
                DocumentKey::Activate => ListKey::Activate,
                DocumentKey::SortNext => ListKey::SortNext,
                DocumentKey::SortReverse => ListKey::SortReverse,
                DocumentKey::LineUp => return Ok(self.scroll_key(true)),
                DocumentKey::LineDown => return Ok(self.scroll_key(false)),
                DocumentKey::Cancel => return Ok(Outcome::Cancel),
                DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
                DocumentKey::NextZone
                | DocumentKey::PreviousZone
                | DocumentKey::NextRegion
                | DocumentKey::PreviousRegion
                | DocumentKey::Back
                | DocumentKey::Edit(_)
                | DocumentKey::Shortcut(_)
                | DocumentKey::Standard(_)
                | DocumentKey::Menu => return Ok(Outcome::Continue),
            };
            let Zone::List(list) = &mut self.lists[zone] else {
                unreachable!("tiles handled above");
            };
            return Ok(match list.handle(document, list_key, page) {
                Some(intent) => Outcome::Intent(intent),
                None => Outcome::Continue,
            });
        }
        // A focused choice to move, or, with none (a host's `None`), an
        // enabled one the first Up or Down focuses.
        let has_focus = self.navigation.focused().is_some() || self.has_enabled_choice();
        match key {
            // On a screen with regions, within the focused choice's region
            // (MUI-070): F6 and Tab go to the others.
            DocumentKey::Previous | DocumentKey::PreviousZone if has_focus => {
                if !self.step_choice(document, false) {
                    self.navigation.handle(&self.screen, Key::Previous)?;
                }
            }
            DocumentKey::Next | DocumentKey::NextZone if has_focus => {
                if !self.step_choice(document, true) {
                    self.navigation.handle(&self.screen, Key::Next)?;
                }
            }
            DocumentKey::Previous | DocumentKey::PreviousZone | DocumentKey::LineUp => {
                self.scroll_to(|o, _| o.saturating_sub(1))
            }
            DocumentKey::Next | DocumentKey::NextZone | DocumentKey::LineDown => {
                self.scroll_to(|o, _| o.saturating_add(1))
            }
            DocumentKey::PageUp => {
                self.scroll_to(|o, page| o.saturating_sub(page.visible_content_rows.max(1)))
            }
            DocumentKey::PageDown => {
                self.scroll_to(|o, page| o.saturating_add(page.visible_content_rows.max(1)))
            }
            DocumentKey::Top => self.scroll_to(|_, _| 0),
            DocumentKey::Bottom => self.scroll_to(|_, page| page.max_offset),
            DocumentKey::Activate => {
                if let Some(event) = self.navigation.handle(&self.screen, Key::Activate)? {
                    return Ok(Outcome::Select(event));
                }
            }
            DocumentKey::Cancel => return Ok(Outcome::Cancel),
            DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
            // Tree, table and entry keys do nothing on choices.
            DocumentKey::Left
            | DocumentKey::Right
            | DocumentKey::SortNext
            | DocumentKey::SortReverse
            | DocumentKey::Back
            | DocumentKey::Edit(_)
            | DocumentKey::Shortcut(_)
            | DocumentKey::Standard(_)
            | DocumentKey::Menu
            | DocumentKey::NextRegion
            | DocumentKey::PreviousRegion => {}
        }
        Ok(Outcome::Continue)
    }

    /// Open the menu of the focused row or tile (CM-03 to CM-06); see
    /// [`Self::handle`].
    fn open_menu(&mut self, document: &Document) -> Outcome {
        if !self.menus {
            return Outcome::Continue;
        }
        let Some((widget, item)) = self.focused_item() else {
            return Outcome::Continue;
        };
        // On a row drawn focused only; otherwise the next frame draws it, in
        // view, and the next press opens (CM-05).
        let drawn = self
            .drawn_item
            .as_ref()
            .is_some_and(|(drawn, shown)| drawn == widget && shown == item);
        let entries = menu_entries(document, widget, item);
        if drawn && !entries.is_empty() {
            self.menu = Some(Menu::new(widget, item, entries));
        }
        Outcome::Continue
    }

    /// A key while the row menu is open; see [`Self::handle`].
    fn menu_key(&mut self, document: &Document, key: DocumentKey) -> Outcome {
        let Some(open) = self.menu.as_mut() else {
            return Outcome::Continue;
        };
        match key {
            DocumentKey::Previous => open.step(false),
            DocumentKey::Next => open.step(true),
            DocumentKey::Top => open.edge(false),
            DocumentKey::Bottom => open.edge(true),
            DocumentKey::Activate => {
                let Some(entry) = open.chosen() else {
                    return Outcome::Continue;
                };
                let (target, command) = (entry.target.clone(), entry.command.clone());
                let outcome = checked_command(document, &open.widget, target, command);
                if matches!(outcome, Outcome::Command(_)) {
                    self.menu = None;
                    // A held Enter's repeats, and shortcuts, give nothing
                    // more until a new revision (CM-10, IA-15).
                    self.given = Some(Given::on(document));
                    self.chosen_in = self.zone;
                }
                return outcome;
            }
            DocumentKey::Cancel | DocumentKey::NextZone | DocumentKey::PreviousZone => {
                self.menu = None;
            }
            DocumentKey::Interrupt => {
                self.menu = None;
                return Outcome::Interrupt;
            }
            _ => {}
        }
        Outcome::Continue
    }

    /// What `shortcut` gives on `document`, the one shown; see
    /// [`Self::handle`]. The core routes it ([`route_shortcut`]): the
    /// action, then the focused widget's item command, then its standard
    /// command, each checked; nothing on a secret screen or a private
    /// view's, no letter or digit alone on literal or untrusted text, and in
    /// a text entry only an action's key with Primary or Alt, or a function
    /// key alone (IA-13, IA-14, MK-06, MK-17).
    fn shortcut_outcome(&self, document: &Document, shortcut: Shortcut) -> Outcome {
        // Only on a drawn frame, and only a key this input tells apart
        // (IA-15, MK-12).
        if !self.drawn || !keys::received(self.key_input, document, &shortcut) {
            return Outcome::Continue;
        }
        let focus = self.shortcut_focus();
        let Some(route) = route_shortcut(document, focus, &shortcut, keys::standard_key) else {
            return Outcome::Continue;
        };
        if !self.drawn_focus(&route) {
            return Outcome::Continue;
        }
        match route {
            ShortcutRoute::Activate(event) => Outcome::Select(event),
            ShortcutRoute::Command(intent) => Outcome::Command(intent),
            ShortcutRoute::Intent(intent) => Outcome::Intent(intent),
            _ => Outcome::Continue,
        }
    }

    /// A focus shortcut (MUI-061 IA-18c, IA-18d), routed by the core
    /// ([`route_shortcut`], [`ShortcutRoute::Focus`]): the focus moves to
    /// its widget as Tab reaching it does, and nothing is given, neither an
    /// answer nor an activation. Only a key this input tells apart (MK-03,
    /// MK-12, IA-18f), and only when the document followed routes it to the
    /// widget the last frame drawn showed it for ([`Self::shown_focus`]):
    /// nothing before the first frame, nor after a frame that failed, but a
    /// revision not drawn yet does not stop it, as it does not stop Tab, so
    /// that the characters typed after it go where it moved. Nothing on a disabled text
    /// entry or text area, nor on the widget that already has the focus,
    /// which every frame keeps in view. Into another region, the next frame
    /// shows it before a key acts there (LR-20), but for a relative edit to
    /// a text entry or text area ([`Self::relative_edit`]).
    fn focus_shortcut(&mut self, document: &Document, shortcut: Shortcut) -> Outcome {
        if !keys::received(self.key_input, document, &shortcut) {
            return Outcome::Continue;
        }
        let focus = self.shortcut_focus();
        let route = route_shortcut(document, focus, &shortcut, keys::standard_key);
        if let Some(ShortcutRoute::Focus(widget)) = route {
            if self.shown_focus.contains(&(widget.clone(), shortcut)) {
                self.focus_widget(document, &widget);
            }
        }
        Outcome::Continue
    }

    /// Move the focus to the tree, table, tiles, text entry or text area
    /// `widget`, as Tab reaching it does: the region it leaves remembers
    /// its zone (LR-19), a region shown read-only is left, and a move into
    /// another region waits for a frame that shows it (LR-20).
    fn focus_widget(&mut self, document: &Document, widget: &str) {
        let list = self.lists.iter().position(|list| list.widget() == widget);
        let entry = self.entries.iter().position(|entry| entry == widget);
        let Some(index) = list.or_else(|| entry.map(|index| self.lists.len() + index)) else {
            return;
        };
        if self.zone == Some(index) && self.viewing.is_none() {
            return;
        }
        if self.has_regions() {
            let regions = regions::ordered(document);
            let from = match self.viewing {
                Some(_) => None,
                None => self.focus_region(document, &regions),
            };
            let to = Self::region_of(document, &regions, widget);
            if from != to || self.viewing.is_some() {
                if let Some(from) = from {
                    self.remember(from);
                }
                self.unrevealed = true;
            }
        }
        // The person's own move, into a region not shown yet, the one the
        // host moved to included (IA-18c).
        if self.unrevealed {
            self.reached_by_person = true;
        }
        self.viewing = None;
        self.zone = Some(index);
    }

    /// Whether `key` is a relative edit of the focused text entry or text
    /// area (MUI-061 IA-18c, MUI-048): an insert, Backspace, Delete, or a
    /// caret move by one grapheme cluster or to an end of the value, and in
    /// a text entry Home and End. Not a text area's Up, Down, Page Up, Page
    /// Down, Home and End, computed from the frame drawn (TA-21), nor an
    /// absolute caret, nor the edits of stage 2.
    fn relative_edit(&self, key: &DocumentKey) -> bool {
        if self.entry_zone().is_none() {
            return false;
        }
        match key {
            DocumentKey::Edit(edit) if edit.is_stage_two() => false,
            DocumentKey::Edit(TextEdit::Caret(caret)) => matches!(
                caret,
                CaretMove::Left | CaretMove::Right | CaretMove::Home | CaretMove::End
            ),
            DocumentKey::Edit(_) | DocumentKey::Left | DocumentKey::Right => true,
            DocumentKey::Top | DocumentKey::Bottom => self.focused_area().is_none(),
            _ => false,
        }
    }

    /// Where the focus is, as the core routes a shortcut or a standard
    /// command's key from it: a text entry, a tree, table or tiles on its
    /// focused row or selected tile, or elsewhere. A text entry too while
    /// the one a revision took away is kept ([`Self::kept_entry`]): the
    /// person may still be typing, so that a letter alone is never an
    /// action's shortcut there (IA-13, IA-14), and a function key or Ctrl
    /// with a letter acts as in an entry.
    fn shortcut_focus(&self) -> ShortcutFocus<'_> {
        if self.entry_zone().is_some() || self.kept_entry.is_some() {
            return ShortcutFocus::Entry;
        }
        let Some(zone) = self.list_zone() else {
            return ShortcutFocus::Elsewhere;
        };
        let zone = &self.lists[zone];
        ShortcutFocus::Collection {
            widget: zone.widget(),
            item: zone.item(),
        }
    }

    /// The renderer's own key of the standard command `command`, Alt+Left
    /// or Alt+Right (SC-05), routed by the core ([`route_standard`]):
    /// Back's or Forward's intent on the focused tree, table or tiles that
    /// declares it, checked as the host's shortcut for it would be; only
    /// on a drawn frame, on a screen where keys act (MK-06), and never
    /// while a text entry has the focus, whose keys these are (SC-09).
    fn standard_outcome(&self, document: &Document, command: StandardCommand) -> Outcome {
        if !self.drawn {
            return Outcome::Continue;
        }
        let focus = self.shortcut_focus();
        match route_standard(document, focus, command, StandardSource::Key) {
            Some(ShortcutRoute::Intent(intent)) => Outcome::Intent(intent),
            _ => Outcome::Continue,
        }
    }

    /// Whether a frame has drawn focused the row or tile that `route` acts
    /// on, when it acts on one (IA-15, MUI-029): a shortcut never acts on a
    /// row the person has not seen focused. A focus not drawn yet is drawn
    /// by the next frame, in view, and the next press acts (CM-05), as for
    /// Enter.
    fn drawn_focus(&self, route: &ShortcutRoute) -> bool {
        let Some((widget, item)) = route.item() else {
            return true;
        };
        self.drawn_item
            .as_ref()
            .is_some_and(|(drawn, shown)| drawn == widget && shown == item)
    }

    /// A key while the text entry `index` has the focus (MUI-048): edits and
    /// caret moves give an entry intent when the document accepts it, Enter
    /// is the screen's Enter on a screen marked OK ([`Self::entry_enter`]),
    /// the scroll keys scroll, and Up, Down, sorting and `Back` do nothing.
    fn entry_key(
        &mut self,
        document: &Document,
        index: usize,
        key: DocumentKey,
    ) -> Result<Outcome, StaleScreen> {
        if self.areas.contains(&self.entries[index]) {
            return self.area_key(document, index, key);
        }
        let edit = match key {
            DocumentKey::Edit(edit) => edit,
            DocumentKey::Left => TextEdit::Caret(CaretMove::Left),
            DocumentKey::Right => TextEdit::Caret(CaretMove::Right),
            DocumentKey::Top => TextEdit::Caret(CaretMove::Home),
            DocumentKey::Bottom => TextEdit::Caret(CaretMove::End),
            DocumentKey::Activate => return Ok(self.entry_enter(document)),
            DocumentKey::Cancel => return Ok(Outcome::Cancel),
            DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
            DocumentKey::LineUp => return Ok(self.scroll_key(true)),
            DocumentKey::LineDown => return Ok(self.scroll_key(false)),
            DocumentKey::PageUp => {
                self.scroll_to(|o, page| o.saturating_sub(page.visible_content_rows.max(1)));
                return Ok(Outcome::Continue);
            }
            DocumentKey::PageDown => {
                self.scroll_to(|o, page| o.saturating_add(page.visible_content_rows.max(1)));
                return Ok(Outcome::Continue);
            }
            DocumentKey::Previous
            | DocumentKey::Next
            | DocumentKey::NextZone
            | DocumentKey::PreviousZone
            | DocumentKey::NextRegion
            | DocumentKey::PreviousRegion
            | DocumentKey::SortNext
            | DocumentKey::SortReverse
            | DocumentKey::Back
            | DocumentKey::Shortcut(_)
            | DocumentKey::Standard(_)
            | DocumentKey::Menu => return Ok(Outcome::Continue),
        };
        let intent = EntryIntent {
            screen_id: self.screen.id.clone(),
            revision: document.revision(),
            widget: self.entries[index].clone(),
            edit,
        };
        Ok(match document.check_entry_intent(&intent) {
            Ok(()) => Outcome::Entry(intent),
            Err(_) => Outcome::Continue,
        })
    }

    /// A key while the text area `index` has the focus (MUI-059 TA-51):
    /// edits and caret moves by cluster as in a text entry, Enter a line
    /// break (TA-22); Up, Down, Page Up, Page Down, and Home and End, which
    /// go to the ends of the visual line, give `Caret(To(n))` computed
    /// from the layout of the frame drawn, only once a frame of the
    /// revision followed has drawn the area focused, and nothing when the
    /// caret would not move (TA-21). The edits of stage 2 give nothing
    /// (TA-60).
    fn area_key(
        &mut self,
        document: &Document,
        index: usize,
        key: DocumentKey,
    ) -> Result<Outcome, StaleScreen> {
        let widget = self.entries[index].clone();
        let edit = match key {
            DocumentKey::Edit(edit) if edit.is_stage_two() => return Ok(Outcome::Continue),
            DocumentKey::Edit(edit) => edit,
            DocumentKey::Left => TextEdit::Caret(CaretMove::Left),
            DocumentKey::Right => TextEdit::Caret(CaretMove::Right),
            DocumentKey::Activate => TextEdit::Insert("\n".into()),
            DocumentKey::Cancel => return Ok(Outcome::Cancel),
            DocumentKey::Interrupt => return Ok(Outcome::Interrupt),
            DocumentKey::LineUp => return Ok(self.scroll_key(true)),
            DocumentKey::LineDown => return Ok(self.scroll_key(false)),
            ref key if computed_move(key) => {
                let drawn = self.drawn;
                let Some((_, _, moves)) = self.area_moves.as_ref().filter(|(id, revision, _)| {
                    drawn && *id == widget && *revision == document.revision()
                }) else {
                    return Ok(Outcome::Continue);
                };
                let (target, goal) = match key {
                    DocumentKey::Previous => (moves.up, Some(moves.goal)),
                    DocumentKey::Next => (moves.down, Some(moves.goal)),
                    DocumentKey::PageUp => (moves.page_up, Some(moves.goal)),
                    DocumentKey::PageDown => (moves.page_down, Some(moves.goal)),
                    DocumentKey::Top => (moves.home, None),
                    _ => (moves.end, None),
                };
                if goal.is_some() {
                    self.goal = goal;
                }
                let Some(target) = target else {
                    return Ok(Outcome::Continue);
                };
                TextEdit::Caret(CaretMove::To(target))
            }
            _ => return Ok(Outcome::Continue),
        };
        let intent = EntryIntent {
            screen_id: self.screen.id.clone(),
            revision: document.revision(),
            widget,
            edit,
        };
        Ok(match document.check_entry_intent(&intent) {
            Ok(()) => Outcome::Entry(intent),
            Err(_) => Outcome::Continue,
        })
    }

    /// The keys a paste gives the focused field (MUI-059 TA-30, TA-13;
    /// MUI-048), in order, to be handed to [`Self::handle`] one by one, as
    /// for the terminal's bracketed paste (`Event::Paste`, once the host
    /// has enabled it with crossterm's `EnableBracketedPaste`): into a
    /// text area, CR LF, CR, NEL, U+2028 and U+2029 turned into LF, each
    /// TAB turned into one space, every other control removed, cut at
    /// grapheme-cluster boundaries into inserts of at most
    /// [`manyui_core::MAX_AREA_INSERT_BYTES`] (TA-11, TA-13); into a text
    /// entry, one insert, its line breaks and each TAB turned into one
    /// space and its other controls removed, or nothing when it is longer
    /// than [`manyui_core::MAX_INSERT_BYTES`], since a paste is never cut
    /// there (MUI-048). So `"name\tsize"` gives `"name size"` in both,
    /// never `"namesize"` (the owner, 2026-12-31). Nothing elsewhere, nor
    /// while a row menu is open.
    ///
    /// Without bracketed paste, a terminal types a paste as keys, and each
    /// line break in it arrives as Enter: harmless in a text area, where
    /// Enter is a line break, but in a text entry on a screen marked OK
    /// (MUI-052) it answers the screen. A host that edits text should
    /// enable bracketed paste.
    pub fn decode_paste(&self, text: &str) -> Vec<DocumentKey> {
        if self.menu.is_some() || self.focused_entry().is_none() {
            return Vec::new();
        }
        let insert = |text: String| DocumentKey::Edit(TextEdit::Insert(text));
        if self.focused_area().is_some() {
            crate::area::paste_inserts(text, manyui_core::MAX_AREA_INSERT_BYTES)
                .into_iter()
                .map(insert)
                .collect()
        } else {
            crate::area::paste_into_entry(text)
                .into_iter()
                .map(insert)
                .collect()
        }
    }

    /// Enter in a text entry (MUI-052, amended by the owner on 2026-12-31):
    /// it answers only a screen marked OK, with the `Select` of its first
    /// choice when that choice is enabled and is not an action (CA-03), and
    /// otherwise gives nothing, never a later choice. It acts only on the
    /// first choice the last frame drew enabled and whole in view
    /// ([`Self::render`]): a first choice a revision enabled or put first is
    /// taken once drawn, and one paged out of view is shown first. Enter on
    /// such a choice asks the next frame to page to it and gives nothing;
    /// the next Enter, once it is drawn, takes it (KG-08a). When a revision
    /// put another choice first while one already answered, the next Enter
    /// only shows the new one in the same way, even drawn, and the one
    /// after takes it (KG-08e, the owner, 2027-01-01); when nothing
    /// answered before, as a first choice disabled, then enabled, the first
    /// Enter once drawn takes it. The choice
    /// the choices keep is not taken: no frame draws it focused while an
    /// entry has the focus. This renderer has no `confirm` outcome, so on a
    /// screen marked OK without choices Enter gives nothing either, and a
    /// host that answers such a screen reads [`DocumentKey::Activate`] with
    /// [`Self::focused_entry`] itself.
    fn entry_enter(&mut self, document: &Document) -> Outcome {
        if !document.has_ok() {
            return Outcome::Continue;
        }
        match self.screen.choices.first() {
            Some(first) if first.enabled && !document.is_action(&first.id) => {
                if std::mem::take(&mut self.confirm_first) {
                    // A revision moved the answer (KG-08e): shown, whole in
                    // view; the next Enter acts.
                    self.reveal_first = true;
                    Outcome::Continue
                } else if self.shown_first.as_deref() == Some(first.id.as_str()) {
                    Outcome::Select(Select {
                        screen_id: self.screen.id.clone(),
                        choice_id: first.id.clone(),
                    })
                } else {
                    // Shown first, whole in view; the next Enter acts.
                    self.reveal_first = true;
                    Outcome::Continue
                }
            }
            _ => Outcome::Continue,
        }
    }

    fn scroll_key(&mut self, up: bool) -> Outcome {
        if up {
            self.scroll_to(|o, _| o.saturating_sub(1));
        } else {
            self.scroll_to(|o, _| o.saturating_add(1));
        }
        Outcome::Continue
    }

    /// Whether the screen has an enabled choice.
    fn has_enabled_choice(&self) -> bool {
        self.screen.choices.iter().any(|choice| choice.enabled)
    }

    /// Zones in order: each tree, table or tiles, each enabled text entry,
    /// then the choices when one is enabled. Entered with no focused choice
    /// (a host's `None`), in either direction, the choices focus their
    /// first enabled one.
    fn next_zone(&mut self, forward: bool) {
        let focusable = self.lists.len() + self.entries.len();
        let choices = self.navigation.focused().is_some() || self.has_enabled_choice();
        let zones = focusable + usize::from(choices);
        // With no zone focused and no choices to stand on, Tab starts from
        // the first zone and Shift+Tab from the last.
        let current = match self.zone {
            Some(zone) => Some(zone),
            None => choices.then_some(focusable),
        };
        let next = match current {
            Some(current) if forward => (current + 1) % zones,
            Some(current) => (current + zones - 1) % zones,
            None if forward => 0,
            None => zones - 1,
        };
        self.zone = (next < focusable).then_some(next);
        if self.zone.is_none() && self.navigation.focused().is_none() {
            self.navigation = Navigation::new(&self.screen);
        }
    }

    /// Whether the document followed has layout regions (MUI-070).
    fn has_regions(&self) -> bool {
        !self.memory.is_empty()
    }

    /// The region `id` is in, as an index of `regions` ([`regions::ordered`]),
    /// `regions.len()` for the footer, and `None` for neither.
    fn region_of(document: &Document, regions: &[Region<'_>], id: &str) -> Option<usize> {
        match regions::place_of(document, regions, id) {
            Place::Region(index) => Some(index),
            Place::Footer => Some(regions.len()),
            Place::Nowhere => None,
        }
    }

    /// The region that holds the focus, as [`Self::region_of`] gives it.
    fn focus_region(&self, document: &Document, regions: &[Region<'_>]) -> Option<usize> {
        let id = if let Some(zone) = self.list_zone() {
            self.lists[zone].widget()
        } else if let Some(index) = self.entry_zone() {
            self.entries.get(index)?.as_str()
        } else {
            self.focused_choice()?
        };
        Self::region_of(document, regions, id)
    }

    /// The focus zones of the region `region` (`regions.len()` for the
    /// footer) in Tab order, as MUI-022 orders the zones of a screen: its
    /// trees, tables and tiles, its enabled text entries, then its choices
    /// when one of them is enabled.
    fn region_stops(
        &self,
        document: &Document,
        regions: &[Region<'_>],
        region: usize,
    ) -> Vec<Stop> {
        let here = |id: &str| Self::region_of(document, regions, id) == Some(region);
        let lists = (0..self.lists.len()).filter(|&index| here(self.lists[index].widget()));
        let entries = (0..self.entries.len())
            .filter(|&index| here(self.entries[index].as_str()))
            .map(|index| self.lists.len() + index);
        let mut stops: Vec<Stop> = lists.chain(entries).map(Stop::Zone).collect();
        let choices = self.screen.choices.iter();
        if choices
            .filter(|choice| choice.enabled)
            .any(|choice| here(choice.id.as_str()))
        {
            stops.push(Stop::Choices);
        }
        stops
    }

    /// The stop that has the focus: a zone, or the choices once one is
    /// focused.
    fn current_stop(&self) -> Option<Stop> {
        match self.zone {
            Some(zone) => Some(Stop::Zone(zone)),
            None => self.navigation.focused().map(|_| Stop::Choices),
        }
    }

    /// Keep the zone that has the focus as the one to go back to in the
    /// region `region` (LR-19).
    fn remember(&mut self, region: usize) {
        let remembered = match self.zone {
            Some(zone) => Some(Remembered::Zone(zone)),
            None => self
                .focused_choice()
                .map(|id| Remembered::Choice(id.to_owned())),
        };
        if let Some(slot) = self.memory.get_mut(region) {
            *slot = remembered;
        }
    }

    /// Focus `stop` of the region `region`. Its choices are entered on the
    /// focused choice when it is one of them, else the one that last had
    /// the focus there (LR-19), else the first enabled one.
    fn enter(&mut self, document: &Document, regions: &[Region<'_>], region: usize, stop: Stop) {
        if let Stop::Zone(zone) = stop {
            self.zone = Some(zone);
            return;
        }
        self.zone = None;
        let choices = &self.screen.choices;
        let here = |index: &usize| {
            choices.get(*index).is_some_and(|choice| {
                choice.enabled && Self::region_of(document, regions, &choice.id) == Some(region)
            })
        };
        let remembered = match self.memory.get(region) {
            Some(Some(Remembered::Choice(id))) => {
                choices.iter().position(|choice| choice.id == *id)
            }
            _ => None,
        };
        let focused = self.navigation.focused().filter(here);
        let first = (0..choices.len()).find(here);
        self.navigation.focused = focused.or(remembered.filter(here)).or(first);
    }

    /// F6 and Shift+F6 (MUI-070 LR-18, LR-19, LR-22): the focus to the next
    /// region, or the previous one, that has a focus zone, in document
    /// order, the footer last, wrapping around; in that region, to the zone
    /// that last had the focus there, else its first. A region with no
    /// focus zone is skipped where it is drawn; where the last frame
    /// collapsed it into the region bar, one at a time, it is shown
    /// read-only, with no focus anywhere, so that every region the bar
    /// names can be reached (LR-12, LR-21a). Nothing on a screen without
    /// regions, or when no other region can be reached. A focus move only:
    /// the next frame shows the region before a key acts in it (LR-20).
    fn next_region(&mut self, document: &Document, forward: bool) {
        let regions = regions::ordered(document);
        if regions.is_empty() || !self.has_regions() {
            return;
        }
        let count = regions.len() + 1;
        let main = regions
            .iter()
            .position(|region| region.role == RegionRole::Main)
            .unwrap_or(0);
        let viewing = self.viewing_index(document);
        let current = match viewing {
            Some(_) => None,
            None => self.focus_region(document, &regions),
        };
        let from = viewing.or(current).unwrap_or(main);
        // The regions the region bar names, as the last frame drew it.
        let collapsed = match &self.arrangement {
            Some((Arrangement::Arranged(plan), _, _)) => plan.collapsed.clone(),
            _ => Vec::new(),
        };
        for step in 1..count {
            let region = if forward {
                (from + step) % count
            } else {
                (from + count - step) % count
            };
            let stops = self.region_stops(document, &regions, region);
            let stop = self.stop_to_enter(region, &stops);
            if stop.is_none() && !collapsed.contains(&region) {
                continue;
            }
            if let Some(current) = current {
                self.remember(current);
            }
            match stop {
                Some(stop) => {
                    self.viewing = None;
                    self.enter(document, &regions, region, stop);
                }
                None => {
                    // Read-only: no zone and no choice has the focus.
                    self.zone = None;
                    self.navigation.focused = None;
                    self.viewing = Some(regions[region].id.to_owned());
                }
            }
            self.unrevealed = true;
            self.reached_by_person = true;
            return;
        }
    }

    /// The stop to focus on entering the region `region`, whose stops are
    /// `stops`: the zone that last had the focus there (LR-19), else its
    /// first; `None` without stops.
    fn stop_to_enter(&self, region: usize, stops: &[Stop]) -> Option<Stop> {
        let first = *stops.first()?;
        Some(match self.memory.get(region) {
            Some(Some(Remembered::Zone(zone))) if stops.contains(&Stop::Zone(*zone)) => {
                Stop::Zone(*zone)
            }
            Some(Some(Remembered::Choice(_))) if stops.contains(&Stop::Choices) => Stop::Choices,
            _ => first,
        })
    }

    /// The index in [`regions::ordered`] of the region shown read-only.
    fn viewing_index(&self, document: &Document) -> Option<usize> {
        let id = self.viewing.as_deref()?;
        regions::ordered(document)
            .iter()
            .position(|region| region.id == id)
    }

    /// A key while the region `shown` is shown read-only (MUI-070 LR-18):
    /// F6 and Shift+F6 move on; Tab and Shift+Tab go to the next, or
    /// previous, focus zone in another region, which the next frame shows
    /// before a key acts there (LR-20); the scroll keys scroll the region;
    /// Cancel and Interrupt keep their meaning. Every other key, Enter
    /// included, acts on nothing: no zone has the focus.
    fn viewing_key(&mut self, document: &Document, shown: usize, key: DocumentKey) -> Outcome {
        match key {
            DocumentKey::NextRegion | DocumentKey::PreviousRegion => {
                self.next_region(document, key == DocumentKey::NextRegion)
            }
            DocumentKey::NextZone | DocumentKey::PreviousZone => {
                let forward = key == DocumentKey::NextZone;
                let regions = regions::ordered(document);
                let count = regions.len() + 1;
                for step in 1..count {
                    let region = if forward {
                        (shown + step) % count
                    } else {
                        (shown + count - step) % count
                    };
                    let stops = self.region_stops(document, &regions, region);
                    let stop = if forward { stops.first() } else { stops.last() };
                    if let Some(&stop) = stop {
                        self.viewing = None;
                        self.enter(document, &regions, region, stop);
                        self.unrevealed = true;
                        self.reached_by_person = true;
                        break;
                    }
                }
            }
            DocumentKey::Previous | DocumentKey::LineUp => {
                self.scroll_to(|o, _| o.saturating_sub(1))
            }
            DocumentKey::Next | DocumentKey::LineDown => self.scroll_to(|o, _| o.saturating_add(1)),
            DocumentKey::PageUp => {
                self.scroll_to(|o, page| o.saturating_sub(page.visible_content_rows.max(1)))
            }
            DocumentKey::PageDown => {
                self.scroll_to(|o, page| o.saturating_add(page.visible_content_rows.max(1)))
            }
            DocumentKey::Top => self.scroll_to(|_, _| 0),
            DocumentKey::Bottom => self.scroll_to(|_, page| page.max_offset),
            DocumentKey::Cancel => return Outcome::Cancel,
            DocumentKey::Interrupt => return Outcome::Interrupt,
            _ => {}
        }
        Outcome::Continue
    }

    /// Tab and Shift+Tab on a screen with regions (MUI-070 LR-23): through
    /// every focus zone in document order, region by region, the footer
    /// last, each region's zones in MUI-022's order; across regions, the
    /// next frame shows the region before a key acts in it (LR-20). `false`
    /// without regions, or with one stop only, where Tab does what it did.
    fn region_tab(&mut self, document: &Document, forward: bool) -> bool {
        if !self.has_regions() {
            return false;
        }
        let regions = regions::ordered(document);
        let stops: Vec<(usize, Stop)> = (0..=regions.len())
            .flat_map(|region| {
                let stops = self.region_stops(document, &regions, region);
                stops.into_iter().map(move |stop| (region, stop))
            })
            .collect();
        if stops.len() < 2 {
            return false;
        }
        let region = self.focus_region(document, &regions);
        let current = self.current_stop().and_then(|current| {
            stops
                .iter()
                .position(|&stop| stop.1 == current && Some(stop.0) == region)
        });
        let count = stops.len();
        let next = match current {
            Some(at) if forward => (at + 1) % count,
            Some(at) => (at + count - 1) % count,
            None if forward => 0,
            None => count - 1,
        };
        let (next_region, stop) = stops[next];
        if region != Some(next_region) {
            if let Some(region) = region {
                self.remember(region);
            }
            self.unrevealed = true;
        }
        // The person's own move, into a region not shown yet, the one the
        // host moved to included (IA-18c).
        if self.unrevealed {
            self.reached_by_person = true;
        }
        self.enter(document, &regions, next_region, stop);
        true
    }

    /// Up and Down on a focused choice of a screen with regions: the
    /// previous or next enabled choice of the same region, without wrapping
    /// (MUI-070), so that they never move the focus into a region the frame
    /// does not show. `false` without regions or a focused choice.
    fn step_choice(&mut self, document: &Document, forward: bool) -> bool {
        let Some(current) = self.navigation.focused().filter(|_| self.has_regions()) else {
            return false;
        };
        let regions = regions::ordered(document);
        let choices = &self.screen.choices;
        let Some(choice) = choices.get(current) else {
            return false;
        };
        let region = Self::region_of(document, &regions, &choice.id);
        let here = |index: &usize| {
            choices.get(*index).is_some_and(|choice| {
                choice.enabled && Self::region_of(document, &regions, &choice.id) == region
            })
        };
        let next = if forward {
            (current + 1..choices.len()).find(here)
        } else {
            (0..current).rev().find(here)
        };
        if let Some(next) = next {
            self.navigation.focused = Some(next);
        }
        true
    }

    fn scroll_to(&mut self, next: impl FnOnce(usize, PageInfo) -> usize) {
        if let Some(page) = self.page {
            self.offset = next(self.offset, page).min(page.max_offset);
        }
    }

    /// Map a crossterm key event knowing the focus (MUI-048). While a text
    /// entry has the focus, a printable character without a modifier other
    /// than Shift gives an insert (Space and letters included: they never
    /// scroll or sort here), unless it is a control character; a
    /// right-to-left character inserts too, since the entry is drawn in
    /// visual order (MUI-057); Backspace and Delete give their edit, and Left, Right,
    /// Home and End move the caret. Enter, Escape, Ctrl+C, Tab and
    /// Shift+Tab, and every other key, are as [`decode_key`]. Otherwise this
    /// is [`decode_key`]. Pasting with Ctrl+V is not decoded in this stage;
    /// a terminal's bracketed paste is [`Self::decode_paste`]'s.
    ///
    /// While a text area has the focus (MUI-059), as in a text entry, but
    /// Enter, repeated too, inserts a line break (TA-22), and so does
    /// Ctrl+J without the kitty protocol ([`KeyInput::Legacy`],
    /// [`KeyInput::LegacyScreen`], [`KeyInput::LegacyXterm`]), since it is
    /// the line feed a terminal sends for Ctrl+Enter. Ctrl+Enter reported
    /// with Ctrl, and Ctrl+J under [`KeyInput::Kitty`], a real Ctrl+J, give
    /// nothing, so that neither changes meaning when Ctrl+Enter becomes
    /// OK (TA-23, TA-60); Ctrl+Enter is an action's key only as a shortcut
    /// the screen binds, below (MK-07c); Up, Down, Page Up and Page Down
    /// stay [`DocumentKey::Previous`], [`DocumentKey::Next`],
    /// [`DocumentKey::PageUp`] and [`DocumentKey::PageDown`], and Home and
    /// End are [`DocumentKey::Top`] and [`DocumentKey::Bottom`], which
    /// [`Self::handle`] turns into `Caret(To(n))` from the frame drawn
    /// (TA-21); Ctrl+Home and Ctrl+End give the caret moves `Home` and
    /// `End`. Shift with a caret key, Ctrl+A, Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z
    /// and Ctrl+X give nothing until MUI-059's stage 2 (TA-60).
    ///
    /// Shortcuts (MUI-068 MK-13): Ctrl+C is [`DocumentKey::Interrupt`],
    /// checked first, whatever the screen declares (SC-07). Then a key
    /// pressed, never repeated, that names a shortcut the screen binds and
    /// [`Self::receivable`] receives gives [`DocumentKey::Shortcut`], before
    /// the keys above: the core refuses every shortcut that a key of the
    /// gate or of text editing uses on that screen (IA-11, MK-10). While a
    /// text entry has the focus, only an action's shortcut with Primary or
    /// Alt, or on a function key alone, does (IA-14, MK-17); every other
    /// key is the entry's. A screen that binds no shortcut decodes exactly
    /// as before (IA-13). A letter is the character typed, an upper-case one
    /// Shift with it; without the kitty protocol, Ctrl with I, M, H or J,
    /// which arrive as Tab, Enter, Backspace and a line feed, is never a
    /// shortcut, nor is a modifier that the terminal did not report
    /// (MK-12). With it ([`KeyInput::Kitty`], MK-15), they are, and so is
    /// Alt with a letter, and Ctrl+Enter, an action's Primary+Enter
    /// (MK-07c-4), in a text entry and a text area too; bound, it is
    /// consumed even when its action is disabled, never a line break nor
    /// Enter (MK-07c-6). Without it, Ctrl+Enter is never a shortcut, and
    /// arrives as before. Alt+Left and Alt+Right give
    /// [`DocumentKey::Standard`] Back and Forward while a tree, table or
    /// tiles that declares the command has the focus (SC-05).
    ///
    /// The row menu (MUI-068 CM-03, CM-09, CM-10): F10, Shift+F10 and the
    /// Menu key, pressed, give [`DocumentKey::Menu`] while a tree, table or
    /// tiles has the focus on a screen with a row menu, and decode as
    /// before elsewhere. While the menu is open, only Up, Down, Home, End,
    /// Enter, Escape, Tab and Shift+Tab are decoded, and Ctrl+C: a
    /// printable key, a shortcut, and a repeated Enter or Escape give
    /// nothing.
    ///
    /// After `KeyboardProtocol::enter`, key events must come through
    /// `KeyboardProtocol::read_event`, or each first be given to
    /// `KeyboardProtocol::is_late_answer`: an answer to its query that
    /// arrives after the wait would otherwise be decoded as Escape and
    /// printable keys (MK-15b).
    #[cfg(feature = "crossterm")]
    pub fn decode_key(&self, event: &ratatui::crossterm::event::KeyEvent) -> Option<DocumentKey> {
        use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
        if event.kind == KeyEventKind::Release {
            return None;
        }
        // Interrupt first (SC-07, SC-08), as `decode_key` gives it.
        if event.modifiers == KeyModifiers::CONTROL && event.code == KeyCode::Char('c') {
            return Some(DocumentKey::Interrupt);
        }
        if self.menu.is_some() {
            return menu_decode(event);
        }
        if let Some(key) = self.region_key(event) {
            return Some(key);
        }
        if self.opens_menu(event) {
            return Some(DocumentKey::Menu);
        }
        if let Some(command) = self.standard_arrow(event) {
            return Some(DocumentKey::Standard(command));
        }
        if let Some(shortcut) = self.bound_shortcut(event) {
            return Some(DocumentKey::Shortcut(shortcut));
        }
        if self.entry_zone().is_none() {
            return decode_key(event);
        }
        let modifiers = event.modifiers;
        // In a text area (MUI-059): Enter, repeated too, a line break
        // (TA-22); without the kitty protocol, Ctrl+J too, the line feed a
        // terminal sends for Ctrl+Enter. Ctrl+Enter reported as such, and
        // Ctrl+J under the kitty protocol, give nothing, so that neither
        // changes meaning when Ctrl+Enter becomes OK or an action's key
        // (TA-23, MK-07c, TA-60). Home and End the ends of the visual
        // line, Ctrl+Home and Ctrl+End those of the value (TA-21). Shift
        // with a caret key, Ctrl+A, Ctrl+Z, Ctrl+Y and Ctrl+X give nothing,
        // reserved for stage 2 (TA-60).
        if self.focused_area().is_some() {
            let plain = modifiers.is_empty();
            let ctrl = modifiers == KeyModifiers::CONTROL;
            let legacy = matches!(
                self.key_input,
                KeyInput::Legacy | KeyInput::LegacyScreen | KeyInput::LegacyXterm
            );
            match event.code {
                KeyCode::Enter if plain => {
                    return Some(DocumentKey::Edit(TextEdit::Insert("\n".into())));
                }
                KeyCode::Enter => return None,
                KeyCode::Char('j') if ctrl && legacy => {
                    return Some(DocumentKey::Edit(TextEdit::Insert("\n".into())));
                }
                KeyCode::Home if plain => return Some(DocumentKey::Top),
                KeyCode::End if plain => return Some(DocumentKey::Bottom),
                KeyCode::Home if ctrl => {
                    return Some(DocumentKey::Edit(TextEdit::Caret(CaretMove::Home)))
                }
                KeyCode::End if ctrl => {
                    return Some(DocumentKey::Edit(TextEdit::Caret(CaretMove::End)))
                }
                _ => {}
            }
        }
        let edit = match event.code {
            // A character with a modifier other than Shift inserts nothing.
            // Linux consoles send AltGr characters (French `@ # |`)
            // unmodified, so they insert; a terminal that reports AltGr as
            // Ctrl+Alt loses them here, which a later stage may relax.
            KeyCode::Char(ch) if (modifiers - KeyModifiers::SHIFT).is_empty() => {
                if ch.is_control() {
                    return None;
                }
                TextEdit::Insert(ch.to_string())
            }
            KeyCode::Backspace if modifiers.is_empty() => TextEdit::Backspace,
            KeyCode::Delete if modifiers.is_empty() => TextEdit::Delete,
            KeyCode::Left if modifiers.is_empty() => TextEdit::Caret(CaretMove::Left),
            KeyCode::Right if modifiers.is_empty() => TextEdit::Caret(CaretMove::Right),
            KeyCode::Home if modifiers.is_empty() => TextEdit::Caret(CaretMove::Home),
            KeyCode::End if modifiers.is_empty() => TextEdit::Caret(CaretMove::End),
            _ => return decode_key(event),
        };
        Some(DocumentKey::Edit(edit))
    }

    /// The region key `event` names on a screen with regions, as
    /// [`Self::decode_key`] gives it (MUI-070 LR-18 to LR-18b, LR-22): F6,
    /// pressed, never repeated, gives [`DocumentKey::NextRegion`], in a
    /// text entry too; Shift+F6, where the terminal reports it with xterm's
    /// modifier parameters, and F16 on the Linux console
    /// ([`Self::set_linux_console`]), give [`DocumentKey::PreviousRegion`].
    /// Ctrl+F6 is the platform's (LR-24), and gives nothing here.
    #[cfg(feature = "crossterm")]
    fn region_key(&self, event: &ratatui::crossterm::event::KeyEvent) -> Option<DocumentKey> {
        use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
        if !self.has_regions() || event.kind != KeyEventKind::Press {
            return None;
        }
        match (event.code, event.modifiers) {
            (KeyCode::F(6), modifiers) if modifiers.is_empty() => Some(DocumentKey::NextRegion),
            (KeyCode::F(6), modifiers) if modifiers == KeyModifiers::SHIFT => {
                Some(DocumentKey::PreviousRegion)
            }
            (KeyCode::F(16), modifiers) if modifiers.is_empty() && self.linux_console => {
                Some(DocumentKey::PreviousRegion)
            }
            _ => None,
        }
    }

    /// Whether `event` opens the row menu, as [`Self::decode_key`] gives it.
    #[cfg(feature = "crossterm")]
    fn opens_menu(&self, event: &ratatui::crossterm::event::KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
        let key = matches!(event.code, KeyCode::F(10) | KeyCode::Menu);
        let modifiers = (event.modifiers - KeyModifiers::SHIFT).is_empty();
        let pressed = event.kind == KeyEventKind::Press;
        key && modifiers && pressed && self.menus && self.list_zone().is_some()
    }

    /// The standard command `event` gives as the renderer's own key outside
    /// the shortcut vocabulary (SC-05), as [`Self::decode_key`] gives it:
    /// Alt+Left, Back, and Alt+Right, Forward, pressed, with the kitty
    /// protocol only (MK-14, MK-15), on a screen where a tree, table or
    /// tiles declares it, whichever has the focus (MK-16a,
    /// [`ShortcutBindings::binds_standard`]); never in a text entry
    /// (SC-09). Only the focused widget that declares it acts on it
    /// ([`Self::handle`]); elsewhere it gives nothing, and never reaches a
    /// tree as Left or Right.
    #[cfg(feature = "crossterm")]
    fn standard_arrow(
        &self,
        event: &ratatui::crossterm::event::KeyEvent,
    ) -> Option<StandardCommand> {
        use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
        let command = match event.code {
            KeyCode::Left => StandardCommand::Back,
            KeyCode::Right => StandardCommand::Forward,
            _ => return None,
        };
        let alt = event.modifiers == KeyModifiers::ALT && event.kind == KeyEventKind::Press;
        if !alt || self.key_input != KeyInput::Kitty {
            return None;
        }
        let bound = self.bindings.binds_standard(self.shortcut_focus(), command);
        bound.then_some(command)
    }

    /// The shortcut `event` names when the screen followed binds it and
    /// this controller receives it, as [`Self::decode_key`] gives it.
    #[cfg(feature = "crossterm")]
    fn bound_shortcut(&self, event: &ratatui::crossterm::event::KeyEvent) -> Option<Shortcut> {
        use ratatui::crossterm::event::KeyEventKind;
        // Never on auto-repeat (IA-15).
        if event.kind != KeyEventKind::Press {
            return None;
        }
        let shortcut = keys::decode_shortcut(event)?;
        // The core's bindings (MK-16a): in a text entry, only an action's
        // key that acts there (IA-14, MK-17).
        let bound = self.bindings.binds(self.shortcut_focus(), &shortcut);
        (bound && self.receivable(&shortcut)).then_some(shortcut)
    }
}

/// A key while the row menu is open (MUI-068 CM-09, CM-10), as
/// [`DocumentController::decode_key`] gives it.
#[cfg(feature = "crossterm")]
fn menu_decode(event: &ratatui::crossterm::event::KeyEvent) -> Option<DocumentKey> {
    use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
    let once = event.kind != KeyEventKind::Repeat;
    let modifiers = event.modifiers;
    if event.code == KeyCode::BackTab && (modifiers - KeyModifiers::SHIFT).is_empty() {
        return Some(DocumentKey::PreviousZone);
    }
    if !modifiers.is_empty() {
        return None;
    }
    Some(match event.code {
        KeyCode::Up => DocumentKey::Previous,
        KeyCode::Down => DocumentKey::Next,
        KeyCode::Home => DocumentKey::Top,
        KeyCode::End => DocumentKey::Bottom,
        KeyCode::Tab => DocumentKey::NextZone,
        KeyCode::Enter if once => DocumentKey::Activate,
        KeyCode::Esc if once => DocumentKey::Cancel,
        _ => return None,
    })
}

/// The document key of a printable scroll or sort key of
/// [`manyui_core::SCROLL_KEYS`] (MUI-061 IA-11, MUI-068 MK-10).
impl From<ScrollAction> for DocumentKey {
    fn from(action: ScrollAction) -> Self {
        match action {
            ScrollAction::PageUp => Self::PageUp,
            ScrollAction::LineDown => Self::LineDown,
            ScrollAction::LineUp => Self::LineUp,
            ScrollAction::Top => Self::Top,
            ScrollAction::Bottom => Self::Bottom,
            ScrollAction::SortNext => Self::SortNext,
            ScrollAction::SortReverse => Self::SortReverse,
        }
    }
}

/// Map a crossterm key event; returns `None` for releases and unmapped keys.
///
/// Up/Shift+Tab and Down/Tab move focus, Page Up/Down, Home and End scroll,
/// Enter activates, Escape cancels and Ctrl+C interrupts. Serial consoles may
/// not send navigation keys, so a few printable keys only scroll: Space/`b`
/// page down/up, `j`/`k` one row down/up, `g`/`G` top/bottom. Printable
/// characters never activate, cancel or move focus. `s` and `S` sort a
/// table: valid only while no zone takes text input; once one does, typed
/// letters must go to the field, never to sorting, as
/// [`DocumentController::decode_key`] does. Every printable key but Space
/// is [`manyui_core::SCROLL_KEYS`], the list the core's shortcut check
/// reserves, so that no document binds one (MUI-061 IA-11, MUI-068 MK-10).
/// It decodes no shortcut and no other modified key: knowing the screen,
/// [`DocumentController::decode_key`] does (MUI-068 MK-13).
#[cfg(feature = "crossterm")]
pub fn decode_key(event: &ratatui::crossterm::event::KeyEvent) -> Option<DocumentKey> {
    use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
    if event.kind == KeyEventKind::Release {
        return None;
    }
    // A held Enter, where the terminal reports repeats, does not activate
    // again: it would go on to the next screen once drawn (MUI-022).
    if event.kind == KeyEventKind::Repeat && event.code == KeyCode::Enter {
        return None;
    }
    let modifiers = event.modifiers;
    if modifiers == KeyModifiers::CONTROL && event.code == KeyCode::Char('c') {
        return Some(DocumentKey::Interrupt);
    }
    if event.code == KeyCode::BackTab && (modifiers - KeyModifiers::SHIFT).is_empty() {
        return Some(DocumentKey::PreviousZone);
    }
    if let KeyCode::Char(ch) = event.code {
        // Some terminals report Shift with an upper-case character.
        if !(modifiers - KeyModifiers::SHIFT).is_empty() {
            return None;
        }
        if ch == ' ' {
            return Some(DocumentKey::PageDown);
        }
        // The core's list, which no shortcut may take. Sorting changes no
        // focus and activates nothing.
        return manyui_core::scroll_key(ch).map(DocumentKey::from);
    }
    if !modifiers.is_empty() {
        return None;
    }
    Some(match event.code {
        KeyCode::Up => DocumentKey::Previous,
        KeyCode::Down => DocumentKey::Next,
        KeyCode::Tab => DocumentKey::NextZone,
        KeyCode::Left => DocumentKey::Left,
        KeyCode::Backspace => DocumentKey::Back,
        KeyCode::Right => DocumentKey::Right,
        KeyCode::PageUp => DocumentKey::PageUp,
        KeyCode::PageDown => DocumentKey::PageDown,
        KeyCode::Home => DocumentKey::Top,
        KeyCode::End => DocumentKey::Bottom,
        KeyCode::Enter => DocumentKey::Activate,
        KeyCode::Esc => DocumentKey::Cancel,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_document_paged_focus;
    use manyui_core::{Choice, Interaction, Widget};
    use ratatui::{backend::TestBackend, Terminal};

    fn choice(id: &str, enabled: bool) -> Widget {
        Widget::Choice(Choice {
            id: id.into(),
            label: id.to_uppercase(),
            enabled,
        })
    }

    fn document(id: &str, lines: usize, choices: Vec<Widget>) -> Document {
        let mut children: Vec<Widget> = (0..lines)
            .map(|index| Widget::Text {
                id: format!("line-{index}"),
                text: format!("Information {index}"),
            })
            .collect();
        children.extend(choices);
        Document::new(
            id.into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: "Details".into(),
                children,
            },
        )
        .unwrap()
    }

    fn draw(
        terminal: &mut Terminal<TestBackend>,
        c: &mut DocumentController,
        doc: &Document,
    ) -> PageInfo {
        let mut page = None;
        terminal
            .draw(|frame| {
                page = Some(
                    c.render(frame, frame.area(), doc, &Labels::english())
                        .unwrap(),
                )
            })
            .unwrap();
        page.unwrap()
    }

    fn buffer_of(draw_with: impl FnOnce(&mut Frame<'_>)) -> ratatui::buffer::Buffer {
        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
        terminal.draw(draw_with).unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn host_focus_draws_like_the_paged_renderer() {
        let doc = document(
            "list",
            40,
            vec![
                choice("item-0", true),
                choice("item-1", true),
                choice("item-2", true),
            ],
        );
        for id in [Some("item-0"), Some("item-2"), None] {
            let mut c = DocumentController::new(&doc);
            c.set_focused_choice(&doc, id).unwrap();
            assert_eq!(c.focused_choice(), id);
            let ours = buffer_of(|frame| {
                c.render(frame, frame.area(), &doc, &Labels::english())
                    .unwrap();
            });
            let paged = buffer_of(|frame| {
                crate::render_document_paged(frame, frame.area(), &doc, id, 0, &Labels::english())
                    .unwrap();
            });
            assert_eq!(ours, paged, "focus {id:?}");
        }
    }

    #[test]
    fn host_focus_is_refused_never_moved() {
        let doc = document(
            "s",
            2,
            vec![
                choice("back", true),
                choice("off", false),
                choice("go", true),
            ],
        );
        let mut c = DocumentController::new(&doc);
        c.set_focused_choice(&doc, Some("go")).unwrap();
        for bad in ["off", "missing", "line-0", "root"] {
            assert_eq!(
                c.set_focused_choice(&doc, Some(bad)),
                Err(FocusError::UnknownChoice),
                "{bad}"
            );
            assert_eq!(c.focused_choice(), Some("go"), "unchanged after {bad}");
        }
        let other = document("t", 2, vec![choice("go", true)]);
        assert_eq!(
            c.set_focused_choice(&other, Some("go")),
            Err(FocusError::StaleScreen)
        );
        assert_eq!(c.focused_choice(), Some("go"));
    }

    #[test]
    fn host_focus_then_keys_and_activate() {
        let doc = document(
            "s",
            2,
            vec![choice("a", true), choice("b", true), choice("c", true)],
        );
        let mut c = DocumentController::new(&doc);
        c.set_focused_choice(&doc, Some("b")).unwrap();
        assert_eq!(c.handle(&doc, DocumentKey::Next), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), Some("c"));
        c.set_focused_choice(&doc, Some("b")).unwrap();
        match c.handle(&doc, DocumentKey::Activate) {
            Ok(Outcome::Select(event)) => assert_eq!(event.choice_id, "b"),
            other => panic!("{other:?}"),
        }
        c.set_focused_choice(&doc, None).unwrap();
        assert_eq!(c.focused_choice(), None);
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    }

    #[test]
    fn with_no_focused_choice_down_and_up_focus_the_first_and_last_enabled_ones() {
        let doc = document(
            "s",
            2,
            vec![
                choice("off", false),
                choice("a", true),
                choice("b", true),
                choice("x", false),
            ],
        );
        let mut c = DocumentController::new(&doc);
        c.set_focused_choice(&doc, None).unwrap();
        assert_eq!(c.handle(&doc, DocumentKey::Next), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), Some("a"));
        assert_eq!(c.handle(&doc, DocumentKey::Next), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), Some("b"));
        c.set_focused_choice(&doc, None).unwrap();
        assert_eq!(c.handle(&doc, DocumentKey::Previous), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), Some("b"));
        // Without other zones, Tab and Shift+Tab are Down and Up.
        c.set_focused_choice(&doc, None).unwrap();
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("a"));
        c.set_focused_choice(&doc, None).unwrap();
        c.handle(&doc, DocumentKey::PreviousZone).unwrap();
        assert_eq!(c.focused_choice(), Some("b"));
        // Enter with no focused choice never selects.
        c.set_focused_choice(&doc, None).unwrap();
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), None);
    }

    #[test]
    fn with_no_focused_choice_tab_into_the_choices_focuses_the_first_enabled_one() {
        let children = vec![
            entry("host", "", true),
            choice("off", false),
            choice("a", true),
            choice("b", true),
        ];
        let doc = document("form", 0, children);
        for key in [DocumentKey::NextZone, DocumentKey::PreviousZone] {
            let mut c = DocumentController::new(&doc);
            c.set_focused_choice(&doc, None).unwrap();
            assert_eq!(c.focused_entry(), Some("host"));
            assert_eq!(c.handle(&doc, key.clone()), Ok(Outcome::Continue));
            assert_eq!(c.focused_choice(), Some("a"), "{key:?}");
            // The next one goes back to the entry, as before.
            c.handle(&doc, key).unwrap();
            assert_eq!(c.focused_entry(), Some("host"));
        }
    }

    #[test]
    fn with_no_enabled_choice_the_keys_do_what_they_did() {
        let doc = document("s", 30, vec![choice("off", false)]);
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        let mut c = DocumentController::new(&doc);
        c.set_focused_choice(&doc, None).unwrap();
        draw(&mut terminal, &mut c, &doc);
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.offset(), 1);
        c.handle(&doc, DocumentKey::PreviousZone).unwrap();
        assert_eq!(c.offset(), 0);
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        assert_eq!(c.focused_choice(), None);
        // With a text entry, Tab never enters the choices.
        let children = vec![entry("host", "", true), choice("off", false)];
        let doc = document("form", 0, children);
        let mut c = DocumentController::new(&doc);
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_entry(), Some("host"));
        assert_eq!(c.focused_choice(), None);
    }

    #[test]
    fn host_focus_follows_a_new_revision_of_the_screen() {
        let first = document("s", 2, vec![choice("a", true), choice("b", true)]).with_revision(1);
        let second = document(
            "s",
            2,
            vec![choice("a", false), choice("b", true), choice("new", true)],
        )
        .with_revision(2);
        let mut c = DocumentController::new(&first);
        c.set_focused_choice(&first, Some("a")).unwrap();
        assert_eq!(
            c.set_focused_choice(&second, Some("a")),
            Err(FocusError::UnknownChoice),
            "disabled in the new revision"
        );
        c.set_focused_choice(&second, Some("new")).unwrap();
        assert_eq!(c.focused_choice(), Some("new"));
        assert_eq!(
            c.handle(&second, DocumentKey::Previous),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.focused_choice(), Some("b"));
    }

    #[test]
    fn scroll_keys_are_clamped_and_never_select() {
        let doc = document("s", 60, vec![choice("back", true), choice("go", true)]);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.handle(&doc, DocumentKey::PageDown), Ok(Outcome::Continue));
        assert_eq!(c.offset(), 0, "no bounds before the first render");
        let page = draw(&mut terminal, &mut c, &doc);
        assert!(page.max_offset > 0);
        for key in [
            DocumentKey::LineDown,
            DocumentKey::PageDown,
            DocumentKey::PageDown,
            DocumentKey::PageDown,
            DocumentKey::Bottom,
            DocumentKey::LineDown,
        ] {
            assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
            assert!(c.offset() <= page.max_offset);
        }
        assert_eq!(c.offset(), page.max_offset);
        let page = draw(&mut terminal, &mut c, &doc);
        assert_eq!(page.offset, page.max_offset);
        let screen: String = (0..24)
            .flat_map(|y| (0..80).map(move |x| (x, y)))
            .map(|(x, y)| terminal.backend().buffer()[(x, y)].symbol().to_owned())
            .collect();
        assert!(
            screen.contains("BACK (back)"),
            "focus visible at the last page"
        );
        c.handle(&doc, DocumentKey::PageUp).unwrap();
        assert_eq!(c.offset(), page.max_offset - page.visible_content_rows);
        c.handle(&doc, DocumentKey::Top).unwrap();
        assert_eq!(c.offset(), 0);
        c.handle(&doc, DocumentKey::LineUp).unwrap();
        assert_eq!(c.offset(), 0);
        assert_eq!(c.focused_choice(), Some("back"));
    }

    #[test]
    fn focus_skips_disabled_and_activation_matches_cli() {
        let doc = document(
            "s",
            2,
            vec![
                choice("back", true),
                choice("off", false),
                choice("go", true),
            ],
        );
        let mut c = DocumentController::new(&doc);
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("go"));
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("go"));
        let Ok(Outcome::Select(event)) = c.handle(&doc, DocumentKey::Activate) else {
            panic!("expected selection");
        };
        let screen = doc.choice_screen();
        assert_eq!(
            manyui_cli::parse(&screen, &["go".into()]),
            Ok(manyui_cli::Input::Select(event.clone()))
        );
        assert_eq!(
            Interaction::new(screen)
                .unwrap()
                .select(&event)
                .unwrap()
                .choice_id,
            "go"
        );
        c.handle(&doc, DocumentKey::Previous).unwrap();
        assert_eq!(c.focused_choice(), Some("back"));
    }

    #[test]
    fn cancel_interrupt_and_stale_documents() {
        let doc = document("s", 1, vec![choice("back", true)]);
        let other = document("s2", 1, vec![choice("back", true)]);
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.handle(&doc, DocumentKey::Cancel), Ok(Outcome::Cancel));
        assert_eq!(
            c.handle(&doc, DocumentKey::Interrupt),
            Ok(Outcome::Interrupt)
        );
        assert_eq!(c.handle(&other, DocumentKey::Activate), Err(StaleScreen));
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        terminal
            .draw(|frame| {
                assert_eq!(
                    c.render(frame, frame.area(), &other, &Labels::english()),
                    Err(RenderError::StaleScreen)
                )
            })
            .unwrap();
    }

    #[test]
    fn without_choices_arrows_scroll_and_activation_is_inert() {
        let doc = document("s", 30, vec![choice("off", false)]);
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_choice(), None);
        draw(&mut terminal, &mut c, &doc);
        c.handle(&doc, DocumentKey::Next).unwrap();
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.offset(), 2);
        c.handle(&doc, DocumentKey::Previous).unwrap();
        assert_eq!(c.offset(), 1);
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
    }

    #[test]
    fn failed_render_discards_bounds() {
        let doc = document("s", 30, vec![choice("back", true)]);
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
        let mut c = DocumentController::new(&doc);
        draw(&mut terminal, &mut c, &doc);
        terminal
            .draw(|frame| {
                assert_eq!(
                    c.render(frame, Rect::new(0, 0, 40, 3), &doc, &Labels::english()),
                    Err(RenderError::AreaTooSmall)
                )
            })
            .unwrap();
        assert_eq!(c.page(), None);
        c.handle(&doc, DocumentKey::Bottom).unwrap();
        assert_eq!(c.offset(), 0);
    }

    #[test]
    fn render_with_draws_the_presentation_given() {
        let doc = Document::new(
            "s".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Text {
                        id: "t".into(),
                        text: "Café \u{1F600}".into(),
                    },
                    choice("go", true),
                ],
            },
        )
        .unwrap();
        let console = Presentation::console(Labels::english(), crate::Theme::plain());
        let screen = |with: bool| {
            let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
            let mut c = DocumentController::new(&doc);
            terminal
                .draw(|frame| {
                    if with {
                        c.render_with(frame, frame.area(), &doc, &console).unwrap();
                    } else {
                        render_document_paged_focus(
                            frame,
                            frame.area(),
                            &doc,
                            Some(Focus::Choice("go")),
                            0,
                            &console,
                        )
                        .unwrap();
                    }
                })
                .unwrap();
            terminal.backend().buffer().clone()
        };
        // The same cells as the console profile drawn directly.
        assert_eq!(screen(true), screen(false));
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn a_held_enter_does_not_activate_again() {
        use ratatui::crossterm::event::{
            KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers,
        };
        let event = |code, kind| KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind,
            state: KeyEventState::NONE,
        };
        assert_eq!(
            decode_key(&event(KeyCode::Enter, KeyEventKind::Press)),
            Some(DocumentKey::Activate)
        );
        assert_eq!(
            decode_key(&event(KeyCode::Enter, KeyEventKind::Repeat)),
            None
        );
        // Navigation keys may repeat.
        assert_eq!(
            decode_key(&event(KeyCode::Down, KeyEventKind::Repeat)),
            Some(DocumentKey::Next)
        );
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn crossterm_decoding_ignores_release_and_text() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        for (ch, modifiers, expected) in [
            (' ', KeyModifiers::NONE, DocumentKey::PageDown),
            ('b', KeyModifiers::NONE, DocumentKey::PageUp),
            ('j', KeyModifiers::NONE, DocumentKey::LineDown),
            ('k', KeyModifiers::NONE, DocumentKey::LineUp),
            ('g', KeyModifiers::NONE, DocumentKey::Top),
            ('G', KeyModifiers::SHIFT, DocumentKey::Bottom),
            ('G', KeyModifiers::NONE, DocumentKey::Bottom),
            ('s', KeyModifiers::NONE, DocumentKey::SortNext),
            ('S', KeyModifiers::SHIFT, DocumentKey::SortReverse),
        ] {
            assert_eq!(
                decode_key(&key(KeyCode::Char(ch), modifiers)),
                Some(expected)
            );
        }
        for ch in ['y', 'n', 'q', '\n', '\r'] {
            assert_eq!(
                decode_key(&key(KeyCode::Char(ch), KeyModifiers::NONE)),
                None
            );
        }
        assert_eq!(
            decode_key(&key(KeyCode::Char('j'), KeyModifiers::ALT)),
            None
        );
        assert_eq!(
            decode_key(&key(KeyCode::Enter, KeyModifiers::NONE)),
            Some(DocumentKey::Activate)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(DocumentKey::Interrupt)
        );
        assert_eq!(
            decode_key(&key(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(DocumentKey::PreviousZone)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Tab, KeyModifiers::NONE)),
            Some(DocumentKey::NextZone)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Esc, KeyModifiers::NONE)),
            Some(DocumentKey::Cancel)
        );
        assert_eq!(
            decode_key(&key(KeyCode::Char('y'), KeyModifiers::NONE)),
            None
        );
        assert_eq!(decode_key(&key(KeyCode::Enter, KeyModifiers::ALT)), None);
        let mut release = key(KeyCode::Enter, KeyModifiers::NONE);
        release.kind = KeyEventKind::Release;
        assert_eq!(decode_key(&release), None);
    }

    /// The printable keys the decoder scrolls and sorts with are the core's
    /// list, which the shortcut check reserves (MUI-061 IA-11, MUI-068
    /// MK-10), so that the two cannot drift.
    #[cfg(feature = "crossterm")]
    #[test]
    fn printable_scroll_keys_are_the_reserved_shortcuts() {
        use manyui_core::{
            Align, Column, DocumentError, ItemCommand, Shortcut, ShortcutKey, TableRow, SCROLL_KEYS,
        };
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let table = Widget::Table {
            id: "files".into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "a1".into(),
                cells: vec!["a1".into()],
            }],
            window: None,
            focused: None,
        };
        let document = Document::new("s".into(), "T".into(), table).unwrap();
        let scrolling = [
            DocumentKey::PageUp,
            DocumentKey::LineDown,
            DocumentKey::LineUp,
            DocumentKey::Top,
            DocumentKey::Bottom,
            DocumentKey::SortNext,
            DocumentKey::SortReverse,
        ];
        for (ch, action) in SCROLL_KEYS {
            let shift = ch.is_ascii_uppercase();
            // Some terminals report Shift with an upper-case character, and
            // some do not.
            let mut modifiers = vec![KeyModifiers::NONE];
            if shift {
                modifiers.push(KeyModifiers::SHIFT);
            }
            for modifiers in modifiers {
                let decoded = decode_key(&KeyEvent::new(KeyCode::Char(ch), modifiers));
                assert_eq!(decoded, Some(DocumentKey::from(action)), "{ch:?}");
                assert!(
                    decoded.as_ref().is_some_and(|key| scrolling.contains(key)),
                    "{ch:?}"
                );
            }
            let mut shortcut = Shortcut::new(ShortcutKey::Letter(ch.to_ascii_lowercase()));
            if shift {
                shortcut = shortcut.with_shift();
            }
            let open = ItemCommand {
                shortcut: Some(shortcut),
                ..ItemCommand::new("open", "Open")
            };
            assert_eq!(
                document.clone().with_item_commands("files", vec![open]),
                Err(DocumentError::ReservedShortcut {
                    widget: "files".into()
                }),
                "{ch:?}"
            );
        }
        // Other letters, and the scroll letters with Shift, do not scroll.
        for ch in ['a', 'n', 'y', 'B', 'J'] {
            assert_eq!(
                decode_key(&KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
                None
            );
        }
    }

    fn files(revision: u64, focused: Option<&str>) -> Document {
        let rows = (0..10)
            .map(|n| manyui_core::TableRow {
                id: format!("r{n}"),
                cells: vec![format!("file {n}")],
            })
            .collect();
        Document::new(
            "files".into(),
            "Files".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Table {
                        id: "t".into(),
                        columns: vec![manyui_core::Column {
                            header: "Name".into(),
                            align: manyui_core::Align::Start,
                        }],
                        sort: None,
                        rows,
                        window: Some(manyui_core::Window {
                            offset: 0,
                            total: 100,
                        }),
                        focused: focused.map(Into::into),
                    },
                    choice("back", true),
                ],
            },
        )
        .unwrap()
        .with_revision(revision)
    }

    fn item_action(outcome: Result<Outcome, StaleScreen>) -> Option<manyui_core::ItemAction> {
        match outcome {
            Ok(Outcome::Intent(intent)) => Some(intent.action),
            _ => None,
        }
    }

    #[test]
    fn rows_have_focus_and_activate_only_once_drawn() {
        use manyui_core::ItemAction;
        let doc = files(1, None);
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_item(), Some(("t", "r0")));
        assert_eq!(c.focused_choice(), None);
        // Not drawn yet: Enter does nothing.
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut terminal, &mut c, &doc);
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Activate)),
            Some(ItemAction::Activate("r0".into()))
        );
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Next)),
            Some(ItemAction::Select("r1".into()))
        );
        // Down then Enter before the redraw: the new row is not activated.
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut terminal, &mut c, &doc);
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Activate)),
            Some(ItemAction::Activate("r1".into()))
        );
        assert!(matches!(
            item_action(c.handle(&doc, DocumentKey::Bottom)),
            Some(ItemAction::Need { .. })
        ));
        assert_eq!(c.focused_item(), Some(("t", "r1")));
        // Tab moves to the choices and back; a choice is selected as before.
        assert_eq!(c.handle(&doc, DocumentKey::NextZone), Ok(Outcome::Continue));
        assert_eq!(c.focused_item(), None);
        assert_eq!(c.focused_choice(), Some("back"));
        assert_eq!(
            c.handle(&doc, DocumentKey::Activate),
            Ok(Outcome::Select(Select {
                screen_id: "files".into(),
                choice_id: "back".into(),
            }))
        );
        assert_eq!(c.handle(&doc, DocumentKey::NextZone), Ok(Outcome::Continue));
        assert_eq!(c.focused_item(), Some(("t", "r1")));
        // A revision moving focus: nothing activated until drawn.
        draw(&mut terminal, &mut c, &doc);
        let next = files(2, Some("r5"));
        assert_eq!(
            c.handle(&next, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.focused_item(), Some(("t", "r5")));
        draw(&mut terminal, &mut c, &next);
        assert_eq!(
            item_action(c.handle(&next, DocumentKey::Activate)),
            Some(ItemAction::Activate("r5".into()))
        );
        // Tree keys and sorting do nothing on choices.
        c.handle(&next, DocumentKey::NextZone).unwrap();
        for key in [DocumentKey::Left, DocumentKey::Right, DocumentKey::SortNext] {
            assert_eq!(c.handle(&next, key), Ok(Outcome::Continue));
        }
    }

    #[test]
    fn without_trees_or_tables_tab_moves_between_choices() {
        let doc = document("s", 1, vec![choice("back", true), choice("go", true)]);
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_choice(), Some("back"));
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("go"));
        c.handle(&doc, DocumentKey::PreviousZone).unwrap();
        assert_eq!(c.focused_choice(), Some("back"));
        assert_eq!(c.focused_item(), None);
    }

    fn treemap(selected: Option<&str>) -> Document {
        let tile = |id: &str, frame: bool, (x, y, w, h)| manyui_core::Tile {
            id: id.into(),
            x,
            y,
            w,
            h,
            tone: manyui_core::Tone::Category(1),
            depth: usize::from(!frame),
            frame,
            label: Some(id.into()),
            detail: None,
        };
        let row = |id: &str, depth| manyui_core::TreeRow {
            id: id.into(),
            depth,
            expandable: depth == 0,
            expanded: depth == 0,
            cells: vec![id.into()],
        };
        Document::new(
            "map".into(),
            "Disk usage".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "tiles".into(),
                        equivalent: "tree".into(),
                        tiles: vec![
                            tile("home", true, (0, 0, 10_000, 10_000)),
                            tile("docs", false, (0, 2_000, 5_000, 8_000)),
                            tile("pics", false, (5_000, 2_000, 5_000, 8_000)),
                        ],
                        selected: selected.map(Into::into),
                        shading: manyui_core::Shading::Flat,
                        fallback: "Treemap".into(),
                    },
                    Widget::Tree {
                        id: "tree".into(),
                        columns: vec![manyui_core::Column {
                            header: "Name".into(),
                            align: manyui_core::Align::Start,
                        }],
                        rows: vec![row("home", 0), row("docs", 1), row("pics", 1)],
                        window: None,
                        ancestors: Vec::new(),
                        focused: None,
                    },
                ],
            },
        )
        .unwrap()
    }

    #[test]
    fn tiles_are_drawn_and_navigated_by_the_controller() {
        use manyui_core::ItemAction;
        let doc = treemap(Some("docs"));
        let mut terminal = Terminal::new(TestBackend::new(30, 16)).unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_item(), Some(("tiles", "docs")));
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut terminal, &mut c, &doc);
        let screen: String = (0..16)
            .map(|y| {
                (0..30)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        assert!(screen.contains("home"), "{screen}");
        // The selected tile keeps its label inside its border.
        assert!(screen.contains("│docs "), "{screen}");
        assert!(screen.contains("pics"), "{screen}");
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Activate)),
            Some(ItemAction::Activate("docs".into()))
        );
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Right)),
            Some(ItemAction::Select("pics".into()))
        );
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        assert_eq!(
            item_action(c.handle(&doc, DocumentKey::Back)),
            Some(ItemAction::Back)
        );
        // Tab goes to the equivalent tree.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_item(), Some(("tree", "home")));
        draw(&mut terminal, &mut c, &doc);
    }

    fn entry(id: &str, value: &str, enabled: bool) -> Widget {
        Widget::TextEntry {
            id: id.into(),
            label: "Name".into(),
            value: value.into(),
            caret: value.chars().count() as u32,
            max_length: 63,
            enabled,
            error: None,
        }
    }

    /// A form at this revision, marked OK: a text entry, then OK.
    fn form(revision: u64, value: &str) -> Document {
        let children = vec![entry("host", value, true), choice("ok", true)];
        document("form", 0, children)
            .with_revision(revision)
            .with_ok()
    }

    fn insert(text: &str) -> DocumentKey {
        DocumentKey::Edit(TextEdit::Insert(text.into()))
    }

    /// Draw `doc` once, as a host does before the next key.
    fn shown(c: &mut DocumentController, doc: &Document) {
        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
        draw(&mut terminal, c, doc);
    }

    fn edited(revision: Option<u64>, edit: TextEdit) -> Result<Outcome, StaleScreen> {
        Ok(Outcome::Entry(EntryIntent {
            screen_id: "form".into(),
            revision,
            widget: "host".into(),
            edit,
        }))
    }

    fn is_edit(outcome: Result<Outcome, StaleScreen>) -> bool {
        matches!(outcome, Ok(Outcome::Entry(_)))
    }

    fn ok() -> Result<Outcome, StaleScreen> {
        Ok(Outcome::Select(Select {
            screen_id: "form".into(),
            choice_id: "ok".into(),
        }))
    }

    #[test]
    fn typing_in_a_text_entry_gives_entry_intents() {
        let doc = form(3, "ab");
        let mut c = DocumentController::new(&doc);
        // Without a tree, table or tiles, focus starts in the first entry.
        assert_eq!(c.focused_entry(), Some("host"));
        assert_eq!(c.focused_choice(), None);
        assert_eq!(c.focused_item(), None);
        for (key, edit) in [
            (insert("c"), TextEdit::Insert("c".into())),
            // Accepted by the document and decoded since MUI-057.
            (insert("\u{5D0}"), TextEdit::Insert("\u{5D0}".into())),
            (DocumentKey::Edit(TextEdit::Backspace), TextEdit::Backspace),
            (DocumentKey::Edit(TextEdit::Delete), TextEdit::Delete),
            (DocumentKey::Left, TextEdit::Caret(CaretMove::Left)),
            (DocumentKey::Right, TextEdit::Caret(CaretMove::Right)),
            (DocumentKey::Top, TextEdit::Caret(CaretMove::Home)),
            (DocumentKey::Bottom, TextEdit::Caret(CaretMove::End)),
            (
                DocumentKey::Edit(TextEdit::Caret(CaretMove::To(1))),
                TextEdit::Caret(CaretMove::To(1)),
            ),
        ] {
            assert_eq!(c.handle(&doc, key), edited(Some(3), edit));
        }
        // What the document refuses is not sent, and Up, Down and sorting
        // do nothing in an entry.
        for key in [
            insert(""),
            insert("a\nb"),
            DocumentKey::Edit(TextEdit::Caret(CaretMove::To(9))),
            DocumentKey::Previous,
            DocumentKey::Next,
            DocumentKey::SortNext,
        ] {
            assert_eq!(c.handle(&doc, key), Ok(Outcome::Continue));
        }
        assert_eq!(c.focused_entry(), Some("host"));
        // An edit is made on the revision shown.
        let next = form(4, "abc");
        assert_eq!(
            c.handle(&next, insert("d")),
            edited(Some(4), TextEdit::Insert("d".into()))
        );
    }

    /// A form marked OK: two entries, a table, then Next and Erase.
    fn held_form(revision: u64) -> Document {
        let rows = ["sda", "sdb"].map(|id| manyui_core::TableRow {
            id: id.into(),
            cells: vec![id.into()],
        });
        let disks = Widget::Table {
            id: "disks".into(),
            columns: vec![manyui_core::Column {
                header: "Name".into(),
                align: manyui_core::Align::Start,
            }],
            sort: None,
            rows: rows.to_vec(),
            window: None,
            focused: None,
        };
        let children = vec![
            entry("host", "ab", true),
            entry("subject", "s", true),
            disks,
            choice("next", true),
            choice("erase", true),
        ];
        document("form", 0, children)
            .with_revision(revision)
            .with_ok()
            .with_initial_focus("host")
            .unwrap()
    }

    /// MUI-048 §4: a focus move by the person drops the key held behind an
    /// edit, so that Enter, pressed as the screen's OK, never acts on what
    /// the focus reached afterwards (Installer's review).
    #[test]
    fn a_focus_move_drops_a_held_enter() {
        let next = Outcome::Select(Select {
            screen_id: "form".into(),
            choice_id: "next".into(),
        });
        let (tab, back_tab) = (DocumentKey::NextZone, DocumentKey::PreviousZone);
        // The moves, where they lead (entry, row, choice), and what the
        // release gives.
        let cases = [
            (vec![], (Some("host"), None, None), next),
            (
                vec![tab.clone()],
                (Some("subject"), None, None),
                Outcome::Continue,
            ),
            (
                vec![back_tab],
                (None, Some(("disks", "sda")), None),
                Outcome::Continue,
            ),
            (
                vec![tab.clone(), tab, DocumentKey::Next],
                (None, None, Some("erase")),
                Outcome::Continue,
            ),
        ];
        let mut wrong = Vec::new();
        for (moves, reached, expected) in cases {
            let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
            let first = held_form(1);
            let mut c = DocumentController::new(&first);
            draw(&mut t, &mut c, &first);
            assert!(is_edit(c.handle(&first, insert("x"))));
            assert_eq!(
                c.handle(&first, DocumentKey::Activate),
                Ok(Outcome::Continue)
            );
            for key in moves {
                draw(&mut t, &mut c, &first);
                assert_eq!(c.handle(&first, key), Ok(Outcome::Continue));
            }
            let second = held_form(2);
            draw(&mut t, &mut c, &second);
            assert_eq!(
                (c.focused_entry(), c.focused_item(), c.focused_choice()),
                reached
            );
            let released = c.release(&second).unwrap();
            if released != expected {
                wrong.push((reached, released));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// MUI-048 §4: a key that moves nothing, Down in an entry, keeps the
    /// key held behind an edit.
    #[test]
    fn a_key_that_moves_nothing_keeps_a_held_enter() {
        let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let first = held_form(1);
        let mut c = DocumentController::new(&first);
        draw(&mut t, &mut c, &first);
        assert!(is_edit(c.handle(&first, insert("x"))));
        assert_eq!(
            c.handle(&first, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.handle(&first, DocumentKey::Next), Ok(Outcome::Continue));
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        let second = held_form(2);
        draw(&mut t, &mut c, &second);
        assert_eq!(
            c.release(&second),
            Ok(Outcome::Select(Select {
                screen_id: "form".into(),
                choice_id: "next".into(),
            }))
        );
    }

    #[test]
    fn enter_is_held_while_an_edit_is_in_flight() {
        let first = form(1, "ab");
        let mut c = DocumentController::new(&first);
        shown(&mut c, &first);
        // Nothing in flight: Enter is the screen's Enter at once.
        assert_eq!(c.handle(&first, DocumentKey::Activate), ok());
        assert!(is_edit(c.handle(&first, insert("c"))));
        // Held, and only the latest held key is kept.
        assert_eq!(c.handle(&first, DocumentKey::Back), Ok(Outcome::Continue));
        assert_eq!(c.held_key(), Some(&DocumentKey::Back));
        assert_eq!(
            c.handle(&first, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        // Cancel and Interrupt are never held.
        assert_eq!(c.handle(&first, DocumentKey::Cancel), Ok(Outcome::Cancel));
        assert_eq!(
            c.handle(&first, DocumentKey::Interrupt),
            Ok(Outcome::Interrupt)
        );
        // Edits compose and are never held, and one typed while a key is
        // held drops it, in key order.
        assert!(is_edit(c.handle(&first, insert("d"))));
        assert_eq!(c.held_key(), None);
        assert_eq!(
            c.handle(&first, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        // Still the revision of the edits: nothing is released.
        assert_eq!(c.release(&first), Ok(Outcome::Continue));
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        // Two edits in flight: the answer to the first releases nothing.
        let second = form(2, "abc");
        assert_eq!(c.release(&second), Ok(Outcome::Continue));
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        // The answer to the last, drawn: Enter goes on that revision, once.
        let third = form(3, "abcd");
        shown(&mut c, &third);
        assert_eq!(c.release(&third), ok());
        assert_eq!(c.held_key(), None);
        assert_eq!(c.release(&third), Ok(Outcome::Continue));
        assert_eq!(c.handle(&third, DocumentKey::Activate), ok());
    }

    /// A screen holding the entry `host`, then `choices`, marked OK when
    /// `ok`. When `marked`, another entry comes first and the host's
    /// initial focus (MUI-075) puts the focus on `host`.
    fn entry_screen(ok: bool, marked: bool, choices: Vec<Widget>) -> Document {
        let mut children = vec![entry("host", "ab", true)];
        if marked {
            children.insert(0, entry("other", "", true));
        }
        children.extend(choices);
        let mut doc = document("form", 0, children);
        if marked {
            doc = doc.with_initial_focus("host").unwrap();
        }
        if ok {
            doc = doc.with_ok();
        }
        doc
    }

    fn selects(id: &str) -> Result<Outcome, StaleScreen> {
        Ok(Outcome::Select(Select {
            screen_id: "form".into(),
            choice_id: id.into(),
        }))
    }

    #[test]
    fn enter_in_a_field_answers_only_a_screen_marked_ok_with_its_first_choice() {
        for marked in [false, true] {
            let enter = |doc: &Document| {
                let mut c = DocumentController::new(doc);
                assert_eq!(c.focused_entry(), Some("host"), "marked {marked}");
                shown(&mut c, doc);
                c.handle(doc, DocumentKey::Activate)
            };
            // Not marked OK: nothing, even with an enabled first choice.
            let erase = entry_screen(
                false,
                marked,
                vec![choice("erase", true), choice("keep", true)],
            );
            assert_eq!(enter(&erase), Ok(Outcome::Continue), "marked {marked}");
            // Marked OK: its first choice.
            let next = entry_screen(
                true,
                marked,
                vec![choice("next", true), choice("back", true)],
            );
            assert_eq!(enter(&next), selects("next"), "marked {marked}");
            // Its first choice disabled: nothing, never the next enabled one.
            for choices in [
                vec![choice("next", false), choice("back", true)],
                vec![
                    choice("connect", false),
                    choice("save", true),
                    choice("cancel", true),
                ],
            ] {
                let doc = entry_screen(true, marked, choices);
                assert_eq!(enter(&doc), Ok(Outcome::Continue), "marked {marked}");
            }
            // Its first choice an action, which acts only from the list
            // (CA-03): nothing.
            let action = entry_screen(true, marked, vec![choice("next", true), choice("b", true)])
                .with_action("next")
                .unwrap();
            assert_eq!(enter(&action), Ok(Outcome::Continue), "marked {marked}");
            // Without choices: this renderer has no confirm outcome, and the
            // host reads Enter itself.
            let text = entry_screen(true, marked, vec![]);
            assert_eq!(enter(&text), Ok(Outcome::Continue), "marked {marked}");
        }
    }

    #[test]
    fn enter_in_a_field_takes_the_first_choice_not_the_one_the_choices_keep() {
        let doc = entry_screen(
            true,
            false,
            vec![choice("next", true), choice("back", true)],
        );
        let mut c = DocumentController::new(&doc);
        shown(&mut c, &doc);
        // To the choices, Down to Back, and back into the entry.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        c.handle(&doc, DocumentKey::Next).unwrap();
        assert_eq!(c.focused_choice(), Some("back"));
        c.handle(&doc, DocumentKey::PreviousZone).unwrap();
        assert_eq!(c.focused_entry(), Some("host"));
        assert_eq!(c.handle(&doc, DocumentKey::Activate), selects("next"));
        // On the choices, Enter still takes the focused one.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.handle(&doc, DocumentKey::Activate), selects("back"));
    }

    /// KG-08a: Enter in an entry never takes a first choice the frame did
    /// not draw whole in view. It pages to it, which stays in view until
    /// another key, and the next Enter takes it (Installer's review).
    #[test]
    fn enter_in_a_field_shows_a_first_choice_out_of_view_first() {
        let mut children = vec![entry("host", "ab", true)];
        children.extend((0..60).map(|index| Widget::Text {
            id: format!("line-{index}"),
            text: format!("Information {index}"),
        }));
        children.push(choice("next", true));
        let doc = Document::new(
            "form".into(),
            "Plan".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children,
            },
        )
        .unwrap()
        .with_ok();
        let mut t = Terminal::new(TestBackend::new(60, 12)).unwrap();
        let shows_next = |t: &Terminal<TestBackend>| {
            let buffer = t.backend().buffer();
            let text: String = buffer.content.iter().map(|cell| cell.symbol()).collect();
            text.contains("NEXT")
        };
        let mut c = DocumentController::new(&doc);
        draw(&mut t, &mut c, &doc);
        assert_eq!(c.focused_entry(), Some("host"));
        assert!(!shows_next(&t));
        // Out of view: shown first, and nothing is selected.
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut t, &mut c, &doc);
        assert!(shows_next(&t));
        // Another frame keeps it in view; the next Enter takes it.
        draw(&mut t, &mut c, &doc);
        assert!(shows_next(&t));
        assert_eq!(c.focused_entry(), Some("host"));
        assert_eq!(c.handle(&doc, DocumentKey::Activate), selects("next"));
        // Another key pages back to the caret, and Enter shows it again.
        assert!(is_edit(c.handle(&doc, DocumentKey::Bottom)));
        draw(&mut t, &mut c, &doc);
        assert!(!shows_next(&t));
        assert_eq!(c.handle(&doc, DocumentKey::Activate), Ok(Outcome::Continue));
        draw(&mut t, &mut c, &doc);
        assert!(shows_next(&t));
        assert_eq!(c.handle(&doc, DocumentKey::Activate), selects("next"));
    }

    #[test]
    fn enter_held_behind_an_edit_on_a_screen_without_ok_gives_nothing() {
        let first = document(
            "form",
            0,
            vec![entry("host", "ab", true), choice("ok", true)],
        )
        .with_revision(1);
        let mut c = DocumentController::new(&first);
        assert!(is_edit(c.handle(&first, insert("c"))));
        assert_eq!(
            c.handle(&first, DocumentKey::Activate),
            Ok(Outcome::Continue)
        );
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        let second = document(
            "form",
            0,
            vec![entry("host", "abc", true), choice("ok", true)],
        )
        .with_revision(2);
        assert_eq!(c.release(&second), Ok(Outcome::Continue));
        assert_eq!(c.held_key(), None);
    }

    #[test]
    fn cancel_and_interrupt_are_never_held() {
        let doc = form(1, "ab");
        for (key, outcome) in [
            (DocumentKey::Cancel, Outcome::Cancel),
            (DocumentKey::Interrupt, Outcome::Interrupt),
        ] {
            let mut c = DocumentController::new(&doc);
            assert!(is_edit(c.handle(&doc, insert("c"))));
            c.handle(&doc, DocumentKey::Activate).unwrap();
            assert_eq!(c.handle(&doc, key), Ok(outcome));
            // The held Enter stays held, and the edit in flight.
            assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
            assert_eq!(c.release(&doc), Ok(Outcome::Continue));
        }
    }

    #[test]
    fn a_held_key_is_dropped_when_not_released_or_on_another_screen() {
        let first = form(1, "ab");
        let mut c = DocumentController::new(&first);
        assert!(is_edit(c.handle(&first, insert("c"))));
        c.handle(&first, DocumentKey::Activate).unwrap();
        // The answer arrives, but a key comes before any release.
        let second = form(2, "abc");
        assert!(is_edit(c.handle(&second, DocumentKey::Left)));
        assert_eq!(c.held_key(), None);
        assert_eq!(c.release(&second), Ok(Outcome::Continue));
        // Another screen: refused, and a new controller holds nothing.
        c.handle(&second, DocumentKey::Activate).unwrap();
        assert_eq!(c.held_key(), Some(&DocumentKey::Activate));
        let children = vec![entry("host", "abc", true), choice("ok", true)];
        let other = document("other", 0, children).with_revision(3);
        assert_eq!(c.release(&other), Err(StaleScreen));
        assert_eq!(c.handle(&other, DocumentKey::Activate), Err(StaleScreen));
        let mut fresh = DocumentController::new(&other);
        assert_eq!(fresh.held_key(), None);
        assert_eq!(fresh.release(&other), Ok(Outcome::Continue));
    }

    #[test]
    fn without_revisions_nothing_is_held() {
        let children = vec![entry("host", "ab", true), choice("ok", true)];
        let doc = document("form", 0, children).with_ok();
        let mut c = DocumentController::new(&doc);
        shown(&mut c, &doc);
        assert_eq!(
            c.handle(&doc, insert("c")),
            edited(None, TextEdit::Insert("c".into()))
        );
        assert_eq!(c.handle(&doc, DocumentKey::Activate), ok());
        assert_eq!(c.held_key(), None);
    }

    /// The focused tree, table or tiles, entry or choice.
    fn focused(c: &DocumentController) -> &str {
        c.focused_item()
            .map(|(widget, _)| widget)
            .or_else(|| c.focused_entry())
            .or_else(|| c.focused_choice())
            .unwrap_or_default()
    }

    #[test]
    fn tab_goes_through_the_lists_then_the_entries_then_the_choices() {
        let table = Widget::Table {
            id: "t".into(),
            columns: vec![manyui_core::Column {
                header: "Name".into(),
                align: manyui_core::Align::Start,
            }],
            sort: None,
            rows: vec![manyui_core::TableRow {
                id: "r0".into(),
                cells: vec!["file 0".into()],
            }],
            window: None,
            focused: None,
        };
        let children = vec![
            table,
            entry("host", "ab", true),
            entry("off", "", false),
            choice("back", true),
        ];
        let doc = document("form", 0, children)
            .with_footer(vec![entry("note", "", true)])
            .unwrap();
        let mut c = DocumentController::new(&doc);
        assert_eq!(focused(&c), "t");
        let mut order = Vec::new();
        for _ in 0..4 {
            c.handle(&doc, DocumentKey::NextZone).unwrap();
            order.push(focused(&c).to_owned());
        }
        assert_eq!(order, ["host", "note", "back", "t"]);
        order.clear();
        for _ in 0..4 {
            c.handle(&doc, DocumentKey::PreviousZone).unwrap();
            order.push(focused(&c).to_owned());
        }
        assert_eq!(order, ["back", "note", "host", "t"]);
    }

    #[test]
    fn a_disabled_entry_is_not_a_zone() {
        let children = vec![
            entry("host", "ab", false),
            choice("back", true),
            choice("ok", true),
        ];
        let doc = document("form", 0, children);
        let mut c = DocumentController::new(&doc);
        assert_eq!(c.focused_entry(), None);
        assert_eq!(c.focused_choice(), Some("back"));
        // Tab moves between the choices, as without an entry.
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("ok"));
        assert_eq!(c.handle(&doc, insert("c")), Ok(Outcome::Continue));
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn decoding_with_an_entry_focused_gives_edits() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let key = KeyEvent::new;
        let doc = form(1, "ab");
        let mut c = DocumentController::new(&doc);
        // Space and letters are text here: they never scroll or sort.
        for (ch, modifiers) in [
            (' ', KeyModifiers::NONE),
            ('j', KeyModifiers::NONE),
            ('s', KeyModifiers::NONE),
            ('G', KeyModifiers::SHIFT),
            ('\u{E9}', KeyModifiers::NONE),
            // Right-to-left text, drawn in visual order (MUI-057).
            ('\u{5D0}', KeyModifiers::NONE),
            ('\u{628}', KeyModifiers::NONE),
        ] {
            assert_eq!(
                c.decode_key(&key(KeyCode::Char(ch), modifiers)),
                Some(insert(&ch.to_string()))
            );
        }
        let edit = |edit| Some(DocumentKey::Edit(edit));
        for (code, expected) in [
            (KeyCode::Backspace, edit(TextEdit::Backspace)),
            (KeyCode::Delete, edit(TextEdit::Delete)),
            (KeyCode::Left, edit(TextEdit::Caret(CaretMove::Left))),
            (KeyCode::Right, edit(TextEdit::Caret(CaretMove::Right))),
            (KeyCode::Home, edit(TextEdit::Caret(CaretMove::Home))),
            (KeyCode::End, edit(TextEdit::Caret(CaretMove::End))),
            (KeyCode::Enter, Some(DocumentKey::Activate)),
            (KeyCode::Esc, Some(DocumentKey::Cancel)),
            (KeyCode::Tab, Some(DocumentKey::NextZone)),
            (KeyCode::Up, Some(DocumentKey::Previous)),
        ] {
            assert_eq!(c.decode_key(&key(code, KeyModifiers::NONE)), expected);
        }
        assert_eq!(
            c.decode_key(&key(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(DocumentKey::PreviousZone)
        );
        assert_eq!(
            c.decode_key(&key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(DocumentKey::Interrupt)
        );
        // Alt, and Ctrl+V: no paste in this stage.
        for (ch, modifiers) in [('j', KeyModifiers::ALT), ('v', KeyModifiers::CONTROL)] {
            assert_eq!(c.decode_key(&key(KeyCode::Char(ch), modifiers)), None);
        }
        // The free function is unchanged, and so is the method off the entry.
        let space = key(KeyCode::Char(' '), KeyModifiers::NONE);
        assert_eq!(decode_key(&space), Some(DocumentKey::PageDown));
        assert_eq!(
            decode_key(&key(KeyCode::Backspace, KeyModifiers::NONE)),
            Some(DocumentKey::Back)
        );
        c.handle(&doc, DocumentKey::NextZone).unwrap();
        assert_eq!(c.focused_choice(), Some("ok"));
        assert_eq!(c.decode_key(&space), Some(DocumentKey::PageDown));
        assert_eq!(
            c.decode_key(&key(KeyCode::Char('s'), KeyModifiers::NONE)),
            Some(DocumentKey::SortNext)
        );
    }
}

#[cfg(test)]
mod shortcut_tests;

#[cfg(test)]
mod initial_focus_tests;

#[cfg(test)]
mod menu_tests;

#[cfg(test)]
mod region_tests;

#[cfg(test)]
mod follow_tests;

#[cfg(test)]
mod need_tests;

#[cfg(test)]
mod area_tests;

#[cfg(test)]
mod enter_tests;
#[cfg(test)]
mod focus_tests;
