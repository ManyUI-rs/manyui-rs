//! A small ordered widget tree, independent of presentation and execution.

use alloc::{
    borrow::ToOwned, collections::BTreeSet, format, string::String, sync::Arc, vec, vec::Vec,
};

use crate::area::{check_area, AreaProblem, TextMark};
use crate::collections::{
    check_focused, check_table, check_tiles, check_tree, CollectionProblem, Column, Shading, Sort,
    TableRow, Tile, TreeRow, Window, ITEM_ID_BYTES,
};
use crate::command::{
    bare, commandable, primary_enter, shortcut_refusal, CommandProblem, CommandSetProblem,
    ItemCommand, ItemCommandSet, Owner, Shortcut, ShortcutProblem, StandardCommand, StandardDecl,
    StandardProblem, MAX_ITEM_COMMANDS,
};
use crate::drawing::{check_drawing, DrawingProblem, Stroke};
use crate::entry::{check_entry, EntryProblem};
use crate::icon::{Icon, IconLabels, IconProblem};
use crate::initial_focus::InitialFocusProblem;
use crate::instrument::{
    check_instrument, InstrumentKind, InstrumentProblem, Parts, Range, Totals, TraitValue,
};
use crate::intent::holds_item;
use crate::presentation::{Presentation, PresentationProblem};
use crate::region::{check_regions, RegionProblem, RegionRole, SplitHint, SplitProblem};
use crate::{direction::valid_lang, Choice, Direction, Screen};

/// A public display value. Absence and an unknown value are distinct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    Known(String),
    Unknown,
    NotProvided,
}

/// A check outcome; a skipped check is not a successful check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Passed,
    Failed,
    Skipped,
    Pending,
}

/// Localized labels supplied by the embedding application.
///
/// Build them from [`Labels::english`] with the struct update syntax,
/// `Labels { warning: "Attention", ..Labels::english() }`, so that a label
/// added later takes its English default instead of breaking the build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Labels<'a> {
    pub unknown: &'a str,
    pub not_provided: &'a str,
    pub passed: &'a str,
    pub failed: &'a str,
    pub skipped: &'a str,
    pub pending: &'a str,
    pub unavailable: &'a str,
    /// Prefix that keeps a warning distinguishable without colour.
    pub warning: &'a str,
    /// The mark of a [`StatusTone::Caution`] status, without colour.
    pub caution: &'a str,
    /// The mark of a [`StatusTone::Critical`] status, without colour.
    pub critical: &'a str,
    /// The mark of untrusted text and columns (MUI-043).
    pub untrusted: &'a str,
    /// Speech for a [`Widget::SecretEntry`] (MUI-047): its role, as
    /// screen readers say "password edit".
    pub masked_field: &'a str,
    /// Speech: the first entry of a secret typed twice.
    pub first_of_two: &'a str,
    /// Speech: the second entry of a secret typed twice.
    pub confirmation: &'a str,
    /// Speech: a masked field with nothing typed.
    pub empty: &'a str,
    /// Speech: after a count of one.
    pub character: &'a str,
    /// Speech: after any other count.
    pub characters: &'a str,
    /// Speech: a masked field emptied at once.
    pub cleared: &'a str,
    /// What joins a label to its value, and ends a heading that introduces
    /// values (MUI-049): `": "` in English; a French product may put a
    /// no-break space before the colon (`"\u{202F}: "`). A heading at the
    /// end of a line drops its trailing whitespace.
    pub separator: &'a str,
    /// The button that does what Enter does, on a screen marked
    /// [`Document::with_ok`] (MUI-052): `"OK"`.
    pub ok: &'a str,
    /// The button that does what Escape does, on a screen marked
    /// [`Document::with_back`] (MUI-052): `"Back"`.
    pub back: &'a str,
    /// The names of keys in a shortcut's hint (MUI-061 IA-17, MUI-068
    /// MK-19), joined with `+` by text renderers: `"Ctrl"`, or `"Strg"` on
    /// a German keyboard. The Primary modifier off macOS.
    pub key_ctrl: &'a str,
    /// The Shift modifier: `"Shift"`, `"Maj"` in French.
    pub key_shift: &'a str,
    /// The Alt modifier: `"Alt"`.
    pub key_alt: &'a str,
    /// The Delete key: `"Del"`, `"Suppr"` in French.
    pub key_delete: &'a str,
    /// The Insert key: `"Ins"`, `"Inser"` in French.
    pub key_insert: &'a str,
    /// What comes before a function key's number: `"F"`, for `F2`.
    pub key_function: &'a str,
    /// The Enter key, in the hint of an action's Primary+Enter (MUI-068
    /// MK-07c-7): `"Enter"`, for `Ctrl+Enter`; a host on macOS gives `"↩"`
    /// with its own Primary name, for `⌘↩` or similar.
    pub key_enter: &'a str,
    /// The entries of a row menu for the standard commands Copy, Cut and
    /// Paste (MUI-068 SC-11): `"Copy"`, `"Cut"`, `"Paste"`. See
    /// [`Labels::standard`].
    pub copy: &'a str,
    pub cut: &'a str,
    pub paste: &'a str,
    /// The keys of an open row menu, shown in place of the screen's footer
    /// (MUI-068 CM-17): `"Enter choose, Esc close"`.
    pub menu_hints: &'a str,
    /// Why a row menu closed by itself, said once: a new revision of the
    /// screen no longer holds its row or its entries (MUI-068 CM-13).
    pub menu_closed: &'a str,
    /// Line mode's entry that lists the regions, to make another one
    /// active, and the heading of that list (MUI-070 LR-37): `"Regions"`.
    pub regions: &'a str,
    /// The accessible name of the footer on a screen with regions, a
    /// labelled group rather than a landmark (MUI-070 §3, LR-34a):
    /// `"Status"`. Graphical renderers name it; text renderers draw no
    /// title for the footer.
    pub status: &'a str,
    /// The words of the row icons (MUI-071 GV-03), their text equivalents
    /// for assistive technology: [`Labels::icon`].
    pub icons: IconLabels<'a>,
}

impl<'a> Labels<'a> {
    /// The label of the row menu's entry for `command` (MUI-068 SC-11):
    /// Copy, Cut and Paste; `None` for the standard commands that are not
    /// row entries, which a host also offers as actions or commands.
    pub fn standard(&self, command: StandardCommand) -> Option<&'a str> {
        match command {
            StandardCommand::Copy => Some(self.copy),
            StandardCommand::Cut => Some(self.cut),
            StandardCommand::Paste => Some(self.paste),
            _ => None,
        }
    }

    /// The word of `icon` (MUI-071 GV-03): `"folder"` in English, what
    /// graphical renderers give assistive technology after a row's first
    /// cell (GV-14).
    pub const fn icon(&self, icon: Icon) -> &'a str {
        self.icons.word(icon)
    }
}

impl Labels<'static> {
    pub const fn english() -> Self {
        Self {
            unknown: "unknown",
            not_provided: "not provided",
            passed: "passed",
            failed: "failed",
            skipped: "skipped",
            pending: "pending",
            unavailable: "unavailable",
            warning: "Warning",
            caution: "caution",
            critical: "critical",
            untrusted: "unverified",
            masked_field: "masked field",
            first_of_two: "1 of 2",
            confirmation: "confirmation",
            empty: "empty",
            character: "character",
            characters: "characters",
            cleared: "all cleared",
            separator: ": ",
            ok: "OK",
            back: "Back",
            key_ctrl: "Ctrl",
            key_shift: "Shift",
            key_alt: "Alt",
            key_delete: "Del",
            key_insert: "Ins",
            key_function: "F",
            key_enter: "Enter",
            copy: "Copy",
            cut: "Cut",
            paste: "Paste",
            menu_hints: "Enter choose, Esc close",
            menu_closed: "Menu closed: the screen changed",
            regions: "Regions",
            status: "Status",
            icons: IconLabels::english(),
        }
    }
}

impl FieldValue {
    pub fn display<'a>(&'a self, labels: &'a Labels<'_>) -> &'a str {
        match self {
            Self::Known(value) => value,
            Self::Unknown => labels.unknown,
            Self::NotProvided => labels.not_provided,
        }
    }
}

/// `done/total unit`, or `done unit` without a total.
pub fn progress_amount(done: u64, total: Option<u64>, unit: Option<&str>) -> String {
    let total = total.map_or(String::new(), |t| format!("/{t}"));
    match unit {
        Some(unit) if !unit.is_empty() => format!("{done}{total} {unit}"),
        _ => format!("{done}{total}"),
    }
}

impl CheckState {
    pub fn display<'a>(self, labels: &'a Labels<'_>) -> &'a str {
        match self {
            Self::Passed => labels.passed,
            Self::Failed => labels.failed,
            Self::Skipped => labels.skipped,
            Self::Pending => labels.pending,
        }
    }
}

/// One node. Groups preserve child order; only choices can be selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Widget {
    Group {
        id: String,
        label: String,
        children: Vec<Widget>,
    },
    Text {
        id: String,
        text: String,
    },
    /// Secondary text, such as examples or plan steps: renderers that can
    /// de-emphasise it do so without colour (the TUI uses the dim attribute,
    /// which survives monochrome); others print it as plain text.
    Muted {
        id: String,
        text: String,
    },
    /// Text that must stay distinguishable, such as data that will be erased.
    /// Renderers prefix it with `Labels::warning` so it survives without colour.
    Warning {
        id: String,
        text: String,
    },
    /// Public information only: product adapters must exclude secrets.
    Field {
        id: String,
        label: String,
        value: FieldValue,
    },
    /// A status provided by the product, not inferred from rendering.
    Check {
        id: String,
        label: String,
        state: CheckState,
    },
    Choice(Choice),
    /// Placeholder for content shown on screen only. The document never holds
    /// that content; a [`crate::PrivateView`] pairs the slot with it.
    Slot {
        id: String,
    },
    /// Measured progress, such as paths copied. `total` is absent when unknown.
    Progress {
        id: String,
        label: String,
        done: u64,
        total: Option<u64>,
        unit: Option<String>,
    },
    /// A step of a running operation and its state. Text renderers mark it
    /// `[ ]`, `[x]` or `[!]`; a failed step is drawn like a warning.
    Step {
        id: String,
        label: String,
        state: StepState,
    },
    /// Time elapsed in a running operation. While `running`, text renderers
    /// draw an activity indicator from `frame`, which the product advances
    /// (`| / - \`); a graphical renderer may animate its own.
    Elapsed {
        id: String,
        label: String,
        seconds: u64,
        running: bool,
        frame: u8,
    },
    /// Rows of a hierarchy in display order (MUI-024), possibly a window of
    /// a longer one (MUI-026). `ancestors` are the public labels of the first
    /// held row's ancestors, outermost first, for a path header.
    Tree {
        id: String,
        columns: Vec<Column>,
        rows: Vec<TreeRow>,
        window: Option<Window>,
        ancestors: Vec<String>,
        /// The row the host puts focus on, if any (MUI-027): set it to
        /// move focus (a tile selected, back from a zoom, a collapsed
        /// ancestor). A frontend follows it when it changes from the
        /// previous revision, and otherwise keeps focus by item ID.
        focused: Option<String>,
    },
    /// Rows under column headers, sorted by at most one column (MUI-025).
    Table {
        id: String,
        columns: Vec<Column>,
        sort: Option<Sort>,
        rows: Vec<TableRow>,
        window: Option<Window>,
        /// The row the host puts focus on, if any, as for a tree.
        focused: Option<String>,
    },
    /// A treemap (MUI-028). `equivalent` names the tree or table of the same
    /// document listing the same items, for anyone who cannot use the
    /// drawing. `fallback` is public text a renderer that does not draw
    /// tiles (line mode, MUI-031) prints in their place, such as "Treemap
    /// not shown; the same entries are listed below"; it may be empty.
    Tiles {
        id: String,
        equivalent: String,
        tiles: Vec<Tile>,
        selected: Option<String>,
        shading: Shading,
        fallback: String,
    },
    /// A link (MUI-046): to a route of the product's console, followed by
    /// an [`crate::ItemAction::Follow`] intent, or to an allowlisted
    /// external page, which text renderers show and never open.
    Link {
        id: String,
        label: String,
        target: LinkTarget,
    },
    /// A status in the product's own word, such as a node's phase, with a
    /// tone that stays distinguishable without colour (MUI-046).
    Status {
        id: String,
        label: String,
        value: String,
        tone: StatusTone,
    },
    /// One choice among `options` narrowing the tree or table `applies_to`
    /// (MUI-046). The engine asks the product again; `selected` is the
    /// option shown as chosen, none when nothing is chosen yet. "All" is
    /// one of the product's options when it offers it: no intent clears a
    /// filter, so that there is only one way to say all.
    Filter {
        id: String,
        applies_to: String,
        label: String,
        options: Vec<FilterOption>,
        selected: Option<String>,
    },
    /// Moves through the pages of the tree or table `applies_to` with the
    /// product's cursor, which the engine keeps (MUI-046). `label` is
    /// public text such as "Events 51 to 100".
    Pager {
        id: String,
        applies_to: String,
        label: String,
        previous: bool,
        next: bool,
    },
    /// Text from outside the product's record, such as a run log or a note
    /// (MUI-043, MUI-046): shown apart under `label` and the untrusted
    /// mark, each line escaped with [`crate::escape_untrusted`]. It never
    /// becomes an action or a link, and is never in a footer.
    Untrusted {
        id: String,
        label: String,
        lines: Vec<String>,
    },
    /// A masked field (MUI-047): only how many characters were typed,
    /// never a character. The product keeps the secret and its input;
    /// this widget takes no key and gives no intent. Text renderers draw
    /// [`secret_entry_text`], exactly as a [`Widget::Text`] holding it.
    SecretEntry {
        id: String,
        /// Public text naming the field, or empty.
        label: String,
        /// Which entry, when the secret is typed twice.
        repeat: Option<SecretRepeat>,
        /// Characters typed, counted as Unicode scalar values.
        length: u32,
        /// Whether text renderers end the field with the input mark `_`.
        cursor: bool,
    },
    /// An area the person draws in with a pen (MUI-055). The host owns the
    /// strokes, built from pen events, and sends them in each document;
    /// renderers draw them and never store, save or send them. Text
    /// renderers show [`crate::drawing_text`] only. Never in the footer,
    /// and a document holding one is never a [`crate::PrivateView`]. It
    /// takes no key and gives no intent: pen events are input to the host.
    Drawing {
        id: String,
        /// The accessible name, such as "Test area"; not empty.
        name: String,
        /// Public text standing for the drawing, supplied by the host, such
        /// as the number of strokes and the pressure range; not empty.
        text: String,
        /// The strokes, in the order drawn: at most
        /// [`crate::MAX_STROKES`], and at most [`crate::MAX_DRAWING_POINTS`]
        /// points in all the drawing areas of a document.
        strokes: Vec<Stroke>,
    },
    /// A widget of the anywidget-instruments industrial library, display
    /// only (MUI-056): a gauge, a tank, a stack light, … Its traits are
    /// checked against the library's pinned contract. Text renderers show
    /// [`crate::instrument_text`] only; the host computes every derived
    /// state, such as an alarm, and states it in `text`. Never in the
    /// footer, never a choice, never in a [`crate::PrivateView`]; it takes
    /// no key and gives no intent. A visualization, never a safety
    /// function.
    Instrument {
        id: String,
        kind: InstrumentKind,
        /// The accessible name, such as "Inlet pressure"; not empty.
        name: String,
        /// Public text standing for the instrument, supplied by the host,
        /// such as "4.2 bar, normal"; not empty.
        text: String,
        /// The text a graphical renderer shows in place of the value, such
        /// as "Sensor fault"; required when `value` is or holds a
        /// non-finite number.
        display: Option<String>,
        /// Ranges of the scale, by role: at most
        /// [`crate::MAX_INSTRUMENT_RANGES`].
        ranges: Vec<Range>,
        /// The contract's traits, in order, each at most once: at most
        /// [`crate::MAX_INSTRUMENT_TRAITS`].
        traits: Vec<(String, TraitValue)>,
    },
    /// A one-line public text field (MUI-048). The host owns the value:
    /// renderers draw it from the document only, never echo a key, and
    /// give what is typed as relative edits ([`crate::EntryIntent`]),
    /// which the host applies before it sends the new value and caret.
    /// Never a secret: use [`Widget::SecretEntry`]. Text renderers draw
    /// [`crate::text_entry_text`], then `error` as a warning. In the
    /// footer, it is the only entry, text or secret; never in a
    /// [`crate::PrivateView`]; never a choice.
    TextEntry {
        id: String,
        /// The accessible name, such as "Host name": not empty, at most
        /// [`crate::MAX_ENTRY_TEXT_BYTES`].
        label: String,
        /// The host's public value: at most `max_length` scalar values and
        /// [`crate::MAX_ENTRY_BYTES`] bytes. Any character, right-to-left
        /// text included (MUI-057); a control or line break in it is drawn
        /// escaped ([`crate::escape_controls`]), so it stays one line.
        value: String,
        /// The caret, in scalar values, on a grapheme-cluster boundary of
        /// `value` ([`crate::entry_boundaries`]).
        caret: u32,
        /// From 1 to [`crate::MAX_ENTRY_LENGTH`] scalar values.
        max_length: u32,
        enabled: bool,
        /// The host's message for this field, such as "Letters, digits and
        /// hyphens only"; shown with the field and given as its
        /// description.
        error: Option<String>,
    },
    /// A public multiline plain-text field (MUI-059, stage 1): a text
    /// entry with line breaks. The host owns the value: renderers draw it
    /// from the document only, never echo a key, and give what is typed as
    /// relative edits ([`crate::EntryIntent`] naming the area), which the
    /// host applies, for example with [`crate::TextEdit::apply_area`],
    /// before it sends the new value and caret. Never a secret: use
    /// [`Widget::SecretEntry`]. Only in the body: never in the footer, never
    /// in a [`crate::PrivateView`] (TA-04); never a choice. Text renderers
    /// draw the label, the value's lines indented under it, then `error` as
    /// a warning (TA-50).
    ///
    /// Stage 1 has no selection and draws no marks: `anchor` must equal
    /// `caret` ([`AreaProblem::Selection`]), and every renderer refuses an
    /// area whose `marks` is not empty (TA-59).
    TextArea {
        id: String,
        /// The accessible name, such as "Message": not empty, at most
        /// [`crate::MAX_ENTRY_TEXT_BYTES`].
        label: String,
        /// The host's public value, shared so that a revision does not copy
        /// it (TA-56): at most `max_length` scalar values, `max_lines`
        /// logical lines and [`crate::MAX_AREA_BYTES`] bytes. LF is its only
        /// line break (TA-10); any other character is accepted, other
        /// controls drawn escaped.
        value: Arc<str>,
        /// The caret, in scalar values, on a grapheme-cluster boundary of
        /// `value` ([`crate::entry_boundaries`]).
        caret: u32,
        /// The selection's other end (TA-24): equal to `caret`, since stage
        /// 1 has no selection.
        anchor: u32,
        /// From 1 to [`crate::MAX_AREA_LENGTH`] scalar values.
        max_length: u32,
        /// From 1 to [`crate::MAX_AREA_LINES`] logical lines.
        max_lines: u32,
        enabled: bool,
        /// The host's message for this field; shown with it and given as
        /// its description.
        error: Option<String>,
        /// Host-supplied marks, such as spelling (TA-40): sorted, not
        /// overlapping, at most [`crate::MAX_MARKS`]. Checked by the core;
        /// refused by every renderer while not empty, until stage 2.
        marks: Vec<TextMark>,
    },
}

