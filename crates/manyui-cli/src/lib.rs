//! Plain-text and command-line projection of a read-only screen.
//!
//! Public text holds any character (MUI-057). Each text field is printed
//! with its controls escaped (`<U+0007>`), as its own bidirectional
//! isolate, in visual order ([`bidi`]); literal and untrusted text shows
//! its formatting characters escaped too. A right-to-left document is
//! mirrored (UT-20): each line is a right-to-left paragraph, so that its
//! start (a marker, a label) is on the right. A private view keeps the
//! rules of MUI-043: its text is refused if it is not a printable line
//! (UT-15).
use std::borrow::Cow;
use std::io::Write;
use std::ops::Range;

use manyui_core::{
    Direction, Document, Entry, Exposed, FieldValue, FilterOption, Labels, LinkTarget, OnScreen,
    PrivateView, RegionRole, Screen, Select, Widget,
};
use unicode_segmentation::UnicodeSegmentation;

pub mod bidi;

/// The result of parsing command-line arguments; no operation has executed.
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Help,
    Select(Select),
}

/// An argument form the CLI projection cannot interpret.
#[derive(Debug, PartialEq, Eq)]
pub enum ArgumentError {
    MissingChoice,
    ExtraArguments,
    UnsupportedOption,
}

/// Parse one explicit choice ID or `--help`. The core validates the event.
pub fn parse(screen: &Screen, args: &[String]) -> Result<Input, ArgumentError> {
    match args {
        [] => Err(ArgumentError::MissingChoice),
        [arg] if arg == "--help" || arg == "-h" => Ok(Input::Help),
        [arg] if arg.starts_with('-') => Err(ArgumentError::UnsupportedOption),
        [separator, choice] if separator == "--" => Ok(Input::Select(Select {
            screen_id: screen.id.clone(),
            choice_id: choice.clone(),
        })),
        [choice] => Ok(Input::Select(Select {
            screen_id: screen.id.clone(),
            choice_id: choice.clone(),
        })),
        _ => Err(ArgumentError::ExtraArguments),
    }
}

/// Render a screen as text. IDs are visible so a caller can use them explicitly.
pub fn render(screen: &Screen) -> String {
    let mut result = format!("{}\n", screen.title);
    for choice in &screen.choices {
        let availability = if choice.enabled { "" } else { " [unavailable]" };
        result.push_str(&format!(
            "- {} ({}){}\n",
            choice.label, choice.id, availability
        ));
    }
    result
}

/// A document cannot be rendered as text.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentRenderError {
    /// It has a slot for content shown on screen only; a string could end up
    /// in a log, a pipe or a history, so it is refused (MUI-018). Use
    /// [`write_private_view`] where the caller has decided it may be shown.
    OnScreenOnly,
    /// In a private view, text holds a control or bidirectional formatting
    /// character, which could drive or reorder the terminal, or a line
    /// break outside paragraph text (UT-15); or the hidden line of
    /// [`LineOptions`] is not a printable line. Nothing is written. Public
    /// text never gives it: its controls are escaped (MUI-057).
    UnsupportedControl,
    /// With numbered choices, a line that is not a choice reads like one
    /// (`2) …`), so a typed number could seem to mean something else, or a
    /// document holds choices with a tree or table, or several trees or
    /// tables, so a number could name two things (MUI-031); nothing is
    /// written.
    AmbiguousChoice,
    /// A widget this renderer does not draw; nothing is written, never a
    /// partial view (MUI-010). Line mode draws every widget today: tiles are
    /// replaced by their fallback line, and their equivalent lists the
    /// items. A text area that holds marks is refused until MUI-059's
    /// stage 2 draws them (TA-59).
    UnsupportedWidget,
}

/// How a document is laid out as lines.
///
/// Fields may be added, as `active_region` was (MUI-070): write a literal
/// with `..LineOptions::default()`, which numbers nothing and leaves every
/// other option off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineOptions<'a> {
    /// Number choices `1)`, `2)`… in document order, disabled ones included so
    /// that a number always names the same choice; hide choice IDs. On a
    /// screen with regions (MUI-070 LR-37), only the items of the active
    /// region are numbered ([`active_region`]), then one more entry,
    /// [`Labels::regions`], which lists the regions ([`render_region_list`]);
    /// the other regions' choices and rows are printed unnumbered.
    pub numbered: bool,
    /// The choice, or the tree or table row (by item ID), marked `>`
    /// (numbered layout only).
    pub focused_choice: Option<&'a str>,
    /// Terminal width for a QR code in a private view; `None` or too narrow
    /// writes its public fallback instead. In a right-to-left document
    /// printed in visual order, also the width each line is right-aligned
    /// to, with spaces before it (UT-20); `None`, as for a pipe, leaves
    /// lines unpadded, still in right-to-left order.
    pub columns: Option<usize>,
    /// When set, a line of paragraph text (text, muted text, warnings) in the
    /// body that reads like a numbered choice is replaced by this public
    /// placeholder instead of refusing the document. Footer content, always
    /// shown (such as an action the person must take), is never hidden. Only
    /// for documents that ask for no decision: a hidden line must never be
    /// part of what a person confirms. Public text holding a control is
    /// printed with the control escaped, not hidden (MUI-057); in a private
    /// view, a line that cannot be printed is hidden too, as before. A
    /// document that must be seen whole ([`Document::requires_full_view`],
    /// MUI-072) is treated the same: hiding a line is not paging it, and no
    /// line is removed.
    pub hidden_line: Option<&'a str>,
    /// Leave the order of right-to-left text to the terminal (MUI-057,
    /// UT-31), for one that applies the bidirectional algorithm itself:
    /// lines are written in logical order, each field still in its own
    /// isolate, with the isolates and embeddings it holds written as they
    /// are, balanced. In a right-to-left document, each line starts with
    /// U+200F RIGHT-TO-LEFT MARK, so that the terminal takes it as a
    /// right-to-left paragraph (UT-20). Off by default: lines are written in
    /// visual order, without any bidirectional formatting character.
    pub terminal_bidi: bool,
    /// The region the person made active through the list of regions
    /// (MUI-070 LR-37), by its group ID: line mode's own state, which the
    /// front end keeps for the screen shown and gives no intent for. `None`,
    /// or an ID that names no region, leaves the region holding the host's
    /// focus active, else the one holding the document's initial focus
    /// (MUI-075 IF-26), else `Main` ([`active_region`]). The front end sets
    /// it, for every later revision of a screen, to the region of the
    /// screen's first display. Nothing on a screen without regions.
    pub active_region: Option<&'a str>,
}

/// Why a private view was not written.
#[derive(Debug)]
pub enum PrivateWriteError {
    Render(DocumentRenderError),
    /// On-screen text holds a control character; nothing was written.
    UnsupportedOnScreenText,
    Io(std::io::Error),
}

impl From<std::io::Error> for PrivateWriteError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Render the document in preorder; group and text nodes are not choices.
pub fn render_document(document: &Document) -> Result<String, DocumentRenderError> {
    render_document_with_labels(document, &Labels::english())
}

/// Render public information using labels supplied by the application.
pub fn render_document_with_labels(
    document: &Document,
    labels: &Labels<'_>,
) -> Result<String, DocumentRenderError> {
    render_document_lines(document, labels, &LineOptions::default())
}

/// Render public information with the given line layout.
///
/// Every document is printed whole, in one output: nothing is paged. A
/// document that must be seen whole ([`Document::requires_full_view`],
/// MUI-072) is printed exactly as without the mark: [`LineOptions::hidden_line`]
/// still replaces a line that reads like a choice, where the host passes
/// it, and no line is removed or paged. A line front end never passes it
/// to a pager or stops it at a `--More--` prompt (FV-08).
pub fn render_document_lines(
    document: &Document,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<String, DocumentRenderError> {
    let lines = lay_out(document, None, labels, options).map_err(|error| match error {
        LayoutError::Render(error) => error,
        LayoutError::OnScreenText => DocumentRenderError::OnScreenOnly,
    })?;
    let mut out = Vec::new();
    write_lines(&mut out, &lines, options).expect("writing to memory");
    Ok(String::from_utf8(out).expect("UTF-8 text"))
}

/// Write a view with content shown on screen only, straight to `out`, without
/// building a copy of that content. The caller decides beforehand that it may
/// be shown there (for example only when standard output is a terminal, after
/// the product's warning that it stays in the terminal's history). Everything
/// is laid out and checked before the first byte is written. The writer's own
/// buffers (a `LineWriter`, the terminal) keep copies that are not zeroized.
///
/// Every text of the view keeps the rules it had before MUI-057 (UT-15): a
/// control or bidirectional formatting character is refused, never escaped
/// or applied.
pub fn write_private_view(
    out: &mut impl Write,
    view: &PrivateView,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<(), PrivateWriteError> {
    let lines =
        lay_out(view.document(), Some(view), labels, options).map_err(|error| match error {
            LayoutError::Render(error) => PrivateWriteError::Render(error),
            LayoutError::OnScreenText => PrivateWriteError::UnsupportedOnScreenText,
        })?;
    write_lines(out, &lines, options)?;
    Ok(())
}

/// Whether `text` can be printed as one line: no control character (a line
/// break included), no bidirectional formatting character and no zero-width
/// character (U+200B to U+200D, U+2060, U+FEFF), which could hide what a line
/// starts with. A frontend checks the prompts it prints itself with it.
pub fn is_printable_line(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || manyui_core::is_bidi_control(c)
            || matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
    })
}

/// The regions of `document` in document order: group, ID and label.
fn region_groups(document: &Document) -> Vec<(&Widget, &str, &str, RegionRole)> {
    let Widget::Group { children, .. } = document.root() else {
        return Vec::new();
    };
    children
        .iter()
        .filter_map(|child| {
            let role = document.region(child.id())?;
            let Widget::Group { id, label, .. } = child else {
                return None;
            };
            Some((child, id.as_str(), label.as_str(), role))
        })
        .collect()
}

/// The items line mode numbers under `widget`, in document order: its
/// choices, and its trees and tables.
fn items(widget: &Widget) -> (Vec<&Widget>, Vec<&Widget>) {
    let (mut choices, mut collections) = (Vec::new(), Vec::new());
    let mut pending = vec![widget];
    while let Some(widget) = pending.pop() {
        match widget {
            Widget::Choice(_) => choices.push(widget),
            Widget::Tree { .. } | Widget::Table { .. } => collections.push(widget),
            Widget::Group { children, .. } => pending.extend(children.iter().rev()),
            _ => {}
        }
    }
    (choices, collections)
}

/// Whether the region `group` has items a number can name: a choice, or a
/// row of a tree or table.
fn has_items(group: &Widget) -> bool {
    let (choices, collections) = items(group);
    !choices.is_empty()
        || collections.iter().any(|widget| match widget {
            Widget::Tree { rows, .. } => !rows.is_empty(),
            Widget::Table { rows, .. } => !rows.is_empty(),
            _ => false,
        })
}

/// Whether `widget` holds `focused`, a choice's ID or a row's item ID, as
/// [`LineOptions::focused_choice`] names it.
fn holds_focus(widget: &Widget, focused: &str) -> bool {
    let (choices, collections) = items(widget);
    choices.iter().any(|choice| choice.id() == focused)
        || collections.iter().any(|widget| match widget {
            Widget::Tree { rows, .. } => rows.iter().any(|row| row.id == focused),
            Widget::Table { rows, .. } => rows.iter().any(|row| row.id == focused),
            _ => false,
        })
}

/// The active region of `document` printed with `options` (MUI-070 LR-37),
/// by its group ID: the one the person chose ([`LineOptions::active_region`]),
/// else the one holding the host's focus ([`LineOptions::focused_choice`]),
/// else the one holding the document's initial focus
/// ([`Document::initial_focus`], MUI-075 IF-26) when it has an item a
/// number can name, else `Main`. An initial focus in the footer, which is
/// not a region, leaves `Main`. `None` on a screen without regions. No
/// number is added, moved or removed for the initial focus.
///
/// This is stateless, and cannot tell a new screen from a revision: the
/// front end keeps the region of the screen's first display in
/// [`LineOptions::active_region`] for every later revision of that
/// screen, so that a mark changed in a revision never moves it (IF-12).
pub fn active_region<'d>(document: &'d Document, options: &LineOptions<'_>) -> Option<&'d str> {
    let groups = region_groups(document);
    let chosen = options
        .active_region
        .and_then(|chosen| groups.iter().find(|(_, id, _, _)| *id == chosen));
    let focused = || {
        let focused = options.focused_choice?;
        groups
            .iter()
            .find(|(group, _, _, _)| holds_focus(group, focused))
    };
    let marked = || {
        let marked = document.initial_focus()?;
        groups
            .iter()
            .find(|(group, _, _, _)| holds_widget(group, marked) && has_items(group))
    };
    let main = || {
        groups
            .iter()
            .find(|(_, _, _, role)| *role == RegionRole::Main)
    };
    chosen
        .or_else(focused)
        .or_else(marked)
        .or_else(main)
        .map(|(_, id, _, _)| *id)
}

/// Whether `widget` is the widget `id` or holds it.
fn holds_widget(widget: &Widget, id: &str) -> bool {
    let mut pending = vec![widget];
    while let Some(widget) = pending.pop() {
        if widget.id() == id {
            return true;
        }
        if let Widget::Group { children, .. } = widget {
            pending.extend(children.iter());
        }
    }
    false
}

