// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Public text in both directions for terminals (MUI-057), shared by line
//! mode and `manyui-tui`.
//!
//! Most terminals show the characters of a line in the order they receive
//! them, so a text renderer gives them in visual order, reordered with the
//! Unicode Bidirectional Algorithm (UAX #9, the `unicode-bidi` crate,
//! UT-31). It takes two steps:
//!
//! 1. [`prepare`] turns one text field into the logical text drawn for it:
//!    its controls written as [`manyui_core::escape_controls`] writes them
//!    (UT-02) or, for literal and untrusted text, its format characters
//!    too, as [`manyui_core::escape_untrusted`] writes them, never applied
//!    (UT-12, UT-13); the field is wrapped in an isolate, LRI or RLI by its
//!    first strong character, else the screen's base direction (UT-05,
//!    UT-10), with the isolates it leaves open closed at its end and any
//!    PDI that closes nothing of its own dropped (UT-11). Each escape is an
//!    isolate of its own, so that `<U+0007>` reads the same in a
//!    right-to-left field. On a left-to-right screen, text that is left to
//!    right and holds no bidirectional formatting character needs no
//!    isolate: it comes back as the escape functions give it, borrowed
//!    when nothing is escaped. On a right-to-left screen, such text is in
//!    an LRI too, since a left-to-right run in a right-to-left line would
//!    otherwise join the next one across the renderer's text (UT-10).
//! 2. [`visual`], or [`visual_slice`] for one line of a wrapped text,
//!    reorders a line made of such fields to visual order. Right-to-left
//!    runs are reversed by grapheme cluster, so that a base keeps its
//!    marks, and their brackets are mirrored (UAX #9 L3 and L4). Every
//!    bidirectional formatting character is then left out: it has been
//!    applied, and no terminal receives one raw. Each line is a paragraph
//!    of the screen's base direction ([`visual_in`]): on a right-to-left
//!    screen, its logical start is on the right, so that the layout is
//!    mirrored (UT-20): a label stands right of its value, a marker right
//!    of its text, and columns go from right to left.
//!
//! [`units`] keeps escapes and console placeholders whole, for cuts and
//! wrapping (UT-21), and [`cut`] cuts between them in logical order.
//!
//! With [`Field::escapes`], the console profile's other choice (UT-14b),
//! each character the Linux console font cannot draw is written as its
//! escape, `<U+7167>`, one scalar value after another and in logical
//! order, instead of a placeholder.

use std::borrow::Cow;
use std::fmt::Write;
use std::ops::Range;

use manyui_core::{
    is_bidi_control, Column, Direction, Document, Icon, IconLabels, Labels, Sort, SortDirection,
    Widget,
};
use unicode_bidi::{BidiClass, Level, ParagraphBidiInfo};
use unicode_segmentation::UnicodeSegmentation;

const LRE: char = '\u{202A}';
const RLE: char = '\u{202B}';
const PDF: char = '\u{202C}';
const LRO: char = '\u{202D}';
const RLO: char = '\u{202E}';
const LRI: char = '\u{2066}';
const RLI: char = '\u{2067}';
const FSI: char = '\u{2068}';
const PDI: char = '\u{2069}';

/// How one text field is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Field {
    /// The screen's base direction (`Document::base_direction`): the
    /// field's direction when it has no strong character (UT-05).
    pub base: Direction,
    /// Literal or untrusted text (UT-12, UT-13): its bidirectional
    /// formatting characters and controls are shown in the notation of
    /// `escape_untrusted`, never applied, and `<` is written `<<`.
    pub literal: bool,
    /// A line feed breaks the line and is kept; otherwise it is escaped as
    /// `<LF>`. Each line is then a paragraph of its own (UAX #9 P1): what
    /// the field leaves open is closed at each line's end.
    pub breaks: bool,
    /// The console profile (UT-32): each run of a script the Linux
    /// console's fonts do not draw (Hebrew, Arabic, Syriac, Thaana, NKo,
    /// Samaritan, Mandaic) becomes one placeholder naming the script and
    /// the grapheme clusters it holds, such as `[Arabic, 12]`. Spaces
    /// between two words of the same script belong to the run.
    pub placeholders: bool,
    /// The console profile's escapes (UT-14b), which take precedence over
    /// `placeholders`: each scalar value the Linux console font cannot draw
    /// (neither [`console_draws`] nor a bidirectional formatting character,
    /// which is applied or escaped as the field has it) is written as its
    /// escape, `<U+7167>`, one by one, so that a base and its marks stay
    /// apart and two different texts never look alike. An escape reads as
    /// left to right: a field of Arabic or Hebrew only is then a field of
    /// escapes in logical order, with nothing left to reorder.
    pub escapes: bool,
}

/// Whether the Linux console font draws `c`, directly or through the
/// console profile's transliteration (`manyui_tui::console_safe`, MUI-023):
/// Latin-1, typographic quotes, dashes, the ellipsis and no-break or thin
/// spaces. Kept in step with that transliteration, which `manyui-tui`
/// tests.
pub fn console_draws(c: char) -> bool {
    u32::from(c) < 0x100
        || matches!(
            c,
            '\u{2018}'
                | '\u{2019}'
                | '\u{201A}'
                | '\u{2032}'
                | '\u{201C}'
                | '\u{201D}'
                | '\u{201E}'
                | '\u{2033}'
                | '\u{2010}'
                ..='\u{2015}' | '\u{2212}' | '\u{2026}' | '\u{202F}' | '\u{2009}'
        )
}

/// Whether `field` writes `c` as an escape because the console font cannot
/// draw it ([`Field::escapes`]).
fn console_escaped(c: char, field: &Field) -> bool {
    field.escapes && !console_draws(c) && !is_bidi_control(c)
}

/// Whether `field` shows runs of a script the console cannot draw as
/// placeholders: not when it escapes them.
fn placeholders(field: &Field) -> bool {
    field.placeholders && !field.escapes
}