/// Which entry of a secret typed twice a [`Widget::SecretEntry`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretRepeat {
    First,
    Second,
}

/// Most mask characters a text renderer draws for a
/// [`Widget::SecretEntry`]: a longer entry is drawn as this many `*` and
/// `+`. The count itself stays exact in the document, JSON and speech.
pub const SECRET_MASK_DRAWN: u32 = 65_536;

/// What a speaking adapter says when a [`Widget::SecretEntry`] is
/// presented, or on request (MUI-047): its label, its place, its role and
/// its state, such as "Passphrase, 1 of 2, masked field, empty". Never
/// the mask, a character or the input mark.
///
/// Call it only when the field is first presented or focused, and when
/// the person asks (a "where am I" key). A document redrawn after a key
/// is not a presentation: while typing, a neutral cue or silence replaces
/// it, because a running count tells anyone near the secret's length.
pub fn secret_entry_spoken(
    label: &str,
    repeat: Option<SecretRepeat>,
    length: u32,
    labels: &Labels<'_>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !label.is_empty() {
        parts.push(label.to_owned());
    }
    match repeat {
        None => {}
        Some(SecretRepeat::First) => parts.push(labels.first_of_two.to_owned()),
        Some(SecretRepeat::Second) => parts.push(labels.confirmation.to_owned()),
    }
    parts.push(labels.masked_field.to_owned());
    parts.push(match length {
        0 => labels.empty.to_owned(),
        1 => format!("1 {}", labels.character),
        n => format!("{n} {}", labels.characters),
    });
    parts.join(", ")
}

/// The text of a [`Widget::SecretEntry`] (MUI-047):
/// `{label}{ (1/2)| (2/2)}: ` then one `*` per character and `_` when
/// `cursor`; without a label, only the mask and the mark.
pub fn secret_entry_text(
    label: &str,
    repeat: Option<SecretRepeat>,
    length: u32,
    cursor: bool,
) -> String {
    secret_entry_joined(": ", label, repeat, length, cursor)
}

/// [`secret_entry_text`] with `labels.separator` after the label
/// (MUI-049).
pub fn secret_entry_text_with(
    labels: &Labels<'_>,
    label: &str,
    repeat: Option<SecretRepeat>,
    length: u32,
    cursor: bool,
) -> String {
    secret_entry_joined(labels.separator, label, repeat, length, cursor)
}

fn secret_entry_joined(
    separator: &str,
    label: &str,
    repeat: Option<SecretRepeat>,
    length: u32,
    cursor: bool,
) -> String {
    let mut text = String::new();
    if !label.is_empty() {
        text.push_str(label);
        text.push_str(match repeat {
            None => "",
            Some(SecretRepeat::First) => " (1/2)",
            Some(SecretRepeat::Second) => " (2/2)",
        });
        text.push_str(separator);
    }
    let drawn = length.min(SECRET_MASK_DRAWN) as usize;
    text.extend(core::iter::repeat_n('*', drawn));
    if length > SECRET_MASK_DRAWN {
        text.push('+');
    }
    if cursor {
        text.push('_');
    }
    text
}

/// Where a [`Widget::Link`] leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A route of the product's console (MUI-040), opaque to ManyUI: no
    /// whitespace, `<`, `>`, control, format or bidirectional character.
    Route(String),
    /// An `http` or `https` URL: printable ASCII, no `@` in its authority,
    /// at most [`LINK_BYTES`].
    External(String),
}

/// The longest route or URL of a link, in bytes.
pub const LINK_BYTES: usize = 2048;

/// The tone of a [`Widget::Status`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Positive,
    Caution,
    Critical,
}

impl StatusTone {
    /// The word text renderers print after the value, so that the tone
    /// survives without colour: none for neutral and positive.
    pub fn mark<'a>(self, labels: &Labels<'a>) -> Option<&'a str> {
        match self {
            Self::Neutral | Self::Positive => None,
            Self::Caution => Some(labels.caution),
            Self::Critical => Some(labels.critical),
        }
    }
}

/// `label: value` (with `labels.separator`, MUI-049), then the tone's mark
/// in parentheses if it has one.
pub fn status_text(label: &str, value: &str, tone: StatusTone, labels: &Labels<'_>) -> String {
    let separator = labels.separator;
    match tone.mark(labels) {
        Some(mark) => format!("{label}{separator}{value} ({mark})"),
        None => format!("{label}{separator}{value}"),
    }
}

/// A link as text: `label <route>` or `label <url>`. Text renderers show
/// an external URL and never open it (MUI-040).
pub fn link_text(label: &str, target: &LinkTarget) -> String {
    match target {
        LinkTarget::Route(to) | LinkTarget::External(to) => format!("{label} <{to}>"),
    }
}

/// A filter as text: `label: [ ] All  [x] Drain`, the chosen option marked
/// `[x]`.
pub fn filter_text(label: &str, options: &[FilterOption], selected: Option<&str>) -> String {
    filter_joined(": ", label, options, selected)
}

/// [`filter_text`] with `labels.separator` after the label (MUI-049).
pub fn filter_text_with(
    labels: &Labels<'_>,
    label: &str,
    options: &[FilterOption],
    selected: Option<&str>,
) -> String {
    filter_joined(labels.separator, label, options, selected)
}

fn filter_joined(
    separator: &str,
    label: &str,
    options: &[FilterOption],
    selected: Option<&str>,
) -> String {
    let shown: Vec<String> = options
        .iter()
        .map(|option| {
            let mark = if selected == Some(option.id.as_str()) {
                "[x]"
            } else {
                "[ ]"
            };
            format!("{mark} {}", option.label)
        })
        .collect();
    format!("{label}{separator}{}", shown.join("  "))
}

/// A pager as text: `< label >`, with `<` only when there is a previous
/// page and `>` only when there is a next one.
pub fn pager_text(label: &str, previous: bool, next: bool) -> String {
    format!(
        "{}{label}{}",
        if previous { "< " } else { "" },
        if next { " >" } else { "" }
    )
}

/// One option of a [`Widget::Filter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterOption {
    pub id: String,
    pub label: String,
}

/// A move of a [`Widget::Pager`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageStep {
    Previous,
    Next,
}

/// What is wrong with a filter or pager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlProblem {
    /// `applies_to` names no tree or table of the document's body.
    AppliesTo,
    /// An option ID is empty, too long or repeated.
    OptionId,
    /// `selected` is not one of the options.
    Selection,
}

/// The state of a [`Widget::Step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Started,
    Done,
    Failed,
}

impl StepState {
    /// The text mark: `[ ]`, `[x]` or `[!]`.
    pub fn mark(self) -> &'static str {
        match self {
            Self::Started => "[ ]",
            Self::Done => "[x]",
            Self::Failed => "[!]",
        }
    }
}

/// The text of an elapsed time, as `label: m:ss`, preceded by an activity
/// indicator (`| / - \`, chosen by `frame`) while running.
pub fn elapsed_text(label: &str, seconds: u64, running: bool, frame: u8) -> String {
    elapsed_joined(": ", label, seconds, running, frame)
}

/// [`elapsed_text`] with `labels.separator` after the label (MUI-049). The
/// colon inside the time is not a separator.
pub fn elapsed_text_with(
    labels: &Labels<'_>,
    label: &str,
    seconds: u64,
    running: bool,
    frame: u8,
) -> String {
    elapsed_joined(labels.separator, label, seconds, running, frame)
}

fn elapsed_joined(separator: &str, label: &str, seconds: u64, running: bool, frame: u8) -> String {
    let time = format!("{label}{separator}{}:{:02}", seconds / 60, seconds % 60);
    if running {
        let spinner = ['|', '/', '-', '\\'][usize::from(frame % 4)];
        format!("{spinner} {time}")
    } else {
        time
    }
}

impl Widget {
    /// The widget ID (a choice's ID for a choice).
    pub fn id(&self) -> &str {
        match self {
            Self::Group { id, .. }
            | Self::Text { id, .. }
            | Self::Muted { id, .. }
            | Self::Warning { id, .. }
            | Self::Field { id, .. }
            | Self::Check { id, .. }
            | Self::Progress { id, .. }
            | Self::Step { id, .. }
            | Self::Elapsed { id, .. }
            | Self::Tree { id, .. }
            | Self::Table { id, .. }
            | Self::Tiles { id, .. }
            | Self::Link { id, .. }
            | Self::Status { id, .. }
            | Self::Filter { id, .. }
            | Self::Pager { id, .. }
            | Self::Untrusted { id, .. }
            | Self::SecretEntry { id, .. }
            | Self::Drawing { id, .. }
            | Self::Instrument { id, .. }
            | Self::TextEntry { id, .. }
            | Self::TextArea { id, .. }
            | Self::Slot { id } => id,
            Self::Choice(choice) => &choice.id,
        }
    }
}

/// Why a document cannot be constructed.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub enum DocumentError {
    EmptyScreenId,
    EmptyWidgetId,
    DuplicateWidgetId,
    /// Footer content is always visible and informational; it cannot hold choices.
    ChoiceInFooter,
    /// A tree, table or tiles widget is invalid: the widget ID, the item ID
    /// when one is concerned (else empty), and the problem.
    InvalidCollection {
        widget: String,
        item: String,
        problem: CollectionProblem,
    },
    /// The revision of a changing document did not increase, or was dropped
    /// on the same screen.
    RevisionBackwards,
    /// Trees, tables and tiles cannot be in the footer, which is always
    /// shown whole.
    CollectionInFooter,
    /// A link's route is empty, too long or holds a control or
    /// bidirectional character, or its URL is not a plain `http` or
    /// `https` URL (MUI-046).
    InvalidLink {
        widget: String,
    },
    /// A filter or pager is invalid.
    InvalidControl {
        widget: String,
        problem: ControlProblem,
    },
    /// Links, filters and pagers cannot be in the footer, which holds the
    /// product's own prompts.
    ControlInFooter,
    /// Untrusted text cannot be in the footer, beside the product's own
    /// prompts and confirmations.
    UntrustedInFooter,
    /// An untrusted column names no column of a tree or table of the body.
    UntrustedColumn {
        widget: String,
        column: usize,
    },
    /// An action names no choice of the body (MUI-051).
    ActionNotChoice {
        widget: String,
    },
    /// A drawing area is invalid (MUI-055).
    InvalidDrawing {
        widget: String,
        problem: DrawingProblem,
    },
    /// A drawing area cannot be in the footer, which is always shown whole.
    DrawingInFooter,
    /// An instrument is invalid (MUI-056).
    InvalidInstrument {
        widget: String,
        problem: InstrumentProblem,
    },
    /// An instrument cannot be in the footer, which is always shown whole.
    InstrumentInFooter,
    /// A text entry is invalid (MUI-048).
    InvalidEntry {
        widget: String,
        problem: EntryProblem,
    },
    /// The footer holds a text entry beside another entry, text or secret
    /// (MUI-048). Secret entries without a text entry are not limited.
    EntriesInFooter,
    /// A text area is invalid (MUI-059).
    InvalidArea {
        widget: String,
        problem: AreaProblem,
    },
    /// A text area cannot be in the footer (MUI-059 TA-04).
    AreaInFooter,
    /// A document's language is not a BCP 47 tag by syntax
    /// ([`Document::with_lang`], MUI-057).
    InvalidLang,
    /// A literal mark names no widget of the body, or a slot
    /// ([`Document::with_literal`], MUI-057).
    LiteralWidget {
        widget: String,
    },
    /// A literal column names no column of a tree or table of the body
    /// ([`Document::with_literal_column`], MUI-057).
    LiteralColumn {
        widget: String,
        column: usize,
    },
    /// A full-view document holds a tree or table whose window holds fewer
    /// rows than its total (FV-05, MUI-072): rows outside the window
    /// cannot be seen.
    FullViewWindow {
        widget: String,
    },
    /// A full-view document holds a pager (FV-05a, MUI-072): a decision
    /// answered on one page covers rows not seen on the others.
    FullViewPager {
        widget: String,
    },
    /// Item commands are invalid ([`Document::with_item_commands`],
    /// MUI-061 IA-01): the tree, table or tiles concerned and the problem.
    InvalidCommand {
        widget: String,
        problem: CommandProblem,
    },
    /// An item's command set is invalid
    /// ([`Document::with_item_command_set`], MUI-061 IA-02): the tree,
    /// table or tiles, the item and the problem.
    InvalidCommandSet {
        widget: String,
        item: String,
        problem: CommandSetProblem,
    },
    /// Standard commands are invalid
    /// ([`Document::with_standard_commands`], MUI-068 SC-01).
    InvalidStandard {
        widget: String,
        problem: StandardProblem,
    },
    /// A shortcut is invalid (MUI-061 IA-10, IA-12, MUI-068 MK-07, MK-08):
    /// the widget whose command, or the choice whose action, it is.
    InvalidShortcut {
        widget: String,
        problem: ShortcutProblem,
    },
    /// A shortcut takes a key that the gate, text editing, a terminal or a
    /// console keeps (MUI-061 IA-11, MUI-068 MK-10), F6 or Shift+F6, which
    /// move between regions (MUI-070 LR-24), or a CUA clipboard key
    /// (Shift+Insert, Primary+Insert) other than as its own
    /// standard command's (MK-10a).
    ReservedShortcut {
        widget: String,
    },
    /// A document holding a secret entry declares a shortcut (MUI-068
    /// MK-05).
    ShortcutWithSecretEntry,
    /// A document holding a secret entry declares an item command or a
    /// standard command (MUI-068 MK-05a, SC-02): a secret screen has no
    /// menu.
    CommandWithSecretEntry,
    /// Region marks are invalid ([`Document::with_regions`], MUI-070): the
    /// group concerned and the problem.
    InvalidRegion {
        widget: String,
        problem: RegionProblem,
    },
    /// A split hint is invalid ([`Document::with_split_hint`], MUI-070
    /// LR-07): the group named and the problem.
    InvalidSplit {
        widget: String,
        problem: SplitProblem,
    },
    /// An icon mark is invalid ([`Document::with_icon`], MUI-071 GV-01,
    /// GV-39): the tree, table or tiles named, the item and the problem.
    InvalidIcon {
        widget: String,
        item: String,
        problem: IconProblem,
    },
    /// A presentation is invalid ([`Document::with_presentation`],
    /// MUI-071 GV-20): the widget named and the problem.
    InvalidPresentation {
        widget: String,
        problem: PresentationProblem,
    },
    /// The initial focus is invalid ([`Document::with_initial_focus`],
    /// MUI-075 IF-04, IF-05, IF-06a): the widget named and the problem.
    InitialFocus {
        widget: String,
        problem: InitialFocusProblem,
    },
}

/// Host IDs in an error are public (MUI-018) but up to 8 KiB: `Debug`
/// shows at most this many bytes of each, then their length.
const ERROR_ID_BYTES: usize = 64;

struct ShortId<'a>(&'a str);

impl core::fmt::Debug for ShortId<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0.len() <= ERROR_ID_BYTES {
            return core::fmt::Debug::fmt(self.0, f);
        }
        let mut end = ERROR_ID_BYTES;
        while !self.0.is_char_boundary(end) {
            end -= 1;
        }
        write!(f, "{:?}… ({} bytes)", &self.0[..end], self.0.len())
    }
}