/// The regions of `document` that have items (choices or rows), in
/// document order, as [`render_region_list`] numbers them from 1: group ID
/// and label.
fn listed_regions(document: &Document) -> Vec<(&str, &str)> {
    region_groups(document)
        .into_iter()
        .filter(|(group, _, _, _)| has_items(group))
        .map(|(_, id, label, _)| (id, label))
        .collect()
}

/// The number of the entry that lists the regions on `document` printed
/// numbered with `options` (MUI-070 LR-37): after every item of the active
/// region, so that a number on screen never names two things (MUI-031),
/// one more than its last choice, or than the last row of its tree or
/// table, the rows outside its window counted. `None` when it is not
/// printed: on a screen without regions, or where no other region has an
/// item. A number the person types is read against this before the active
/// region's items.
pub fn regions_entry(document: &Document, options: &LineOptions<'_>) -> Option<u64> {
    let active = active_region(document, options)?;
    let groups = region_groups(document);
    let others = groups
        .iter()
        .any(|(group, id, _, _)| *id != active && has_items(group));
    if !others {
        return None;
    }
    let (group, _, _, _) = groups.iter().find(|(_, id, _, _)| *id == active)?;
    let (choices, collections) = items(group);
    let rows = collections.iter().map(|widget| match widget {
        Widget::Tree { rows, window, .. } => last_row(rows.len(), *window),
        Widget::Table { rows, window, .. } => last_row(rows.len(), *window),
        _ => 0,
    });
    let last = rows.chain([choices.len() as u64]).max().unwrap_or(0);
    Some(last + 1)
}

/// The last position a tree or table of `count` rows held in `window` may
/// number: the last row held, or its total.
fn last_row(count: usize, window: Option<manyui_core::Window>) -> u64 {
    match window {
        Some(window) => window.total.max(window.offset + count as u64),
        None => count as u64,
    }
}

/// The choice `number` names on `document` printed numbered with `options`
/// (MUI-031, MUI-070 LR-37), by ID: on a screen with regions, a choice of
/// the active region only, counted from 1 in document order, disabled ones
/// included; without regions, of the whole screen, as printed. `None` for
/// 0, for the entry that lists the regions ([`regions_entry`]) and for a
/// number that names no choice, such as one of `Main`'s while a region
/// without items is active. Rows are not choices: a tree's or table's row
/// is named by its position. The front end checks the choice it gets, as
/// it checks any.
pub fn numbered_choice<'d>(
    document: &'d Document,
    options: &LineOptions<'_>,
    number: u64,
) -> Option<&'d str> {
    if number == 0 || regions_entry(document, options) == Some(number) {
        return None;
    }
    let scope = match active_region(document, options) {
        Some(active) => {
            region_groups(document)
                .into_iter()
                .find(|(_, id, _, _)| *id == active)?
                .0
        }
        None => document.root(),
    };
    let (choices, _) = items(scope);
    let index = usize::try_from(number - 1).ok()?;
    choices.get(index).map(|choice| choice.id())
}

/// The region `number` names in the list of regions of `document`
/// ([`render_region_list`]), by its group ID: the front end prints the
/// screen again with it as [`LineOptions::active_region`] (MUI-070 LR-37).
/// `None` for 0, which goes back to the screen as it was, and for a number
/// that names no region.
pub fn listed_region(document: &Document, number: u64) -> Option<&str> {
    let index = usize::try_from(number.checked_sub(1)?).ok()?;
    listed_regions(document).get(index).map(|(id, _)| *id)
}

/// The list of regions, the first of line mode's two steps to make another
/// region active (MUI-070 LR-37), as IA-22 lists a row's commands: the
/// heading [`Labels::regions`], then each region that has items, in
/// document order, numbered from 1 and named by its label, the active one
/// marked `> `, then `0)` and [`Labels::back`], which goes back. Choosing a
/// region ([`listed_region`]) prints the screen again with it active and
/// its items numbered. This is line mode's state: it gives no intent, as
/// F6 gives none (LR-22). A right-to-left document is mirrored (UT-20), as
/// its screen is. On a screen without regions, nothing is listed but `0)`.
pub fn render_region_list(
    document: &Document,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<String, DocumentRenderError> {
    let printer = Printer {
        public: true,
        base: document.base_direction(),
        terminal_bidi: options.terminal_bidi,
        rtl: document.base_direction() == Direction::Rtl,
    };
    let active = active_region(document, options);
    let mut lines = vec![printer.text(labels.regions, false)?.into_owned()];
    for (number, (id, label)) in (1u64..).zip(listed_regions(document)) {
        let marker = if active == Some(id) { "> " } else { "  " };
        let label = printer.text(label, document.is_literal(id))?;
        lines.push(format!("{marker}{number}) {label}"));
    }
    lines.push(format!("  0) {}", printer.text(labels.back, false)?));
    let mut out = String::new();
    for line in lines {
        let line = if printer.rtl {
            printer.mirrored(&line, options.columns)
        } else {
            line
        };
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

/// The entries of the active region within `body`, the display entries of
/// `document`, its heading included, and the depth of its items, where the
/// entry that lists the regions is printed (MUI-070 LR-37). `None` when
/// nothing is numbered, or on a screen without regions: every item is then
/// numbered, as before.
fn active_entries(
    document: &Document,
    body: &[Entry<'_>],
    options: &LineOptions<'_>,
) -> Option<(Range<usize>, usize)> {
    if !options.numbered {
        return None;
    }
    let active = active_region(document, options)?;
    let start = body.iter().position(|entry| entry.widget.id() == active)?;
    let depth = body[start].depth;
    let end = body[start + 1..]
        .iter()
        .position(|entry| entry.depth <= depth)
        .map_or(body.len(), |after| start + 1 + after);
    Some((start..end, depth + 1))
}

/// A row line of a tree or table as printed outside the active region
/// (MUI-070 LR-37): its number and `)` blanked, so that its cells stay
/// under their headers and no number on screen names two things.
fn unnumbered(text: &str) -> String {
    let lead = text.len()
        - text
            .trim_start_matches(|c: char| c == ' ' || c.is_ascii_digit())
            .len();
    match text[lead..].strip_prefix(')') {
        Some(rest) => format!("{}{rest}", " ".repeat(lead + 1)),
        None => text.to_owned(),
    }
}

/// The shape of a numbered choice after any leading whitespace: `2) …` or
/// `> 2) …`, also with full-width `＞`, digits or `）`, or with any Unicode
/// space, as a person would read it. Format characters, which are drawn as
/// nothing (zero-width and bidirectional ones), are read as absent, so that
/// none can hide what a line starts with.
fn looks_like_choice(line: &str) -> bool {
    let shown: String = line
        .chars()
        .filter(|c| c.is_control() || !manyui_core::is_escaped_in_untrusted(*c))
        .collect();
    let rest = shown.trim_start();
    let rest = rest
        .strip_prefix(['>', '\u{FF1E}'])
        .unwrap_or(rest)
        .trim_start();
    let digits: usize = rest
        .chars()
        .take_while(|c| c.is_numeric())
        .map(char::len_utf8)
        .sum();
    digits > 0 && rest[digits..].trim_start().starts_with([')', '\u{FF09}'])
}

/// The columns a printed line takes in line mode: its characters, but the
/// bidirectional formatting characters it holds with
/// [`LineOptions::terminal_bidi`].
fn width(text: &str) -> usize {
    text.chars()
        .filter(|c| !manyui_core::is_bidi_control(*c))
        .count()
}

/// U+200F RIGHT-TO-LEFT MARK.
const RLM: char = '\u{200F}';

/// How the text of a document is printed (MUI-057).
#[derive(Clone, Copy)]
struct Printer {
    /// Public text: escaped, isolated and in visual order. In a private
    /// view, text is printed as given, and refused if it is not a
    /// printable line (UT-15).
    public: bool,
    base: Direction,
    terminal_bidi: bool,
    /// Public text of a right-to-left document: fields are kept in logical
    /// order and each line is mirrored whole once laid out
    /// ([`Printer::mirrored`], UT-20).
    rtl: bool,
}

impl Printer {
    /// One text field as printed; `base` is the direction of a field
    /// without a strong character.
    fn field<'t>(
        &self,
        text: &'t str,
        literal: bool,
        base: Direction,
    ) -> Result<Cow<'t, str>, DocumentRenderError> {
        if !self.public {
            return if is_printable_line(text) {
                Ok(Cow::Borrowed(text))
            } else {
                Err(DocumentRenderError::UnsupportedControl)
            };
        }
        let field = bidi::Field {
            base,
            literal,
            breaks: false,
            placeholders: false,
            escapes: false,
        };
        Ok(match bidi::prepare(text, field) {
            prepared if self.terminal_bidi || self.rtl => prepared,
            Cow::Borrowed(prepared) => bidi::visual(prepared),
            Cow::Owned(prepared) => Cow::Owned(bidi::visual(&prepared).into_owned()),
        })
    }

    /// One text field as printed, in the screen's base direction.
    fn text<'t>(&self, text: &'t str, literal: bool) -> Result<Cow<'t, str>, DocumentRenderError> {
        self.field(text, literal, self.base)
    }

    /// A label of the application as printed: as given in a private view,
    /// where only the labels a line uses are checked, as before.
    fn label(&self, text: &str) -> String {
        if self.public {
            self.text(text, false)
                .map(Cow::into_owned)
                .unwrap_or_default()
        } else {
            text.to_owned()
        }
    }

    /// The direction of paragraph text, whose lines are printed apart: that
    /// of the whole text, for a line without a strong character.
    fn paragraph_base(&self, text: &str, literal: bool) -> Direction {
        let field = bidi::Field {
            base: self.base,
            literal,
            breaks: true,
            placeholders: false,
            escapes: false,
        };
        bidi::field_direction(text, field)
    }

    /// Whether a printed line reads like a numbered choice, as written or,
    /// for a terminal that reorders it, as it may then be shown. A line of
    /// a right-to-left document, in logical order here, is also read as it
    /// is mirrored: its logical start is the one a reader sees first, on
    /// the right, and its visual order is checked as well.
    fn reads_like_choice(&self, line: &str) -> bool {
        looks_like_choice(line)
            || (self.terminal_bidi && looks_like_choice(&bidi::visual(line)))
            || (self.rtl && looks_like_choice(&bidi::visual_in(line, Direction::Rtl)))
    }

    /// A line of a right-to-left document, laid out in logical order, as
    /// printed (UT-20).
    ///
    /// In visual order, it is reordered as a right-to-left paragraph, its
    /// logical start on the right, then right-aligned to `columns` with
    /// spaces before it when the width is known; a pipe, without one, gets
    /// the line unpadded.
    ///
    /// In logical order, for a terminal that reorders, it starts with a
    /// right-to-left mark (U+200F). The terminal finds a paragraph's
    /// direction by its first strong character outside isolates (UAX #9 P2
    /// and P3); without the mark, a line made of isolated fields has none
    /// and is taken as left to right, its label on the left. The mark is
    /// preferred to a terminal escape that sets the paragraph's direction,
    /// such as ECMA-48 SCP (`CSI 2 SP k`), which the proposal for BiDi in
    /// terminal emulators uses: line mode writes text, never a control
    /// sequence, often to a pipe or a log where an escape would be noise,
    /// and few terminals implement it; the mark is a character every
    /// UAX #9 implementation reads, it stays with the line when copied, and
    /// takes no column.
    fn mirrored(&self, line: &str, columns: Option<usize>) -> String {
        if line.is_empty() {
            return String::new();
        }
        if self.terminal_bidi {
            let mut out = String::with_capacity(line.len() + RLM.len_utf8());
            out.push(RLM);
            out.push_str(line);
            return out;
        }
        let drawn = bidi::visual_in(line, Direction::Rtl);
        // Each grapheme cluster takes one column, as in a table's cells; a
        // wide character makes the line one column shorter than padded.
        let used = drawn.graphemes(true).count();
        match columns {
            Some(columns) if used < columns => {
                let mut out = " ".repeat(columns - used);
                out.push_str(&drawn);
                out
            }
            _ => drawn.into_owned(),
        }
    }
}

enum LayoutError {
    Render(DocumentRenderError),
    OnScreenText,
}

impl From<DocumentRenderError> for LayoutError {
    fn from(error: DocumentRenderError) -> Self {
        Self::Render(error)
    }
}

/// One printed line: public text, or content shown on screen only.
enum Out<'v> {
    Line {
        text: String,
        choice: bool,
    },
    OnScreen {
        indent: String,
        content: &'v OnScreen,
    },
}