/// Scripts the Linux console's fonts do not draw, by block: all are
/// written right to left (UT-32). Characters of the Common script within
/// these blocks, such as the Arabic comma, count with them.
const SCRIPTS: [(u32, u32, &str); 15] = [
    (0x0590, 0x05FF, "Hebrew"),
    (0x0600, 0x06FF, "Arabic"),
    (0x0700, 0x074F, "Syriac"),
    (0x0750, 0x077F, "Arabic"),
    (0x0780, 0x07BF, "Thaana"),
    (0x07C0, 0x07FF, "NKo"),
    (0x0800, 0x083F, "Samaritan"),
    (0x0840, 0x085F, "Mandaic"),
    (0x0860, 0x086F, "Syriac"),
    (0x0870, 0x08FF, "Arabic"),
    (0xFB1D, 0xFB4F, "Hebrew"),
    (0xFB50, 0xFDFF, "Arabic"),
    (0xFE70, 0xFEFC, "Arabic"),
    (0x10E60, 0x10E7F, "Arabic"),
    (0x1EE00, 0x1EEFF, "Arabic"),
];

/// The script [`Field::placeholders`] replaces `c` with, if any.
pub fn console_script(c: char) -> Option<&'static str> {
    let code = u32::from(c);
    SCRIPTS
        .iter()
        .find(|(first, last, _)| (*first..=*last).contains(&code))
        .map(|(_, _, name)| *name)
}

/// Whether `c` is right to left or an Arabic number (UAX #9 classes R, AL
/// and AN): a field holding one is drawn in an isolate.
fn right_to_left(c: char) -> bool {
    matches!(
        unicode_bidi::bidi_class(c),
        BidiClass::R | BidiClass::AL | BidiClass::AN
    )
}

/// Whether `field` shows `c` escaped.
fn escaped(c: char, field: &Field) -> bool {
    if c == '\n' && field.breaks {
        return false;
    }
    if field.literal {
        c == '<' || manyui_core::is_escaped_in_untrusted(c) || console_escaped(c, field)
    } else {
        manyui_core::is_escaped_control(c) || console_escaped(c, field)
    }
}

/// `c` in the notation of `escape_untrusted`, which `escape_controls`
/// shares: `<ESC>`, `<U+0007>`, or `<<` for `<`; a character the console
/// cannot draw ([`Field::escapes`]) as `<U+XXXX>` in the same notation.
fn push_escape(out: &mut String, c: char) {
    if c == '<' || manyui_core::is_escaped_in_untrusted(c) {
        let mut buffer = [0; 4];
        out.push_str(&manyui_core::escape_untrusted(c.encode_utf8(&mut buffer)));
    } else {
        let _ = write!(out, "<U+{:04X}>", u32::from(c));
    }
}

/// The direction of one paragraph of a field: by its first strong
/// character, else `base`. Literal text is read without the characters it
/// shows escaped, since they are not applied; a character the console
/// escapes ([`Field::escapes`]) reads as its escape does, left to right.
fn direction(text: &str, field: &Field, base: Direction) -> Direction {
    if field.literal || field.escapes {
        let applied: String = text
            .chars()
            .filter_map(|c| {
                if console_escaped(c, field) {
                    Some('U')
                } else if field.literal && escaped(c, field) {
                    None
                } else {
                    Some(c)
                }
            })
            .collect();
        manyui_core::text_direction(&applied, base)
    } else {
        manyui_core::text_direction(text, base)
    }
}

/// The direction of each paragraph of `text` (one, unless line feeds break
/// it): its own first strong character decides, else that of the whole
/// field, else the base direction.
fn directions(text: &str, field: &Field) -> Vec<Direction> {
    let whole = direction(text, field, field.base);
    if field.breaks && text.contains('\n') {
        text.split('\n')
            .map(|part| direction(part, field, whole))
            .collect()
    } else {
        vec![whole]
    }
}

/// The direction of a whole field: by its first strong character, else
/// the base direction (UT-05). Literal text is read without the characters
/// it shows escaped.
pub fn field_direction(text: &str, field: Field) -> Direction {
    direction(text, &field, field.base)
}

/// `text`, one text field, as it is drawn, in logical order (see the
/// module documentation). Borrowed when nothing changes, which is the case
/// of any left-to-right text without a control, a bidirectional formatting
/// character or, with placeholders, a character the console cannot draw.
pub fn prepare(text: &str, field: Field) -> Cow<'_, str> {
    prepare_marked(text, field, text.len()).0
}

/// [`prepare`], and where byte `mark` of `text`, a character boundary, is
/// drawn: the offset in the result of the first thing drawn from there on
/// (an escape's `<`, a placeholder's `[`), or the result's length when
/// nothing is. A text entry's caret is drawn there.
pub fn prepare_marked(text: &str, field: Field, mark: usize) -> (Cow<'_, str>, usize) {
    // Nothing to draw, nothing to isolate: an empty label stays empty.
    if text.is_empty() {
        return (Cow::Borrowed(text), mark);
    }
    // Printable ASCII in a left-to-right screen, not literal (which shows
    // `<` escaped): nothing to escape, isolate or replace, as below.
    if field.base == Direction::Ltr
        && !field.literal
        && text.bytes().all(|byte| (0x20..0x7f).contains(&byte))
    {
        return (Cow::Borrowed(text), mark);
    }
    prepare_any(text, field, mark, None)
}

/// [`prepare_marked`] for a part of a paragraph, such as one row of a
/// wrapped text area (MUI-059), drawn in `direction`, the direction of the
/// whole paragraph ([`field_direction`] of it), rather than by the part's
/// own first strong character: every row of a paragraph then reads in the
/// paragraph's order (UAX #9 P2, P3). `text` holds no line feed.
pub fn prepare_marked_in(
    text: &str,
    field: Field,
    direction: Direction,
    mark: usize,
) -> (Cow<'_, str>, usize) {
    if text.is_empty() {
        return (Cow::Borrowed(text), mark);
    }
    if field.base == Direction::Ltr
        && direction == Direction::Ltr
        && !field.literal
        && text.bytes().all(|byte| (0x20..0x7f).contains(&byte))
    {
        return (Cow::Borrowed(text), mark);
    }
    prepare_any(text, field, mark, Some(direction))
}