impl core::fmt::Debug for DocumentError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::EmptyScreenId => f.write_str("EmptyScreenId"),
            Self::EmptyWidgetId => f.write_str("EmptyWidgetId"),
            Self::DuplicateWidgetId => f.write_str("DuplicateWidgetId"),
            Self::ChoiceInFooter => f.write_str("ChoiceInFooter"),
            Self::InvalidCollection {
                widget,
                item,
                problem,
            } => f
                .debug_struct("InvalidCollection")
                .field("widget", &ShortId(widget))
                .field("item", &ShortId(item))
                .field("problem", problem)
                .finish(),
            Self::RevisionBackwards => f.write_str("RevisionBackwards"),
            Self::CollectionInFooter => f.write_str("CollectionInFooter"),
            Self::InvalidLink { widget } => f
                .debug_struct("InvalidLink")
                .field("widget", &ShortId(widget))
                .finish(),
            Self::InvalidControl { widget, problem } => f
                .debug_struct("InvalidControl")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::ControlInFooter => f.write_str("ControlInFooter"),
            Self::UntrustedInFooter => f.write_str("UntrustedInFooter"),
            Self::UntrustedColumn { widget, column } => f
                .debug_struct("UntrustedColumn")
                .field("widget", &ShortId(widget))
                .field("column", column)
                .finish(),
            Self::ActionNotChoice { widget } => f
                .debug_struct("ActionNotChoice")
                .field("widget", &ShortId(widget))
                .finish(),
            Self::InvalidDrawing { widget, problem } => f
                .debug_struct("InvalidDrawing")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::DrawingInFooter => f.write_str("DrawingInFooter"),
            Self::InvalidInstrument { widget, problem } => f
                .debug_struct("InvalidInstrument")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::InstrumentInFooter => f.write_str("InstrumentInFooter"),
            Self::InvalidEntry { widget, problem } => f
                .debug_struct("InvalidEntry")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::EntriesInFooter => f.write_str("EntriesInFooter"),
            Self::InvalidArea { widget, problem } => f
                .debug_struct("InvalidArea")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::AreaInFooter => f.write_str("AreaInFooter"),
            Self::InvalidLang => f.write_str("InvalidLang"),
            Self::LiteralWidget { widget } => f
                .debug_struct("LiteralWidget")
                .field("widget", &ShortId(widget))
                .finish(),
            Self::LiteralColumn { widget, column } => f
                .debug_struct("LiteralColumn")
                .field("widget", &ShortId(widget))
                .field("column", column)
                .finish(),
            Self::FullViewWindow { widget } => f
                .debug_struct("FullViewWindow")
                .field("widget", &ShortId(widget))
                .finish(),
            Self::FullViewPager { widget } => f
                .debug_struct("FullViewPager")
                .field("widget", &ShortId(widget))
                .finish(),
            Self::InvalidCommand { widget, problem } => f
                .debug_struct("InvalidCommand")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::InvalidCommandSet {
                widget,
                item,
                problem,
            } => f
                .debug_struct("InvalidCommandSet")
                .field("widget", &ShortId(widget))
                .field("item", &ShortId(item))
                .field("problem", problem)
                .finish(),
            Self::InvalidStandard { widget, problem } => f
                .debug_struct("InvalidStandard")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::InvalidShortcut { widget, problem } => f
                .debug_struct("InvalidShortcut")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::ReservedShortcut { widget } => f
                .debug_struct("ReservedShortcut")
                .field("widget", &ShortId(widget))
                .finish(),
            Self::ShortcutWithSecretEntry => f.write_str("ShortcutWithSecretEntry"),
            Self::CommandWithSecretEntry => f.write_str("CommandWithSecretEntry"),
            Self::InvalidRegion { widget, problem } => f
                .debug_struct("InvalidRegion")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::InvalidSplit { widget, problem } => f
                .debug_struct("InvalidSplit")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::InvalidIcon {
                widget,
                item,
                problem,
            } => f
                .debug_struct("InvalidIcon")
                .field("widget", &ShortId(widget))
                .field("item", &ShortId(item))
                .field("problem", problem)
                .finish(),
            Self::InvalidPresentation { widget, problem } => f
                .debug_struct("InvalidPresentation")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
            Self::InitialFocus { widget, problem } => f
                .debug_struct("InitialFocus")
                .field("widget", &ShortId(widget))
                .field("problem", problem)
                .finish(),
        }
    }
}

/// A validated, read-only public document. Screen IDs identify instances, not types.
///
/// This type is not a secret container: source adapters must omit passwords,
/// one-time recovery keys and other sensitive content before construction.
/// Its `Debug` output includes public labels and values.
#[derive(Clone, PartialEq, Eq)]
pub struct Document {
    screen_id: String,
    title: String,
    root: Widget,
    footer: Vec<Widget>,
    revision: Option<u64>,
    /// Untrusted columns (MUI-046): tree or table ID and column, in the
    /// order marked.
    untrusted: Vec<(String, usize)>,
    /// Choices that are actions (MUI-051), in the order marked.
    actions: Vec<String>,
    /// Enter answers this screen (MUI-052).
    ok: bool,
    /// Escape goes back on this screen (MUI-052).
    back: bool,
    /// The screen's base direction, when the document sets one (MUI-057).
    dir: Option<Direction>,
    /// The screen's language, a BCP 47 tag, when the document sets one.
    lang: Option<String>,
    /// Widgets whose text is literal (MUI-057, UT-13), in the order marked.
    literal: Vec<String>,
    /// Literal columns: tree or table ID and column, in the order marked.
    literal_columns: Vec<(String, usize)>,
    /// The screen must be seen whole: drawn all at once or refused, never
    /// scrolled or paged (MUI-072).
    full_view: bool,
    /// Item commands (MUI-061): tree, table or tiles ID and its commands,
    /// in the order declared.
    item_commands: Vec<(String, Vec<ItemCommand>)>,
    /// Shortcuts of actions (MUI-061): choice ID and shortcut, in the order
    /// given.
    shortcuts: Vec<(String, Shortcut)>,
    /// Focus shortcuts (MUI-061 IA-18): text entry, text area, tree, table
    /// or tiles ID and shortcut, in the order given.
    focus_shortcuts: Vec<(String, Shortcut)>,
    /// Standard commands (MUI-068): tree, table or tiles ID and its
    /// declarations, in the order declared.
    standard_commands: Vec<(String, Vec<StandardDecl>)>,
    /// Item command sets (MUI-061 IA-02): tree, table or tiles ID and its
    /// items' sets, in the order declared.
    item_command_sets: Vec<(String, Vec<ItemCommandSet>)>,
    /// Layout regions (MUI-070): group ID and role, in the order given.
    regions: Vec<(String, RegionRole)>,
    /// Split hints (MUI-070): region group ID and hint, in the order given.
    splits: Vec<(String, SplitHint)>,
    /// Row icons (MUI-071): tree, table or tiles ID and its items' icons,
    /// each in the order given.
    icons: Vec<(String, Vec<(String, Icon)>)>,
    /// Presentations (MUI-071): widget ID and presentation, in the order
    /// given.
    presentations: Vec<(String, Presentation)>,
    /// The focus zone a new screen starts in (MUI-075), by widget ID.
    pub(crate) initial_focus: Option<String>,
}

/// As derived, with the revision, the untrusted columns, the actions and
/// every later member only when set, so that a document without them prints
/// as before they existed.
impl core::fmt::Debug for Document {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut out = f.debug_struct("Document");
        out.field("screen_id", &self.screen_id)
            .field("title", &self.title)
            .field("root", &self.root)
            .field("footer", &self.footer);
        if let Some(revision) = &self.revision {
            out.field("revision", revision);
        }
        if !self.untrusted.is_empty() {
            out.field("untrusted", &self.untrusted);
        }
        if !self.actions.is_empty() {
            out.field("actions", &self.actions);
        }
        if self.ok {
            out.field("ok", &self.ok);
        }
        if self.back {
            out.field("back", &self.back);
        }
        if let Some(dir) = &self.dir {
            out.field("dir", dir);
        }
        if let Some(lang) = &self.lang {
            out.field("lang", lang);
        }
        if !self.literal.is_empty() {
            out.field("literal", &self.literal);
        }
        if !self.literal_columns.is_empty() {
            out.field("literal_columns", &self.literal_columns);
        }
        if self.full_view {
            out.field("requires_full_view", &self.full_view);
        }
        if !self.item_commands.is_empty() {
            out.field("item_commands", &self.item_commands);
        }
        if !self.shortcuts.is_empty() {
            out.field("shortcuts", &self.shortcuts);
        }
        if !self.focus_shortcuts.is_empty() {
            out.field("focus_shortcuts", &self.focus_shortcuts);
        }
        if !self.standard_commands.is_empty() {
            out.field("standard_commands", &self.standard_commands);
        }
        if !self.item_command_sets.is_empty() {
            out.field("item_command_sets", &self.item_command_sets);
        }
        if !self.regions.is_empty() {
            out.field("regions", &self.regions);
        }
        if !self.splits.is_empty() {
            out.field("splits", &self.splits);
        }
        if !self.icons.is_empty() {
            out.field("icons", &self.icons);
        }
        if !self.presentations.is_empty() {
            out.field("presentations", &self.presentations);
        }
        if let Some(initial_focus) = &self.initial_focus {
            out.field("initial_focus", initial_focus);
        }
        out.finish()
    }
}

/// A node in preorder, with its depth relative to the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub depth: usize,
    pub widget: &'a Widget,
}

impl Document {
    /// Reject empty or ambiguous IDs across all widget kinds before projection.
    pub fn new(screen_id: String, title: String, root: Widget) -> Result<Self, DocumentError> {
        if screen_id.is_empty() {
            return Err(DocumentError::EmptyScreenId);
        }
        validate_ids(core::iter::once(&root))?;
        Ok(Self {
            screen_id,
            title,
            root,
            footer: Vec::new(),
            revision: None,
            untrusted: Vec::new(),
            actions: Vec::new(),
            ok: false,
            back: false,
            dir: None,
            lang: None,
            literal: Vec::new(),
            literal_columns: Vec::new(),
            full_view: false,
            item_commands: Vec::new(),
            shortcuts: Vec::new(),
            focus_shortcuts: Vec::new(),
            standard_commands: Vec::new(),
            item_command_sets: Vec::new(),
            regions: Vec::new(),
            splits: Vec::new(),
            icons: Vec::new(),
            presentations: Vec::new(),
            initial_focus: None,
        })
    }

    /// Mark column `column` of the tree or table `widget` of the body as
    /// untrusted text (MUI-043, MUI-046): renderers escape each of its cells
    /// with [`crate::escape_untrusted`] before fitting it, and mark its
    /// header. Marking a column twice changes nothing.
    pub fn with_untrusted_column(
        mut self,
        widget: &str,
        column: usize,
    ) -> Result<Self, DocumentError> {
        if !self.has_column(widget, column) {
            return Err(DocumentError::UntrustedColumn {
                widget: widget.to_owned(),
                column,
            });
        }
        if !self.is_untrusted_column(widget, column) {
            self.untrusted.push((widget.to_owned(), column));
        }
        Ok(self)
    }

    /// Whether column `column` of the tree or table `widget` holds
    /// untrusted text.
    pub fn is_untrusted_column(&self, widget: &str, column: usize) -> bool {
        self.untrusted
            .iter()
            .any(|(id, marked)| id == widget && *marked == column)
    }

    /// The untrusted columns, in the order marked.
    ///
    /// No type forces an adapter to read this: every adapter refuses a
    /// document with untrusted columns (`UnsupportedWidget`) until it draws
    /// them escaped and marked, never as public text (MUI-010, MUI-043).
    pub fn untrusted_columns(&self) -> &[(String, usize)] {
        &self.untrusted
    }

    /// Mark the choice `choice` of the body as an action (MUI-051): a
    /// command such as continue, back, cancel or quit, rather than one of
    /// the options that answer a question (a language, a keyboard, a disk).
    /// A renderer that draws buttons draws only actions as buttons; every
    /// other choice is a list row, whatever its number or length. Without
    /// any mark, no choice is an action. Marking a choice twice changes
    /// nothing. A disabled choice may be an action; it is drawn unavailable
    /// as any disabled choice is. The marks are kept in the order given, and
    /// two documents compare equal only with the same marks in the same
    /// order: a host marks its actions in a fixed order, for example the
    /// order of the choices.
    pub fn with_action(mut self, choice: &str) -> Result<Self, DocumentError> {
        let found = self
            .entries()
            .into_iter()
            .any(|entry| matches!(entry.widget, Widget::Choice(c) if c.id == choice));
        if !found {
            return Err(DocumentError::ActionNotChoice {
                widget: choice.to_owned(),
            });
        }
        if !self.is_action(choice) {
            self.actions.push(choice.to_owned());
        }
        Ok(self)
    }

    /// Whether the choice `choice` is marked as an action.
    pub fn is_action(&self, choice: &str) -> bool {
        self.actions.iter().any(|id| id == choice)
    }

    /// The choices marked as actions, in the order marked.
    pub fn actions(&self) -> &[String] {
        &self.actions
    }

    /// Mark this screen as one that Enter answers (MUI-052): a question,
    /// whose answer is the selected option, typed text or a secret. A
    /// renderer that draws buttons then draws an OK button doing what Enter
    /// does, unless the screen has actions of its own
    /// ([`Self::with_action`]).
    pub fn with_ok(mut self) -> Self {
        self.ok = true;
        self
    }

    /// Whether Enter answers this screen.
    pub fn has_ok(&self) -> bool {
        self.ok
    }

    /// Mark this screen as one where Escape goes back (MUI-052). A
    /// renderer that draws buttons then draws a back button doing exactly
    /// what Escape does. Leaving an installation or a program is never
    /// this: it needs its own, confirmed path.
    pub fn with_back(mut self) -> Self {
        self.back = true;
        self
    }

    /// Whether Escape goes back on this screen.
    pub fn has_back(&self) -> bool {
        self.back
    }

    /// Mark this screen as one that must be seen whole (MUI-072, FV-01),
    /// such as a confirmation listing what will be erased: every renderer
    /// draws all of it at once, its footer included, or refuses it with its
    /// own too-small error, and never scrolls it, pages it or cuts a line
    /// (FV-06). Marking twice changes nothing.
    ///
    /// Refused when the document holds a tree or table whose window holds
    /// fewer rows than its total, whose other rows cannot be seen
    /// ([`DocumentError::FullViewWindow`], FV-05), or a pager, since a
    /// person answering on one page has not seen the others
    /// ([`DocumentError::FullViewPager`], FV-05a): a host with a list too
    /// long for one screen splits the decision instead. The mark is checked
    /// when it is set and again by every later builder that adds widgets
    /// ([`Self::with_footer`]), so that no order of calls gives a marked
    /// document holding either. A private view may carry the mark, which
    /// changes nothing there (FV-12).
    ///
    /// Refused on a document with regions ([`DocumentError::InvalidRegion`]
    /// with [`RegionProblem::FullView`], MUI-070 LR-15a), as
    /// [`Self::with_regions`] refuses regions on a marked document: a
    /// screen seen whole is never split into regions.
    pub fn with_requires_full_view(mut self) -> Result<Self, DocumentError> {
        check_full_view(core::iter::once(&self.root).chain(&self.footer))?;
        if let Some((group, _)) = self.regions.first() {
            return Err(DocumentError::InvalidRegion {
                widget: group.clone(),
                problem: RegionProblem::FullView,
            });
        }
        self.full_view = true;
        Ok(self)
    }

    /// Whether this screen must be seen whole (MUI-072): renderers and
    /// front ends take the fact from here, never from a list of their own
    /// (FV-08).
    pub fn requires_full_view(&self) -> bool {
        self.full_view
    }

    /// Mark the regions of the screen (MUI-070): each group named takes the
    /// role given, a landmark that renderers arrange in the room they have
    /// and assistive technology moves between (LR-01). A renderer that does
    /// not arrange them draws the groups as it draws any group, in document
    /// order under their labels: the stacked arrangement (LR-14). The marks
    /// are given all at once, since together they cover the root group's
    /// children, and kept in the order given; an empty list marks nothing.
    ///
    /// Refused ([`DocumentError::InvalidRegion`]) for a mark naming anything
    /// but a group that is a direct child of the body's root group
    /// ([`RegionProblem::Place`], LR-04), a group marked twice or a
    /// document whose regions were already marked, even with an empty list
    /// the second time (`Repeated`), a role given twice (`Duplicate`), a
    /// group with an empty label, which names the landmark (`Label`,
    /// LR-06), a child of the root group left unmarked or no `Main`
    /// (`Main`, LR-05), a secret entry outside `Main` (`Secret`, LR-36),
    /// and a document that must be seen whole (`FullView`, LR-15a). A
    /// private view refuses a document with regions
    /// ([`crate::OnScreenError::RegionInPrivateView`], LR-35).
    pub fn with_regions(mut self, regions: &[(&str, RegionRole)]) -> Result<Self, DocumentError> {
        let invalid = |widget: &str, problem| DocumentError::InvalidRegion {
            widget: widget.to_owned(),
            problem,
        };
        if let Some((marked, _)) = self.regions.first() {
            return Err(invalid(marked, RegionProblem::Repeated));
        }
        let Some(&(first, _)) = regions.first() else {
            return Ok(self);
        };
        if self.full_view {
            return Err(invalid(first, RegionProblem::FullView));
        }
        check_regions(&self.root, regions)
            .map_err(|(widget, problem)| invalid(&widget, problem))?;
        self.regions = regions
            .iter()
            .map(|(group, role)| ((*group).to_owned(), *role))
            .collect();
        // The initial focus is checked again (MUI-075 IF-07).
        self.check_initial_focus()?;
        Ok(self)
    }