/// Lay the document out as lines and check every one before anything is
/// written. Public text has its controls escaped and each field is printed
/// in visual order (MUI-057); in a private view, control and bidirectional
/// characters are refused (UT-15). A line break is a break only in
/// paragraph text (text, muted text, warnings), which is split into lines;
/// anywhere else it is escaped, or refused in a private view. With numbered
/// choices, no other line may read like a choice.
fn lay_out<'v>(
    document: &Document,
    view: Option<&'v PrivateView>,
    labels: &Labels<'_>,
    options: &LineOptions<'_>,
) -> Result<Vec<Out<'v>>, LayoutError> {
    fn single(text: &str) -> Result<&str, DocumentRenderError> {
        if is_printable_line(text) {
            Ok(text)
        } else {
            Err(DocumentRenderError::UnsupportedControl)
        }
    }
    let printer = Printer {
        public: view.is_none(),
        base: document.base_direction(),
        terminal_bidi: options.terminal_bidi,
        rtl: view.is_none() && document.base_direction() == Direction::Rtl,
    };
    // The separator joins every label to its value, through the shared
    // text functions too (MUI-049). It is a field of its own, isolated in
    // the document's direction like any field without a strong character
    // (UT-05), never forced into an LRI: in a right-to-left document, an
    // RLI keeps `": "` reading right to left, the colon against the label
    // and the space before the value, so that "label: value" reads right,
    // the label on the right once the line is mirrored (UT-20).
    let separator = printer.text(labels.separator, false)?;
    // The labels the shared text functions take, as printed.
    let printed = bidi::LabelTexts::new(labels, |text| printer.label(text));
    let printed = printed.labels();
    let mut lines = Vec::new();
    let push = |text: String, choice: bool, lines: &mut Vec<Out<'v>>| {
        lines.push(Out::Line { text, choice });
    };
    // Paragraph text: one line per line break, continuation lines aligned.
    let paragraph = |indent: &str,
                     prefix: &str,
                     text: &str,
                     literal: bool,
                     footer: bool,
                     lines: &mut Vec<Out<'v>>|
     -> Result<(), DocumentRenderError> {
        let continuation = " ".repeat(width(prefix));
        let base = printer.paragraph_base(text, literal);
        for (index, part) in text.split('\n').enumerate() {
            let lead = if index == 0 { prefix } else { &continuation };
            let line = match options.hidden_line.filter(|_| !footer) {
                // As before MUI-057 (UT-15).
                Some(hidden) if !printer.public => {
                    let line = format!("{indent}{lead}{part}");
                    if !is_printable_line(part) || (options.numbered && looks_like_choice(&line)) {
                        format!("{indent}{lead}{hidden}")
                    } else {
                        line
                    }
                }
                Some(hidden) => {
                    let line = format!("{indent}{lead}{}", printer.field(part, literal, base)?);
                    if options.numbered && printer.reads_like_choice(&line) {
                        format!("{indent}{lead}{hidden}")
                    } else {
                        line
                    }
                }
                None => format!("{indent}{lead}{}", printer.field(part, literal, base)?),
            };
            lines.push(Out::Line {
                text: line,
                choice: false,
            });
        }
        Ok(())
    };
    let warning = |printer: &Printer| -> Result<String, DocumentRenderError> {
        Ok(if labels.warning.is_empty() {
            String::new()
        } else {
            format!("{}{separator}", printer.text(labels.warning, false)?)
        })
    };
    if let Some(hidden) = options.hidden_line {
        if looks_like_choice(single(hidden)?) {
            return Err(DocumentRenderError::AmbiguousChoice.into());
        }
    }
    push(
        printer.text(document.title(), false)?.into_owned(),
        false,
        &mut lines,
    );
    let mut number = 0;
    let mut collections = 0;
    let body = document.display_entries();
    // On a screen with regions, only the active region is numbered, its
    // entries `active`, followed by the entry that lists the regions, at
    // the depth of its items (MUI-070 LR-37).
    let active = active_entries(document, &body, options);
    let mut regions_line = match (&active, regions_entry(document, options)) {
        (Some((entries, depth)), Some(number)) => {
            let label = printer.text(labels.regions, false)?;
            let indent = "  ".repeat(*depth);
            Some((entries.end, format!("{indent}  {number}) {label}")))
        }
        _ => None,
    };
    for (index, (entry, footer)) in body
        .iter()
        .map(|entry| (*entry, false))
        .chain(
            document
                .footer_entries()
                .into_iter()
                .map(|entry| (entry, true)),
        )
        .enumerate()
    {
        // Outside the active region, items are printed unnumbered.
        let numbered = options.numbered
            && active
                .as_ref()
                .is_none_or(|(entries, _)| entries.contains(&index));
        if let Some((_, text)) = regions_line.take_if(|(at, _)| *at == index) {
            push(text, true, &mut lines);
        }
        let indent = "  ".repeat(entry.depth);
        // The host marks text literal (UT-13): shown, never applied.
        let literal = document.is_literal(entry.widget.id());
        let text = |text: &str| printer.text(text, literal).map(Cow::into_owned);
        match entry.widget {
            Widget::Group { label, .. } => {
                push(format!("{indent}{}", text(label)?), false, &mut lines)
            }
            Widget::Text { text: body, .. } | Widget::Muted { text: body, .. } => {
                paragraph(&indent, "", body, literal, footer, &mut lines)?
            }
            // Exactly as a text holding the same characters (MUI-047).
            Widget::SecretEntry {
                label,
                repeat,
                length,
                cursor,
                ..
            } => {
                let body =
                    manyui_core::secret_entry_text_with(labels, label, *repeat, *length, *cursor);
                paragraph(&indent, "", &body, literal, footer, &mut lines)?
            }
            Widget::Warning { text: body, .. } => {
                let prefix = warning(&printer)?;
                paragraph(&indent, &prefix, body, literal, footer, &mut lines)?
            }
            // Exactly as a text holding `{label}{separator}{value}`, then
            // the error as a warning on the next line (MUI-048). Line mode
            // cannot edit.
            Widget::TextEntry {
                label,
                value,
                error,
                ..
            } => {
                let body = manyui_core::text_entry_text(labels.separator, label, value);
                paragraph(&indent, "", &body, literal, footer, &mut lines)?;
                if let Some(error) = error {
                    let prefix = warning(&printer)?;
                    paragraph(&indent, &prefix, error, literal, footer, &mut lines)?
                }
            }
            // The label, then the value's lines indented under it, each
            // as a line of paragraph text, then the error as a warning
            // (MUI-059 TA-50). Line mode cannot edit and prints the whole
            // value. Marks are not drawn before stage 2: an area that holds
            // one is refused, never printed without them (TA-59).
            Widget::TextArea {
                label,
                value,
                error,
                marks,
                ..
            } => {
                if !marks.is_empty() {
                    return Err(DocumentRenderError::UnsupportedWidget.into());
                }
                push(
                    format!("{indent}{}{}", text(label)?, bidi::trim_end(&separator)),
                    false,
                    &mut lines,
                );
                let inner = format!("{indent}  ");
                paragraph(&inner, "", value, literal, footer, &mut lines)?;
                if let Some(error) = error {
                    let prefix = warning(&printer)?;
                    paragraph(&indent, &prefix, error, literal, footer, &mut lines)?
                }
            }
            Widget::Field { label, value, .. } => {
                let value = match value {
                    FieldValue::Known(value) => text(value)?,
                    _ => printer.text(value.display(labels), false)?.into_owned(),
                };
                push(
                    format!("{indent}{}{separator}{value}", text(label)?),
                    false,
                    &mut lines,
                )
            }
            Widget::Check { label, state, .. } => push(
                format!(
                    "{indent}{}{separator}{}",
                    text(label)?,
                    state.display(&printed)
                ),
                false,
                &mut lines,
            ),
            // The host's text equivalent, never the strokes (MUI-055).
            Widget::Drawing {
                name, text: body, ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::drawing_text(&printed, &text(name)?, &text(body)?)
                ),
                false,
                &mut lines,
            ),
            // The host's text equivalent, never the traits (MUI-056).
            Widget::Instrument {
                name, text: body, ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::instrument_text(&printed, &text(name)?, &text(body)?)
                ),
                false,
                &mut lines,
            ),
            Widget::Progress {
                label,
                done,
                total,
                unit,
                ..
            } => {
                let unit = unit.as_deref().map(&text).transpose()?;
                let amount = manyui_core::progress_amount(*done, *total, unit.as_deref());
                let line = if label.is_empty() {
                    format!("{indent}{amount}")
                } else {
                    format!("{indent}{}{separator}{amount}", text(label)?)
                };
                push(line, false, &mut lines)
            }
            Widget::Step { label, state, .. } => push(
                format!("{indent}{} {}", state.mark(), text(label)?),
                false,
                &mut lines,
            ),
            Widget::Elapsed {
                label,
                seconds,
                running,
                frame,
                ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::elapsed_text_with(
                        &printed,
                        &text(label)?,
                        *seconds,
                        *running,
                        *frame
                    )
                ),
                false,
                &mut lines,
            ),
            Widget::Tree { id, .. } | Widget::Table { id, .. } => {
                if numbered {
                    collections += 1;
                }
                let untrusted_mark = printer.text(labels.untrusted, false)?;
                // Public text: every header, ancestor and cell printed as a
                // field, untrusted columns escaped as literal ones are, their
                // headers marked (MUI-046). A private view keeps the core's
                // escape of untrusted cells and checks each line.
                let (shown, untrusted) = if printer.public {
                    let print = |cell: &str, literal: bool| {
                        printer
                            .text(cell, literal)
                            .map(Cow::into_owned)
                            .unwrap_or_default()
                    };
                    let shown = bidi::collection(entry.widget, document, &untrusted_mark, print);
                    (shown, Vec::new())
                } else {
                    let untrusted: Vec<usize> = document
                        .untrusted_columns()
                        .iter()
                        .filter(|(widget, _)| widget == id)
                        .map(|(_, column)| *column)
                        .collect();
                    (None, untrusted)
                };
                // Outside the active region, the marker column stays, so
                // that cells line up as in any region, and the numbers are
                // blanked (MUI-070 LR-37).
                let layout = manyui_core::CollectionLayout {
                    marker: options.numbered,
                    focused: options.focused_choice.filter(|_| numbered),
                    width,
                    fit: None,
                    untrusted: &untrusted,
                    untrusted_mark: &untrusted_mark,
                    direction: document.base_direction(),
                    icons: document.icons(id),
                };
                let widget = shown.as_ref().unwrap_or(entry.widget);
                for line in manyui_core::collection_lines(widget, &layout).expect("a tree or table")
                {
                    let text = if printer.public {
                        format!("{indent}{}", line.text)
                    } else {
                        // Every line is checked: it holds the headers, cells
                        // and ancestors as given.
                        format!("{indent}{}", single(&line.text)?)
                    };
                    match line.item {
                        Some(_) if options.numbered && !numbered => {
                            push(unnumbered(&text), false, &mut lines)
                        }
                        item => push(text, item.is_some(), &mut lines),
                    }
                }
            }
            // The equivalent, which validation requires in the same
            // document, lists the items; only the fallback line takes the
            // treemap's place, unnumbered (MUI-031).
            Widget::Tiles { fallback, .. } => {
                if !fallback.is_empty() {
                    push(format!("{indent}{}", text(fallback)?), false, &mut lines)
                }
            }
            // Console widgets (MUI-046). Shown, not numbered: line mode
            // acts on choices and rows only, so no number names two things.
            // Each piece is printed, then the shared text is built.
            Widget::Link { label, target, .. } => {
                let target = match target {
                    LinkTarget::Route(to) => LinkTarget::Route(printer.text(to, false)?.into()),
                    LinkTarget::External(to) => {
                        LinkTarget::External(printer.text(to, false)?.into())
                    }
                };
                push(
                    format!("{indent}{}", manyui_core::link_text(&text(label)?, &target)),
                    false,
                    &mut lines,
                )
            }
            Widget::Status {
                label, value, tone, ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::status_text(&text(label)?, &text(value)?, *tone, &printed)
                ),
                false,
                &mut lines,
            ),
            Widget::Filter {
                label,
                options,
                selected,
                ..
            } => {
                let shown = options
                    .iter()
                    .map(|option| {
                        Ok(FilterOption {
                            id: option.id.clone(),
                            label: text(&option.label)?,
                        })
                    })
                    .collect::<Result<Vec<_>, DocumentRenderError>>()?;
                push(
                    format!(
                        "{indent}{}",
                        manyui_core::filter_text_with(
                            &printed,
                            &text(label)?,
                            &shown,
                            selected.as_deref()
                        )
                    ),
                    false,
                    &mut lines,
                )
            }
            Widget::Pager {
                label,
                previous,
                next,
                ..
            } => push(
                format!(
                    "{indent}{}",
                    manyui_core::pager_text(&text(label)?, *previous, *next)
                ),
                false,
                &mut lines,
            ),
            // Apart and labelled: a heading with the untrusted mark, then
            // each line escaped totally after `| `, so that no escaped line
            // can imitate a numbered choice or the product's text.
            Widget::Untrusted {
                label, lines: body, ..
            } => {
                push(
                    format!(
                        "{indent}{} ({}){}",
                        text(label)?,
                        printer.text(labels.untrusted, false)?,
                        bidi::trim_end(&separator)
                    ),
                    false,
                    &mut lines,
                );
                for line in body {
                    let escaped = if printer.public {
                        printer.text(line, true)?.into_owned()
                    } else {
                        single(&manyui_core::escape_untrusted(line))?.to_owned()
                    };
                    push(format!("{indent}  | {escaped}"), false, &mut lines);
                }
            }
            Widget::Slot { id } => {
                let content = view
                    .and_then(|view| view.slot(id))
                    .ok_or(DocumentRenderError::OnScreenOnly)?;
                match content.expose_for_display() {
                    Exposed::Text(text) => {
                        if !is_printable_line(text) {
                            return Err(LayoutError::OnScreenText);
                        }
                    }
                    Exposed::Matrix { fallback, .. } => {
                        single(fallback)?;
                    }
                }
                lines.push(Out::OnScreen { indent, content });
            }
            Widget::Choice(choice) => {
                if numbered {
                    number += 1;
                }
                let suffix = if choice.enabled {
                    String::new()
                } else {
                    format!(" [{}]", printer.text(labels.unavailable, false)?)
                };
                let label = text(&choice.label)?;
                let line = if numbered {
                    let marker = if options.focused_choice == Some(choice.id.as_str()) {
                        "> "
                    } else {
                        "  "
                    };
                    format!("{indent}{marker}{number}) {label}{suffix}")
                } else if options.numbered {
                    // Outside the active region (MUI-070 LR-37): no number,
                    // and no ID, which line mode's numbered syntax never
                    // takes.
                    format!("{indent}  - {label}{suffix}")
                } else {
                    // The ID is what a person types: shown literal, so
                    // that no character of it is hidden or applied.
                    format!(
                        "{indent}- {label} ({}){suffix}",
                        printer.text(&choice.id, true)?
                    )
                };
                push(line, numbered || !options.numbered, &mut lines)
            }
        }
    }
    // The active region ends the screen's body, and no footer follows.
    if let Some((_, text)) = regions_line.take() {
        push(text, true, &mut lines);
    }
    if options.numbered {
        // A number must never name two things (MUI-031): on a screen with
        // regions, within the active region, the only one numbered.
        if collections > 1 || (collections == 1 && number > 0) {
            return Err(DocumentRenderError::AmbiguousChoice.into());
        }
        let ambiguous = lines.iter().any(|line| match line {
            Out::Line { text, choice } => !choice && printer.reads_like_choice(text),
            Out::OnScreen { content, .. } => match content.expose_for_display() {
                Exposed::Text(text) => looks_like_choice(text),
                Exposed::Matrix { fallback, .. } => looks_like_choice(fallback),
            },
        });
        if ambiguous {
            return Err(DocumentRenderError::AmbiguousChoice.into());
        }
    }
    // A right-to-left document is mirrored line by line (UT-20), once every
    // line is laid out and checked in logical order.
    if printer.rtl {
        for line in &mut lines {
            if let Out::Line { text, .. } = line {
                *text = printer.mirrored(text, options.columns);
            }
        }
    }
    Ok(lines)
}