/// [`prepare_marked`] without its shortcut for printable ASCII; with
/// `forced`, one paragraph of that direction.
fn prepare_any(
    text: &str,
    field: Field,
    mark: usize,
    forced: Option<Direction>,
) -> (Cow<'_, str>, usize) {
    let isolated = field.base == Direction::Rtl
        || forced == Some(Direction::Rtl)
        || text.chars().any(|c| {
            (right_to_left(c) && !console_escaped(c, &field))
                || (placeholders(&field) && console_script(c).is_some())
                || (!field.literal && is_bidi_control(c))
        });
    let dirs = match forced {
        Some(direction) => vec![direction],
        None => directions(text, &field),
    };
    if !isolated && dirs.iter().all(|d| *d == Direction::Ltr) {
        if !text.chars().any(|c| escaped(c, &field)) {
            return (Cow::Borrowed(text), mark);
        }
        // Left to right: the escapes only, as the core writes them.
        let mut out = String::with_capacity(text.len() + 8);
        let mut marked = None;
        for (at, c) in text.char_indices() {
            if at >= mark && marked.is_none() {
                marked = Some(out.len());
            }
            if escaped(c, &field) {
                push_escape(&mut out, c);
            } else {
                out.push(c);
            }
        }
        let end = out.len();
        return (Cow::Owned(out), marked.unwrap_or(end));
    }
    let mut builder = Builder {
        out: String::with_capacity(text.len() + 16),
        isolates: 0,
        run: None,
        want: false,
        mark: None,
    };
    let mut paragraphs = dirs.into_iter();
    builder.open(paragraphs.next().unwrap_or_default());
    for (at, cluster) in text.grapheme_indices(true) {
        if at >= mark && builder.mark.is_none() {
            builder.want = true;
        }
        let special = cluster
            .chars()
            .any(|c| (c == '\n' && field.breaks) || escaped(c, &field) || is_bidi_control(c));
        if special {
            builder.flush();
            for c in cluster.chars() {
                if c == '\n' && field.breaks {
                    builder.close();
                    builder.out.push('\n');
                    builder.open(paragraphs.next().unwrap_or_default());
                } else if escaped(c, &field) {
                    builder.out.push(LRI);
                    builder.visible();
                    push_escape(&mut builder.out, c);
                    builder.out.push(PDI);
                } else if is_bidi_control(c) {
                    // Public text only: literal text escapes them.
                    match c {
                        LRI | RLI | FSI => {
                            builder.isolates += 1;
                            builder.out.push(c);
                        }
                        // A PDI that closes nothing of the field would
                        // close the field's own isolate: dropped.
                        PDI if builder.isolates == 0 => {}
                        PDI => {
                            builder.isolates -= 1;
                            builder.out.push(c);
                        }
                        _ => builder.out.push(c),
                    }
                } else {
                    builder.visible();
                    builder.out.push(c);
                }
            }
            continue;
        }
        let script = cluster
            .chars()
            .next()
            .filter(|_| placeholders(&field))
            .and_then(console_script);
        if let Some(script) = script {
            let same = builder.run.as_ref().is_some_and(|run| run.script == script);
            if same {
                if let Some(run) = builder.run.as_mut() {
                    run.clusters += run.spaces + 1;
                    run.spaces = 0;
                }
            } else {
                builder.flush();
                builder.run = Some(Run {
                    script,
                    clusters: 1,
                    spaces: 0,
                    marked: false,
                });
            }
            builder.mark_run();
            continue;
        }
        if cluster == " " && builder.run.is_some() {
            if let Some(run) = builder.run.as_mut() {
                run.spaces += 1;
            }
            builder.mark_run();
            continue;
        }
        builder.flush();
        builder.visible();
        builder.out.push_str(cluster);
    }
    builder.flush();
    builder.close();
    let end = builder.out.len();
    (Cow::Owned(builder.out), builder.mark.unwrap_or(end))
}

/// A run of clusters of a script the console cannot draw, and the spaces
/// after it, which belong to it if the same script follows.
struct Run {
    script: &'static str,
    clusters: usize,
    spaces: usize,
    /// The mark falls in the run or its spaces.
    marked: bool,
}

/// An isolated field being written.
struct Builder {
    out: String,
    /// Isolates of the field's own text left open.
    isolates: usize,
    run: Option<Run>,
    /// The mark is reached and nothing is drawn from it yet.
    want: bool,
    mark: Option<usize>,
}

impl Builder {
    /// Open a paragraph of the field.
    fn open(&mut self, direction: Direction) {
        self.out.push(match direction {
            Direction::Ltr => LRI,
            Direction::Rtl => RLI,
        });
    }

    /// Close a paragraph of the field, and the isolates its text left open
    /// (embeddings and overrides close with them, UAX #9 X6a).
    fn close(&mut self) {
        for _ in 0..self.isolates {
            self.out.push(PDI);
        }
        self.isolates = 0;
        self.out.push(PDI);
    }

    /// Something visible is drawn at the end of the output.
    fn visible(&mut self) {
        if self.want {
            self.mark = Some(self.out.len());
            self.want = false;
        }
    }

    /// The mark falls in the current run.
    fn mark_run(&mut self) {
        if self.want {
            if let Some(run) = self.run.as_mut() {
                run.marked = true;
                self.want = false;
            }
        }
    }

    /// Write the current run as its placeholder, then its spaces.
    fn flush(&mut self) {
        let Some(run) = self.run.take() else {
            return;
        };
        self.out.push(LRI);
        if run.marked {
            self.mark = Some(self.out.len());
        }
        let _ = write!(self.out, "[{}, {}]", run.script, run.clusters);
        self.out.push(PDI);
        for _ in 0..run.spaces {
            self.out.push(' ');
        }
    }
}

/// Whether `text` needs the bidirectional algorithm: it holds a
/// bidirectional formatting character, or a right-to-left character.
fn needs_reordering(text: &str) -> bool {
    text.chars().any(|c| is_bidi_control(c) || right_to_left(c))
}

/// `text`, lines made of fields from [`prepare`], in visual order and
/// without bidirectional formatting characters (see the module
/// documentation). Each line is a paragraph, left to right. Borrowed when
/// nothing needs reordering.
pub fn visual(text: &str) -> Cow<'_, str> {
    visual_in(text, Direction::Ltr)
}

/// [`visual`] on a screen whose base direction is `base`: each line is a
/// paragraph of that direction. Right to left, the line's logical start
/// is drawn on the right and its end on the left, the renderer's own text
/// between fields (a marker, a number, brackets) mirrored with it (UT-20).
/// Left to right, the same as [`visual`]; right to left, always owned,
/// since even text without a strong character is reordered.
pub fn visual_in(text: &str, base: Direction) -> Cow<'_, str> {
    if base == Direction::Ltr && !needs_reordering(text) {
        return Cow::Borrowed(text);
    }
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| reordered(line, base).0)
        .collect();
    Cow::Owned(lines.join("\n"))
}