    /// The role of the region `group`, if it is one.
    pub fn region(&self, group: &str) -> Option<RegionRole> {
        self.regions
            .iter()
            .find(|(id, _)| id == group)
            .map(|(_, role)| *role)
    }

    /// The regions, group ID and role, in the order marked; empty on a
    /// screen without regions.
    pub fn regions(&self) -> &[(String, RegionRole)] {
        &self.regions
    }

    /// Give the host's split hint for the `Navigation` or `Aside` region
    /// `group` (MUI-070 LR-07, LR-28): the width the person chose, kept by
    /// the host per screen kind and unit. A renderer follows a hint that
    /// changed from the previous revision, clamped, and otherwise keeps its
    /// own split; `Main` takes the rest.
    ///
    /// Refused ([`DocumentError::InvalidSplit`]) for a group that is not a
    /// `Navigation` or `Aside` region ([`SplitProblem::Region`]), so after
    /// [`Self::with_regions`] only, a width of 0 (`Extent`), and a region
    /// whose hint was already given (`Repeated`). A hint with `collapsed`
    /// on the region that holds the initial focus is refused
    /// ([`DocumentError::InitialFocus`] with
    /// [`crate::InitialFocusProblem::Collapsed`], MUI-075 IF-06a).
    pub fn with_split_hint(mut self, group: &str, hint: SplitHint) -> Result<Self, DocumentError> {
        let invalid = |problem| DocumentError::InvalidSplit {
            widget: group.to_owned(),
            problem,
        };
        if !self.region(group).is_some_and(RegionRole::takes_split) {
            return Err(invalid(SplitProblem::Region));
        }
        if self.split_hint(group).is_some() {
            return Err(invalid(SplitProblem::Repeated));
        }
        if hint.pixels == Some(0) || hint.cells == Some(0) {
            return Err(invalid(SplitProblem::Extent));
        }
        self.splits.push((group.to_owned(), hint));
        // A region the person collapsed holds no initial focus (MUI-075
        // IF-06a, IF-07).
        self.check_initial_focus()?;
        Ok(self)
    }

    /// The split hint of the region `group`, if the host gave one.
    pub fn split_hint(&self, group: &str) -> Option<SplitHint> {
        self.splits
            .iter()
            .find(|(id, _)| id == group)
            .map(|(_, hint)| *hint)
    }

    /// The split hints, region group ID and hint, in the order given.
    pub fn split_hints(&self) -> &[(String, SplitHint)] {
        &self.splits
    }

    /// Give the held row or tile `item` of the tree, table or tiles
    /// `widget` of the body the icon `icon` (MUI-071 GV-01): what the entry
    /// is, drawn before the text of its first column, never chosen by a
    /// renderer (GV-05). A document mark, so that no row gains a field; the
    /// icon belongs to the row as this revision holds it. Text renderers
    /// draw its marker ([`Icon::text_marker`], GV-11), graphical ones its
    /// drawing, and assistive technology hears its word
    /// ([`Labels::icon`]). One call checks the widget's rows: a host marking
    /// many rows gives them at once with [`Self::with_icons`].
    ///
    /// Refused ([`DocumentError::InvalidIcon`]) for a widget that is not a
    /// tree, table or tiles of the body ([`IconProblem::Widget`]), an item
    /// it does not hold (`Item`), and an item that already has an icon
    /// (`Repeated`, GV-39). A private view refuses a document with icons
    /// ([`crate::OnScreenError::IconInPrivateView`], GV-38).
    pub fn with_icon(self, widget: &str, item: &str, icon: Icon) -> Result<Self, DocumentError> {
        self.with_icons(widget, &[(item, icon)])
    }

    /// [`Self::with_icon`] for several items of `widget` at once, in the
    /// order given, in time linear in the rows held and the icons: at most
    /// one icon per held row or tile (GV-39). Nothing is marked when one is
    /// refused; an empty list marks nothing.
    pub fn with_icons(
        mut self,
        widget: &str,
        icons: &[(&str, Icon)],
    ) -> Result<Self, DocumentError> {
        let invalid = |item: &str, problem| DocumentError::InvalidIcon {
            widget: widget.to_owned(),
            item: item.to_owned(),
            problem,
        };
        let Some(&(first, _)) = icons.first() else {
            return Ok(self);
        };
        let held: BTreeSet<&str> = match self
            .entries()
            .into_iter()
            .find(|entry| commandable(entry.widget) && entry.widget.id() == widget)
            .map(|entry| entry.widget)
        {
            Some(Widget::Tree { rows, .. }) => rows.iter().map(|row| row.id.as_str()).collect(),
            Some(Widget::Table { rows, .. }) => rows.iter().map(|row| row.id.as_str()).collect(),
            Some(Widget::Tiles { tiles, .. }) => {
                tiles.iter().map(|tile| tile.id.as_str()).collect()
            }
            _ => return Err(invalid(first, IconProblem::Widget)),
        };
        let mut marked: BTreeSet<&str> = self
            .icons(widget)
            .iter()
            .map(|(item, _)| item.as_str())
            .collect();
        for (item, _) in icons {
            if !held.contains(item) {
                return Err(invalid(item, IconProblem::Item));
            }
            if !marked.insert(item) {
                return Err(invalid(item, IconProblem::Repeated));
            }
        }
        let given = icons.iter().map(|(item, icon)| ((*item).to_owned(), *icon));
        match self.icons.iter_mut().find(|(id, _)| id == widget) {
            Some((_, marks)) => marks.extend(given),
            None => self.icons.push((widget.to_owned(), given.collect())),
        }
        Ok(self)
    }

    /// The icon of the item `item` of `widget`, if the host gave one.
    pub fn icon(&self, widget: &str, item: &str) -> Option<Icon> {
        self.icons(widget)
            .iter()
            .find(|(id, _)| id == item)
            .map(|(_, icon)| *icon)
    }

    /// The icons of the items of `widget`, item ID and icon, in the order
    /// given; empty for a widget without icons. A renderer drawing many rows
    /// indexes them once rather than asking [`Self::icon`] for each.
    pub fn icons(&self, widget: &str) -> &[(String, Icon)] {
        self.icons
            .iter()
            .find(|(id, _)| id == widget)
            .map_or(&[], |(_, icons)| icons.as_slice())
    }

    /// Every widget's icons, in the order given.
    pub fn icon_marks(&self) -> &[(String, Vec<(String, Icon)>)] {
        &self.icons
    }

    /// Ask that the widget `widget` of the body be presented as
    /// `presentation` (MUI-071 GV-20), such as a table as a grid of items:
    /// a hint, like the cards of a compact table (MUI-044), that changes
    /// only the drawing and the arrow keys, never what the items are or
    /// what they do. A renderer that does not draw it draws the widget as
    /// before (GV-40); text renderers draw a grid as its table (GV-26).
    ///
    /// Refused ([`DocumentError::InvalidPresentation`]) for a grid on
    /// anything but a table of the body ([`PresentationProblem::Widget`]),
    /// a `detail` naming no column of the table (`Column`), and a widget
    /// whose presentation was already given (`Repeated`). A private view
    /// refuses a document with a presentation
    /// ([`crate::OnScreenError::PresentationInPrivateView`], GV-38).
    pub fn with_presentation(
        mut self,
        widget: &str,
        presentation: Presentation,
    ) -> Result<Self, DocumentError> {
        let invalid = |problem| DocumentError::InvalidPresentation {
            widget: widget.to_owned(),
            problem,
        };
        let columns = self
            .entries()
            .into_iter()
            .find_map(|entry| match entry.widget {
                Widget::Table { id, columns, .. } if id == widget => Some(columns.len()),
                _ => None,
            });
        let Some(columns) = columns else {
            return Err(invalid(PresentationProblem::Widget));
        };
        match presentation {
            Presentation::Grid {
                detail: Some(detail),
            } if detail >= columns => return Err(invalid(PresentationProblem::Column)),
            _ => {}
        }
        if self.presentation(widget).is_some() {
            return Err(invalid(PresentationProblem::Repeated));
        }
        self.presentations.push((widget.to_owned(), presentation));
        Ok(self)
    }

    /// The presentation of `widget`, if the host asked for one.
    pub fn presentation(&self, widget: &str) -> Option<Presentation> {
        self.presentations
            .iter()
            .find(|(id, _)| id == widget)
            .map(|(_, presentation)| *presentation)
    }

    /// The presentations, widget ID and presentation, in the order given.
    pub fn presentations(&self) -> &[(String, Presentation)] {
        &self.presentations
    }

    /// Declare the commands of the items of the tree, table or tiles
    /// `widget` of the body (MUI-061 IA-01), such as rename or move to the
    /// trash, in the host's order: a renderer lists them in a row's menu and
    /// gives a [`crate::CommandIntent`] for the one chosen. Every enabled
    /// command applies to every held item, unless the item's command set
    /// says otherwise ([`Self::with_item_command_set`], IA-02). An empty
    /// list declares nothing.
    ///
    /// Refused ([`DocumentError::InvalidCommand`]) for a widget that is not
    /// a tree, table or tiles of the body, or whose commands were already
    /// declared; a command ID that is empty, longer than
    /// [`crate::ITEM_ID_BYTES`] or repeated; an empty label; more than
    /// [`MAX_ITEM_COMMANDS`] commands. Refused on a document holding a
    /// secret entry ([`DocumentError::CommandWithSecretEntry`], MUI-068
    /// MK-05a), and for a shortcut that is invalid, reserved or already
    /// another command's or action's on this screen (IA-11, IA-12, MK-07,
    /// MK-08, MK-10, MK-10a), and for a letter or digit alone, or with
    /// Shift, on a destructive command
    /// ([`ShortcutProblem::BareDestructive`], IA-13, condition 3), which
    /// keeps Delete, keys with Primary or Alt, function keys and its menu
    /// entry. A private view refuses a document with commands
    /// ([`crate::OnScreenError::ShortcutInPrivateView`], MK-04).
    pub fn with_item_commands(
        mut self,
        widget: &str,
        commands: Vec<ItemCommand>,
    ) -> Result<Self, DocumentError> {
        let invalid = |problem| DocumentError::InvalidCommand {
            widget: widget.to_owned(),
            problem,
        };
        if !self.is_commandable(widget) {
            return Err(invalid(CommandProblem::Widget));
        }
        if self.item_commands.iter().any(|(id, _)| id == widget) {
            return Err(invalid(CommandProblem::Repeated));
        }
        if commands.is_empty() {
            return Ok(self);
        }
        if self.has_secret_entry() {
            return Err(DocumentError::CommandWithSecretEntry);
        }
        if commands.len() > MAX_ITEM_COMMANDS {
            return Err(invalid(CommandProblem::TooMany));
        }
        for (index, command) in commands.iter().enumerate() {
            if command.id.is_empty() || command.id.len() > ITEM_ID_BYTES {
                return Err(invalid(CommandProblem::Id));
            }
            if commands[..index].iter().any(|other| other.id == command.id) {
                return Err(invalid(CommandProblem::Duplicate));
            }
            if command.label.is_empty() {
                return Err(invalid(CommandProblem::Label));
            }
        }
        self.check_new_shortcuts(
            widget,
            commands
                .iter()
                .filter_map(|command| command.shortcut.as_ref())
                .map(|shortcut| (shortcut, Owner::Command)),
        )?;
        // A letter or digit alone never gives a destructive command (IA-13,
        // condition 3).
        let bare_destructive = |command: &ItemCommand| {
            command.destructive && command.shortcut.as_ref().is_some_and(bare)
        };
        if commands.iter().any(bare_destructive) {
            return Err(DocumentError::InvalidShortcut {
                widget: widget.to_owned(),
                problem: ShortcutProblem::BareDestructive,
            });
        }
        self.item_commands.push((widget.to_owned(), commands));
        Ok(self)
    }

    /// The commands declared for the items of `widget`, in the host's
    /// order; empty when none are.
    pub fn item_commands(&self, widget: &str) -> &[ItemCommand] {
        self.item_commands
            .iter()
            .find(|(id, _)| id == widget)
            .map(|(_, commands)| commands.as_slice())
            .unwrap_or(&[])
    }

    /// Every widget's item commands, in the order declared.
    pub fn item_command_marks(&self) -> &[(String, Vec<ItemCommand>)] {
        &self.item_commands
    }

    /// Declare the commands that apply to the item `item` of the tree,
    /// table or tiles `widget` (MUI-061 IA-02), by their IDs among those of
    /// [`Self::with_item_commands`]: a renderer lists only those in the
    /// item's menu ([`Self::applicable_commands`]), and
    /// [`Self::check_command_intent`] refuses any other on it
    /// ([`crate::IntentError::NotApplicable`]). An item with no set takes
    /// every command of its widget; an empty set takes none, such as a file
    /// list's `..` row. The set is positive, so that a command declared
    /// later stays off a restricted item until the host says otherwise.
    ///
    /// Refused ([`DocumentError::InvalidCommandSet`]) for a widget that is
    /// not a tree, table or tiles of the body ([`CommandSetProblem::Widget`]),
    /// an item it does not hold (`Item`), a command it does not declare
    /// (`Unknown`) or one named twice (`Duplicate`), and an item whose set
    /// was already declared, even with the same commands (`Repeated`).
    /// Refused on a document holding a secret entry, even when empty
    /// ([`DocumentError::CommandWithSecretEntry`], MUI-068 MK-05a). A
    /// private view refuses a document with a set
    /// ([`crate::OnScreenError::ShortcutInPrivateView`], MK-04).
    pub fn with_item_command_set(
        mut self,
        widget: &str,
        item: &str,
        commands: &[&str],
    ) -> Result<Self, DocumentError> {
        let invalid = |problem| DocumentError::InvalidCommandSet {
            widget: widget.to_owned(),
            item: item.to_owned(),
            problem,
        };
        let held = self
            .entries()
            .into_iter()
            .find(|entry| commandable(entry.widget) && entry.widget.id() == widget)
            .map(|entry| holds_item(entry.widget, item));
        match held {
            None => return Err(invalid(CommandSetProblem::Widget)),
            Some(false) => return Err(invalid(CommandSetProblem::Item)),
            Some(true) => {}
        }
        if self.item_command_set(widget, item).is_some() {
            return Err(invalid(CommandSetProblem::Repeated));
        }
        if self.has_secret_entry() {
            return Err(DocumentError::CommandWithSecretEntry);
        }
        let declared = self.item_commands(widget);
        for (index, id) in commands.iter().enumerate() {
            if !declared.iter().any(|command| command.id == *id) {
                return Err(invalid(CommandSetProblem::Unknown));
            }
            if commands[..index].contains(id) {
                return Err(invalid(CommandSetProblem::Duplicate));
            }
        }
        let set = ItemCommandSet {
            item: item.to_owned(),
            commands: commands.iter().map(|id| (*id).to_owned()).collect(),
        };
        match self
            .item_command_sets
            .iter_mut()
            .find(|(id, _)| id == widget)
        {
            Some((_, sets)) => sets.push(set),
            None => self.item_command_sets.push((widget.to_owned(), vec![set])),
        }
        Ok(self)
    }

    /// The IDs of the commands that apply to the item `item` of `widget`
    /// (IA-02), in the host's order, when its set was declared: `None`
    /// when every command of the widget applies, an empty slice when none
    /// does.
    pub fn item_command_set(&self, widget: &str, item: &str) -> Option<&[String]> {
        self.item_command_sets
            .iter()
            .find(|(id, _)| id == widget)
            .and_then(|(_, sets)| sets.iter().find(|set| set.item == item))
            .map(|set| set.commands.as_slice())
    }

    /// Whether the command `command` of `widget` applies to its item `item`
    /// (IA-02): the item's set names it, or the item has no set. It does not
    /// say whether the widget declares the command, nor whether it is
    /// enabled.
    pub fn command_applies(&self, widget: &str, item: &str, command: &str) -> bool {
        self.item_command_set(widget, item)
            .is_none_or(|set| set.iter().any(|id| id == command))
    }

    /// The commands of `widget` that apply to its item `item` (IA-02), in
    /// the host's order: those its set names, or all of them without a
    /// set; what a renderer lists in the item's menu. Each keeps its
    /// `enabled`: a disabled one is listed and never activated (MUI-068
    /// CM-07). Empty for a widget without item commands.
    pub fn applicable_commands(&self, widget: &str, item: &str) -> Vec<&ItemCommand> {
        let set = self.item_command_set(widget, item);
        self.item_commands(widget)
            .iter()
            .filter(|command| set.is_none_or(|set| set.contains(&command.id)))
            .collect()
    }

    /// Every widget's item command sets, in the order declared.
    pub fn item_command_set_marks(&self) -> &[(String, Vec<ItemCommandSet>)] {
        &self.item_command_sets
    }