/// Tree levels indented in line mode; deeper rows show their depth.
pub use manyui_core::TREE_INDENT_LEVELS;

fn write_lines(
    out: &mut impl Write,
    lines: &[Out<'_>],
    options: &LineOptions<'_>,
) -> std::io::Result<()> {
    for line in lines {
        match line {
            Out::Line { text, .. } => writeln!(out, "{text}")?,
            Out::OnScreen { indent, content } => write_on_screen(out, indent, content, options)?,
        }
    }
    Ok(())
}

/// On-screen text byte for byte, or the QR code cell by cell: no copy of the
/// content is built here.
fn write_on_screen(
    out: &mut impl Write,
    indent: &str,
    content: &OnScreen,
    options: &LineOptions<'_>,
) -> std::io::Result<()> {
    match content.expose_for_display() {
        Exposed::Text(text) => {
            out.write_all(indent.as_bytes())?;
            out.write_all(text.as_bytes())?;
            out.write_all(b"\n")
        }
        Exposed::Matrix {
            width,
            modules,
            fallback,
        } => {
            let (columns, rows) = manyui_core::qr_half_block_size(width);
            if options
                .columns
                .is_some_and(|available| columns <= available)
            {
                let mut cell = [0; 4];
                for row in 0..rows {
                    for x in 0..columns {
                        let block = manyui_core::qr_half_block(width, modules, x, row);
                        out.write_all(block.encode_utf8(&mut cell).as_bytes())?;
                    }
                    out.write_all(b"\n")?;
                }
                Ok(())
            } else {
                writeln!(out, "{indent}{fallback}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use manyui_core::{OnScreen, PrivateView, StepState};

    fn notice(key: &str) -> PrivateView {
        let document = Document::new(
            "n".into(),
            "Recovery key".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![
                    Widget::Warning {
                        id: "w".into(),
                        text: "It stays in this terminal's history.".into(),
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
        PrivateView::new(
            document,
            vec![
                ("key".into(), OnScreen::text(key.into())),
                (
                    "qr".into(),
                    OnScreen::matrix(1, vec![true], "QR code too wide".into()).unwrap(),
                ),
            ],
        )
        .unwrap()
    }

    #[test]
    fn private_view_is_written_directly_with_qr_or_fallback() {
        let options = |columns| LineOptions {
            numbered: true,
            focused_choice: Some("ack"),
            columns,
            hidden_line: None,
            terminal_bidi: false,
            active_region: None,
        };
        let mut out = Vec::new();
        write_private_view(
            &mut out,
            &notice("KEY-1"),
            &Labels::english(),
            &options(Some(80)),
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        // One module plus the quiet zone: 5 columns, 3 half-block rows.
        assert_eq!(
            text,
            "Recovery key\nWarning: It stays in this terminal's history.\nKEY-1\n\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\n\u{2588}\u{2588}\u{2584}\u{2588}\u{2588}\n\u{2580}\u{2580}\u{2580}\u{2580}\u{2580}\n> 1) I have written it down\n"
        );
        let mut out = Vec::new();
        write_private_view(
            &mut out,
            &notice("KEY-1"),
            &Labels::english(),
            &options(Some(4)),
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\nQR code too wide\n") && !text.contains('\u{2588}'));

        let mut out = Vec::new();
        assert!(matches!(
            write_private_view(
                &mut out,
                &notice("KEY\u{1b}[2J"),
                &Labels::english(),
                &options(None)
            ),
            Err(PrivateWriteError::UnsupportedOnScreenText)
        ));
        assert!(out.is_empty(), "nothing written before refusing");
    }

    fn one(widget: Widget) -> Document {
        Document::new("s".into(), "T".into(), widget).unwrap()
    }

    fn numbered() -> LineOptions<'static> {
        LineOptions {
            numbered: true,
            ..LineOptions::default()
        }
    }

    #[test]
    fn every_printed_field_shows_its_controls_escaped() {
        let labels = Labels::english();
        let printed = |widget: Widget, options: &LineOptions<'_>| {
            render_document_lines(&one(widget), &labels, options).unwrap()
        };
        let choice = |id: &str, label: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: label.into(),
                enabled: true,
            })
        };
        // Escapes in a progress unit, a choice ID, a line break in a label
        // (a hardware-supplied disk model faking a line), an elapsed time
        // (MUI-057, UT-02): shown, never written raw, never a refusal.
        for (widget, options, expected) in [
            (
                Widget::Progress {
                    id: "p".into(),
                    label: "Copy".into(),
                    done: 1,
                    total: Some(2),
                    unit: Some("paths\u{1b}]0;x\u{7}".into()),
                },
                LineOptions::default(),
                "T\nCopy: 1/2 paths<ESC>]0;x<U+0007>\n",
            ),
            (
                choice("a\u{1b}[2J", "A"),
                LineOptions::default(),
                "T\n- A (a<ESC>[2J)\n",
            ),
            (
                choice("a", "X\n> 2) EXAMPLE SSD"),
                numbered(),
                "T\n  1) X<LF>> 2) EXAMPLE SSD\n",
            ),
            (
                Widget::Step {
                    id: "s".into(),
                    label: "Copy\n[x] Verify".into(),
                    state: StepState::Started,
                },
                LineOptions::default(),
                "T\n[ ] Copy<LF>[x] Verify\n",
            ),
            (
                Widget::Elapsed {
                    id: "e".into(),
                    label: "Elapsed\u{1b}[2J".into(),
                    seconds: 1,
                    running: true,
                    frame: 0,
                },
                LineOptions::default(),
                "T\n| Elapsed<ESC>[2J: 0:01\n",
            ),
            // A bell, as the notation of untrusted text writes it.
            (
                Widget::Text {
                    id: "t".into(),
                    text: "Done\u{7}".into(),
                },
                LineOptions::default(),
                "T\nDone<U+0007>\n",
            ),
        ] {
            let text = printed(widget, &options);
            assert_eq!(text, expected);
            assert!(
                !text.chars().any(|c| c.is_control() && c != '\n'),
                "{text:?}"
            );
        }
        assert!(!is_printable_line("Type S1\u{1b}[8m: "));
        assert!(!is_printable_line("\u{200B}2) Proceed"));
        assert!(!is_printable_line("Proceed\u{FEFF}"));
        assert!(is_printable_line("Type S1: "));
    }

    #[test]
    fn bidirectional_characters_apply_within_their_field_only() {
        let labels = Labels::english();
        let choice = |label: &str| {
            one(Widget::Choice(Choice {
                id: "a".into(),
                label: label.into(),
                enabled: true,
            }))
        };
        // Public text applies an override, within its own isolate...
        assert_eq!(
            render_document_lines(&choice("EXAMPLE \u{202E}DSS"), &labels, &numbered()).unwrap(),
            "T\n  1) EXAMPLE SSD\n"
        );
        // ...and text the host marks literal shows it, unapplied (UT-13).
        let literal = choice("EXAMPLE \u{202E}DSS").with_literal("a").unwrap();
        assert_eq!(
            render_document_lines(&literal, &labels, &numbered()).unwrap(),
            "T\n  1) EXAMPLE <U+202E>DSS\n"
        );
        let text = one(Widget::Text {
            id: "t".into(),
            text: "left \u{2067}right".into(),
        });
        assert_eq!(render_document(&text).unwrap(), "T\nleft right\n");
        // A leading invisible character cannot hide a choice's shape.
        let fake = one(Widget::Text {
            id: "t".into(),
            text: "\u{200B}\u{2066}2) Proceed".into(),
        });
        assert_eq!(
            render_document_lines(&fake, &labels, &numbered()),
            Err(DocumentRenderError::AmbiguousChoice)
        );
    }

    #[test]
    fn steps_and_elapsed_time_are_plain_lines() {
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Step {
                        id: "a".into(),
                        label: "Copy".into(),
                        state: StepState::Done,
                    },
                    Widget::Step {
                        id: "b".into(),
                        label: "Verify".into(),
                        state: StepState::Failed,
                    },
                    Widget::Elapsed {
                        id: "e".into(),
                        label: "Elapsed".into(),
                        seconds: 125,
                        running: true,
                        frame: 6,
                    },
                    Widget::Elapsed {
                        id: "f".into(),
                        label: "Total".into(),
                        seconds: 9,
                        running: false,
                        frame: 0,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(
            render_document_with_labels(&document, &Labels::english()).unwrap(),
            "T\n[x] Copy\n[!] Verify\n- Elapsed: 2:05\nTotal: 0:09\n"
        );
    }

    #[test]
    fn a_hidden_line_replaces_only_paragraph_lines_that_read_like_choices() {
        let labels = Labels::english();
        let options = LineOptions {
            numbered: true,
            hidden_line: Some("[line not shown]"),
            ..LineOptions::default()
        };
        let document = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Muted {
                        id: "a".into(),
                        text: "1) error: no such device\nkept\n\u{1b}[31mred".into(),
                    },
                    Widget::Warning {
                        id: "b".into(),
                        text: "Touch the security key".into(),
                    },
                ],
            },
        )
        .unwrap();
        // A control is shown escaped (MUI-057), not hidden.
        assert_eq!(
            render_document_lines(&document, &labels, &options).unwrap(),
            "T\n[line not shown]\nkept\n<ESC>[31mred\nWarning: Touch the security key\n"
        );
        // Footer content is never hidden: escaped, or refused when it reads
        // like a choice.
        let footed = one(Widget::Text {
            id: "t".into(),
            text: "x".into(),
        })
        .with_footer(vec![Widget::Warning {
            id: "w".into(),
            text: "Touch\u{1b}[8m the key".into(),
        }])
        .unwrap();
        assert_eq!(
            render_document_lines(&footed, &labels, &options).unwrap(),
            "T\nx\nWarning: Touch<ESC>[8m the key\n"
        );
        let footed = one(Widget::Text {
            id: "t".into(),
            text: "x".into(),
        })
        .with_footer(vec![Widget::Text {
            id: "w".into(),
            text: "2) Touch the key".into(),
        }])
        .unwrap();
        assert_eq!(
            render_document_lines(&footed, &labels, &options),
            Err(DocumentRenderError::AmbiguousChoice)
        );
        // Anything but paragraph text is escaped, never hidden.
        let step = one(Widget::Step {
            id: "s".into(),
            label: "Copy\u{1b}[2J".into(),
            state: StepState::Started,
        });
        assert_eq!(
            render_document_lines(&step, &labels, &options).unwrap(),
            "T\n[ ] Copy<ESC>[2J\n"
        );
        // A placeholder must itself be printable and not read like a choice.
        let text = one(Widget::Text {
            id: "t".into(),
            text: "x".into(),
        });
        for hidden in ["2) hidden", "\u{1b}[2J"] {
            let options = LineOptions {
                hidden_line: Some(hidden),
                ..options
            };
            assert!(render_document_lines(&text, &labels, &options).is_err());
        }
    }

    fn columns() -> Vec<manyui_core::Column> {
        vec![
            manyui_core::Column {
                header: "Name".into(),
                align: manyui_core::Align::Start,
            },
            manyui_core::Column {
                header: "Size".into(),
                align: manyui_core::Align::End,
            },
        ]
    }

    fn table_row(id: &str, name: &str, size: &str) -> manyui_core::TableRow {
        manyui_core::TableRow {
            id: id.into(),
            cells: vec![name.into(), size.into()],
        }
    }

    fn table(rows: Vec<manyui_core::TableRow>, window: Option<manyui_core::Window>) -> Widget {
        Widget::Table {
            id: "t".into(),
            columns: columns(),
            sort: Some(manyui_core::Sort {
                column: 1,
                direction: manyui_core::SortDirection::Descending,
            }),
            rows,
            window,
            focused: None,
        }
    }

    #[test]
    fn table_rows_are_numbered_by_absolute_position_with_aligned_columns() {
        let document = one(table(
            vec![
                table_row("a", "alpha", "1 KiB"),
                table_row("b", "beta", "12 MiB"),
            ],
            Some(manyui_core::Window {
                offset: 9,
                total: 120,
            }),
        ));
        let options = LineOptions {
            focused_choice: Some("b"),
            ..numbered()
        };
        assert_eq!(
            render_document_lines(&document, &Labels::english(), &options).unwrap(),
            "T\n      Name   Size v\n  10) alpha   1 KiB\n> 11) beta   12 MiB\n[10-11/120]\n"
        );
        assert_eq!(
            render_document(&document).unwrap(),
            "T\n    Name   Size v\n10) alpha   1 KiB\n11) beta   12 MiB\n[10-11/120]\n"
        );
        let empty = one(table(
            Vec::new(),
            Some(manyui_core::Window {
                offset: 0,
                total: 0,
            }),
        ));
        assert_eq!(
            render_document_lines(&empty, &Labels::english(), &numbered()).unwrap(),
            "T\n     Name  Size v\n[0/0]\n"
        );
    }

    #[test]
    fn tree_rows_show_depth_expansion_and_the_path_of_a_window() {
        let row = |id: &str, depth, expandable, expanded, size: &str| manyui_core::TreeRow {
            id: id.into(),
            depth,
            expandable,
            expanded,
            cells: vec![id.into(), size.into()],
        };
        let document = one(Widget::Tree {
            id: "t".into(),
            columns: columns(),
            rows: vec![
                row("docs", 2, true, true, "3 MiB"),
                row("a.txt", 3, false, false, "1 MiB"),
                row("pics", 2, true, false, "2 MiB"),
            ],
            window: Some(manyui_core::Window {
                offset: 4,
                total: 50,
            }),
            ancestors: vec!["home".into(), "alice".into()],
            focused: None,
        });
        assert_eq!(
            render_document_lines(&document, &Labels::english(), &numbered()).unwrap(),
            concat!(
                "T\n",
                "home > alice\n",
                "     Name              Size\n",
                "  5)     [-] docs     3 MiB\n",
                "  6)           a.txt  1 MiB\n",
                "  7)     [+] pics     2 MiB\n",
                "[5-7/50]\n",
            )
        );
        let deep = one(Widget::Tree {
            id: "t".into(),
            columns: columns(),
            rows: vec![row("deep", usize::MAX, false, false, "1 B")],
            window: Some(manyui_core::Window {
                offset: 0,
                total: 1,
            }),
            ancestors: Vec::new(),
            focused: None,
        });
        let text = render_document(&deep).unwrap();
        let line = text.lines().nth(2).unwrap();
        let lead = format!(
            "{}(depth {})     ",
            "  ".repeat(TREE_INDENT_LEVELS),
            usize::MAX
        );
        assert_eq!(line, format!("1) {lead}deep   1 B"));
    }

    #[test]
    fn a_number_never_names_two_things() {
        let choice = Widget::Choice(Choice {
            id: "back".into(),
            label: "Back".into(),
            enabled: true,
        });
        let rows = || vec![table_row("a", "alpha", "1 KiB")];
        let group = |children| {
            one(Widget::Group {
                id: "g".into(),
                label: String::new(),
                children,
            })
        };
        let with_choice = group(vec![table(rows(), None), choice]);
        let two = group(vec![
            table(rows(), None),
            Widget::Table {
                id: "u".into(),
                columns: columns(),
                sort: None,
                rows: rows(),
                window: None,
                focused: None,
            },
        ]);
        for document in [&with_choice, &two] {
            assert_eq!(
                render_document_lines(document, &Labels::english(), &numbered()),
                Err(DocumentRenderError::AmbiguousChoice)
            );
            // Choices named by ID and rows by position do not collide.
            assert!(render_document(document).is_ok());
        }
        // A header that reads like a row number is refused too.
        let mut fake = columns();
        fake[0].header = "2) alpha".into();
        let fake = one(Widget::Table {
            id: "t".into(),
            columns: fake,
            sort: None,
            rows: rows(),
            window: None,
            focused: None,
        });
        assert_eq!(
            render_document_lines(&fake, &Labels::english(), &numbered()),
            Err(DocumentRenderError::AmbiguousChoice)
        );
    }

    #[test]
    fn an_override_in_a_cell_header_or_ancestor_ends_with_it() {
        let bad = "a\u{202E}bc";
        // The override reverses the rest of its cell, never the next
        // column (UT-10, UT-11).
        let document = one(table(vec![table_row("x", bad, "1")], None));
        assert_eq!(
            render_document(&document).unwrap(),
            "T\n   Name  Size v\n1) acb        1\n"
        );
        // A literal column shows it (UT-13).
        let literal = document.clone().with_literal_column("t", 0).unwrap();
        assert_eq!(
            render_document(&literal).unwrap(),
            "T\n   Name         Size v\n1) a<U+202E>bc       1\n"
        );
        let mut header = columns();
        header[1].header = bad.into();
        let headed = one(Widget::Table {
            id: "t".into(),
            columns: header,
            sort: None,
            rows: Vec::new(),
            window: None,
            focused: None,
        });
        assert_eq!(render_document(&headed).unwrap(), "T\n   Name  acb\n");
        let tree = one(Widget::Tree {
            id: "t".into(),
            columns: columns(),
            rows: vec![manyui_core::TreeRow {
                id: "x".into(),
                depth: 2,
                expandable: false,
                expanded: false,
                cells: vec!["x".into(), "1".into()],
            }],
            window: Some(manyui_core::Window {
                offset: 3,
                total: 9,
            }),
            ancestors: vec![bad.into(), "home".into()],
            focused: None,
        });
        let text = render_document_lines(&tree, &Labels::english(), &numbered()).unwrap();
        assert!(text.starts_with("T\nacb > home\n"), "{text}");
    }

    #[test]
    fn tiles_print_their_fallback_and_leave_the_items_to_the_equivalent() {
        let tiles = |fallback: &str| {
            one(Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "map".into(),
                        equivalent: "t".into(),
                        tiles: Vec::new(),
                        selected: None,
                        shading: manyui_core::Shading::Flat,
                        fallback: fallback.into(),
                    },
                    table(vec![table_row("a", "alpha", "1 KiB")], None),
                ],
            })
        };
        assert_eq!(
            render_document_lines(
                &tiles("(treemap not shown)"),
                &Labels::english(),
                &numbered()
            )
            .unwrap(),
            "T\n(treemap not shown)\n     Name   Size v\n  1) alpha   1 KiB\n"
        );
        assert_eq!(
            render_document_lines(&tiles(""), &Labels::english(), &numbered()).unwrap(),
            "T\n     Name   Size v\n  1) alpha   1 KiB\n"
        );
        // The fallback is printed as any field, and can never read like a
        // row.
        assert!(
            render_document_lines(&tiles("a\u{202E}bc"), &Labels::english(), &numbered())
                .unwrap()
                .starts_with("T\nacb\n")
        );
        assert_eq!(
            render_document_lines(&tiles("1) alpha"), &Labels::english(), &numbered()),
            Err(DocumentRenderError::AmbiguousChoice)
        );
    }

    #[test]
    fn paragraphs_are_split_and_cannot_fake_a_numbered_choice() {
        let labels = Labels::english();
        let warning = one(Widget::Warning {
            id: "w".into(),
            text: "First line\nsecond line".into(),
        });
        assert_eq!(
            render_document_lines(&warning, &labels, &numbered()).unwrap(),
            "T\nWarning: First line\n         second line\n"
        );
        for text in [
            "2) EXAMPLE SSD",
            "Model\n> 2) EXAMPLE SSD",
            "  12) x",
            "\u{00A0}2) Proceed",
            "\u{3000}2) Proceed",
            "2\u{FF09} Proceed",
            "\u{FF12}) Proceed",
            "\u{FF1E} 2 ) Proceed",
        ] {
            let doc = one(Widget::Text {
                id: "t".into(),
                text: text.into(),
            });
            assert_eq!(
                render_document_lines(&doc, &labels, &numbered()),
                Err(DocumentRenderError::AmbiguousChoice),
                "{text:?}"
            );
            // Without numbers, nothing can be mistaken for one.
            assert!(render_document_lines(&doc, &labels, &LineOptions::default()).is_ok());
        }
    }

    #[test]
    fn numbered_choices_keep_disabled_numbers_and_controls_are_escaped() {
        let doc = |label: &str| {
            Document::new(
                "s".into(),
                "Network".into(),
                Widget::Group {
                    id: "g".into(),
                    label: String::new(),
                    children: vec![
                        Widget::Choice(Choice {
                            id: "a".into(),
                            label: "No proxy".into(),
                            enabled: true,
                        }),
                        Widget::Choice(Choice {
                            id: "b".into(),
                            label: label.into(),
                            enabled: false,
                        }),
                        Widget::Choice(Choice {
                            id: "c".into(),
                            label: "Other".into(),
                            enabled: true,
                        }),
                    ],
                },
            )
            .unwrap()
        };
        let options = LineOptions {
            numbered: true,
            focused_choice: Some("c"),
            columns: None,
            hidden_line: None,
            terminal_bidi: false,
            active_region: None,
        };
        assert_eq!(
            render_document_lines(&doc("Blocked"), &Labels::english(), &options).unwrap(),
            "Network\n  1) No proxy\n  2) Blocked [unavailable]\n> 3) Other\n"
        );
        assert_eq!(
            render_document_lines(&doc("Bad\u{1b}]0;x\u{7}"), &Labels::english(), &options)
                .unwrap(),
            "Network\n  1) No proxy\n  2) Bad<ESC>]0;x<U+0007> [unavailable]\n> 3) Other\n"
        );
    }
    #[test]
    fn documents_with_on_screen_slots_are_refused() {
        let doc = Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![Widget::Slot { id: "key".into() }],
            },
        )
        .unwrap();
        assert_eq!(
            render_document(&doc),
            Err(DocumentRenderError::OnScreenOnly)
        );
    }

    use super::*;
    use manyui_core::{CheckState, Choice, Error, FieldValue, Interaction};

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
            ],
        }
    }

    #[test]
    fn displays_ids_and_disabled_choices() {
        assert_eq!(
            render(&screen()),
            "Choose\n- First (a)\n- Second (b) [unavailable]\n"
        );
    }

    #[test]
    fn parse_and_core_validate_explicit_choice_without_executing() {
        let mut interaction = Interaction::new(screen()).unwrap();
        let Input::Select(disabled) = parse(interaction.screen(), &["b".into()]).unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(interaction.select(&disabled), Err(Error::DisabledChoice));
        let Input::Select(unknown) = parse(interaction.screen(), &["missing".into()]).unwrap()
        else {
            panic!("expected selection")
        };
        assert_eq!(interaction.select(&unknown), Err(Error::UnknownChoice));
        let Input::Select(enabled) = parse(interaction.screen(), &["a".into()]).unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(interaction.select(&enabled).unwrap().choice_id, "a");
    }

    #[test]
    fn help_and_invalid_arguments_do_not_select() {
        let s = screen();
        assert_eq!(parse(&s, &["--help".into()]), Ok(Input::Help));
        assert_eq!(parse(&s, &[]), Err(ArgumentError::MissingChoice));
        assert_eq!(
            parse(&s, &["--unknown".into()]),
            Err(ArgumentError::UnsupportedOption)
        );
        assert!(matches!(
            parse(&s, &["--".into(), "-id".into()]),
            Ok(Input::Select(_))
        ));
        assert_eq!(
            parse(&s, &["a".into(), "b".into()]),
            Err(ArgumentError::ExtraArguments)
        );
    }

    #[test]
    fn document_projection_preserves_groups_text_and_order() {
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
        assert_eq!(
            render_document(&document).unwrap(),
            "Title\nGroup\n  Details\n  - First (a)\n  - Second (b) [unavailable]\n"
        );
        assert_eq!(
            parse(&document.choice_screen(), &["a".into()]),
            Ok(Input::Select(Select {
                screen_id: "screen".into(),
                choice_id: "a".into()
            }))
        );
    }

    /// MUI-047: a secret entry prints exactly as the text field Installer
    /// builds today, in the body and the footer, wrapped like it.
    #[test]
    fn a_secret_entry_prints_exactly_as_its_text() {
        use manyui_core::{secret_entry_text, SecretRepeat};
        let cases = [
            ("Passphrase", Some(SecretRepeat::First), 4, true),
            ("Passphrase", Some(SecretRepeat::Second), 0, false),
            ("PIN", None, 6, false),
            ("", Some(SecretRepeat::First), 3, true),
            ("Passphrase", None, 300, true),
        ];
        for (label, repeat, length, cursor) in cases {
            let screen = |field: Widget, in_footer: bool| {
                let intro = Widget::Text {
                    id: "intro".into(),
                    text: "Choose a passphrase.".into(),
                };
                if in_footer {
                    Document::new("s".into(), "Encryption".into(), intro)
                        .unwrap()
                        .with_footer(vec![field])
                        .unwrap()
                } else {
                    Document::new(
                        "s".into(),
                        "Encryption".into(),
                        Widget::Group {
                            id: "root".into(),
                            label: String::new(),
                            children: vec![intro, field],
                        },
                    )
                    .unwrap()
                }
            };
            for in_footer in [false, true] {
                let as_text = screen(
                    Widget::Text {
                        id: "field".into(),
                        text: secret_entry_text(label, repeat, length, cursor),
                    },
                    in_footer,
                );
                let as_entry = screen(
                    Widget::SecretEntry {
                        id: "field".into(),
                        label: label.into(),
                        repeat,
                        length,
                        cursor,
                    },
                    in_footer,
                );
                assert_eq!(
                    render_document_with_labels(&as_entry, &Labels::english()).unwrap(),
                    render_document_with_labels(&as_text, &Labels::english()).unwrap(),
                    "{label:?} {repeat:?} {length} {cursor} footer={in_footer}"
                );
            }
        }
    }

    #[test]
    fn the_separator_joins_every_label_to_its_value() {
        // A marker separator (MUI-049): it appears wherever a label meets
        // its value, and no `": "` is left.
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let doc = Document::new(
            "s".into(),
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
                    Widget::Progress {
                        id: "g".into(),
                        label: "Copy".into(),
                        done: 1,
                        total: Some(2),
                        unit: None,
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
        let text = render_document_with_labels(&doc, &labels).unwrap();
        for joined in [
            "Disk => sda",
            "Network => passed",
            "Warning => Erases",
            "Copy => ",
            "Phase => Ready",
            "Time => 1:05",
            "Passphrase => ***",
            "Log (unverified) =>\n",
        ] {
            assert!(text.contains(joined), "{joined}\n{text}");
        }
        assert!(!text.contains(": "), "{text}");
        // A separator never breaks a line: its control is shown.
        let broken = Labels {
            separator: ":\n",
            ..Labels::english()
        };
        let text = render_document_with_labels(&doc, &broken).unwrap();
        assert!(text.contains("Disk:<LF>sda\n"), "{text}");
    }

    #[test]
    fn information_states_are_distinct_and_localizable() {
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
            "s".into(),
            "Informations".into(),
            Widget::Group {
                id: "root".into(),
                label: "Résultats".into(),
                children: vec![
                    Widget::Field {
                        id: "known".into(),
                        label: "Nom".into(),
                        value: FieldValue::Known("Produit".into()),
                    },
                    Widget::Field {
                        id: "unknown".into(),
                        label: "Révision".into(),
                        value: FieldValue::Unknown,
                    },
                    Widget::Field {
                        id: "missing".into(),
                        label: "Profil".into(),
                        value: FieldValue::NotProvided,
                    },
                    Widget::Check {
                        id: "ok".into(),
                        label: "A".into(),
                        state: CheckState::Passed,
                    },
                    Widget::Check {
                        id: "fail".into(),
                        label: "B".into(),
                        state: CheckState::Failed,
                    },
                    Widget::Check {
                        id: "skip".into(),
                        label: "C".into(),
                        state: CheckState::Skipped,
                    },
                    Widget::Check {
                        id: "wait".into(),
                        label: "D".into(),
                        state: CheckState::Pending,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(render_document_with_labels(&doc, &labels).unwrap(), "Informations\nRésultats\n  Nom: Produit\n  Révision: inconnu\n  Profil: absent\n  A: réussi\n  B: échoué\n  C: ignoré\n  D: en attente\n");
    }

    #[test]
    fn console_widgets_are_drawn_apart_and_never_numbered() {
        use manyui_core::{Align, Column, FilterOption, LinkTarget, StatusTone, TableRow};
        let table = Widget::Table {
            id: "t".into(),
            columns: vec![
                Column {
                    header: "Kind".into(),
                    align: Align::Start,
                },
                Column {
                    header: "Message".into(),
                    align: Align::Start,
                },
            ],
            sort: None,
            rows: vec![TableRow {
                id: "r".into(),
                cells: vec!["Drain".into(), "a\u{1B}[2J<ESC>\u{200B}".into()],
            }],
            window: None,
            focused: None,
        };
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                Widget::Link {
                    id: "back".into(),
                    label: "Nodes".into(),
                    target: LinkTarget::Route("nodes".into()),
                },
                Widget::Link {
                    id: "docs".into(),
                    label: "Docs".into(),
                    target: LinkTarget::External("https://example.org/d".into()),
                },
                Widget::Status {
                    id: "phase".into(),
                    label: "Phase".into(),
                    value: "NotReady".into(),
                    tone: StatusTone::Critical,
                },
                Widget::Status {
                    id: "conn".into(),
                    label: "Stream".into(),
                    value: "live".into(),
                    tone: StatusTone::Positive,
                },
                Widget::Filter {
                    id: "kind".into(),
                    applies_to: "t".into(),
                    label: "Kind".into(),
                    options: vec![
                        FilterOption {
                            id: "all".into(),
                            label: "All".into(),
                        },
                        FilterOption {
                            id: "drain".into(),
                            label: "Drain".into(),
                        },
                    ],
                    selected: Some("drain".into()),
                },
                table,
                Widget::Pager {
                    id: "p".into(),
                    applies_to: "t".into(),
                    label: "Events 51 to 100".into(),
                    previous: true,
                    next: false,
                },
                Widget::Untrusted {
                    id: "log".into(),
                    label: "Run log".into(),
                    lines: vec!["  2) Show it".into(), "\u{1B}]0;x\u{7}".into()],
                },
            ],
        };
        let document = Document::new("s".into(), "Node n1".into(), root)
            .unwrap()
            .with_untrusted_column("t", 1)
            .unwrap();
        assert_eq!(
            render_document(&document).unwrap(),
            "Node n1\n\
             Nodes <nodes>\n\
             Docs <https://example.org/d>\n\
             Phase: NotReady (critical)\n\
             Stream: live\n\
             Kind: [ ] All  [x] Drain\n   \
             Kind   Message (unverified)\n\
             1) Drain  a<ESC>[2J<<ESC><U+200B>\n\
             < Events 51 to 100\n\
             Run log (unverified):\n  \
             |   2) Show it\n  \
             | <ESC>]0;x<U+0007>\n"
        );
    }

    #[test]
    fn untrusted_text_never_reads_as_a_numbered_choice() {
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                Widget::Choice(Choice {
                    id: "ok".into(),
                    label: "Continue".into(),
                    enabled: true,
                }),
                Widget::Untrusted {
                    id: "u".into(),
                    label: "Note".into(),
                    lines: vec!["1) Continue".into(), "2) Erase the disk".into()],
                },
            ],
        };
        let document = Document::new("s".into(), "T".into(), root).unwrap();
        let options = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        let text = render_document_lines(&document, &Labels::english(), &options).unwrap();
        assert_eq!(
            text,
            "T\n  1) Continue\nNote (unverified):\n  | 1) Continue\n  | 2) Erase the disk\n"
        );
    }

    const HEBREW: &str = "\u{5E9}\u{5DC}\u{5D5}\u{5DD}";

    fn reversed(text: &str) -> String {
        text.chars().rev().collect()
    }

    #[test]
    fn right_to_left_text_is_printed_in_visual_order() {
        // A mixed-direction file name: the Hebrew run and the number after
        // it are reversed, the rest keeps its order (UAX #9).
        let name = format!("report-{HEBREW}-2.pdf");
        let document = one(table(vec![table_row("a", &name, "1 KiB")], None));
        let shown = format!("report-2-{}.pdf", reversed(HEBREW));
        assert_eq!(
            render_document(&document).unwrap(),
            format!("T\n   Name{}Size v\n1) {shown}   1 KiB\n", " ".repeat(15))
        );
        // A right-to-left document: a field without a strong character
        // takes its direction (UT-05).
        let rtl = one(Widget::Text {
            id: "t".into(),
            text: "12 - 34".into(),
        })
        .with_dir(Direction::Rtl);
        assert_eq!(render_document(&rtl).unwrap(), "T\n34 - 12\n");
        // Left to right, the same document prints as before.
        let ltr = one(Widget::Text {
            id: "t".into(),
            text: "12 - 34".into(),
        });
        assert_eq!(render_document(&ltr).unwrap(), "T\n12 - 34\n");
    }

    #[test]
    fn a_bidi_terminal_gets_logical_order_with_balanced_isolates() {
        let text = one(Widget::Text {
            id: "t".into(),
            text: format!("{HEBREW}\u{2067}x"),
        });
        let options = LineOptions {
            terminal_bidi: true,
            ..LineOptions::default()
        };
        assert_eq!(
            render_document_lines(&text, &Labels::english(), &options).unwrap(),
            format!("T\n\u{2067}{HEBREW}\u{2067}x\u{2069}\u{2069}\n")
        );
        assert_eq!(
            render_document(&text).unwrap(),
            format!("T\nx{}\n", reversed(HEBREW))
        );
    }

    #[test]
    fn a_right_to_left_separator_is_isolated_against_its_label() {
        // The separator is a field without a strong character: in a
        // right-to-left document it takes an RLI (UT-05), never an LRI, so
        // the colon stays against the label and the space before the value.
        let field = one(Widget::Field {
            id: "f".into(),
            label: HEBREW.into(),
            value: FieldValue::Known("sda".into()),
        })
        .with_dir(Direction::Rtl);
        let options = LineOptions {
            terminal_bidi: true,
            ..LineOptions::default()
        };
        // Each line starts with a right-to-left mark, so that the terminal
        // takes it as a right-to-left paragraph, the label on the right
        // (UT-20); a left-to-right value is in an LRI (UT-10).
        assert_eq!(
            render_document_lines(&field, &Labels::english(), &options).unwrap(),
            format!(
                "\u{200F}\u{2066}T\u{2069}\n\
                 \u{200F}\u{2067}{HEBREW}\u{2069}\u{2067}: \u{2069}\u{2066}sda\u{2069}\n"
            )
        );
        // In visual order, the value on the left of the separator.
        assert_eq!(
            render_document(&field).unwrap(),
            format!("T\nsda :{}\n", reversed(HEBREW))
        );
    }

    /// The playground's right-to-left example (MUI-067): a settings screen
    /// in Arabic.
    const TITLE: &str = "\u{627}\u{644}\u{625}\u{639}\u{62F}\u{627}\u{62F}\u{627}\u{62A}";
    const INTRO: &str = "\u{627}\u{62E}\u{62A}\u{631} \u{644}\u{63A}\u{629} \
                         \u{627}\u{644}\u{648}\u{627}\u{62C}\u{647}\u{629}.";
    const ARABIC: &str = "\u{627}\u{644}\u{639}\u{631}\u{628}\u{64A}\u{629}";
    const VERSION: &str = "\u{627}\u{644}\u{625}\u{635}\u{62F}\u{627}\u{631}";
    const DEVICE: &str = "\u{627}\u{633}\u{645} \u{627}\u{644}\u{62C}\u{647}\u{627}\u{632}";

    fn settings() -> Document {
        let choice = |id: &str, label: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: label.into(),
                enabled: true,
            })
        };
        let field = |id: &str, label: &str, value: &str| Widget::Field {
            id: id.into(),
            label: label.into(),
            value: FieldValue::Known(value.into()),
        };
        Document::new(
            "language".into(),
            TITLE.into(),
            Widget::Group {
                id: "main".into(),
                label: String::new(),
                children: vec![
                    Widget::Text {
                        id: "intro".into(),
                        text: INTRO.into(),
                    },
                    choice("arabic", ARABIC),
                    choice("english", "English"),
                    field("version", VERSION, "1.2.0"),
                    field("device", DEVICE, "node-a"),
                ],
            },
        )
        .unwrap()
        .with_dir(Direction::Rtl)
        .with_ok()
        .with_back()
    }

    #[test]
    fn a_right_to_left_document_is_mirrored_in_visual_order() {
        // Each line a right-to-left paragraph (UT-20): its start on the
        // right, a label right of its value, a marker right of its label.
        let lines = [
            reversed(TITLE),
            reversed(INTRO),
            format!("(arabic) {} -", reversed(ARABIC)),
            "(english) English -".to_owned(),
            format!("1.2.0 :{}", reversed(VERSION)),
            format!("node-a :{}", reversed(DEVICE)),
        ];
        let expected: String = lines.iter().map(|line| format!("{line}\n")).collect();
        assert_eq!(render_document(&settings()).unwrap(), expected);
        // Right-aligned when the width is known.
        let options = LineOptions {
            columns: Some(40),
            ..LineOptions::default()
        };
        let padded: String = lines.iter().map(|line| format!("{line:>40}\n")).collect();
        assert_eq!(
            render_document_lines(&settings(), &Labels::english(), &options).unwrap(),
            padded
        );
        // Numbered: the number and the focus marker on the right, mirrored.
        let options = LineOptions {
            numbered: true,
            focused_choice: Some("arabic"),
            ..LineOptions::default()
        };
        let text = render_document_lines(&settings(), &Labels::english(), &options).unwrap();
        let text: Vec<&str> = text.lines().collect();
        assert_eq!(text[2], format!("{} (1 <", reversed(ARABIC)));
        assert_eq!(text[3], "English (2  ");
        // A typed number still names the same choice: input is not mirrored.
        assert_eq!(
            parse(&settings().choice_screen(), &["arabic".into()]),
            Ok(Input::Select(Select {
                screen_id: "language".into(),
                choice_id: "arabic".into()
            }))
        );
    }

    #[test]
    fn a_right_to_left_document_starts_each_logical_line_with_a_mark() {
        let options = LineOptions {
            terminal_bidi: true,
            ..LineOptions::default()
        };
        let text = render_document_lines(&settings(), &Labels::english(), &options).unwrap();
        assert_eq!(
            text,
            format!(
                "\u{200F}\u{2067}{TITLE}\u{2069}\n\
                 \u{200F}\u{2067}{INTRO}\u{2069}\n\
                 \u{200F}- \u{2067}{ARABIC}\u{2069} (\u{2066}arabic\u{2069})\n\
                 \u{200F}- \u{2066}English\u{2069} (\u{2066}english\u{2069})\n\
                 \u{200F}\u{2067}{VERSION}\u{2069}\u{2067}: \u{2069}\u{2067}1.2.0\u{2069}\n\
                 \u{200F}\u{2067}{DEVICE}\u{2069}\u{2067}: \u{2069}\u{2066}node-a\u{2069}\n"
            )
        );
        // Every isolate is closed on its own line.
        for line in text.lines() {
            assert!(bidi::reopen(line).is_empty(), "{line:?}");
        }
    }

    #[test]
    fn a_right_to_left_table_is_mirrored_and_right_aligned() {
        let rows = vec![table_row("a", "alpha", "1 KiB")];
        let document = one(table(rows, None)).with_dir(Direction::Rtl);
        let options = LineOptions {
            columns: Some(20),
            ..LineOptions::default()
        };
        // Columns aligned at the start go right, the sizes, aligned at
        // the end, left; the row number on the right.
        assert_eq!(
            render_document_lines(&document, &Labels::english(), &options).unwrap(),
            format!("{:>20}\n    v Size   Name   \n    1 KiB   alpha (1\n", "T")
        );
        // A choice-like line is still refused, read from the right.
        let fake = one(Widget::Text {
            id: "t".into(),
            text: "2) Proceed".into(),
        })
        .with_dir(Direction::Rtl);
        assert_eq!(
            render_document_lines(&fake, &Labels::english(), &numbered()),
            Err(DocumentRenderError::AmbiguousChoice)
        );
    }

    #[test]
    fn a_private_view_still_refuses_controls_and_bidirectional_characters() {
        // UT-15: on-screen content, and every text of a private view, keep
        // the rules of MUI-043.
        let options = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        let mut out = Vec::new();
        assert!(matches!(
            write_private_view(
                &mut out,
                &notice("KEY\u{202E}1"),
                &Labels::english(),
                &options
            ),
            Err(PrivateWriteError::UnsupportedOnScreenText)
        ));
        let document = Document::new(
            "n".into(),
            "Recovery \u{202E}key".into(),
            Widget::Group {
                id: "body".into(),
                label: String::new(),
                children: vec![Widget::Slot { id: "key".into() }],
            },
        )
        .unwrap();
        let view = PrivateView::new(
            document,
            vec![("key".into(), OnScreen::text("KEY-1".into()))],
        )
        .unwrap();
        assert!(matches!(
            write_private_view(&mut out, &view, &Labels::english(), &options),
            Err(PrivateWriteError::Render(
                DocumentRenderError::UnsupportedControl
            ))
        ));
        assert!(out.is_empty(), "nothing written before refusing");
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::*;
    use manyui_core::{drawing_text, Choice, Labels, Stroke, StrokePoint};

    fn screen(widget: Widget) -> Document {
        Document::new(
            "pen".into(),
            "Tablet".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    widget,
                    Widget::Choice(Choice {
                        id: "done".into(),
                        label: "Done".into(),
                        enabled: true,
                    }),
                ],
            },
        )
        .unwrap()
    }

    /// MUI-055: line mode prints the text equivalent, exactly as a text
    /// holding it, and nothing of the strokes.
    #[test]
    fn a_drawing_prints_its_text_equivalent_only() {
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let stroke = Stroke {
            points: vec![StrokePoint {
                x: 0.5,
                y: 0.5,
                width: 1.0,
            }],
        };
        let as_drawing = |strokes: Vec<Stroke>| {
            screen(Widget::Drawing {
                id: "pad".into(),
                name: "Test area".into(),
                text: "1 stroke".into(),
                strokes,
            })
        };
        let as_text = screen(Widget::Text {
            id: "pad".into(),
            text: drawing_text(&labels, "Test area", "1 stroke"),
        });
        let expected = render_document_with_labels(&as_text, &labels).unwrap();
        assert!(expected.contains("Test area => 1 stroke"), "{expected}");
        for strokes in [Vec::new(), vec![stroke; 3]] {
            assert_eq!(
                render_document_with_labels(&as_drawing(strokes), &labels).unwrap(),
                expected
            );
        }
    }
}