/// The line `range` of `text` (bytes, on character boundaries) as
/// [`visual`] draws it, in the isolates and embeddings left open before
/// it on its own line of `text`, so that a field wrapped over several
/// lines keeps its direction on each.
pub fn visual_slice(text: &str, range: Range<usize>) -> Cow<'_, str> {
    visual_slice_in(text, range, Direction::Ltr)
}

/// [`visual_slice`], the line a paragraph of direction `base`
/// ([`visual_in`]).
pub fn visual_slice_in(text: &str, range: Range<usize>, base: Direction) -> Cow<'_, str> {
    let line = &text[range.clone()];
    let open = open_stack(&text[..range.start]);
    if base == Direction::Ltr && open.is_empty() && !needs_reordering(line) {
        return Cow::Borrowed(line);
    }
    let (whole, _) = self_contained(&open, line);
    Cow::Owned(reordered(&whole, base).0)
}

/// [`visual_slice`], and where each grapheme cluster drawn comes from:
/// for each, in visual order, its byte offset in `text` and its byte
/// offset in the line drawn.
pub fn visual_map(text: &str, range: Range<usize>) -> (String, Vec<(usize, usize)>) {
    visual_map_in(text, range, Direction::Ltr)
}

/// [`visual_map`], the line a paragraph of direction `base`
/// ([`visual_in`]).
pub fn visual_map_in(
    text: &str,
    range: Range<usize>,
    base: Direction,
) -> (String, Vec<(usize, usize)>) {
    let open = open_stack(&text[..range.start]);
    let (whole, prefix) = self_contained(&open, &text[range.clone()]);
    let (drawn, map) = reordered(&whole, base);
    let map = map
        .into_iter()
        .filter(|(at, _)| *at >= prefix && *at - prefix < range.len())
        .map(|(at, drawn)| (range.start + at - prefix, drawn))
        .collect();
    (drawn, map)
}

/// `text` without its bidirectional formatting characters, in logical
/// order: for a terminal that applies the algorithm itself (UT-31).
pub fn logical(text: &str) -> Cow<'_, str> {
    if !text.contains(is_bidi_control) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().filter(|c| !is_bidi_control(*c)).collect())
}

/// The explicit formatting characters still open at the end of `text`, as
/// a string that opens them again, outermost first, for text that goes on
/// where `text` stops (on another line, or after a cut).
pub fn reopen(text: &str) -> String {
    open_stack(text).into_iter().collect()
}

/// `line` in a paragraph of its own: the characters `open` opened before
/// it, `line`, then what closes everything left open; and where `line`
/// starts in it.
fn self_contained(open: &[char], line: &str) -> (String, usize) {
    let mut whole: String = open.iter().collect();
    let prefix = whole.len();
    whole.push_str(line);
    let mut stack = open.to_vec();
    for c in line.chars() {
        step(&mut stack, c);
    }
    whole.push_str(&closing(&stack));
    (whole, prefix)
}

/// One line, one paragraph of direction `base`: in visual order, clusters
/// of right-to-left runs reversed whole and their brackets mirrored,
/// without bidirectional formatting characters; and for each cluster
/// drawn, its offset in `line` and in the result.
fn reordered(line: &str, base: Direction) -> (String, Vec<(usize, usize)>) {
    if line.is_empty() {
        return (String::new(), Vec::new());
    }
    let level = match base {
        Direction::Ltr => Level::ltr(),
        Direction::Rtl => Level::rtl(),
    };
    let info = ParagraphBidiInfo::new(line, Some(level));
    let levels = info.reordered_levels(0..line.len());
    let clusters: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
    let cluster_levels: Vec<Level> = clusters.iter().map(|(at, _)| levels[*at]).collect();
    let mut out = String::with_capacity(line.len());
    let mut map = Vec::with_capacity(clusters.len());
    for index in ParagraphBidiInfo::reorder_visual(&cluster_levels) {
        let (at, cluster) = clusters[index];
        if cluster.chars().all(is_bidi_control) {
            continue;
        }
        map.push((at, out.len()));
        match mirrored(cluster).filter(|_| cluster_levels[index].is_rtl()) {
            Some(mirror) => out.push(mirror),
            None => out.push_str(cluster),
        }
    }
    (out, map)
}

/// The mirror of a cluster that is one paired bracket or comparison sign
/// (Bidi_Mirroring_Glyph, the common pairs), drawn in a right-to-left run.
fn mirrored(cluster: &str) -> Option<char> {
    let mut chars = cluster.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    const PAIRS: [(char, char); 33] = [
        ('(', ')'),
        ('<', '>'),
        ('[', ']'),
        ('{', '}'),
        ('\u{AB}', '\u{BB}'),
        ('\u{2039}', '\u{203A}'),
        ('\u{2045}', '\u{2046}'),
        ('\u{207D}', '\u{207E}'),
        ('\u{208D}', '\u{208E}'),
        ('\u{2264}', '\u{2265}'),
        ('\u{2266}', '\u{2267}'),
        ('\u{226A}', '\u{226B}'),
        ('\u{2308}', '\u{2309}'),
        ('\u{230A}', '\u{230B}'),
        ('\u{2329}', '\u{232A}'),
        ('\u{27E6}', '\u{27E7}'),
        ('\u{27E8}', '\u{27E9}'),
        ('\u{2983}', '\u{2984}'),
        ('\u{3008}', '\u{3009}'),
        ('\u{300A}', '\u{300B}'),
        ('\u{300C}', '\u{300D}'),
        ('\u{300E}', '\u{300F}'),
        ('\u{3010}', '\u{3011}'),
        ('\u{3014}', '\u{3015}'),
        ('\u{3016}', '\u{3017}'),
        ('\u{3018}', '\u{3019}'),
        ('\u{301A}', '\u{301B}'),
        ('\u{FF08}', '\u{FF09}'),
        ('\u{FF1C}', '\u{FF1E}'),
        ('\u{FF3B}', '\u{FF3D}'),
        ('\u{FF5B}', '\u{FF5D}'),
        ('\u{FF5F}', '\u{FF60}'),
        ('\u{FF62}', '\u{FF63}'),
    ];
    PAIRS.iter().find_map(|&(open, close)| {
        if c == open {
            Some(close)
        } else if c == close {
            Some(open)
        } else {
            None
        }
    })
}