    /// Give the choice `choice`, marked as an action ([`Self::with_action`]),
    /// a shortcut (MUI-061 IA-10): pressing it gives the choice's selection,
    /// checked as a click on it is (MUI-068 MK-02). The host configures it
    /// from the person's settings.
    ///
    /// Refused ([`DocumentError::InvalidShortcut`]) for a choice that is
    /// not an action, or already has a shortcut
    /// ([`ShortcutProblem::Target`]), and for a shortcut that is invalid,
    /// reserved ([`DocumentError::ReservedShortcut`]) or already another
    /// command's or action's on this screen. Refused on a document holding
    /// a secret entry ([`DocumentError::ShortcutWithSecretEntry`], MK-05).
    ///
    /// Primary+Enter ([`crate::ShortcutKey::Enter`], MUI-068 MK-07c) is
    /// taken only here, by an action, and is refused as reserved on a
    /// screen marked OK ([`Self::with_ok`]), where Enter and Primary+Enter
    /// are OK's (MK-07c-2). Since [`Self::with_ok`] cannot refuse, a screen marked
    /// OK after the shortcut is refused by [`Self::validate`], and the
    /// core's binding rule never binds the key there
    /// ([`crate::ShortcutBindings`], [`crate::route_shortcut`]).
    pub fn with_shortcut(
        mut self,
        choice: &str,
        shortcut: Shortcut,
    ) -> Result<Self, DocumentError> {
        if !self.is_action(choice) || self.shortcut(choice).is_some() {
            return Err(DocumentError::InvalidShortcut {
                widget: choice.to_owned(),
                problem: ShortcutProblem::Target,
            });
        }
        if self.has_secret_entry() {
            return Err(DocumentError::ShortcutWithSecretEntry);
        }
        self.check_new_shortcuts(choice, core::iter::once((&shortcut, Owner::Action)))?;
        self.shortcuts.push((choice.to_owned(), shortcut));
        self.validate()?;
        Ok(self)
    }

    /// Check what no builder can check alone, since a builder that cannot
    /// refuse, such as [`Self::with_ok`], may come after the one it
    /// conflicts with. Today: no action's shortcut is Primary+Enter on a
    /// screen marked OK ([`DocumentError::ReservedShortcut`], naming the
    /// action, MUI-068 MK-07c-2), so that one key never has two meanings,
    /// whichever of [`Self::with_ok`] and [`Self::with_shortcut`] came
    /// first.
    ///
    /// `manyui-json` calls it on every document it decodes and encodes. A
    /// host that builds documents in Rust calls it once built. A renderer
    /// that is given such a document anyway never binds Primary+Enter
    /// there ([`crate::ok_takes_shortcut`]): OK wins.
    pub fn validate(&self) -> Result<(), DocumentError> {
        if !self.ok {
            return Ok(());
        }
        match self
            .shortcuts
            .iter()
            .find(|(_, shortcut)| primary_enter(shortcut))
        {
            Some((choice, _)) => Err(DocumentError::ReservedShortcut {
                widget: choice.clone(),
            }),
            None => Ok(()),
        }
    }

    /// The shortcut of the action `choice`, if it has one.
    pub fn shortcut(&self, choice: &str) -> Option<Shortcut> {
        self.shortcuts
            .iter()
            .find(|(id, _)| id == choice)
            .map(|(_, shortcut)| *shortcut)
    }

    /// The shortcuts of actions, in the order given.
    pub fn shortcuts(&self) -> &[(String, Shortcut)] {
        &self.shortcuts
    }

    /// Give the text entry, text area, tree, table or tiles `widget` of the
    /// body a focus shortcut (MUI-061 IA-18): pressing it moves the focus
    /// to that widget, as Tab reaching it does, and gives no intent of its
    /// own (IA-18c). A widget has at most one. It is a document mark by
    /// widget ID, beside [`Self::with_shortcut`]'s marks by choice ID, so
    /// that a widget ID is never read as a choice ID. The host configures
    /// it from the person's settings, as every shortcut (IA-10).
    ///
    /// Refused ([`DocumentError::InvalidShortcut`]) for an ID that names no
    /// widget of the body, a widget of another kind (text, image,
    /// separator, drawing, instrument, secret entry, choice) or of the
    /// footer, and a widget that already has a focus shortcut
    /// ([`ShortcutProblem::Target`], IA-18a); on a document holding a
    /// secret entry ([`DocumentError::ShortcutWithSecretEntry`], MK-05);
    /// for a key that is invalid, reserved ([`DocumentError::ReservedShortcut`])
    /// or Primary+Enter, an action's only ([`ShortcutProblem::Key`],
    /// MK-07c-5); for a key that does not act while a text entry or text
    /// area has the focus, as [`crate::acts_in_entry`] decides it
    /// ([`ShortcutProblem::FocusKey`], IA-18b), so that the key acts from
    /// the field it leaves; and for a key already another action's, item
    /// command's, standard command's or focus shortcut's on this screen
    /// ([`ShortcutProblem::Duplicate`], IA-12). A private view refuses a
    /// document with one ([`crate::OnScreenError::ShortcutInPrivateView`],
    /// MK-04).
    pub fn with_focus_shortcut(
        mut self,
        widget: &str,
        shortcut: Shortcut,
    ) -> Result<Self, DocumentError> {
        let invalid = |problem| DocumentError::InvalidShortcut {
            widget: widget.to_owned(),
            problem,
        };
        let focusable = self.entries().into_iter().any(|entry| {
            entry.widget.id() == widget
                && matches!(
                    entry.widget,
                    Widget::TextEntry { .. }
                        | Widget::TextArea { .. }
                        | Widget::Tree { .. }
                        | Widget::Table { .. }
                        | Widget::Tiles { .. }
                )
        });
        if !focusable || self.focus_shortcut(widget).is_some() {
            return Err(invalid(ShortcutProblem::Target));
        }
        if self.has_secret_entry() {
            return Err(DocumentError::ShortcutWithSecretEntry);
        }
        let table = self
            .entries()
            .iter()
            .any(|entry| matches!(entry.widget, Widget::Table { .. }));
        if let Some(error) = shortcut_refusal(widget, &shortcut, Owner::Focus, table) {
            return Err(error);
        }
        // The core's own rule, so that the two cannot drift (IA-18b).
        if !crate::acts_in_entry(&shortcut) {
            return Err(invalid(ShortcutProblem::FocusKey));
        }
        self.check_new_shortcuts(widget, core::iter::once((&shortcut, Owner::Focus)))?;
        self.focus_shortcuts.push((widget.to_owned(), shortcut));
        Ok(self)
    }

    /// The focus shortcut of `widget`, if it has one (MUI-061 IA-18): what
    /// a renderer shows beside its label (IA-18g) and gives assistive
    /// technology as the widget's keyboard shortcut (IA-18h).
    pub fn focus_shortcut(&self, widget: &str) -> Option<Shortcut> {
        self.focus_shortcuts
            .iter()
            .find(|(id, _)| id == widget)
            .map(|(_, shortcut)| *shortcut)
    }

    /// The focus shortcuts, by widget ID, in the order given.
    pub fn focus_shortcuts(&self) -> &[(String, Shortcut)] {
        &self.focus_shortcuts
    }

    /// Declare which standard commands the tree, table or tiles `widget`
    /// of the body supports (MUI-068 SC-01), each at most once and enabled
    /// or not: each renderer gives them on its platform's keys (SC-05) and
    /// lists Copy, Cut and Paste in the widget's menu (SC-11). A renderer
    /// never performs one (SC-04). An empty list declares nothing.
    ///
    /// Refused ([`DocumentError::InvalidStandard`]) for a widget that is
    /// not a tree, table or tiles of the body, or whose standard commands
    /// were already declared; a command declared twice; Select all, which
    /// only a multiselectable widget may declare, and no widget is until
    /// MUI-069. Refused on a document holding a secret entry
    /// ([`DocumentError::CommandWithSecretEntry`], SC-02), and for a
    /// shortcut as [`Self::with_item_commands`] refuses one, except that a
    /// CUA clipboard key is accepted as its own command's: Shift+Insert for
    /// Paste and Primary+Insert for Copy (MK-10a).
    pub fn with_standard_commands(
        mut self,
        widget: &str,
        declarations: Vec<StandardDecl>,
    ) -> Result<Self, DocumentError> {
        let invalid = |problem| DocumentError::InvalidStandard {
            widget: widget.to_owned(),
            problem,
        };
        if !self.is_commandable(widget) {
            return Err(invalid(StandardProblem::Widget));
        }
        if self.standard_commands.iter().any(|(id, _)| id == widget) {
            return Err(invalid(StandardProblem::Repeated));
        }
        if declarations.is_empty() {
            return Ok(self);
        }
        if self.has_secret_entry() {
            return Err(DocumentError::CommandWithSecretEntry);
        }
        for (index, declared) in declarations.iter().enumerate() {
            if declarations[..index]
                .iter()
                .any(|other| other.command == declared.command)
            {
                return Err(invalid(StandardProblem::Duplicate));
            }
            // MUI-069 allows it on a multiselectable widget.
            if declared.command == StandardCommand::SelectAll {
                return Err(invalid(StandardProblem::SelectAll));
            }
        }
        self.check_new_shortcuts(
            widget,
            declarations.iter().filter_map(|declared| {
                let shortcut = declared.shortcut.as_ref()?;
                Some((shortcut, Owner::Standard(declared.command)))
            }),
        )?;
        self.standard_commands
            .push((widget.to_owned(), declarations));
        Ok(self)
    }

    /// The standard commands `widget` declares, in the order declared;
    /// empty when none are.
    pub fn standard_commands(&self, widget: &str) -> &[StandardDecl] {
        self.standard_commands
            .iter()
            .find(|(id, _)| id == widget)
            .map(|(_, declarations)| declarations.as_slice())
            .unwrap_or(&[])
    }

    /// The declaration of `command` by `widget`, if it declares it.
    pub fn standard_command(
        &self,
        widget: &str,
        command: StandardCommand,
    ) -> Option<&StandardDecl> {
        self.standard_commands(widget)
            .iter()
            .find(|declared| declared.command == command)
    }

    /// Every widget's standard commands, in the order declared.
    pub fn standard_command_marks(&self) -> &[(String, Vec<StandardDecl>)] {
        &self.standard_commands
    }

    /// Whether `widget` is a tree, table or tiles of the body.
    pub(crate) fn is_commandable(&self, widget: &str) -> bool {
        self.entries()
            .into_iter()
            .any(|entry| commandable(entry.widget) && entry.widget.id() == widget)
    }

    /// Check shortcuts about to be declared for `widget` (a tree, table or
    /// tiles, or an action), each with what it is declared for: each valid
    /// (MK-07, MK-08, MK-07c-5), not reserved (IA-11, MK-10, MK-10a), and
    /// none already declared on this screen, nor twice among them (IA-12).
    fn check_new_shortcuts<'a>(
        &self,
        widget: &str,
        new: impl Iterator<Item = (&'a Shortcut, Owner)>,
    ) -> Result<(), DocumentError> {
        let table = self
            .entries()
            .iter()
            .any(|entry| matches!(entry.widget, Widget::Table { .. }));
        let mut seen: Vec<Shortcut> = self.declared_shortcuts().collect();
        for (shortcut, owner) in new {
            if let Some(error) = shortcut_refusal(widget, shortcut, owner, table) {
                return Err(error);
            }
            if seen.contains(shortcut) {
                return Err(DocumentError::InvalidShortcut {
                    widget: widget.to_owned(),
                    problem: ShortcutProblem::Duplicate,
                });
            }
            seen.push(*shortcut);
        }
        Ok(())
    }

    /// Every shortcut this document declares: of item commands, actions,
    /// standard commands and focus shortcuts (IA-12, IA-18a).
    fn declared_shortcuts(&self) -> impl Iterator<Item = Shortcut> + '_ {
        let commands = self
            .item_commands
            .iter()
            .flat_map(|(_, commands)| commands.iter().filter_map(|command| command.shortcut));
        let standard = self.standard_commands.iter().flat_map(|(_, declarations)| {
            declarations.iter().filter_map(|declared| declared.shortcut)
        });
        let actions = self.shortcuts.iter().map(|(_, shortcut)| *shortcut);
        let focus = self.focus_shortcuts.iter().map(|(_, shortcut)| *shortcut);
        commands.chain(actions).chain(standard).chain(focus)
    }

    /// Set the screen's base direction (MUI-057, UT-03): the direction of
    /// its layout, and of each text field without a strong character
    /// ([`Self::text_direction`]). Without it, the base direction is
    /// [`Direction::Ltr`].
    pub fn with_dir(mut self, dir: Direction) -> Self {
        self.dir = Some(dir);
        self
    }

    /// The base direction the document sets, if any.
    pub fn dir(&self) -> Option<Direction> {
        self.dir
    }

    /// The screen's base direction: the one set, else [`Direction::Ltr`].
    pub fn base_direction(&self) -> Direction {
        self.dir.unwrap_or_default()
    }

    /// The direction of one text field of this screen, by the first-strong
    /// rule within the field, else the base direction
    /// ([`crate::text_direction`], UT-05).
    pub fn text_direction(&self, text: &str) -> Direction {
        crate::text_direction(text, self.base_direction())
    }

    /// Set the screen's language (MUI-057, UT-04), a BCP 47 tag such as
    /// `ar`, `he-IL` or `zh-Hant-TW`, for shaping, hyphenation and speech.
    /// Only its syntax is checked: subtags of 1 to 8 ASCII letters or
    /// digits, the first of letters, joined by hyphens, at most
    /// [`crate::MAX_LANG_BYTES`] in all; else [`DocumentError::InvalidLang`].
    /// Without it, renderers use their own default.
    pub fn with_lang(mut self, lang: &str) -> Result<Self, DocumentError> {
        if !valid_lang(lang) {
            return Err(DocumentError::InvalidLang);
        }
        self.lang = Some(lang.to_owned());
        Ok(self)
    }

    /// The screen's language, if the document sets one.
    pub fn lang(&self) -> Option<&str> {
        self.lang.as_deref()
    }

    /// Mark the widget `widget` of the body or the footer as literal
    /// (MUI-057, UT-13):
    /// every renderer shows the bidirectional formatting characters and
    /// controls of its text visibly, as [`crate::escape_untrusted`] writes
    /// them, and never applies them. A host marks the text that names the
    /// object of a destructive or irreversible confirmation, such as a
    /// disk's model and serial given by the device, so that an override
    /// cannot disguise it. Any widget of the body or the footer but a slot,
    /// such as a warning pinned in the footer; for a tree or table, every
    /// header and cell. Marking a widget twice changes nothing.
    /// A renderer never guesses which text is literal.
    pub fn with_literal(mut self, widget: &str) -> Result<Self, DocumentError> {
        let named = |entry: Entry<'_>| {
            entry.widget.id() == widget && !matches!(entry.widget, Widget::Slot { .. })
        };
        if !(self.entries().into_iter().any(named) || self.footer_entries().into_iter().any(named))
        {
            return Err(DocumentError::LiteralWidget {
                widget: widget.to_owned(),
            });
        }
        if !self.literal.iter().any(|id| id == widget) {
            self.literal.push(widget.to_owned());
        }
        Ok(self)
    }

    /// Whether the widget `widget` is marked literal as a whole.
    pub fn is_literal(&self, widget: &str) -> bool {
        self.literal.iter().any(|id| id == widget)
    }

    /// The widgets marked literal as a whole, in the order marked.
    pub fn literals(&self) -> &[String] {
        &self.literal
    }

    /// Mark column `column` of the tree or table `widget` of the body as
    /// literal (MUI-057, UT-13): its cells are shown as for
    /// [`Self::with_literal`]. Marking a column twice changes nothing.
    pub fn with_literal_column(
        mut self,
        widget: &str,
        column: usize,
    ) -> Result<Self, DocumentError> {
        if !self.has_column(widget, column) {
            return Err(DocumentError::LiteralColumn {
                widget: widget.to_owned(),
                column,
            });
        }
        if !is_marked(&self.literal_columns, widget, column) {
            self.literal_columns.push((widget.to_owned(), column));
        }
        Ok(self)
    }

    /// Whether the cells of column `column` of the tree or table `widget`
    /// are literal: the column is marked, or the whole widget is.
    pub fn is_literal_column(&self, widget: &str, column: usize) -> bool {
        self.is_literal(widget) || is_marked(&self.literal_columns, widget, column)
    }

    /// The columns marked literal, in the order marked; a widget marked as
    /// a whole is in [`Self::literals`] instead.
    pub fn literal_columns(&self) -> &[(String, usize)] {
        &self.literal_columns
    }

    /// Whether `widget` is a tree or table of the body with column `column`.
    fn has_column(&self, widget: &str, column: usize) -> bool {
        self.entries()
            .into_iter()
            .find_map(|entry| match entry.widget {
                Widget::Tree { id, columns, .. } | Widget::Table { id, columns, .. }
                    if id == widget =>
                {
                    Some(columns.len())
                }
                _ => None,
            })
            .is_some_and(|count| column < count)
    }

    /// Mark this document as revision `revision` of a screen that changes
    /// while shown (MUI-027); the screen ID stays the same.
    pub fn with_revision(mut self, revision: u64) -> Self {
        self.revision = Some(revision);
        self
    }

    /// The revision, for a document that changes while shown.
    pub fn revision(&self) -> Option<u64> {
        self.revision
    }

    /// Check that `next` may follow this document on the same screen: its
    /// revision must increase (MUI-027), so that two different documents
    /// never share one; the same document may be sent again. A screen may
    /// start changing (no revision, then one) but not stop: dropping the
    /// revision would let intents made on any revision through. Another
    /// screen starts afresh.
    pub fn check_next_revision(&self, next: &Document) -> Result<(), DocumentError> {
        if self.screen_id != next.screen_id {
            return Ok(());
        }
        match (self.revision, next.revision) {
            (Some(_), None) => Err(DocumentError::RevisionBackwards),
            (Some(current), Some(following))
                if following < current || (following == current && self != next) =>
            {
                Err(DocumentError::RevisionBackwards)
            }
            _ => Ok(()),
        }
    }

    /// Add content that renderers keep visible below the body, such as an
    /// input line, refused-answer feedback or key hints. IDs stay unique
    /// across the whole document; choices are not allowed in the footer.
    pub fn with_footer(mut self, footer: Vec<Widget>) -> Result<Self, DocumentError> {
        let mut pending: Vec<&Widget> = footer.iter().collect();
        // A text entry is the footer's only entry, text or secret
        // (MUI-048); secret entries alone keep their rule (MUI-047).
        let (mut texts, mut secrets) = (0, 0);
        while let Some(node) = pending.pop() {
            match node {
                Widget::TextEntry { .. } => texts += 1,
                Widget::SecretEntry { .. } => secrets += 1,
                Widget::Choice(_) => return Err(DocumentError::ChoiceInFooter),
                Widget::Tree { .. } | Widget::Table { .. } | Widget::Tiles { .. } => {
                    return Err(DocumentError::CollectionInFooter)
                }
                Widget::Link { .. } | Widget::Filter { .. } | Widget::Pager { .. } => {
                    return Err(DocumentError::ControlInFooter)
                }
                Widget::Untrusted { .. } => return Err(DocumentError::UntrustedInFooter),
                Widget::Drawing { .. } => return Err(DocumentError::DrawingInFooter),
                Widget::Instrument { .. } => return Err(DocumentError::InstrumentInFooter),
                Widget::TextArea { .. } => return Err(DocumentError::AreaInFooter),
                Widget::Group { children, .. } => pending.extend(children.iter()),
                _ => {}
            }
        }
        if texts > 0 && texts + secrets > 1 {
            return Err(DocumentError::EntriesInFooter);
        }
        validate_ids(core::iter::once(&self.root).chain(footer.iter()))?;
        // A secret entry added after commands or shortcuts is refused as
        // one there before them is (MUI-068 MK-05, MK-05a).
        if secrets > 0 {
            if !self.item_commands.is_empty()
                || !self.standard_commands.is_empty()
                || !self.item_command_sets.is_empty()
            {
                return Err(DocumentError::CommandWithSecretEntry);
            }
            if !self.shortcuts.is_empty() || !self.focus_shortcuts.is_empty() {
                return Err(DocumentError::ShortcutWithSecretEntry);
            }
        }
        // The footer's rules above already refuse every tree, table and
        // pager; the mark is checked again so that it never depends on them
        // (MUI-072).
        if self.full_view {
            check_full_view(footer.iter())?;
        }
        self.footer = footer;
        // An initial focus in the footer replaced is gone (MUI-075 IF-07).
        self.check_initial_focus()?;
        Ok(self)
    }

    pub fn footer(&self) -> &[Widget] {
        &self.footer
    }

    /// Body nodes to display, in preorder. A group with an empty label is
    /// purely structural: it produces no row and adds no indentation.
    pub fn display_entries(&self) -> Vec<Entry<'_>> {
        display(core::slice::from_ref(&self.root))
    }

    /// Footer nodes to display, with the same rule as `display_entries`.
    pub fn footer_entries(&self) -> Vec<Entry<'_>> {
        display(&self.footer)
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The root widget of the body.
    pub fn root(&self) -> &Widget {
        &self.root
    }
    pub fn screen_id(&self) -> &str {
        &self.screen_id
    }

    /// Whether the body or the footer holds a [`Widget::SecretEntry`]: a
    /// speaking adapter keeps key, character and word echo off while such
    /// a document is on screen (MUI-047, UI-012).
    pub fn has_secret_entry(&self) -> bool {
        let mut pending: Vec<&Widget> = core::iter::once(&self.root)
            .chain(self.footer.iter())
            .collect();
        while let Some(widget) = pending.pop() {
            match widget {
                Widget::SecretEntry { .. } => return true,
                Widget::Group { children, .. } => pending.extend(children.iter()),
                _ => {}
            }
        }
        false
    }

    /// Whether the body holds a [`Widget::Drawing`] (MUI-055).
    pub fn has_drawing(&self) -> bool {
        self.entries()
            .iter()
            .any(|entry| matches!(entry.widget, Widget::Drawing { .. }))
    }

    /// Whether the body or the footer holds a [`Widget::TextEntry`]
    /// (MUI-048).
    pub fn has_entry(&self) -> bool {
        self.entries()
            .into_iter()
            .chain(self.footer_entries())
            .any(|entry| matches!(entry.widget, Widget::TextEntry { .. }))
    }

    /// Whether the body holds a [`Widget::TextArea`] (MUI-059).
    pub fn has_text_area(&self) -> bool {
        self.entries()
            .iter()
            .any(|entry| matches!(entry.widget, Widget::TextArea { .. }))
    }

    /// Whether the body holds a [`Widget::Instrument`] (MUI-056).
    pub fn has_instrument(&self) -> bool {
        self.entries()
            .iter()
            .any(|entry| matches!(entry.widget, Widget::Instrument { .. }))
    }

    /// Visit every node in document order without depending on a UI toolkit.
    pub fn entries(&self) -> Vec<Entry<'_>> {
        let mut result = Vec::new();
        let mut pending = vec![(&self.root, 0)];
        while let Some((widget, depth)) = pending.pop() {
            result.push(Entry { depth, widget });
            if let Widget::Group { children, .. } = widget {
                pending.extend(children.iter().rev().map(|child| (child, depth + 1)));
            }
        }
        result
    }

    /// Project the document's choices to the existing selection interaction.
    pub fn choice_screen(&self) -> Screen {
        Screen {
            id: self.screen_id.clone(),
            title: self.title.clone(),
            choices: self
                .entries()
                .into_iter()
                .filter_map(|entry| match entry.widget {
                    Widget::Choice(choice) => Some(choice.clone()),
                    Widget::Group { .. }
                    | Widget::Text { .. }
                    | Widget::Muted { .. }
                    | Widget::Warning { .. }
                    | Widget::Field { .. }
                    | Widget::Check { .. }
                    | Widget::Progress { .. }
                    | Widget::Step { .. }
                    | Widget::Elapsed { .. }
                    | Widget::Tree { .. }
                    | Widget::Table { .. }
                    | Widget::Tiles { .. }
                    | Widget::Link { .. }
                    | Widget::Status { .. }
                    | Widget::Filter { .. }
                    | Widget::Pager { .. }
                    | Widget::Untrusted { .. }
                    | Widget::SecretEntry { .. }
                    | Widget::Drawing { .. }
                    | Widget::Instrument { .. }
                    | Widget::TextEntry { .. }
                    | Widget::TextArea { .. }
                    | Widget::Slot { .. } => None,
                })
                .collect(),
        }
    }
}