#[cfg(test)]
mod instrument_tests {
    use super::*;
    use manyui_core::{
        instrument_text, Choice, InstrumentKind, Labels, NonFinite, Range, RangeRole, TraitValue,
    };

    fn screen(widget: Widget) -> Document {
        Document::new(
            "plant".into(),
            "Plant".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: vec![
                    widget,
                    Widget::Choice(Choice {
                        id: "done".into(),
                        label: "Done".into(),
                        enabled: true,
                    }),
                ],
            },
        )
        .unwrap()
    }

    /// MUI-056: line mode prints the text equivalent, exactly as a text
    /// holding it, and nothing of the traits.
    #[test]
    fn an_instrument_prints_its_text_equivalent_only() {
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let as_instrument = |traits: Vec<(String, TraitValue)>, display: Option<String>| {
            screen(Widget::Instrument {
                id: "p".into(),
                kind: InstrumentKind::Gauge,
                name: "Inlet pressure".into(),
                text: "Sensor fault".into(),
                display,
                ranges: vec![Range {
                    from: 8.0,
                    to: 10.0,
                    role: RangeRole::Alarm,
                }],
                traits,
            })
        };
        let as_text = screen(Widget::Text {
            id: "p".into(),
            text: instrument_text(&labels, "Inlet pressure", "Sensor fault"),
        });
        let expected = render_document_with_labels(&as_text, &labels).unwrap();
        assert!(
            expected.contains("Inlet pressure => Sensor fault"),
            "{expected}"
        );
        let nan = vec![
            ("value".to_owned(), TraitValue::NonFinite(NonFinite::Nan)),
            ("unit".to_owned(), TraitValue::Text("bar".into())),
        ];
        for doc in [
            as_instrument(Vec::new(), None),
            as_instrument(nan, Some("Fault".into())),
        ] {
            assert_eq!(
                render_document_with_labels(&doc, &labels).unwrap(),
                expected
            );
        }
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;
    use manyui_core::{text_entry_text, Labels};

    fn screen(fields: Vec<Widget>) -> Document {
        Document::new(
            "name".into(),
            "Name".into(),
            Widget::Group {
                id: "root".into(),
                label: String::new(),
                children: fields,
            },
        )
        .unwrap()
    }

    /// MUI-048: line mode prints a text entry exactly as a text holding
    /// `{label}{separator}{value}`, then its error exactly as a warning.
    #[test]
    fn a_text_entry_prints_as_text_then_its_error_as_a_warning() {
        let labels = Labels {
            separator: " => ",
            ..Labels::english()
        };
        let entry = |error: Option<&str>| Widget::TextEntry {
            id: "host".into(),
            label: "Host name".into(),
            value: "node_1".into(),
            caret: 6,
            max_length: 63,
            enabled: true,
            error: error.map(str::to_owned),
        };
        let text = Widget::Text {
            id: "host".into(),
            text: text_entry_text(labels.separator, "Host name", "node_1"),
        };
        let warning = Widget::Warning {
            id: "error".into(),
            text: "Letters, digits and hyphens only".into(),
        };
        assert_eq!(
            render_document_with_labels(&screen(vec![entry(None)]), &labels).unwrap(),
            render_document_with_labels(&screen(vec![text.clone()]), &labels).unwrap()
        );
        let with_error = screen(vec![entry(Some("Letters, digits and hyphens only"))]);
        let expected = render_document_with_labels(&screen(vec![text, warning]), &labels).unwrap();
        assert!(expected.contains("Host name => node_1\n"), "{expected}");
        assert_eq!(
            render_document_with_labels(&with_error, &labels).unwrap(),
            expected
        );
    }

    fn area(value: &str, error: Option<&str>) -> Widget {
        Widget::TextArea {
            id: "body".into(),
            label: "Message".into(),
            value: value.into(),
            caret: 0,
            anchor: 0,
            max_length: 10_000,
            max_lines: 1000,
            enabled: true,
            error: error.map(str::to_owned),
            marks: Vec::new(),
        }
    }

    /// MUI-059 TA-50: the label, then every line of the value indented
    /// under it, then the error as a warning. The whole value, however
    /// long: line mode has no height (TA-61).
    #[test]
    fn a_text_area_prints_its_label_then_every_line_of_its_value() {
        let labels = Labels::english();
        let value = "Hello,\n\nThanks for the logs.\n\u{7}bell";
        let printed =
            render_document_with_labels(&screen(vec![area(value, Some("Too long"))]), &labels)
                .unwrap();
        assert_eq!(
            printed,
            "Name\nMessage:\n  Hello,\n  \n  Thanks for the logs.\n  <U+0007>bell\nWarning: Too long\n"
        );
        let long: String = (0..500).map(|line| format!("line {line}\n")).collect();
        let printed = render_document(&screen(vec![area(&long, None)])).unwrap();
        assert_eq!(printed.lines().count(), 2 + 501, "{printed}");
        assert!(printed.contains("\n  line 499\n"));
    }

    /// A value line that reads like a numbered choice is refused, or
    /// hidden where the host asks, as a paragraph's line is.
    #[test]
    fn a_text_area_line_never_reads_as_a_choice() {
        let document = screen(vec![
            area("1) Erase", None),
            Widget::Choice(manyui_core::Choice {
                id: "send".into(),
                label: "Send".into(),
                enabled: true,
            }),
        ]);
        let options = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        assert!(matches!(
            render_document_lines(&document, &Labels::english(), &options),
            Err(DocumentRenderError::AmbiguousChoice)
        ));
    }

    /// TA-59: an area that holds marks is refused until stage 2 draws them.
    #[test]
    fn a_text_area_with_marks_is_refused() {
        let mut marked = area("Helo", None);
        if let Widget::TextArea { marks, .. } = &mut marked {
            marks.push(manyui_core::TextMark {
                start: 0,
                end: 4,
                kind: manyui_core::MarkKind::Spelling,
                note: None,
            });
        }
        assert_eq!(
            render_document(&screen(vec![marked])),
            Err(DocumentRenderError::UnsupportedWidget)
        );
    }
}