fn is_isolate(c: char) -> bool {
    matches!(c, LRI | RLI | FSI)
}

/// The explicit formatting characters open after `text`, outermost first,
/// as UAX #9 X1 to X8 track them: a PDF closes the last embedding or
/// override unless an isolate is last, a PDI closes the last isolate and
/// everything opened in it, a line feed ends the paragraph.
fn open_stack(text: &str) -> Vec<char> {
    let mut stack = Vec::new();
    for c in text.chars() {
        step(&mut stack, c);
    }
    stack
}

fn step(stack: &mut Vec<char>, c: char) {
    match c {
        LRE | RLE | LRO | RLO | LRI | RLI | FSI => stack.push(c),
        PDF => {
            if stack.last().is_some_and(|last| !is_isolate(*last)) {
                stack.pop();
            }
        }
        PDI => {
            if let Some(at) = stack.iter().rposition(|open| is_isolate(*open)) {
                stack.truncate(at);
            }
        }
        '\n' => stack.clear(),
        _ => {}
    }
}

/// What closes `stack`, innermost first.
fn closing(stack: &[char]) -> String {
    stack
        .iter()
        .rev()
        .map(|open| if is_isolate(*open) { PDI } else { PDF })
        .collect()
}

/// The pieces of prepared text that are never split: an escape (`<<`,
/// `<NAME>`) or a console placeholder (`[Arabic, 12]`), with the isolate
/// around it if it has one, else one grapheme cluster. A bidirectional
/// formatting character is a piece of its own, zero columns wide.
pub fn units(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let size =
            atom(rest).unwrap_or_else(|| rest.graphemes(true).next().map_or(rest.len(), str::len));
        result.push(&rest[..size]);
        rest = &rest[size..];
    }
    result
}

/// The length of the escape or placeholder `rest` starts with.
fn atom(rest: &str) -> Option<usize> {
    if let Some(body) = rest.strip_prefix(LRI) {
        let end = body.find(PDI)?;
        let inner = &body[..end];
        let whole = escape_len(inner) == Some(inner.len()) || is_placeholder(inner);
        return whole.then_some(LRI.len_utf8() + end + PDI.len_utf8());
    }
    escape_len(rest)
}

/// The length of the escape `text` starts with: `<<`, or `<NAME>` with a
/// name of two or more ASCII capital letters, digits and `+`.
fn escape_len(text: &str) -> Option<usize> {
    let body = text.strip_prefix('<')?;
    if body.starts_with('<') {
        return Some(2);
    }
    let close = body.find('>')?;
    let name = &body[..close];
    let named = name.len() >= 2
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'+');
    named.then_some(close + 2)
}

/// Whether `inner` is a console placeholder, `[Script, n]`.
fn is_placeholder(inner: &str) -> bool {
    let Some(body) = inner
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    else {
        return false;
    };
    body.split_once(", ").is_some_and(|(script, clusters)| {
        !script.is_empty()
            && script.bytes().all(|b| b.is_ascii_alphabetic())
            && !clusters.is_empty()
            && clusters.bytes().all(|b| b.is_ascii_digit())
    })
}

/// The longest logical start of `text`, prepared text, at most `room` wide
/// as `width` measures it, cut between [`units`], with the isolates and
/// embeddings it leaves open closed, so that what follows stays out of
/// them (UT-11, UT-21).
pub fn cut(text: &str, room: usize, width: fn(&str) -> usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for unit in units(text) {
        let size = width(unit);
        if used + size > room {
            break;
        }
        used += size;
        out.push_str(unit);
    }
    balanced(&out)
}

/// `text` with the isolates and embeddings it leaves open closed at its
/// end: a piece of prepared text cut or wrapped off, drawn on its own.
/// [`reopen`] opens them again for what follows.
pub fn balanced(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 6);
    out.push_str(text);
    out.push_str(&closing(&open_stack(text)));
    out
}

/// `text`, prepared, without the whitespace at its end, inside the isolates
/// and embeddings that close it, which are kept: `\u{2067}: \u{2069}`, an
/// isolated separator, gives `\u{2067}:\u{2069}`. The same as
/// [`str::trim_end`] for text that ends with no such character. Borrowed
/// when nothing is trimmed.
pub fn trim_end(text: &str) -> Cow<'_, str> {
    let body = text.trim_end_matches(|c: char| c.is_whitespace() || c == PDI || c == PDF);
    let tail = &text[body.len()..];
    if !tail.contains(char::is_whitespace) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(body);
    out.extend(tail.chars().filter(|c| *c == PDI || *c == PDF));
    Cow::Owned(out)
}

/// `line`, laid out from prepared fields, with each `marker` that directly
/// follows a field's end moved into the field, before what closes it, so
/// that a cut marker stands at the field's logical end (UT-21): on the left
/// of a right-to-left field. Borrowed when no field is isolated.
pub fn marker_inside(line: &str, marker: char) -> Cow<'_, str> {
    if !line.contains(PDI) && !line.contains(PDF) {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut stack = Vec::new();
    let mut closed = false;
    for c in line.chars() {
        if c == marker && closed {
            let end = out.trim_end_matches([PDI, PDF]).len();
            out.insert(end, c);
            closed = false;
            continue;
        }
        let depth = stack.len();
        step(&mut stack, c);
        closed = matches!(c, PDI | PDF) && depth > 0 && stack.is_empty();
        out.push(c);
    }
    Cow::Owned(out)
}

/// The labels of an application as a renderer draws them: each mapped
/// once, then lent as [`Labels`] to the core's shared text functions.
pub struct LabelTexts {
    texts: [String; 35],
    /// The icons' words, in the order of `Icon::ALL` (MUI-071 GV-03).
    icons: [String; 20],
}