/// The refusals of the full-view mark (MUI-072, FV-05, FV-05a) over
/// `roots` and their descendants, in document order.
fn check_full_view<'a>(roots: impl Iterator<Item = &'a Widget>) -> Result<(), DocumentError> {
    let mut pending: Vec<&Widget> = roots.collect();
    pending.reverse();
    while let Some(widget) = pending.pop() {
        if windowed(widget) {
            return Err(DocumentError::FullViewWindow {
                widget: widget.id().to_owned(),
            });
        }
        match widget {
            Widget::Pager { id, .. } => {
                return Err(DocumentError::FullViewPager { widget: id.clone() })
            }
            Widget::Group { children, .. } => pending.extend(children.iter().rev()),
            _ => {}
        }
    }
    Ok(())
}

/// Whether `widget` is a tree or table whose window holds fewer rows than
/// its total (MUI-026): its other rows are not in the document.
fn windowed(widget: &Widget) -> bool {
    let (held, window) = match widget {
        Widget::Tree { rows, window, .. } => (rows.len(), window),
        Widget::Table { rows, window, .. } => (rows.len(), window),
        _ => return false,
    };
    window
        .as_ref()
        .is_some_and(|window| (held as u64) < window.total)
}

/// Whether `marks` holds column `column` of `widget`.
fn is_marked(marks: &[(String, usize)], widget: &str, column: usize) -> bool {
    marks
        .iter()
        .any(|(id, marked)| id == widget && *marked == column)
}

fn validate_ids<'a>(roots: impl Iterator<Item = &'a Widget>) -> Result<(), DocumentError> {
    let mut ids = BTreeSet::new();
    let mut collections = BTreeSet::new();
    let mut tiles = Vec::new();
    let mut controls = Vec::new();
    let mut points = 0;
    let mut totals = Totals::default();
    let mut pending: Vec<&Widget> = roots.collect();
    while let Some(node) = pending.pop() {
        if node.id().is_empty() {
            return Err(DocumentError::EmptyWidgetId);
        }
        if !ids.insert(node.id()) {
            return Err(DocumentError::DuplicateWidgetId);
        }
        let invalid =
            |(problem, item): (CollectionProblem, String)| DocumentError::InvalidCollection {
                widget: node.id().to_owned(),
                item,
                problem,
            };
        match node {
            Widget::Group { children, .. } => pending.extend(children.iter()),
            Widget::Tree {
                columns,
                rows,
                window,
                ancestors,
                focused,
                ..
            } => {
                check_tree(columns, rows, window.as_ref(), ancestors).map_err(invalid)?;
                check_focused(focused.as_deref(), rows.iter().map(|row| row.id.as_str()))
                    .map_err(invalid)?;
                collections.insert(node.id());
            }
            Widget::Table {
                columns,
                sort,
                rows,
                window,
                focused,
                ..
            } => {
                check_table(columns, sort.as_ref(), rows, window.as_ref()).map_err(invalid)?;
                check_focused(focused.as_deref(), rows.iter().map(|row| row.id.as_str()))
                    .map_err(invalid)?;
                collections.insert(node.id());
            }
            Widget::Tiles {
                tiles: list,
                selected,
                equivalent,
                ..
            } => {
                check_tiles(list, selected.as_deref()).map_err(invalid)?;
                tiles.push((node.id(), equivalent.as_str()));
            }
            Widget::Link { id, target, .. } => {
                if !valid_link(target) {
                    return Err(DocumentError::InvalidLink { widget: id.clone() });
                }
            }
            Widget::Filter {
                id,
                applies_to,
                options,
                selected,
                ..
            } => {
                let mut seen = BTreeSet::new();
                for option in options {
                    if option.id.is_empty()
                        || option.id.len() > ITEM_ID_BYTES
                        || !seen.insert(option.id.as_str())
                    {
                        return Err(DocumentError::InvalidControl {
                            widget: id.clone(),
                            problem: ControlProblem::OptionId,
                        });
                    }
                }
                if selected
                    .as_ref()
                    .is_some_and(|chosen| !seen.contains(chosen.as_str()))
                {
                    return Err(DocumentError::InvalidControl {
                        widget: id.clone(),
                        problem: ControlProblem::Selection,
                    });
                }
                controls.push((id.as_str(), applies_to.as_str()));
            }
            Widget::Pager { id, applies_to, .. } => {
                controls.push((id.as_str(), applies_to.as_str()))
            }
            Widget::Drawing {
                id,
                name,
                text,
                strokes,
            } => check_drawing(name, text, strokes, &mut points).map_err(|problem| {
                DocumentError::InvalidDrawing {
                    widget: id.clone(),
                    problem,
                }
            })?,
            Widget::Instrument {
                id,
                kind,
                name,
                text,
                display,
                ranges,
                traits,
            } => {
                let parts = Parts {
                    kind: *kind,
                    name,
                    text,
                    display: display.as_deref(),
                    ranges,
                    traits,
                };
                check_instrument(&parts, &mut totals).map_err(|problem| {
                    DocumentError::InvalidInstrument {
                        widget: id.clone(),
                        problem,
                    }
                })?
            }
            Widget::TextEntry {
                id,
                label,
                value,
                caret,
                max_length,
                error,
                ..
            } => check_entry(label, value, *caret, *max_length, error.as_deref()).map_err(
                |problem| DocumentError::InvalidEntry {
                    widget: id.clone(),
                    problem,
                },
            )?,
            Widget::TextArea {
                id,
                label,
                value,
                caret,
                anchor,
                max_length,
                max_lines,
                error,
                marks,
                ..
            } => check_area(
                label,
                value,
                *caret,
                *anchor,
                *max_length,
                *max_lines,
                error.as_deref(),
                marks,
            )
            .map_err(|problem| DocumentError::InvalidArea {
                widget: id.clone(),
                problem,
            })?,
            _ => {}
        }
    }
    // A filter or pager acts on a list of the same document.
    for (widget, applies_to) in controls {
        if !collections.contains(applies_to) {
            return Err(DocumentError::InvalidControl {
                widget: widget.to_owned(),
                problem: ControlProblem::AppliesTo,
            });
        }
    }
    // A treemap is never the only way to reach its items (MUI-028).
    for (widget, equivalent) in tiles {
        if !collections.contains(equivalent) {
            return Err(DocumentError::InvalidCollection {
                widget: widget.to_owned(),
                item: String::new(),
                problem: CollectionProblem::Equivalent,
            });
        }
    }
    Ok(())
}

/// A route: not empty, at most [`LINK_BYTES`], no whitespace, `<`, `>`, or
/// character untrusted text escapes (controls, format and bidirectional
/// characters), so that `label <route>` reads as one link (manyui-app's
/// `Route` checks more). A URL: `http://` or
/// `https://`, printable ASCII without a backslash, a non-empty authority with no
/// `@`, at most [`LINK_BYTES`].
fn valid_link(target: &LinkTarget) -> bool {
    match target {
        LinkTarget::Route(route) => {
            !route.is_empty()
                && route.len() <= LINK_BYTES
                && !route.chars().any(|c| {
                    c.is_whitespace() || matches!(c, '<' | '>') || crate::is_escaped_in_untrusted(c)
                })
        }
        LinkTarget::External(url) => {
            let Some(rest) = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
            else {
                return false;
            };
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            url.len() <= LINK_BYTES
                && url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
                && !authority.is_empty()
                && !authority.contains('@')
        }
    }
}