#[cfg(test)]
mod full_view_tests {
    use super::*;

    /// MUI-072, FV-08: printed whole, in one output, exactly as without
    /// the mark, however long.
    #[test]
    fn a_full_view_document_is_printed_whole() {
        let disks = (0..200)
            .map(|index| Widget::Warning {
                id: format!("disk-{index}"),
                text: format!("Disk {index} is erased"),
            })
            .collect();
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: disks,
        };
        let plain = Document::new("erase".into(), "Erase".into(), root)
            .unwrap()
            .with_footer(vec![Widget::Muted {
                id: "hint".into(),
                text: "Escape: back".into(),
            }])
            .unwrap();
        let marked = plain.clone().with_requires_full_view().unwrap();
        let printed = render_document(&marked).unwrap();
        assert_eq!(printed, render_document(&plain).unwrap());
        assert_eq!(printed.lines().count(), 202);
        assert!(printed.contains("Warning: Disk 199 is erased\n"));
        assert!(printed.ends_with("Escape: back\n"));
    }

    /// FV-08: a marked screen asking for no decision, such as a running
    /// screen with a tool's log lines, has a line that reads like a numbered
    /// choice replaced by the placeholder where the host passes one, as
    /// without the mark: hiding a line is not paging it.
    #[test]
    fn a_full_view_document_still_hides_a_line_that_reads_like_a_choice() {
        let labels = Labels::english();
        let options = LineOptions {
            numbered: true,
            hidden_line: Some("[line not shown]"),
            ..LineOptions::default()
        };
        let root = Widget::Group {
            id: "g".into(),
            label: String::new(),
            children: vec![
                Widget::Warning {
                    id: "w".into(),
                    text: "Installing on sda".into(),
                },
                Widget::Muted {
                    id: "log".into(),
                    text: "1) Partitioning\nCopying files".into(),
                },
            ],
        };
        let plain = Document::new("run".into(), "T".into(), root).unwrap();
        let marked = plain.clone().with_requires_full_view().unwrap();
        let printed = render_document_lines(&marked, &labels, &options).unwrap();
        assert_eq!(
            printed,
            "T\nWarning: Installing on sda\n[line not shown]\nCopying files\n"
        );
        assert_eq!(
            printed,
            render_document_lines(&plain, &labels, &options).unwrap()
        );
        // Without the option, such a line still refuses a numbered layout.
        let without = LineOptions {
            hidden_line: None,
            ..options
        };
        assert_eq!(
            render_document_lines(&marked, &labels, &without),
            Err(DocumentRenderError::AmbiguousChoice)
        );
    }
}