impl LabelTexts {
    /// Each label of `labels` as `show` gives it.
    pub fn new(labels: &Labels<'_>, mut show: impl FnMut(&str) -> String) -> Self {
        let all = [
            labels.unknown,
            labels.not_provided,
            labels.passed,
            labels.failed,
            labels.skipped,
            labels.pending,
            labels.unavailable,
            labels.warning,
            labels.caution,
            labels.critical,
            labels.untrusted,
            labels.masked_field,
            labels.first_of_two,
            labels.confirmation,
            labels.empty,
            labels.character,
            labels.characters,
            labels.cleared,
            labels.separator,
            labels.ok,
            labels.back,
            labels.key_ctrl,
            labels.key_shift,
            labels.key_alt,
            labels.key_delete,
            labels.key_insert,
            labels.key_function,
            labels.key_enter,
            labels.copy,
            labels.cut,
            labels.paste,
            labels.menu_hints,
            labels.menu_closed,
            labels.regions,
            labels.status,
        ];
        Self {
            texts: all.map(&mut show),
            icons: Icon::ALL.map(|icon| show(labels.icon(icon))),
        }
    }

    /// The labels, borrowed.
    pub fn labels(&self) -> Labels<'_> {
        let [unknown, not_provided, passed, failed, skipped, pending, unavailable, warning, caution, critical, untrusted, masked_field, first_of_two, confirmation, empty, character, characters, cleared, separator, ok, back, key_ctrl, key_shift, key_alt, key_delete, key_insert, key_function, key_enter, copy, cut, paste, menu_hints, menu_closed, regions, status] =
            &self.texts;
        Labels {
            unknown,
            not_provided,
            passed,
            failed,
            skipped,
            pending,
            unavailable,
            warning,
            caution,
            critical,
            untrusted,
            masked_field,
            first_of_two,
            confirmation,
            empty,
            character,
            characters,
            cleared,
            separator,
            ok,
            back,
            key_ctrl,
            key_shift,
            key_alt,
            key_delete,
            key_insert,
            key_function,
            key_enter,
            copy,
            cut,
            paste,
            menu_hints,
            menu_closed,
            regions,
            status,
            icons: self.icon_labels(),
        }
    }

    /// The icons' words, borrowed.
    fn icon_labels(&self) -> IconLabels<'_> {
        let [folder, file, text, document, image, audio, video, archive, code, executable, link, home, desktop, downloads, computer, drive, removable, network, trash, unknown] =
            &self.icons;
        IconLabels {
            folder,
            file,
            text,
            document,
            image,
            audio,
            video,
            archive,
            code,
            executable,
            link,
            home,
            desktop,
            downloads,
            computer,
            drive,
            removable,
            network,
            trash,
            unknown,
        }
    }
}