fn display(roots: &[Widget]) -> Vec<Entry<'_>> {
    let mut result = Vec::new();
    let mut pending: Vec<(&Widget, usize)> = roots.iter().rev().map(|w| (w, 0)).collect();
    while let Some((widget, depth)) = pending.pop() {
        let mut child_depth = depth;
        if let Widget::Group {
            label, children, ..
        } = widget
        {
            if !label.is_empty() {
                result.push(Entry { depth, widget });
                child_depth += 1;
            }
            pending.extend(children.iter().rev().map(|child| (child, child_depth)));
        } else {
            result.push(Entry { depth, widget });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, Interaction, Select};

    #[test]
    fn ok_and_back_are_off_by_default_and_shown_only_when_set() {
        let root = Widget::Text {
            id: "t".into(),
            text: "Text".into(),
        };
        let plain = Document::new("s".into(), "T".into(), root).unwrap();
        assert!(!plain.has_ok() && !plain.has_back());
        let debug = format!("{plain:?}");
        assert!(!debug.contains("ok") && !debug.contains("back"));
        let both = plain.clone().with_ok().with_back();
        assert!(both.has_ok() && both.has_back());
        assert_ne!(both, plain);
        assert!(format!("{both:?}").contains("back: true"));
        let ok = plain.with_ok();
        assert!(ok.has_ok() && !ok.has_back());
    }

    #[test]
    fn only_choices_of_the_body_are_actions_and_none_by_default() {
        let choice = |id: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: id.into(),
                enabled: true,
            })
        };
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![
                Widget::Text {
                    id: "t".into(),
                    text: "Text".into(),
                },
                choice("fr"),
                choice("en"),
                choice("back"),
            ],
        };
        let plain = Document::new("s".into(), "T".into(), root).unwrap();
        assert!(plain.actions().is_empty());
        assert!(!plain.is_action("back"));
        assert!(!format!("{plain:?}").contains("actions"));
        let marked = plain.clone().with_action("back").unwrap();
        assert!(marked.is_action("back"));
        assert!(!marked.is_action("fr"));
        assert_eq!(marked.actions(), ["back".to_owned()]);
        assert_eq!(marked.clone().with_action("back").unwrap(), marked);
        assert_ne!(marked, plain);
        assert!(format!("{marked:?}").contains("actions"));
        assert_eq!(
            plain.clone().with_action("t"),
            Err(DocumentError::ActionNotChoice { widget: "t".into() })
        );
        assert_eq!(
            plain.with_action("nothing"),
            Err(DocumentError::ActionNotChoice {
                widget: "nothing".into()
            })
        );
    }

    #[test]
    fn unlabelled_groups_are_structural_and_footer_excludes_choices() {
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![
                Widget::Text {
                    id: "t".into(),
                    text: "Text".into(),
                },
                Widget::Group {
                    id: "list".into(),
                    label: String::new(),
                    children: vec![Widget::Choice(Choice {
                        id: "a".into(),
                        label: "A".into(),
                        enabled: true,
                    })],
                },
                Widget::Group {
                    id: "named".into(),
                    label: "Named".into(),
                    children: vec![Widget::Text {
                        id: "n".into(),
                        text: "Inner".into(),
                    }],
                },
            ],
        };
        let doc = Document::new("s".into(), "T".into(), root).unwrap();
        let shown: Vec<_> = doc
            .display_entries()
            .iter()
            .map(|e| (e.depth, e.widget.id()))
            .collect();
        assert_eq!(shown, [(0, "t"), (0, "a"), (0, "named"), (1, "n")]);
        let hint = Widget::Text {
            id: "hint".into(),
            text: "Enter: confirm".into(),
        };
        let doc = doc.with_footer(vec![hint.clone()]).unwrap();
        assert_eq!(doc.footer_entries().len(), 1);
        assert_eq!(doc.choice_screen().choices.len(), 1);
        assert_eq!(
            doc.clone().with_footer(vec![Widget::Text {
                id: "t".into(),
                text: "dup".into()
            }]),
            Err(DocumentError::DuplicateWidgetId)
        );
        assert_eq!(
            doc.with_footer(vec![Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![Widget::Choice(Choice {
                    id: "c".into(),
                    label: "C".into(),
                    enabled: true,
                })],
            }]),
            Err(DocumentError::ChoiceInFooter)
        );
    }

    fn tree() -> Widget {
        Widget::Group {
            id: "root".into(),
            label: "Actions".into(),
            children: vec![
                Widget::Text {
                    id: "description".into(),
                    text: "Read only".into(),
                },
                Widget::Group {
                    id: "nested".into(),
                    label: "Options".into(),
                    children: vec![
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
            ],
        }
    }

    #[test]
    fn ordered_tree_projects_only_choices_and_preserves_validation() {
        let document = Document::new("instance-1".into(), "Choose".into(), tree()).unwrap();
        let entries = document.entries();
        let ids: Vec<_> = entries.iter().map(|e| (e.depth, e.widget.id())).collect();
        assert_eq!(
            ids,
            [
                (0, "root"),
                (1, "description"),
                (1, "nested"),
                (2, "a"),
                (2, "b")
            ]
        );
        let mut interaction = Interaction::new(document.choice_screen()).unwrap();
        assert_eq!(
            interaction.select(&Select {
                screen_id: "instance-1".into(),
                choice_id: "description".into()
            }),
            Err(Error::UnknownChoice)
        );
        assert_eq!(
            interaction.select(&Select {
                screen_id: "instance-1".into(),
                choice_id: "b".into()
            }),
            Err(Error::DisabledChoice)
        );
        assert_eq!(
            interaction.select(&Select {
                screen_id: "old".into(),
                choice_id: "a".into()
            }),
            Err(Error::StaleScreen)
        );
        assert_eq!(
            interaction
                .select(&Select {
                    screen_id: "instance-1".into(),
                    choice_id: "a".into()
                })
                .unwrap()
                .choice_id,
            "a"
        );
    }

    #[test]
    fn rejects_empty_and_duplicate_ids_across_widget_kinds() {
        let duplicate = Widget::Group {
            id: "same".into(),
            label: "Group".into(),
            children: vec![Widget::Text {
                id: "same".into(),
                text: "Text".into(),
            }],
        };
        assert_eq!(
            Document::new("screen".into(), "Title".into(), duplicate),
            Err(DocumentError::DuplicateWidgetId)
        );
        let empty = Widget::Text {
            id: String::new(),
            text: "Text".into(),
        };
        assert_eq!(
            Document::new("screen".into(), "Title".into(), empty),
            Err(DocumentError::EmptyWidgetId)
        );
        assert_eq!(
            Document::new(String::new(), "Title".into(), tree()),
            Err(DocumentError::EmptyScreenId)
        );
    }

    #[test]
    fn informational_nodes_never_become_choices() {
        let doc = Document::new(
            "screen".into(),
            "Info".into(),
            Widget::Group {
                id: "root".into(),
                label: "Info".into(),
                children: vec![
                    Widget::Field {
                        id: "version".into(),
                        label: "Version".into(),
                        value: FieldValue::Unknown,
                    },
                    Widget::Check {
                        id: "verify".into(),
                        label: "Verify".into(),
                        state: CheckState::Skipped,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(doc.choice_screen().choices.len(), 0);
        let mut interaction = Interaction::new(doc.choice_screen()).unwrap();
        assert_eq!(
            interaction.select(&Select {
                screen_id: "screen".into(),
                choice_id: "verify".into()
            }),
            Err(Error::UnknownChoice)
        );
    }
}

#[cfg(test)]
mod console_widgets {
    use super::*;
    use crate::{IntentError, ItemAction, ItemIntent};

    fn table() -> Widget {
        Widget::Table {
            id: "events".into(),
            columns: vec![Column {
                header: "Message".into(),
                align: crate::Align::Start,
            }],
            sort: None,
            rows: vec![TableRow {
                id: "e1".into(),
                cells: vec!["x".into()],
            }],
            window: None,
            focused: None,
        }
    }

    fn page() -> Document {
        let root = Widget::Group {
            id: "page".into(),
            label: String::new(),
            children: vec![
                Widget::Link {
                    id: "back".into(),
                    label: "Nodes".into(),
                    target: LinkTarget::Route("nodes".into()),
                },
                Widget::Link {
                    id: "out".into(),
                    label: "Docs".into(),
                    target: LinkTarget::External("https://example.org/".into()),
                },
                Widget::Filter {
                    id: "kind".into(),
                    applies_to: "events".into(),
                    label: "Kind".into(),
                    options: vec![FilterOption {
                        id: "drain".into(),
                        label: "Drain".into(),
                    }],
                    selected: None,
                },
                table(),
                Widget::Pager {
                    id: "pages".into(),
                    applies_to: "events".into(),
                    label: "1 to 50".into(),
                    previous: false,
                    next: true,
                },
            ],
        };
        Document::new("s".into(), "T".into(), root)
            .unwrap()
            .with_revision(1)
    }

    fn intent(widget: &str, action: ItemAction) -> ItemIntent {
        ItemIntent {
            screen_id: "s".into(),
            revision: Some(1),
            widget: widget.into(),
            action,
        }
    }

    #[test]
    fn intents_on_links_filters_and_pagers_are_checked() {
        let doc = page();
        let check = |widget: &str, action| doc.check_item_intent(&intent(widget, action));
        assert_eq!(check("back", ItemAction::Follow), Ok(()));
        assert_eq!(
            check("out", ItemAction::Follow),
            Err(IntentError::UnsupportedAction)
        );
        assert_eq!(check("kind", ItemAction::Filter("drain".into())), Ok(()));
        assert_eq!(
            check("kind", ItemAction::Filter("power".into())),
            Err(IntentError::UnknownItem)
        );
        assert_eq!(check("pages", ItemAction::Page(PageStep::Next)), Ok(()));
        assert_eq!(
            check("pages", ItemAction::Page(PageStep::Previous)),
            Err(IntentError::UnsupportedAction)
        );
        assert_eq!(
            check("events", ItemAction::Follow),
            Err(IntentError::UnsupportedAction)
        );
        assert_eq!(
            check("kind", ItemAction::Page(PageStep::Next)),
            Err(IntentError::UnsupportedAction)
        );
    }

    #[test]
    fn untrusted_columns_are_document_state_shown_only_when_present() {
        let plain = Document::new("s".into(), "T".into(), table()).unwrap();
        let debug = format!("{plain:?}");
        assert!(!debug.contains("untrusted"), "{debug}");
        let marked = plain.clone().with_untrusted_column("events", 0).unwrap();
        assert!(marked.is_untrusted_column("events", 0));
        assert!(!plain.is_untrusted_column("events", 0));
        assert_ne!(marked, plain);
        assert!(format!("{marked:?}").ends_with(r#"untrusted: [("events", 0)] }"#));
        assert_eq!(
            marked.clone().with_untrusted_column("events", 0).unwrap(),
            marked
        );
        assert_eq!(
            plain.clone().with_untrusted_column("events", 1),
            Err(DocumentError::UntrustedColumn {
                widget: "events".into(),
                column: 1
            })
        );
        assert!(plain.with_untrusted_column("nothing", 0).is_err());
    }

    #[test]
    fn the_footer_holds_no_control_and_no_untrusted_text() {
        let doc = Document::new("s".into(), "T".into(), table()).unwrap();
        let footer = |widget: Widget| doc.clone().with_footer(vec![widget]);
        assert_eq!(
            footer(Widget::Untrusted {
                id: "u".into(),
                label: "Note".into(),
                lines: vec!["Enter: confirm".into()],
            }),
            Err(DocumentError::UntrustedInFooter)
        );
        assert_eq!(
            footer(Widget::Link {
                id: "l".into(),
                label: "L".into(),
                target: LinkTarget::Route("x".into()),
            }),
            Err(DocumentError::ControlInFooter)
        );
        assert!(footer(Widget::Status {
            id: "st".into(),
            label: "Stream".into(),
            value: "live".into(),
            tone: StatusTone::Positive,
        })
        .is_ok());
    }

    #[test]
    fn a_route_reads_as_one_link() {
        let valid = |route: &str| valid_link(&LinkTarget::Route(route.into()));
        assert!(valid("nodes/n1?since=3"));
        assert!(valid("nœuds/é"));
        for bad in [
            "",
            "x> (critical)",
            "a b",
            "a<b",
            "a\u{200B}b",
            "a\u{2028}b",
            "a\u{1B}",
        ] {
            assert!(!valid(bad), "{bad:?}");
        }
    }

    #[test]
    fn external_links_are_plain_ascii_without_userinfo() {
        let valid = |url: &str| valid_link(&LinkTarget::External(url.into()));
        assert!(valid("https://example.org"));
        assert!(valid("http://xn--exmple-cua.org/a?b=c@d#e"));
        for bad in [
            "https://good.example@evil.example",
            "https://user:pw@example.org/",
            "ftp://example.org",
            "HTTPS://example.org",
            "https:///path",
            "https://exämple.org",
            "https://example.org/a b",
            "https://example.org/\u{7}",
        ] {
            assert!(!valid(bad), "{bad}");
        }
        assert!(!valid(&format!(
            "https://example.org/{}",
            "a".repeat(LINK_BYTES)
        )));
    }

    #[test]
    fn status_text_keeps_the_tone_without_colour() {
        let labels = Labels::english();
        assert_eq!(
            status_text("Phase", "Draining", StatusTone::Caution, &labels),
            "Phase: Draining (caution)"
        );
        assert_eq!(
            status_text("Phase", "Ready", StatusTone::Positive, &labels),
            "Phase: Ready"
        );
    }
}

#[cfg(test)]
mod separator_tests {
    use super::*;

    #[test]
    fn english_keeps_the_colon_and_the_old_functions_agree() {
        let labels = Labels::english();
        assert_eq!(labels.separator, ": ");
        let options = [FilterOption {
            id: "all".into(),
            label: "All".into(),
        }];
        assert_eq!(
            secret_entry_text_with(&labels, "Passphrase", Some(SecretRepeat::First), 2, true),
            secret_entry_text("Passphrase", Some(SecretRepeat::First), 2, true)
        );
        assert_eq!(
            filter_text_with(&labels, "Show", &options, Some("all")),
            filter_text("Show", &options, Some("all"))
        );
        assert_eq!(
            elapsed_text_with(&labels, "Time", 65, true, 1),
            elapsed_text("Time", 65, true, 1)
        );
    }

    #[test]
    fn a_french_separator_is_used_wherever_a_label_meets_its_value() {
        let labels = Labels {
            separator: "\u{202F}: ",
            ..Labels::english()
        };
        let options = [FilterOption {
            id: "all".into(),
            label: "Tous".into(),
        }];
        assert_eq!(
            status_text("Phase", "Prête", StatusTone::Caution, &labels),
            "Phase\u{202F}: Prête (caution)"
        );
        assert_eq!(
            secret_entry_text_with(&labels, "Phrase", Some(SecretRepeat::Second), 2, true),
            "Phrase (2/2)\u{202F}: **_"
        );
        // Without a label, no separator.
        assert_eq!(secret_entry_text_with(&labels, "", None, 2, false), "**");
        assert_eq!(
            filter_text_with(&labels, "Afficher", &options, None),
            "Afficher\u{202F}: [ ] Tous"
        );
        // The colon inside the time is not a separator.
        assert_eq!(
            elapsed_text_with(&labels, "Durée", 65, false, 0),
            "Durée\u{202F}: 1:05"
        );
    }
}

#[cfg(test)]
mod secret_entry_tests {
    use super::*;

    fn entry(id: &str, length: u32) -> Widget {
        Widget::SecretEntry {
            id: id.into(),
            label: "Passphrase".into(),
            repeat: Some(SecretRepeat::Second),
            length,
            cursor: true,
        }
    }

    #[test]
    fn text_is_installer_field_text() {
        assert_eq!(
            secret_entry_text("Passphrase", None, 4, false),
            "Passphrase: ****"
        );
        assert_eq!(
            secret_entry_text("Passphrase", Some(SecretRepeat::First), 3, true),
            "Passphrase (1/2): ***_"
        );
        assert_eq!(
            secret_entry_text("Passphrase", Some(SecretRepeat::Second), 0, true),
            "Passphrase (2/2): _"
        );
        // Without a label, neither the repeat nor `: `.
        assert_eq!(
            secret_entry_text("", Some(SecretRepeat::First), 2, true),
            "**_"
        );
        assert_eq!(secret_entry_text("", None, 0, false), "");
    }

    #[test]
    fn a_very_long_entry_is_drawn_bounded_with_a_mark() {
        let at = secret_entry_text("", None, SECRET_MASK_DRAWN, false);
        assert_eq!(at.len(), SECRET_MASK_DRAWN as usize);
        assert!(!at.contains('+'));
        let over = secret_entry_text("", None, u32::MAX, true);
        assert_eq!(over.len(), SECRET_MASK_DRAWN as usize + 2);
        assert!(over.ends_with("*+_"));
    }

    #[test]
    fn speech_says_label_place_role_and_state_never_the_mask() {
        let english = Labels::english();
        assert_eq!(
            secret_entry_spoken("Passphrase", Some(SecretRepeat::First), 0, &english),
            "Passphrase, 1 of 2, masked field, empty"
        );
        assert_eq!(
            secret_entry_spoken("Passphrase", Some(SecretRepeat::Second), 1, &english),
            "Passphrase, confirmation, masked field, 1 character"
        );
        assert_eq!(
            secret_entry_spoken("", None, 12, &english),
            "masked field, 12 characters"
        );
        let french = Labels {
            masked_field: "champ masqué",
            first_of_two: "1 sur 2",
            empty: "vide",
            characters: "caractères",
            ..Labels::english()
        };
        let spoken = secret_entry_spoken("Phrase secrète", Some(SecretRepeat::First), 4, &french);
        assert_eq!(
            spoken,
            "Phrase secrète, 1 sur 2, champ masqué, 4 caractères"
        );
        assert!(!spoken.contains('*') && !spoken.contains('_'));
    }

    #[test]
    fn has_secret_entry_in_body_footer_or_group() {
        let plain = Document::new(
            "s".into(),
            "T".into(),
            Widget::Text {
                id: "t".into(),
                text: "Passphrase: ****".into(),
            },
        )
        .unwrap();
        assert!(
            !plain.has_secret_entry(),
            "text that looks masked is not one"
        );
        let in_footer = plain.clone().with_footer(vec![entry("field", 4)]).unwrap();
        assert!(in_footer.has_secret_entry());
        let nested = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![Widget::Group {
                    id: "inner".into(),
                    label: "Disk".into(),
                    children: vec![entry("field", 0)],
                }],
            },
        )
        .unwrap();
        assert!(nested.has_secret_entry());
        assert!(nested.choice_screen().choices.is_empty(), "never a choice");
    }

    #[test]
    fn no_intent_reaches_a_secret_entry() {
        let doc = Document::new("s".into(), "T".into(), entry("field", 3)).unwrap();
        for action in [
            crate::ItemAction::Activate("field".into()),
            crate::ItemAction::Follow,
        ] {
            let intent = crate::ItemIntent {
                screen_id: "s".into(),
                revision: None,
                widget: "field".into(),
                action,
            };
            assert_eq!(
                doc.check_item_intent(&intent),
                Err(crate::IntentError::UnknownWidget)
            );
        }
    }

    #[test]
    fn ids_stay_unique() {
        let doc = Document::new("s".into(), "T".into(), entry("field", 1)).unwrap();
        assert_eq!(
            doc.with_footer(vec![entry("field", 2)]),
            Err(DocumentError::DuplicateWidgetId)
        );
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::*;
    use crate::{StrokePoint, MAX_DRAWING_POINTS};

    fn area(id: &str, strokes: Vec<Stroke>) -> Widget {
        Widget::Drawing {
            id: id.into(),
            name: "Test area".into(),
            text: "1 stroke".into(),
            strokes,
        }
    }

    fn line(points: usize) -> Stroke {
        Stroke {
            points: vec![
                StrokePoint {
                    x: 0.5,
                    y: 0.5,
                    width: 1.0,
                };
                points
            ],
        }
    }

    #[test]
    fn a_drawing_is_validated_and_never_a_choice() {
        let doc = Document::new("s".into(), "T".into(), area("pad", vec![line(2)])).unwrap();
        assert!(doc.has_drawing());
        assert!(doc.choice_screen().choices.is_empty());
        let intent = crate::ItemIntent {
            screen_id: "s".into(),
            revision: None,
            widget: "pad".into(),
            action: crate::ItemAction::Activate("pad".into()),
        };
        assert_eq!(
            doc.check_item_intent(&intent),
            Err(crate::IntentError::UnknownWidget)
        );
        assert_eq!(
            Document::new("s".into(), "T".into(), area("pad", vec![line(0)])),
            Err(DocumentError::InvalidDrawing {
                widget: "pad".into(),
                problem: DrawingProblem::EmptyStroke
            })
        );
    }

    #[test]
    fn the_point_limit_spans_the_document() {
        let half = MAX_DRAWING_POINTS / 2;
        let root = |extra: usize| Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                area("a", vec![line(half)]),
                area("b", vec![line(half + extra)]),
            ],
        };
        assert!(Document::new("s".into(), "T".into(), root(0)).is_ok());
        assert!(matches!(
            Document::new("s".into(), "T".into(), root(1)),
            Err(DocumentError::InvalidDrawing {
                problem: DrawingProblem::TooManyPoints,
                ..
            })
        ));
    }

    #[test]
    fn a_drawing_is_never_in_the_footer() {
        let doc = Document::new(
            "s".into(),
            "T".into(),
            Widget::Text {
                id: "t".into(),
                text: "x".into(),
            },
        )
        .unwrap();
        assert!(!doc.has_drawing());
        assert_eq!(
            doc.with_footer(vec![area("pad", Vec::new())]),
            Err(DocumentError::DrawingInFooter)
        );
    }
}

#[cfg(test)]
mod instrument_tests {
    use super::*;
    use crate::{NonFinite, RangeRole};

    fn gauge(id: &str, traits: Vec<(String, TraitValue)>) -> Widget {
        Widget::Instrument {
            id: id.into(),
            kind: InstrumentKind::Gauge,
            name: "Inlet pressure".into(),
            text: "4.2 bar, normal".into(),
            display: None,
            ranges: vec![Range {
                from: 8.0,
                to: 10.0,
                role: RangeRole::Alarm,
            }],
            traits,
        }
    }

    fn value(value: TraitValue) -> Vec<(String, TraitValue)> {
        vec![("value".into(), value)]
    }

    #[test]
    fn an_instrument_is_validated_and_never_a_choice() {
        let ok = gauge("p", value(TraitValue::Number(4.2)));
        let doc = Document::new("s".into(), "T".into(), ok).unwrap();
        assert!(doc.has_instrument());
        assert!(!doc.has_drawing());
        assert!(doc.choice_screen().choices.is_empty());
        let intent = crate::ItemIntent {
            screen_id: "s".into(),
            revision: None,
            widget: "p".into(),
            action: crate::ItemAction::Activate("p".into()),
        };
        assert_eq!(
            doc.check_item_intent(&intent),
            Err(crate::IntentError::UnknownWidget)
        );
        let nan = gauge("p", value(TraitValue::NonFinite(NonFinite::Nan)));
        assert_eq!(
            Document::new("s".into(), "T".into(), nan),
            Err(DocumentError::InvalidInstrument {
                widget: "p".into(),
                problem: InstrumentProblem::Display
            })
        );
    }

    #[test]
    fn the_number_limit_spans_the_document() {
        let markers = |count: usize| {
            vec![(
                "markers".to_owned(),
                TraitValue::Array(vec![TraitValue::Number(1.0); count]),
            )]
        };
        let tank = |id: &str, count: usize| Widget::Instrument {
            id: id.into(),
            kind: InstrumentKind::Tank,
            name: "Tank".into(),
            text: "Half full".into(),
            display: None,
            ranges: Vec::new(),
            traits: markers(count),
        };
        let root = |extra: usize| Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: (0..16)
                .map(|index| tank(&format!("t{index}"), crate::MAX_INSTRUMENT_ITEMS))
                .chain(core::iter::once(tank("last", extra)))
                .collect(),
        };
        assert!(Document::new("s".into(), "T".into(), root(0)).is_ok());
        assert!(matches!(
            Document::new("s".into(), "T".into(), root(1)),
            Err(DocumentError::InvalidInstrument {
                problem: InstrumentProblem::TooLarge,
                ..
            })
        ));
    }

    #[test]
    fn an_instrument_is_never_in_the_footer() {
        let doc = Document::new(
            "s".into(),
            "T".into(),
            Widget::Text {
                id: "t".into(),
                text: "x".into(),
            },
        )
        .unwrap();
        assert!(!doc.has_instrument());
        assert_eq!(
            doc.with_footer(vec![gauge("p", Vec::new())]),
            Err(DocumentError::InstrumentInFooter)
        );
    }

    #[test]
    fn debug_shortens_the_widget_id() {
        let error = DocumentError::InvalidInstrument {
            widget: "w".repeat(8192),
            problem: InstrumentProblem::Mode,
        };
        assert!(format!("{error:?}").len() < 400);
    }
}

#[cfg(test)]
mod unicode_text_tests {
    use super::*;
    use crate::{escape_controls, escape_untrusted, Align};

    fn text(id: &str, text: &str) -> Widget {
        Widget::Text {
            id: id.into(),
            text: text.into(),
        }
    }

    fn disks() -> Widget {
        Widget::Table {
            id: "disks".into(),
            columns: vec![
                Column {
                    header: "Model".into(),
                    align: Align::Start,
                },
                Column {
                    header: "Size".into(),
                    align: Align::End,
                },
            ],
            sort: None,
            rows: vec![TableRow {
                id: "sda".into(),
                cells: vec!["Disk\u{202E}txt.exe".into(), "1 TB".into()],
            }],
            window: None,
            focused: None,
        }
    }

    fn page() -> Document {
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                text("intro", "Erase this disk?"),
                disks(),
                Widget::Slot { id: "key".into() },
            ],
        };
        Document::new("erase".into(), "Erase".into(), root).unwrap()
    }

    #[test]
    fn every_script_control_and_bidi_character_is_public_text() {
        // UT-01, UT-02: right-to-left letters, numbers, marks, wide and
        // emoji characters, bidirectional formatting characters, C0 and C1
        // controls, line and paragraph separators.
        let all = "\u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{627}\u{644}\u{633}\u{644}\u{627}\u{645} \
                   \u{661}\u{662} 12 e\u{301} 日本 🙂 \u{61C}\u{200E}\u{200F}\u{202A}\u{202B}\
                   \u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069} \u{0}\u{7}\u{1B}[2J\
                   \u{7F}\u{85}\u{9F}\u{2028}\u{2029}\n";
        let root = Widget::Group {
            id: "g".into(),
            label: all.into(),
            children: vec![
                text("t", all),
                Widget::Field {
                    id: "f".into(),
                    label: all.into(),
                    value: FieldValue::Known(all.into()),
                },
                Widget::Choice(Choice {
                    id: "c".into(),
                    label: all.into(),
                    enabled: true,
                }),
            ],
        };
        let document = Document::new("s".into(), all.into(), root).unwrap();
        assert_eq!(document.title(), all);
        // Every control is drawn escaped; nothing else changes.
        let drawn = escape_controls(all);
        assert!(!drawn.chars().any(crate::is_escaped_control), "{drawn}");
        assert!(drawn.contains("\u{202E}") && drawn.contains("\u{5E9}"));
        assert!(drawn.contains("<NUL><U+0007><ESC>[2J<DEL><U+0085><U+009F><U+2028><U+2029><LF>"));
    }

    #[test]
    fn dir_and_lang_are_absent_by_default_and_shown_only_when_set() {
        let plain = Document::new("s".into(), "T".into(), text("t", "x")).unwrap();
        assert_eq!(plain.dir(), None);
        assert_eq!(plain.base_direction(), Direction::Ltr);
        assert_eq!(plain.lang(), None);
        let debug = format!("{plain:?}");
        assert!(!debug.contains("dir") && !debug.contains("lang"), "{debug}");
        let arabic = plain
            .clone()
            .with_dir(Direction::Rtl)
            .with_lang("ar-EG")
            .unwrap();
        assert_eq!(arabic.dir(), Some(Direction::Rtl));
        assert_eq!(arabic.base_direction(), Direction::Rtl);
        assert_eq!(arabic.lang(), Some("ar-EG"));
        assert_ne!(arabic, plain);
        assert!(format!("{arabic:?}").ends_with(r#"dir: Rtl, lang: "ar-EG" }"#));
        // Set to ltr is not the same document as unset: it encodes apart.
        assert_ne!(plain.clone().with_dir(Direction::Ltr), plain);
        let long = "a".repeat(36);
        for bad in ["", "ar_EG", "a\u{202E}r", "toolongsub", long.as_str()] {
            assert_eq!(
                plain.clone().with_lang(bad),
                Err(DocumentError::InvalidLang),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_field_takes_its_first_strong_direction_else_the_base_one() {
        let ltr = Document::new("s".into(), "T".into(), text("t", "x")).unwrap();
        let rtl = ltr.clone().with_dir(Direction::Rtl);
        assert_eq!(
            ltr.text_direction("\u{5E9}\u{5DC}\u{5D5}\u{5DD}"),
            Direction::Rtl
        );
        assert_eq!(rtl.text_direction("Disk 1"), Direction::Ltr);
        assert_eq!(ltr.text_direction("42"), Direction::Ltr);
        assert_eq!(rtl.text_direction("42"), Direction::Rtl);
    }

    #[test]
    fn literal_marks_name_widgets_and_columns_of_the_body() {
        let plain = page();
        assert!(!format!("{plain:?}").contains("literal"));
        assert!(!plain.is_literal("disks"));
        assert!(!plain.is_literal_column("disks", 0));
        let marked = plain
            .clone()
            .with_literal("intro")
            .unwrap()
            .with_literal_column("disks", 0)
            .unwrap();
        assert!(marked.is_literal("intro"));
        assert!(!marked.is_literal("disks"));
        assert!(marked.is_literal_column("disks", 0));
        assert!(!marked.is_literal_column("disks", 1));
        assert_eq!(marked.literals(), ["intro".to_owned()]);
        assert_eq!(marked.literal_columns(), [("disks".to_owned(), 0)]);
        assert_ne!(marked, plain);
        let debug = format!("{marked:?}");
        assert!(debug.ends_with(r#"literal: ["intro"], literal_columns: [("disks", 0)] }"#));
        // Marking twice changes nothing.
        let again = marked
            .clone()
            .with_literal("intro")
            .unwrap()
            .with_literal_column("disks", 0)
            .unwrap();
        assert_eq!(again, marked);
        // A whole tree or table: every column is literal.
        let whole = plain.clone().with_literal("disks").unwrap();
        assert!(whole.is_literal_column("disks", 1));
        assert!(whole.literal_columns().is_empty());
        // What a renderer shows of a literal cell: the override, visibly.
        assert_eq!(
            escape_untrusted("Disk\u{202E}txt.exe"),
            "Disk<U+202E>txt.exe"
        );
        // Only widgets and columns of the body, never a slot.
        for widget in ["nothing", "key"] {
            assert_eq!(
                plain.clone().with_literal(widget),
                Err(DocumentError::LiteralWidget {
                    widget: widget.into()
                })
            );
        }
        for (widget, column) in [("disks", 2), ("intro", 0), ("nothing", 0)] {
            assert_eq!(
                plain.clone().with_literal_column(widget, column),
                Err(DocumentError::LiteralColumn {
                    widget: widget.into(),
                    column
                })
            );
        }
        let footer = Document::new("s".into(), "T".into(), text("t", "x"))
            .unwrap()
            .with_footer(vec![text("hint", "Enter")])
            .unwrap();
        // A widget of the footer may be marked too (Installer's review).
        assert!(footer.with_literal("hint").unwrap().is_literal("hint"));
    }
}

#[cfg(test)]
mod full_view_tests {
    use super::*;

    fn column() -> Column {
        Column {
            header: "Disk".into(),
            align: crate::Align::Start,
        }
    }

    fn table(rows: usize, window: Option<Window>) -> Widget {
        Widget::Table {
            id: "disks".into(),
            columns: vec![column()],
            sort: None,
            rows: (0..rows)
                .map(|row| TableRow {
                    id: format!("d{row}"),
                    cells: vec![format!("Disk {row}")],
                })
                .collect(),
            window,
            focused: None,
        }
    }

    fn tree(rows: usize, window: Option<Window>) -> Widget {
        Widget::Tree {
            id: "parts".into(),
            columns: vec![column()],
            rows: (0..rows)
                .map(|row| TreeRow {
                    id: format!("p{row}"),
                    depth: 0,
                    expandable: false,
                    expanded: false,
                    cells: vec![format!("Partition {row}")],
                })
                .collect(),
            window,
            ancestors: Vec::new(),
            focused: None,
        }
    }

    fn erase(widget: Widget) -> Document {
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![
                Widget::Warning {
                    id: "erased".into(),
                    text: "Everything on these disks will be erased.".into(),
                },
                widget,
                Widget::Choice(Choice {
                    id: "erase".into(),
                    label: "Erase".into(),
                    enabled: true,
                }),
            ],
        };
        Document::new("erase".into(), "Erase disks".into(), root).unwrap()
    }

    #[test]
    fn the_mark_is_off_by_default_and_shown_only_when_set() {
        let plain = erase(table(2, None));
        assert!(!plain.requires_full_view());
        let debug = format!("{plain:?}");
        assert!(!debug.contains("full_view"), "{debug}");
        let marked = plain.clone().with_requires_full_view().unwrap();
        assert!(marked.requires_full_view());
        assert_ne!(marked, plain);
        assert_eq!(marked.screen_id(), plain.screen_id());
        assert!(format!("{marked:?}").ends_with("requires_full_view: true }"));
        // Marking twice changes nothing.
        assert_eq!(marked.clone().with_requires_full_view().unwrap(), marked);
        // The other marks keep it.
        let both = marked.with_ok().with_back().with_revision(3);
        assert!(both.requires_full_view() && both.has_ok() && both.has_back());
    }

    #[test]
    fn a_collection_holding_all_its_rows_may_be_seen_whole() {
        let whole = Some(Window {
            offset: 0,
            total: 2,
        });
        for widget in [
            table(2, None),
            table(2, whole),
            tree(2, None),
            tree(2, whole),
        ] {
            assert!(erase(widget).with_requires_full_view().is_ok());
        }
    }

    #[test]
    fn a_windowed_tree_or_table_is_refused() {
        let window = |offset, total| Some(Window { offset, total });
        for (widget, id) in [
            (table(2, window(0, 3)), "disks"),
            (table(2, window(1, 3)), "disks"),
            (table(0, window(0, 1)), "disks"),
            (tree(2, window(5, 9)), "parts"),
        ] {
            assert_eq!(
                erase(widget).with_requires_full_view(),
                Err(DocumentError::FullViewWindow { widget: id.into() })
            );
        }
        // Nested in a group as well.
        let nested = Widget::Group {
            id: "inner".into(),
            label: "Disks".into(),
            children: vec![table(1, window(0, 2))],
        };
        assert_eq!(
            erase(nested).with_requires_full_view(),
            Err(DocumentError::FullViewWindow {
                widget: "disks".into()
            })
        );
    }

    #[test]
    fn a_pager_is_refused() {
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![
                table(2, None),
                Widget::Pager {
                    id: "pages".into(),
                    applies_to: "disks".into(),
                    label: "1 to 2".into(),
                    previous: false,
                    next: false,
                },
            ],
        };
        let document = Document::new("erase".into(), "Erase".into(), root).unwrap();
        assert_eq!(
            document.with_requires_full_view(),
            Err(DocumentError::FullViewPager {
                widget: "pages".into()
            })
        );
    }

    #[test]
    fn a_builder_called_after_the_mark_cannot_add_what_it_refuses() {
        let marked = erase(table(2, None)).with_requires_full_view().unwrap();
        let pager = Widget::Pager {
            id: "pages".into(),
            applies_to: "disks".into(),
            label: "1 to 2".into(),
            previous: false,
            next: true,
        };
        let window = Window {
            offset: 0,
            total: 3,
        };
        let windowed = Widget::Table {
            id: "more".into(),
            columns: vec![column()],
            sort: None,
            rows: Vec::new(),
            window: Some(window),
            focused: None,
        };
        // The footer's own rules refuse both, nested in a group as well,
        // before the mark is checked again.
        let footers = [
            (vec![pager.clone()], DocumentError::ControlInFooter),
            (vec![windowed], DocumentError::CollectionInFooter),
            (
                vec![Widget::Group {
                    id: "hints".into(),
                    label: String::new(),
                    children: vec![pager],
                }],
                DocumentError::ControlInFooter,
            ),
        ];
        for (footer, error) in footers {
            assert_eq!(marked.clone().with_footer(footer), Err(error));
        }
        // A footer the mark allows keeps the mark.
        let hint = Widget::Muted {
            id: "hint".into(),
            text: "Escape: back".into(),
        };
        let footed = marked.with_footer(vec![hint]).unwrap();
        assert!(footed.requires_full_view());
        assert_eq!(footed.footer().len(), 1);
    }

    #[test]
    fn the_shared_check_covers_the_footer() {
        // What `with_footer` checks again on a marked document, should the
        // footer's rules ever allow a pager or a windowed collection.
        let pager = Widget::Pager {
            id: "pages".into(),
            applies_to: "disks".into(),
            label: "1 to 2".into(),
            previous: false,
            next: true,
        };
        let window = Window {
            offset: 0,
            total: 2,
        };
        let windowed = table(1, Some(window));
        let hints = Widget::Group {
            id: "hints".into(),
            label: String::new(),
            children: vec![pager],
        };
        assert_eq!(
            check_full_view([hints].iter()),
            Err(DocumentError::FullViewPager {
                widget: "pages".into()
            })
        );
        assert_eq!(
            check_full_view([windowed].iter()),
            Err(DocumentError::FullViewWindow {
                widget: "disks".into()
            })
        );
        assert_eq!(check_full_view([table(2, None)].iter()), Ok(()));
    }

    #[test]
    fn a_private_view_may_carry_the_mark() {
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![Widget::Slot { id: "key".into() }],
        };
        let document = Document::new("key".into(), "Recovery key".into(), root)
            .unwrap()
            .with_requires_full_view()
            .unwrap();
        let view = crate::PrivateView::new(
            document,
            vec![("key".into(), crate::OnScreen::text("ABCD-EFGH".into()))],
        )
        .unwrap();
        assert!(view.document().requires_full_view());
    }
}