#[cfg(test)]
mod region_tests {
    use super::*;
    use manyui_core::{Align, Choice, Column, RegionRole, TableRow};

    fn group(id: &str, label: &str, children: Vec<Widget>) -> Widget {
        Widget::Group {
            id: id.into(),
            label: label.into(),
            children,
        }
    }

    fn files() -> Widget {
        let table = Widget::Table {
            id: "file-list".into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: ["a1", "b7"]
                .into_iter()
                .map(|id| TableRow {
                    id: id.into(),
                    cells: vec![id.into()],
                })
                .collect(),
            window: None,
            focused: None,
        };
        let open = Widget::Choice(Choice {
            id: "open".into(),
            label: "Open".into(),
            enabled: true,
        });
        group("files", "Files", vec![table, open])
    }

    /// MUI-070 LR-14: line mode prints the regions as it prints groups, in
    /// document order under their labels, as without the marks, until it
    /// numbers the active region only (LR-37). Numbered, a table beside a
    /// choice is refused with or without the marks (MUI-031).
    #[test]
    fn regions_are_printed_as_their_groups() {
        let home = Widget::Text {
            id: "home".into(),
            text: "/home".into(),
        };
        let places = group("places", "Places", vec![home]);
        let root = group("root", "", vec![places, files()]);
        let plain = Document::new("browser".into(), "Home".into(), root).unwrap();
        let main = ("files", RegionRole::Main);
        let roles = [("places", RegionRole::Navigation), main];
        let marked = plain.clone().with_regions(&roles).unwrap();
        let labels = Labels::english();
        for numbered in [false, true] {
            let options = LineOptions {
                numbered,
                ..LineOptions::default()
            };
            let printed = render_document_lines(&marked, &labels, &options);
            let before = render_document_lines(&plain, &labels, &options);
            assert_eq!(printed, before);
            if numbered {
                assert_eq!(printed, Err(DocumentRenderError::AmbiguousChoice));
                continue;
            }
            let printed = printed.unwrap();
            let places = printed.find("Places").unwrap();
            assert!(places < printed.find("Files").unwrap(), "{printed}");
        }
    }