/// A copy of the tree or table `widget` of `document` holding its texts as
/// `show(text, literal)` gives them, to lay out with the core's
/// `collection_lines` and no untrusted column: every header and ancestor,
/// literal when the whole widget is marked literal, and every cell, literal
/// in a literal or untrusted column (UT-12, UT-13). Each header ends with
/// its sort mark and, for an untrusted column, ` (untrusted_mark)`, as the
/// core writes them, and the copy has no sort. `None` for another widget.
pub fn collection(
    widget: &Widget,
    document: &Document,
    untrusted_mark: &str,
    mut show: impl FnMut(&str, bool) -> String,
) -> Option<Widget> {
    if !matches!(widget, Widget::Tree { .. } | Widget::Table { .. }) {
        return None;
    }
    let id = widget.id();
    let whole = document.is_literal(id);
    let mut copy = widget.clone();
    let (columns, sort, rows): (&mut Vec<Column>, Option<Sort>, Vec<&mut Vec<String>>) =
        match &mut copy {
            Widget::Tree {
                columns,
                rows,
                ancestors,
                ..
            } => {
                for ancestor in ancestors.iter_mut() {
                    *ancestor = show(ancestor.as_str(), whole);
                }
                let rows = rows.iter_mut().map(|row| &mut row.cells).collect();
                (columns, None, rows)
            }
            Widget::Table {
                columns,
                sort,
                rows,
                ..
            } => {
                let rows = rows.iter_mut().map(|row| &mut row.cells).collect();
                (columns, sort.take(), rows)
            }
            _ => return None,
        };
    for (index, column) in columns.iter_mut().enumerate() {
        let mark = match sort {
            Some(sort) if sort.column == index => match sort.direction {
                SortDirection::Ascending => " ^",
                SortDirection::Descending => " v",
            },
            _ => "",
        };
        let mut header = show(column.header.as_str(), whole);
        header.push_str(mark);
        if document.is_untrusted_column(id, index) {
            let _ = write!(header, " ({untrusted_mark})");
        }
        column.header = header;
    }
    for cells in rows {
        for (index, cell) in cells.iter_mut().enumerate() {
            let literal =
                document.is_literal_column(id, index) || document.is_untrusted_column(id, index);
            *cell = show(cell.as_str(), literal);
        }
    }
    Some(copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_ascii_is_prepared_as_it_was() {
        let printable: String = (0x20u8..0x7f).map(char::from).collect();
        let mut texts = vec![printable.clone(), "a".into(), " ".into(), "1.5 KiB".into()];
        texts.extend(printable.chars().map(String::from));
        texts.extend(printable.chars().map(|c| format!("x{c}<{c}y 0")));
        for text in &texts {
            for (breaks, placeholders, escapes) in [
                (false, false, false),
                (true, false, false),
                (true, true, false),
                (false, false, true),
            ] {
                let field = Field {
                    base: Direction::Ltr,
                    literal: false,
                    breaks,
                    placeholders,
                    escapes,
                };
                for mark in [0, text.len() / 2, text.len()] {
                    assert_eq!(
                        prepare_marked(text, field, mark),
                        prepare_any(text, field, mark, None),
                        "{text:?}"
                    );
                }
            }
        }
    }

    const HEBREW: &str = "\u{5E9}\u{5DC}\u{5D5}\u{5DD}";
    const ARABIC: &str = "\u{645}\u{631}\u{62D}\u{628}\u{627}";

    fn public() -> Field {
        Field::default()
    }

    fn literal() -> Field {
        Field {
            literal: true,
            ..Field::default()
        }
    }

    /// Prepared then drawn.
    fn drawn(text: &str, field: Field) -> String {
        visual(&prepare(text, field)).into_owned()
    }

    fn reversed(text: &str) -> String {
        text.chars().rev().collect()
    }

    #[test]
    fn left_to_right_text_without_controls_is_borrowed_unchanged() {
        for text in [
            "",
            "Disk 1",
            "Ready, \u{E9}\u{E0} \u{65E5}\u{672C} \u{1F642}",
            "a < b",
        ] {
            assert!(matches!(prepare(text, public()), Cow::Borrowed(same) if same == text));
            assert!(matches!(visual(text), Cow::Borrowed(same) if same == text));
        }
        // Literal text doubles `<`, but needs no isolate.
        assert_eq!(prepare("a < b", literal()), "a << b");
    }

    #[test]
    fn controls_are_escaped_never_written_raw() {
        assert_eq!(drawn("bell\u{7}", public()), "bell<U+0007>");
        assert_eq!(prepare("bell\u{7}", public()), "bell<U+0007>");
        assert_eq!(drawn("a\u{1B}[2Jb", public()), "a<ESC>[2Jb");
        assert_eq!(drawn("a\nb", public()), "a<LF>b");
        let breaks = Field {
            breaks: true,
            ..public()
        };
        assert_eq!(drawn("a\nb\r", breaks), "a\nb<CR>");
        // In a right-to-left field too, the escape reads left to right.
        let text = format!("{HEBREW}\u{7}");
        assert_eq!(
            drawn(&text, public()),
            format!("<U+0007>{}", reversed(HEBREW))
        );
        for c in drawn(&text, public()).chars() {
            assert!(!c.is_control() && !is_bidi_control(c), "{c:?}");
        }
    }

    #[test]
    fn a_right_to_left_field_is_drawn_in_visual_order() {
        assert_eq!(drawn(HEBREW, public()), reversed(HEBREW));
        // A mixed-direction file name: the Latin and the digits keep
        // their order, the Hebrew run is reversed.
        let name = format!("{HEBREW} v2.txt");
        assert_eq!(
            drawn(&name, public()),
            format!("v2.txt {}", reversed(HEBREW))
        );
        let name = format!("report-{ARABIC}.pdf");
        assert_eq!(
            drawn(&name, public()),
            format!("report-{}.pdf", reversed(ARABIC))
        );
        // Brackets are mirrored in a right-to-left run.
        let text = format!("{HEBREW} (1)");
        assert_eq!(drawn(&text, public()), format!("(1) {}", reversed(HEBREW)));
        // A base keeps its mark: reversed by cluster.
        let pointed = "\u{5E9}\u{5B8}\u{5DC}";
        assert_eq!(drawn(pointed, public()), "\u{5DC}\u{5E9}\u{5B8}");
    }

    #[test]
    fn the_base_direction_decides_a_field_without_a_strong_character() {
        let rtl = Field {
            base: Direction::Rtl,
            ..public()
        };
        assert_eq!(drawn("12 - 34", public()), "12 - 34");
        assert_eq!(drawn("12 - 34", rtl), "34 - 12");
        // A strong character decides over the base: left to right, in an
        // isolate of its own on a right-to-left screen (UT-10).
        assert_eq!(prepare("Disk 1", rtl), "\u{2066}Disk 1\u{2069}");
        assert_eq!(drawn("Disk 1", rtl), "Disk 1");
        assert!(matches!(prepare("Disk 1", public()), Cow::Borrowed(_)));
        // An empty field stays empty.
        assert!(matches!(prepare("", rtl), Cow::Borrowed("")));
    }

    #[test]
    fn a_right_to_left_line_starts_on_the_right() {
        let rtl = Field {
            base: Direction::Rtl,
            ..public()
        };
        // A label, a separator and a value, in logical order: the label is
        // drawn on the right, its value on the left (UT-20).
        let line = format!(
            "{}{}{}",
            prepare(HEBREW, rtl),
            prepare(": ", rtl),
            prepare("sda", rtl)
        );
        assert_eq!(
            visual_in(&line, Direction::Rtl),
            format!("sda :{}", reversed(HEBREW))
        );
        // As a left-to-right paragraph, the separator would stand against
        // the value.
        assert_eq!(
            visual_in(&line, Direction::Ltr),
            format!("{} :sda", reversed(HEBREW))
        );
        assert!(matches!(visual_in("a b", Direction::Ltr), Cow::Borrowed(_)));
        // The renderer's text between fields is mirrored with the line: a
        // marker before a field goes right of it, brackets turn round.
        let choice = format!("> 1) {} ({})", prepare("Disk", rtl), prepare("d", rtl));
        assert_eq!(visual_in(&choice, Direction::Rtl), "(d) Disk (1 <");
        // Columns go from right to left; each line is a paragraph.
        let (a, b, c) = (prepare("a", rtl), prepare("b", rtl), prepare("c", rtl));
        let row = format!("{a}  {b}\n{c}");
        assert_eq!(visual_in(&row, Direction::Rtl), "b  a\nc");
        let end = row.find('\n').unwrap_or_default();
        assert_eq!(visual_slice_in(&row, 0..end, Direction::Rtl), "b  a");
        let (slice, map) = visual_map_in(&row, 0..end, Direction::Rtl);
        assert_eq!(slice, "b  a");
        assert_eq!(map.first().map(|(at, _)| *at), row.find('b'));
    }

    #[test]
    fn trimming_keeps_what_closes_a_field() {
        assert_eq!(trim_end("\u{2067}: \u{2069}"), "\u{2067}:\u{2069}");
        assert_eq!(trim_end(": "), ":");
        assert!(matches!(trim_end(":"), Cow::Borrowed(":")));
        assert!(matches!(trim_end("\u{2067}:\u{2069}"), Cow::Borrowed(_)));
    }

    #[test]
    fn an_override_is_closed_at_the_end_of_its_field() {
        let field = format!("{HEBREW}\u{202E}abc");
        let prepared = prepare(&field, public());
        let line = format!("{prepared}  next");
        // The override reverses the rest of its field only.
        assert_eq!(visual(&line), format!("cba{}  next", reversed(HEBREW)));
        // A PDI that closes nothing of the field is dropped; an isolate
        // left open is closed.
        let prepared = prepare("a\u{2069}b\u{2067}c", public());
        assert_eq!(prepared, "\u{2066}ab\u{2067}c\u{2069}\u{2069}");
        assert!(open_stack(&prepared).is_empty());
    }

    #[test]
    fn literal_text_shows_its_formatting_characters_and_applies_none() {
        let text = "EXAMPLE \u{202E}DSS 1";
        assert_eq!(drawn(text, literal()), "EXAMPLE <U+202E>DSS 1");
        assert_eq!(drawn("a<b", literal()), "a<<b");
        // In a right-to-left field, the escape is in its place, unapplied.
        let text = format!("{HEBREW}\u{202E}1");
        assert_eq!(
            drawn(&text, literal()),
            format!("1<U+202E>{}", reversed(HEBREW))
        );
    }

    #[test]
    fn console_escapes_write_each_scalar_value_in_logical_order() {
        let escapes = Field {
            escapes: true,
            // Escapes take precedence over placeholders.
            placeholders: true,
            ..public()
        };
        // Two names differing only in CJK characters stay apart.
        assert_eq!(drawn("\u{7167}\u{7247}", escapes), "<U+7167><U+7247>");
        assert_eq!(drawn("\u{6587}\u{6863}", escapes), "<U+6587><U+6863>");
        // Right to left: escaped in logical order, never reversed, even on
        // a right-to-left screen.
        let arabic = "<U+0645><U+0631><U+062D><U+0628><U+0627>";
        assert_eq!(drawn(ARABIC, escapes), arabic);
        let rtl = Field {
            base: Direction::Rtl,
            ..escapes
        };
        assert_eq!(drawn(ARABIC, rtl), arabic);
        assert_eq!(
            drawn(&format!("Disk {HEBREW} 2"), escapes),
            "Disk <U+05E9><U+05DC><U+05D5><U+05DD> 2"
        );
        // A base and its mark are escaped one by one.
        assert_eq!(drawn("e\u{301}", escapes), "e<U+0301>");
        assert_eq!(drawn("\u{1F600}", escapes), "<U+1F600>");
        // What the console draws, or transliterates later, is left as is.
        let drawable = "caf\u{E9} \u{2013} \u{2018}1\u{2019}\u{2026}";
        assert_eq!(prepare(drawable, escapes), drawable);
        // A literal field doubles `<`, so its text never reads as an
        // escape of the console's.
        let literal = Field {
            literal: true,
            ..escapes
        };
        assert_eq!(drawn("<U+7167>", literal), "<<U+7167>");
        assert_eq!(drawn("\u{7167}", literal), "<U+7167>");
        // Cuts keep each escape whole.
        let prepared = prepare("\u{7167}\u{7247}\u{7167}", escapes);
        assert_eq!(cut(&prepared, 12, str::len), "<U+7167>");
    }

    #[test]
    fn console_placeholders_name_the_script_and_count_clusters() {
        let console = Field {
            placeholders: true,
            ..public()
        };
        let text = format!("{ARABIC} {ARABIC}");
        assert_eq!(drawn(&text, console), "[Arabic, 11]");
        let text = format!("Disk {HEBREW}, {ARABIC} 2");
        assert_eq!(drawn(&text, console), "Disk [Hebrew, 4], [Arabic, 5] 2");
        // A right-to-left field keeps its direction: its runs reversed.
        let text = format!("{HEBREW} abc");
        assert_eq!(drawn(&text, console), "abc [Hebrew, 4]");
        for unit in units(&prepare(&text, console)) {
            assert!(unit != "[", "{unit:?}");
        }
    }

    #[test]
    fn cuts_are_logical_and_keep_escapes_and_placeholders_whole() {
        let count: fn(&str) -> usize = |text| {
            text.chars()
                .filter(|c| !is_bidi_control(*c) && !c.is_control())
                .count()
        };
        let prepared = prepare("ab\u{7}cd", public());
        assert_eq!(cut(&prepared, 3, count), "ab");
        assert_eq!(cut(&prepared, 10, count), "ab<U+0007>");
        // The logical start of a right-to-left field is kept, and what it
        // opened is closed.
        let text = format!("{HEBREW}abc");
        let prepared = prepare(&text, public());
        let kept = cut(&prepared, 2, count);
        assert!(open_stack(&kept).is_empty());
        assert_eq!(visual(&kept), "\u{5DC}\u{5E9}");
        // The marker goes inside, at the logical end: on the left.
        let line = format!("{kept}~  x");
        assert_eq!(visual(&marker_inside(&line, '~')), "~\u{5DC}\u{5E9}  x");
        assert!(matches!(marker_inside("ab~  x", '~'), Cow::Borrowed(_)));
    }

    #[test]
    fn a_wrapped_line_keeps_the_direction_of_its_field() {
        let text = format!("{HEBREW} 12 - 34");
        let prepared = prepare(&text, public());
        let start = prepared.find('1').unwrap_or_default();
        let slice = visual_slice(&prepared, start..prepared.len());
        assert_eq!(slice, "34 - 12");
        let (drawn, map) = visual_map(&prepared, start..prepared.len());
        assert_eq!(drawn, "34 - 12");
        assert_eq!(map.first().map(|(at, _)| *at), prepared.find('3'));
    }

    #[test]
    fn the_mark_follows_the_text() {
        let (prepared, mark) = prepare_marked("ab\u{7}c", public(), 2);
        assert_eq!(&prepared[mark..], "<U+0007>c");
        let (prepared, mark) = prepare_marked(HEBREW, public(), 2);
        assert_eq!(&prepared[mark..mark + 2], "\u{5DC}");
        let (prepared, mark) = prepare_marked(HEBREW, public(), HEBREW.len());
        assert_eq!(mark, prepared.len());
    }

    #[test]
    fn units_recognise_only_escapes_and_placeholders() {
        assert_eq!(units("a<ESC>b<<c"), ["a", "<ESC>", "b", "<<", "c"]);
        assert_eq!(units("<b> <x"), ["<", "b", ">", " ", "<", "x"]);
        assert_eq!(
            units("\u{2066}[Arabic, 3]\u{2069}"),
            ["\u{2066}[Arabic, 3]\u{2069}"]
        );
        assert_eq!(units("\u{2066}[a b]\u{2069}").len(), 7);
    }

    /// Every label, the icons' words included (MUI-071 GV-03), lent back
    /// as given, each in its own place.
    #[test]
    fn label_texts_lend_every_label_back() {
        let english = Labels::english();
        let texts = LabelTexts::new(&english, str::to_owned);
        assert_eq!(texts.labels(), english);
        let marked = LabelTexts::new(&english, |text| format!("<{text}>"));
        for icon in Icon::ALL {
            let word = english.icon(icon);
            assert_eq!(marked.labels().icon(icon), format!("<{word}>"));
        }
    }
}