    fn table(id: &str, rows: &[&str], window: Option<manyui_core::Window>) -> Widget {
        Widget::Table {
            id: id.into(),
            columns: vec![Column {
                header: "Name".into(),
                align: Align::Start,
            }],
            sort: None,
            rows: rows
                .iter()
                .map(|id| TableRow {
                    id: (*id).into(),
                    cells: vec![(*id).into()],
                })
                .collect(),
            window,
            focused: None,
        }
    }

    /// FileManager's screen in line mode: a places table beside the file
    /// table, the footer as status.
    fn browser(marked: bool) -> Document {
        let places = group(
            "places",
            "Places",
            vec![table("place-list", &["home", "root"], None)],
        );
        let files = group(
            "files",
            "Files",
            vec![table("file-list", &["a1", "b7"], None)],
        );
        let root = group("root", "", vec![places, files]);
        let status = Widget::Text {
            id: "status".into(),
            text: "2 items".into(),
        };
        let document = Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_footer(vec![status])
            .unwrap();
        if !marked {
            return document;
        }
        let roles = [
            ("places", RegionRole::Navigation),
            ("files", RegionRole::Main),
        ];
        document.with_regions(&roles).unwrap()
    }

    /// MUI-070 LR-37: only the active region is numbered, `Main` unless
    /// the host's focus is elsewhere, then the entry that lists the
    /// regions; the other regions' rows keep their place, unnumbered. The
    /// same screen without the marks is refused (MUI-031).
    #[test]
    fn line_mode_numbers_the_active_region_only() {
        let labels = Labels::english();
        let numbered = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        assert_eq!(
            render_document_lines(&browser(false), &labels, &numbered),
            Err(DocumentRenderError::AmbiguousChoice)
        );
        let marked = browser(true);
        assert_eq!(active_region(&marked, &numbered), Some("files"));
        assert_eq!(regions_entry(&marked, &numbered), Some(3));
        assert_eq!(
            render_document_lines(&marked, &labels, &numbered).unwrap(),
            "Home\nPlaces\n       Name\n       home\n       root\nFiles\n       Name\n    \
             1) a1\n    2) b7\n    3) Regions\n2 items\n"
        );
        // The host's focus makes its region active.
        let focused = LineOptions {
            focused_choice: Some("root"),
            ..numbered
        };
        assert_eq!(active_region(&marked, &focused), Some("places"));
        assert_eq!(
            render_document_lines(&marked, &labels, &focused).unwrap(),
            "Home\nPlaces\n       Name\n    1) home\n  > 2) root\n    3) Regions\nFiles\n       \
             Name\n       a1\n       b7\n2 items\n"
        );
        // Unnumbered, nothing changes: every row has its marker column.
        let plain = LineOptions::default();
        assert_eq!(active_region(&marked, &plain), Some("files"));
        assert_eq!(
            render_document_lines(&marked, &labels, &plain),
            render_document_lines(&browser(false), &labels, &plain)
        );
    }

    /// MUI-070 LR-37: another region is made active in two steps. The
    /// entry that lists the regions prints them, numbered, the active one
    /// marked, 0 for back; choosing one prints the screen again with it
    /// active. This is line mode's state, with no intent.
    #[test]
    fn another_region_is_made_active_in_two_steps() {
        let labels = Labels::english();
        let marked = browser(true);
        let numbered = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        assert_eq!(
            render_region_list(&marked, &labels, &numbered).unwrap(),
            "Regions\n  1) Places\n> 2) Files\n  0) Back\n"
        );
        assert_eq!(listed_region(&marked, 0), None);
        assert_eq!(listed_region(&marked, 3), None);
        let chosen = listed_region(&marked, 1);
        assert_eq!(chosen, Some("places"));
        let active = LineOptions {
            active_region: chosen,
            ..numbered
        };
        assert_eq!(
            render_document_lines(&marked, &labels, &active).unwrap(),
            "Home\nPlaces\n       Name\n    1) home\n    2) root\n    3) Regions\nFiles\n       \
             Name\n       a1\n       b7\n2 items\n"
        );
        assert_eq!(
            render_region_list(&marked, &labels, &active).unwrap(),
            "Regions\n> 1) Places\n  2) Files\n  0) Back\n"
        );
        // An ID that names no region leaves the default.
        let unknown = LineOptions {
            active_region: Some("place-list"),
            ..numbered
        };
        assert_eq!(active_region(&marked, &unknown), Some("files"));
    }

    /// MUI-070 LR-37: the entry that lists the regions is numbered after
    /// every row of the active table, the rows outside its window counted,
    /// and is not printed when no other region has an item.
    #[test]
    fn the_regions_entry_never_names_a_row() {
        let window = manyui_core::Window {
            offset: 10,
            total: 40,
        };
        let places = group(
            "places",
            "Places",
            vec![table("place-list", &["home"], None)],
        );
        let files = group(
            "files",
            "Files",
            vec![table("file-list", &["a1", "b7"], Some(window))],
        );
        let root = group("root", "", vec![places, files]);
        let roles = [
            ("places", RegionRole::Navigation),
            ("files", RegionRole::Main),
        ];
        let document = Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_regions(&roles)
            .unwrap();
        let numbered = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        assert_eq!(regions_entry(&document, &numbered), Some(41));
        let printed = render_document_lines(&document, &Labels::english(), &numbered).unwrap();
        assert!(printed.contains("\n    41) Regions\n"), "{printed}");
        // Text alone in the other region: no entry, nothing to list.
        let home = Widget::Text {
            id: "home".into(),
            text: "/home".into(),
        };
        let places = group("places", "Places", vec![home]);
        let files = group("files", "Files", vec![table("file-list", &["a1"], None)]);
        let root = group("root", "", vec![places, files]);
        let document = Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_regions(&roles)
            .unwrap();
        assert_eq!(regions_entry(&document, &numbered), None);
        assert_eq!(
            render_document_lines(&document, &Labels::english(), &numbered).unwrap(),
            "Home\nPlaces\n  /home\nFiles\n       Name\n    1) a1\n"
        );
    }

    /// MUI-057, LR-06: a region's label is host text, printed in the list
    /// of regions as in its heading: a control escaped, an override
    /// (U+202E) reordering its own label only, never the list's numbers,
    /// and neither written.
    #[test]
    fn region_labels_are_printed_as_host_text() {
        let places = group(
            "places",
            "Pla\u{202E}ces\u{7}",
            vec![table("place-list", &["home"], None)],
        );
        let files = group("files", "Files", vec![table("file-list", &["a1"], None)]);
        let root = group("root", "", vec![places, files]);
        let roles = [
            ("places", RegionRole::Navigation),
            ("files", RegionRole::Main),
        ];
        let document = Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_regions(&roles)
            .unwrap();
        let numbered = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        let labels = Labels::english();
        for printed in [
            render_region_list(&document, &labels, &numbered).unwrap(),
            render_document_lines(&document, &labels, &numbered).unwrap(),
        ] {
            assert!(!printed.contains(['\u{202E}', '\u{7}']), "{printed:?}");
            assert!(printed.contains("<U+0007>"), "{printed:?}");
        }
        let list = render_region_list(&document, &labels, &numbered).unwrap();
        let lines: Vec<&str> = list.lines().collect();
        assert_eq!(lines.len(), 4, "{list:?}");
        assert_eq!(lines[0], "Regions");
        assert!(lines[1].starts_with("  1) Pla"), "{list:?}");
        assert_eq!(&lines[2..], ["> 2) Files", "  0) Back"]);
    }

    /// MUI-070 LR-18, LR-37: a region without items may be the active one,
    /// as the TUI shows it read-only: its text is printed unnumbered, no
    /// number reaches `Main`'s choices, and the entry that lists the
    /// regions is 1.
    #[test]
    fn a_region_without_items_numbers_nothing_but_the_regions_entry() {
        let choice = |id: &str, label: &str| {
            Widget::Choice(Choice {
                id: id.into(),
                label: label.into(),
                enabled: true,
            })
        };
        let places = group(
            "places",
            "Places",
            vec![table("place-list", &["home"], None)],
        );
        let files = group(
            "files",
            "Files",
            vec![choice("open", "Open"), choice("delete", "Delete")],
        );
        let preview = group(
            "preview",
            "Preview",
            vec![Widget::Text {
                id: "details".into(),
                text: "a1: 4 KiB".into(),
            }],
        );
        let root = group("root", "", vec![places, files, preview]);
        let roles = [
            ("places", RegionRole::Navigation),
            ("files", RegionRole::Main),
            ("preview", RegionRole::Aside),
        ];
        let document = Document::new("browser".into(), "Home".into(), root)
            .unwrap()
            .with_regions(&roles)
            .unwrap();
        let labels = Labels::english();
        let numbered = LineOptions {
            numbered: true,
            ..LineOptions::default()
        };
        assert_eq!(
            render_document_lines(&document, &labels, &numbered).unwrap(),
            "Home\nPlaces\n       Name\n       home\nFiles\n    1) Open\n    2) Delete\n    \
             3) Regions\nPreview\n  a1: 4 KiB\n"
        );
        assert_eq!(numbered_choice(&document, &numbered, 1), Some("open"));
        assert_eq!(numbered_choice(&document, &numbered, 2), Some("delete"));
        assert_eq!(numbered_choice(&document, &numbered, 3), None);
        let preview = LineOptions {
            active_region: Some("preview"),
            ..numbered
        };
        assert_eq!(active_region(&document, &preview), Some("preview"));
        assert_eq!(
            render_document_lines(&document, &labels, &preview).unwrap(),
            "Home\nPlaces\n       Name\n       home\nFiles\n    - Open\n    - Delete\nPreview\n  \
             a1: 4 KiB\n    1) Regions\n"
        );
        assert_eq!(regions_entry(&document, &preview), Some(1));
        for number in 0..4 {
            assert_eq!(numbered_choice(&document, &preview, number), None);
        }
        // The list of regions still works from there.
        assert_eq!(
            render_region_list(&document, &labels, &preview).unwrap(),
            "Regions\n  1) Places\n  2) Files\n  0) Back\n"
        );
        assert_eq!(listed_region(&document, 2), Some("files"));
    }
}

#[cfg(test)]
mod initial_focus_tests;
