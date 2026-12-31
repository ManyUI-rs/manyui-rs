//! The text lines of a tree or table, shared by the line-mode CLI and the
//! TUI so that both show the same rows (MUI-026, MUI-031). Nothing here
//! checks text for control characters: each renderer checks the lines it
//! prints.
use alloc::{
    borrow::ToOwned,
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};

use crate::{Align, Column, Direction, Icon, Sort, SortDirection, Widget, Window};

/// Tree levels indented; deeper rows show their depth instead, so that no
/// depth makes lines of unbounded length (MUI-031).
pub const TREE_INDENT_LEVELS: usize = 16;

/// One line of a tree or table: a path header, the column headers, a row
/// (with its item ID) or the window's range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionLine<'a> {
    pub text: String,
    /// The row's item ID; `None` for the other lines.
    pub item: Option<&'a str>,
    /// The row's absolute position, counted from 1 as shown.
    pub position: Option<u64>,
    /// A cell of the row was cut or a column dropped to fit: a renderer
    /// shows a focused row's full text elsewhere on the same screen, so that
    /// rows cut alike are never acted on unseen (MUI-031).
    pub cut: bool,
}

/// How rows are laid out.
#[derive(Clone, Copy, Debug)]
pub struct CollectionLayout<'a> {
    /// Leave two columns before each row's number for a `> ` focus marker.
    pub marker: bool,
    /// The row marked `> `.
    pub focused: Option<&'a str>,
    /// The width of a cell's text: `char`s in line mode, terminal columns in
    /// a TUI.
    pub width: fn(&str) -> usize,
    /// Fit rows in a number of columns (a TUI); `None` keeps every cell
    /// whole (line mode).
    pub fit: Option<Fit>,
    /// Columns holding untrusted text (`Document::is_untrusted_column`,
    /// MUI-046): each cell is escaped with [`crate::escape_untrusted`]
    /// before it is fitted, a cut never falls inside an escape, and the
    /// header ends with ` (` `untrusted_mark` `)`. Empty for none.
    pub untrusted: &'a [usize],
    /// The mark of an untrusted column's header, `Labels::untrusted`.
    pub untrusted_mark: &'a str,
    /// The direction of the lines' paragraphs, the document's
    /// [`crate::Document::base_direction`] (MUI-057 UT-20). Lines are laid
    /// out in logical order either way; in a right-to-left paragraph, a
    /// decimal column (GV-33) pads the end side of each cell's integer part
    /// and the start side of the rest, so that numbers, which are drawn
    /// left to right, line up on their point once the line is mirrored.
    pub direction: Direction,
    /// The icons of the widget's rows, `Document::icons` (MUI-071): when
    /// any is given, each row's first cell starts with its icon's marker
    /// and a space ([`Icon::text_marker`], two spaces for a row without
    /// one), after a tree's indentation and `[+]`, counted in widths and
    /// never removed by a cut (GV-11). Empty for none, and the rows are
    /// laid out as before (GV-12).
    pub icons: &'a [(String, Icon)],
}

/// How rows are fitted in a width, so that no row is refused for being
/// wide: end-aligned columns (sizes) stay whole, the first start-aligned
/// column (a name) is cut to fit and ends with [`CUT_MARKER`], then columns
/// are dropped from the right if still needed. The full text stays in the
/// document, for the host to show elsewhere.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub columns: usize,
    /// The longest prefix of a text that is at most this wide, cut between
    /// grapheme clusters.
    pub cut: fn(&str, usize) -> String,
}

/// Columns a cut name keeps before columns after it are dropped, after a
/// tree's indentation and `[+]` marker: the name's own text, at the deepest
/// row held.
pub const NAME_COLUMNS: usize = 8;

/// Ends a cell cut to fit (ASCII, within the console font, MUI-023). A name
/// that really ends with `~` (a backup file) looks alike: the focused row's
/// full text, shown whenever it is cut, tells them apart.
pub const CUT_MARKER: &str = "~";

/// The lines of `widget` when it is a tree or table, else `None`. Rows are
/// numbered by absolute position, numbers right-aligned; the header marks
/// the sort column ` ^` or ` v`, so the direction is not shown by colour
/// alone (MUI-025); a tree's first cell is indented two spaces per depth,
/// up to [`TREE_INDENT_LEVELS`], after `[+]`, `[-]` or blanks; a windowed
/// tree's ancestors come first as a path (`home > alice`) and a window
/// last as `[first-last/total]`.
///
/// The same lines as [`CollectionPlan::head`], then
/// [`CollectionPlan::row_line`] for each row held, then
/// [`CollectionPlan::tail`].
pub fn collection_lines<'a>(
    widget: &'a Widget,
    layout: &CollectionLayout<'_>,
) -> Option<Vec<CollectionLine<'a>>> {
    let (plan, texts) = CollectionPlan::measure(widget, layout)?;
    let mut lines: Vec<CollectionLine<'a>> = plan.head();
    let ids = row_ids(widget);
    lines.reserve(texts.len() + 1);
    for (index, (id, texts)) in ids.into_iter().zip(texts).enumerate() {
        lines.push(plan.format_row(index, id, &texts));
    }
    lines.extend(plan.tail());
    Some(lines)
}

/// The item IDs of a tree's or table's rows, in order; empty otherwise.
fn row_ids(widget: &Widget) -> Vec<&str> {
    match widget {
        Widget::Tree { rows, .. } => rows.iter().map(|row| row.id.as_str()).collect(),
        Widget::Table { rows, .. } => rows.iter().map(|row| row.id.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// The ID and cells of row `index` of a tree or table.
fn row_at(widget: &Widget, index: usize) -> Option<(&str, &[String])> {
    match widget {
        Widget::Tree { rows, .. } => rows
            .get(index)
            .map(|row| (row.id.as_str(), row.cells.as_slice())),
        Widget::Table { rows, .. } => rows
            .get(index)
            .map(|row| (row.id.as_str(), row.cells.as_slice())),
        _ => None,
    }
}

/// A tree's or table's layout, measured once over every row held: the
/// widths of its columns, the columns shown and how each row starts. A
/// renderer that draws only some rows formats just those with
/// [`Self::row_line`], each exactly as [`collection_lines`] lays it out:
/// the cost of formatting no longer grows with the rows held, only that of
/// measuring them (MUI-026).
#[derive(Clone, Debug)]
pub struct CollectionPlan {
    /// The path header and the column headers.
    head: Vec<String>,
    /// The window's range, `[first-last/total]`.
    tail: Option<String>,
    /// The absolute position of the first row held.
    offset: u64,
    /// Each row's indentation, `[+]` marker and icon marker, before its
    /// first cell.
    leads: Vec<String>,
    aligns: Vec<Align>,
    /// For each decimal column (GV-33), the widest parts before and after
    /// the alignment point, and its mark.
    decimal: Vec<Option<(char, usize, usize)>>,
    widths: Vec<usize>,
    /// The columns shown, from the left.
    shown: usize,
    number_width: usize,
    lead_width: usize,
    marker: bool,
    focused: Option<String>,
    width: fn(&str) -> usize,
    fit: Option<Fit>,
    untrusted: Vec<usize>,
    direction: Direction,
}

impl CollectionPlan {
    /// The plan of `widget` when it is a tree or table, else `None`.
    pub fn new(widget: &Widget, layout: &CollectionLayout<'_>) -> Option<Self> {
        Self::measure(widget, layout).map(|(plan, _)| plan)
    }

    /// The plan, and each row's cells as measured.
    fn measure(widget: &Widget, layout: &CollectionLayout<'_>) -> Option<(Self, Vec<Vec<String>>)> {
        // Each row's icon marker, indexed once (GV-11); none without icons.
        let icons: BTreeMap<&str, Icon> = layout
            .icons
            .iter()
            .map(|(item, icon)| (item.as_str(), *icon))
            .collect();
        let icon_marker = |id: &str| -> String {
            if layout.icons.is_empty() {
                return String::new();
            }
            let marker = icons.get(id).map_or(' ', |icon| icon.text_marker());
            format!("{marker} ")
        };
        let mut head = Vec::new();
        let (columns, sort, window, leads, cells): (_, _, _, Vec<String>, Vec<&[String]>) =
            match widget {
                Widget::Tree {
                    columns,
                    rows,
                    window,
                    ancestors,
                    ..
                } => {
                    if !ancestors.is_empty() {
                        head.push(ancestors.join(" > "));
                    }
                    let offset = window.map_or(0, |window| window.offset);
                    let indent = tree_indent(rows, columns.len(), offset, layout);
                    let leads = rows
                        .iter()
                        .map(|row| {
                            let marker = match (row.expandable, row.expanded) {
                                (true, true) => "[-] ",
                                (true, false) => "[+] ",
                                (false, _) => "    ",
                            };
                            let lead = indentation(row.depth, indent);
                            let icon = icon_marker(&row.id);
                            lead + marker + &icon
                        })
                        .collect();
                    let cells = rows.iter().map(|row| &row.cells[..]).collect();
                    (columns, None, *window, leads, cells)
                }
                Widget::Table {
                    columns,
                    sort,
                    rows,
                    window,
                    ..
                } => {
                    let leads = rows.iter().map(|row| icon_marker(&row.id)).collect();
                    let cells = rows.iter().map(|row| &row.cells[..]).collect();
                    (columns, *sort, *window, leads, cells)
                }
                _ => return None,
            };
        let mut plan = Self {
            head,
            tail: None,
            offset: window.map_or(0, |window| window.offset),
            leads,
            aligns: columns.iter().map(|column| column.align).collect(),
            decimal: Vec::new(),
            widths: Vec::new(),
            shown: columns.len(),
            number_width: 0,
            lead_width: 0,
            marker: layout.marker,
            focused: layout.focused.map(ToOwned::to_owned),
            width: layout.width,
            fit: layout.fit,
            untrusted: layout.untrusted.to_vec(),
            direction: layout.direction,
        };
        let texts = plan.measure_rows(columns, sort, window, &cells, layout);
        Some((plan, texts))
    }

    /// The path header and the column headers, before the rows.
    pub fn head(&self) -> Vec<CollectionLine<'static>> {
        self.head
            .iter()
            .map(|text| CollectionLine {
                text: text.clone(),
                item: None,
                position: None,
                cut: false,
            })
            .collect()
    }

    /// The window's range, after the rows, when the widget is windowed.
    pub fn tail(&self) -> Option<CollectionLine<'static>> {
        self.tail.as_ref().map(|text| CollectionLine {
            text: text.clone(),
            item: None,
            position: None,
            cut: false,
        })
    }

    /// The number of rows held.
    pub fn rows(&self) -> usize {
        self.leads.len()
    }

    /// The line of row `index` of `widget`, the widget this plan was made
    /// for, exactly as [`collection_lines`] lays it out; `None` beyond the
    /// rows held or for another kind of widget. A widget other than the one
    /// measured gives a line laid out with this plan's widths and columns,
    /// which may be misaligned, cut or padded otherwise, never a panic.
    pub fn row_line<'w>(&self, widget: &'w Widget, index: usize) -> Option<CollectionLine<'w>> {
        let (id, cells) = row_at(widget, index)?;
        let lead = self.leads.get(index)?;
        let mut texts = self.texts(lead, cells);
        self.pad_decimal(&mut texts);
        Some(self.format_row(index, id, &texts))
    }

    /// The widest a row's line can be: the sum of the widths of its parts,
    /// the marker, the number, each column shown at its width and the gaps
    /// between them. A renderer that measures a line as the sum of its
    /// parts' widths, as when no part joins the next into one grapheme
    /// cluster, can tell from it alone that every row fits a width.
    pub fn max_row_width(&self) -> usize {
        match self.shown {
            // `{position}) ~`, or `{position})` without columns.
            0 => self.lead_width + 1,
            shown => self.lead_width + self.widths[..shown].iter().sum::<usize>() + 2 * (shown - 1),
        }
    }

    /// A row's cells before decimal padding: untrusted ones escaped, the
    /// first after `lead`.
    fn texts(&self, lead: &str, cells: &[String]) -> Vec<String> {
        cells
            .iter()
            .enumerate()
            .map(|(index, cell)| {
                let cell = if self.untrusted.contains(&index) {
                    crate::escape_untrusted(cell)
                } else {
                    cell.clone()
                };
                if index == 0 {
                    format!("{lead}{cell}")
                } else {
                    cell
                }
            })
            .collect()
    }

    /// The width of `text`'s parts before and after its alignment point.
    fn split(&self, text: &str, mark: char) -> (usize, usize) {
        let point = alignment_point(text, mark);
        ((self.width)(&text[..point]), (self.width)(&text[point..]))
    }

    /// Cells of a decimal column padded to their alignment point (GV-33),
    /// to be end-aligned as a block.
    fn pad_decimal(&self, texts: &mut [String]) {
        for (index, decimal) in self.decimal.iter().enumerate() {
            let (Some((mark, before, after)), Some(text)) = (decimal, texts.get_mut(index)) else {
                continue;
            };
            let (left, right) = self.split(text, *mark);
            // Saturating: a widget other than the one measured may hold a
            // wider cell, which is then misaligned, never a panic.
            let (start, end) = match self.direction {
                Direction::Ltr => (before.saturating_sub(left), after.saturating_sub(right)),
                Direction::Rtl => (after.saturating_sub(right), before.saturating_sub(left)),
            };
            *text = format!("{}{text}{}", " ".repeat(start), " ".repeat(end));
        }
    }

    /// Measure every row: the header, the decimal columns, the widths and
    /// the columns shown. Returns each row's cells as measured.
    fn measure_rows(
        &mut self,
        columns: &[Column],
        sort: Option<Sort>,
        window: Option<Window>,
        cells: &[&[String]],
        layout: &CollectionLayout<'_>,
    ) -> Vec<Vec<String>> {
        let width = self.width;
        let count = cells.len() as u64;
        let last = self.offset + count;
        self.number_width = last.max(1).to_string().len();
        let header: Vec<String> = columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let mark = match sort {
                    Some(sort) if sort.column == index => match sort.direction {
                        SortDirection::Ascending => " ^",
                        SortDirection::Descending => " v",
                    },
                    _ => "",
                };
                if layout.untrusted.contains(&index) {
                    format!("{}{mark} ({})", column.header, layout.untrusted_mark)
                } else {
                    format!("{}{mark}", column.header)
                }
            })
            .collect();
        // The widest indentation and marker before a name (trees only).
        let lead_max = self.leads.iter().map(|lead| width(lead)).max().unwrap_or(0);
        let mut body: Vec<Vec<String>> = self
            .leads
            .iter()
            .zip(cells)
            .map(|(lead, cells)| self.texts(lead, cells))
            .collect();
        // Cells of a decimal column padded to their alignment point (GV-33),
        // then end-aligned as a block.
        self.decimal = columns
            .iter()
            .enumerate()
            .map(|(index, column)| match column.align {
                Align::Decimal(mark) => {
                    let (before, after) = body
                        .iter()
                        .filter_map(|texts| texts.get(index))
                        .map(|text| self.split(text, mark))
                        .fold((0, 0), |(b, a), (before, after)| {
                            (b.max(before), a.max(after))
                        });
                    Some((mark, before, after))
                }
                _ => None,
            })
            .collect();
        for texts in &mut body {
            self.pad_decimal(texts);
        }
        let mut widths: Vec<usize> = header.iter().map(|text| width(text)).collect();
        for texts in &body {
            for (column, text) in widths.iter_mut().zip(texts) {
                *column = (*column).max(width(text));
            }
        }
        let lead_width = if layout.marker { 2 } else { 0 } + self.number_width + 2;
        // Columns shown: all, unless fitting drops some from the right.
        let mut shown = columns.len();
        if let Some(fit) = layout.fit {
            let total = |widths: &[usize], shown: usize| {
                lead_width + widths[..shown].iter().sum::<usize>() + 2 * shown.saturating_sub(1)
            };
            // Hidden columns are counted in the header (` +2`), which must fit.
            let hidden = |shown: usize| match columns.len() - shown {
                0 => 0,
                n => format!(" +{n}").len(),
            };
            let fits = |widths: &[usize], shown: usize| {
                total(widths, shown) + hidden(shown) <= fit.columns
            };
            // The first start-aligned column is the one cut, else the first
            // centred one, cut as a start-aligned one (GV-31).
            let name = columns
                .iter()
                .position(|c| c.align == Align::Start)
                .or_else(|| columns.iter().position(|c| c.align == Align::Center));
            let natural = name.map(|name| widths[name]);
            // The name absorbs the shortage, down to a few columns...
            if let Some(name) = name {
                let over = total(&widths, shown).saturating_sub(fit.columns);
                // The lead is part of the first cell; the floor is the name's.
                let lead = if name == 0 { lead_max } else { 0 };
                let floor = widths[name].min(lead + NAME_COLUMNS);
                widths[name] = widths[name].saturating_sub(over).max(floor);
            }
            // ...then columns after it are dropped from the right...
            let keep = name.map_or(0, |name| name + 1);
            while shown > keep && !fits(&widths, shown) {
                shown -= 1;
            }
            if let (Some(name), Some(natural)) = (name.filter(|name| *name < shown), natural) {
                // ...the name shrinks further only if it still does not fit, and
                // gets back any room the dropped columns freed.
                let excess = (total(&widths, shown) + hidden(shown)).saturating_sub(fit.columns);
                // A first column keeps its icon markers whole (GV-11), and the
                // lead before them.
                let keep = match name == 0 && !layout.icons.is_empty() {
                    true => lead_max + CUT_MARKER.len(),
                    false => CUT_MARKER.len(),
                };
                widths[name] = widths[name].saturating_sub(excess).max(keep);
                let room = fit
                    .columns
                    .saturating_sub(total(&widths, shown) + hidden(shown));
                widths[name] = natural.min(widths[name] + room);
            }
            while shown > 0 && !fits(&widths, shown) {
                shown -= 1;
            }
        }
        self.widths = widths;
        self.shown = shown;
        self.lead_width = lead_width;
        if !columns.is_empty() {
            let mut text = format!("{}{}", " ".repeat(lead_width), self.align(&header));
            text.truncate(text.trim_end().len());
            if shown < columns.len() {
                text.push_str(&format!(" +{}", columns.len() - shown));
            }
            self.head.push(text);
        }
        self.tail = window.map(|window| {
            if count == 0 {
                format!("[0/{}]", window.total)
            } else {
                format!("[{}-{last}/{}]", self.offset + 1, window.total)
            }
        });
        body
    }

    /// A cell fitted in its column: cut with [`CUT_MARKER`] when wider.
    fn cell(&self, text: &str, column_width: usize, untrusted: bool) -> String {
        match self.fit {
            Some(fit) if (self.width)(text) > column_width => {
                let room = column_width.saturating_sub(CUT_MARKER.len());
                // Untrusted text is cut between escapes, on its own text:
                // an escape is shown whole or not at all.
                let kept = if untrusted {
                    crate::untrusted::cut_escaped(text, room, self.width, fit.cut)
                } else {
                    (fit.cut)(text, room)
                };
                format!("{kept}{CUT_MARKER}")
            }
            _ => text.to_owned(),
        }
    }

    /// The columns shown of `texts`, each fitted, padded and aligned.
    fn align(&self, texts: &[String]) -> String {
        let mut line = String::new();
        for (index, ((text, column_width), align)) in texts
            .iter()
            .zip(&self.widths)
            .zip(&self.aligns)
            .take(self.shown)
            .enumerate()
        {
            if index > 0 {
                line.push_str("  ");
            }
            let text = &self.cell(text, *column_width, self.untrusted.contains(&index));
            let pad = " ".repeat(column_width.saturating_sub((self.width)(text)));
            match align {
                Align::Start => {
                    line.push_str(text);
                    line.push_str(&pad);
                }
                // The odd cell of padding on the end side (GV-31).
                Align::Center => {
                    let (start, end) = pad.split_at(pad.len() / 2);
                    line.push_str(start);
                    line.push_str(text);
                    line.push_str(end);
                }
                // A number is drawn as `End` (GV-32), and a decimal cell,
                // already padded to its point, as one block (GV-33).
                Align::End | Align::Number | Align::Decimal(_) => {
                    line.push_str(&pad);
                    line.push_str(text);
                }
            }
        }
        line.trim_end().to_owned()
    }

    /// The line of row `index`, `id`, from its measured cells.
    fn format_row<'w>(&self, index: usize, id: &'w str, texts: &[String]) -> CollectionLine<'w> {
        let position = self.offset + index as u64 + 1;
        let number_width = self.number_width;
        let marker = match self.marker {
            true if self.focused.as_deref() == Some(id) => "> ",
            true => "  ",
            false => "",
        };
        let cut = self.shown < self.aligns.len()
            || texts
                .iter()
                .zip(&self.widths)
                .any(|(text, column_width)| (self.width)(text) > *column_width);
        let cells = if self.shown == 0 && !self.aligns.is_empty() {
            CUT_MARKER.to_owned()
        } else {
            self.align(texts)
        };
        let text = format!("{marker}{position:>number_width$}) {cells}");
        CollectionLine {
            text: text.trim_end().to_owned(),
            item: Some(id),
            position: Some(position),
            cut: cut && self.fit.is_some(),
        }
    }
}

/// How a tree indents its rows: up to `levels` levels, a deeper row then
/// showing its depth, `(depth 17) ` in full or `(7) ` short. One form for
/// the whole tree, never mixed.
#[derive(Clone, Copy)]
struct Indent {
    levels: usize,
    full: bool,
}

/// [`TREE_INDENT_LEVELS`] levels, then `(depth N) `: as before MUI-071.
const INDENT: Indent = Indent {
    levels: TREE_INDENT_LEVELS,
    full: true,
};

/// A tree row's indentation at `depth`: two spaces per level up to
/// `indent.levels`, then, for a deeper row, its depth after them, so that
/// two depths never share an indentation.
fn indentation(depth: usize, indent: Indent) -> String {
    let spaces = "  ".repeat(depth.min(indent.levels));
    match (depth <= indent.levels, indent.full) {
        (true, _) => spaces,
        (false, true) => format!("{spaces}(depth {depth}) "),
        (false, false) => format!("{spaces}({depth}) "),
    }
}

/// How a tree indents (MUI-071 GV-11): [`INDENT`], unless rows are fitted
/// and carry icons, whose markers a cut keeps with the lead before them.
/// Then the indentation shrinks first, down to none, the deepest row's
/// lead (indentation, depth, `[+] ` and marker) deciding, once every
/// other column is dropped:
/// 1. `(depth N) ` with the most levels that leave [`NAME_COLUMNS`] of
///    its name;
/// 2. else `(N) ` with the most levels that leave them;
/// 3. else the shortest lead of either form, the most levels among equals;
///    the name is then cut like any cell (MUI-031).
///
/// A tree without icons, or not fitted, is indented as before.
fn tree_indent(
    rows: &[crate::TreeRow],
    columns: usize,
    offset: u64,
    layout: &CollectionLayout<'_>,
) -> Indent {
    let (Some(fit), false) = (layout.fit, layout.icons.is_empty()) else {
        return INDENT;
    };
    let number_width = (offset + rows.len() as u64).max(1).to_string().len();
    let hidden = match columns.saturating_sub(1) {
        0 => 0,
        n => format!(" +{n}").len(),
    };
    let marker = if layout.marker { 2 } else { 0 };
    let room = fit
        .columns
        .saturating_sub(marker + number_width + 2 + hidden);
    // The lead grows with depth whatever the levels: the deepest row
    // decides. `[+] ` and the icon's marker take 6 columns.
    let deepest = rows.iter().map(|row| row.depth).max().unwrap_or(0);
    let lead = |indent: Indent| indentation(deepest, indent).len() + 6;
    let indents = |full: bool| {
        (0..=TREE_INDENT_LEVELS)
            .rev()
            .map(move |levels| Indent { levels, full })
    };
    let fits = |indent: &Indent| lead(*indent) + NAME_COLUMNS <= room;
    indents(true)
        .find(fits)
        .or_else(|| indents(false).find(fits))
        .or_else(|| {
            // `(depth N) ` can be longer than the levels it replaces.
            indents(true)
                .chain(indents(false))
                .min_by_key(|indent| (lead(*indent), core::cmp::Reverse(indent.levels)))
        })
        .unwrap_or(INDENT)
}

/// The byte offset of a cell's alignment point in a column aligned on
/// `mark` (GV-33): before the first `mark` next to a decimal digit, else
/// after the last run of decimal digits, else at the cell's end. A mark
/// away from digits, the `.` of `640 p.m.`, is text.
fn alignment_point(text: &str, mark: char) -> usize {
    let digit = |c: Option<char>| c.is_some_and(crate::is_decimal_digit);
    let touching = text.char_indices().find(|(index, c)| {
        *c == mark
            && (digit(text[..*index].chars().next_back())
                || digit(text[index + c.len_utf8()..].chars().next()))
    });
    if let Some((point, _)) = touching {
        return point;
    }
    text.char_indices()
        .rev()
        .find(|(_, c)| crate::is_decimal_digit(*c))
        .map_or(text.len(), |(index, c)| index + c.len_utf8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TableRow;

    fn table() -> Widget {
        let column = |header: &str, align| Column {
            header: header.into(),
            align,
        };
        Widget::Table {
            id: "t".into(),
            columns: vec![
                column("Name", Align::Start),
                column("Size", Align::End),
                column("Share", Align::End),
            ],
            sort: None,
            rows: vec![TableRow {
                id: "a".into(),
                cells: vec![
                    "a-very-long-file-name.tar.gz".into(),
                    "12 MiB".into(),
                    "40%".into(),
                ],
            }],
            window: None,
            focused: None,
        }
    }

    fn fitted(columns: usize) -> Vec<String> {
        let layout = CollectionLayout {
            marker: true,
            focused: Some("a"),
            width: |text| text.chars().count(),
            fit: Some(Fit {
                columns,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons: &[],
        };
        collection_lines(&table(), &layout)
            .unwrap()
            .into_iter()
            .map(|line| line.text)
            .collect()
    }

    #[test]
    fn the_name_absorbs_the_shortage_and_sizes_stay_whole() {
        let lines = fitted(30);
        assert_eq!(
            lines,
            [
                "     Name          Size  Share",
                "> 1) a-very-lo~  12 MiB    40%"
            ]
        );
        assert!(lines.iter().all(|line| line.chars().count() <= 30));
        let layout = CollectionLayout {
            marker: false,
            focused: None,
            width: |text| text.chars().count(),
            fit: Some(Fit {
                columns: 30,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons: &[],
        };
        let widget = table();
        let lines = collection_lines(&widget, &layout).unwrap();
        assert_eq!((lines[1].position, lines[1].cut), (Some(1), true));
        let wide = CollectionLayout {
            fit: Some(Fit {
                columns: 80,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            ..layout
        };
        assert!(!collection_lines(&widget, &wide).unwrap()[1].cut);
        // Wide enough: nothing is cut.
        assert_eq!(
            fitted(80)[1],
            "> 1) a-very-long-file-name.tar.gz  12 MiB    40%"
        );
    }

    #[test]
    fn columns_are_dropped_from_the_right_then_only_the_marker_is_left() {
        // The share goes first; the header says how many are hidden.
        assert_eq!(
            fitted(24),
            ["     Name        Size +1", "> 1) a-very-~  12 MiB"]
        );
        // The name keeps a few columns before the size goes, and gets the
        // freed room back.
        assert_eq!(fitted(21), ["     Name +2", "> 1) a-very-long-~"]);
        assert_eq!(fitted(11), ["     Na~ +2", "> 1) a-~"]);
        // Not even the name fits beside the row number.
        assert_eq!(fitted(5), [" +3", "> 1) ~"]);
    }

    #[test]
    fn a_deep_name_keeps_its_own_columns_before_others_are_dropped() {
        let column = |header: &str, align| Column {
            header: header.into(),
            align,
        };
        let row = |id: &str, depth, name: &str| crate::TreeRow {
            id: id.into(),
            depth,
            expandable: false,
            expanded: false,
            cells: vec![
                name.into(),
                "12 MiB".into(),
                "40%".into(),
                "1,204".into(),
                "2026-12-12".into(),
            ],
        };
        let tree = Widget::Tree {
            id: "t".into(),
            columns: vec![
                column("Name", Align::Start),
                column("Size", Align::End),
                column("Share", Align::End),
                column("Items", Align::End),
                column("Modified", Align::End),
            ],
            rows: vec![
                row("/", 0, "root"),
                row("/a", 1, "alpha"),
                row("/a/f", 2, "photographs-2026"),
            ],
            window: None,
            ancestors: Vec::new(),
            focused: None,
        };
        let layout = CollectionLayout {
            marker: true,
            focused: Some("/a/f"),
            width: |text| text.chars().count(),
            fit: Some(Fit {
                columns: 40,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons: &[],
        };
        let lines: Vec<String> = collection_lines(&tree, &layout)
            .unwrap()
            .into_iter()
            .map(|line| line.text)
            .collect();
        assert!(
            lines.iter().all(|line| line.chars().count() <= 40),
            "{lines:#?}"
        );
        // At depth 2, behind 8 columns of indentation and marker, the name
        // keeps at least 8 of its own (with the room the dropped columns
        // freed): columns on the right went first.
        assert_eq!(
            lines,
            [
                "     Name                 Size  Share +2",
                "  1)     root           12 MiB    40%",
                "  2)       alpha        12 MiB    40%",
                "> 3)         photogra~  12 MiB    40%",
            ]
        );
    }

    /// The lines of a table of `columns` and `rows`, fitted in `fit`
    /// columns when given, by character count.
    fn aligned(columns: Vec<Column>, rows: &[&[&str]], fit: Option<usize>) -> Vec<String> {
        let widget = Widget::Table {
            id: "t".into(),
            columns,
            sort: None,
            rows: rows
                .iter()
                .enumerate()
                .map(|(index, cells)| TableRow {
                    id: index.to_string(),
                    cells: cells.iter().map(|cell| (*cell).to_owned()).collect(),
                })
                .collect(),
            window: None,
            focused: None,
        };
        let layout = CollectionLayout {
            marker: false,
            focused: None,
            width: |text| text.chars().count(),
            fit: fit.map(|columns| Fit {
                columns,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons: &[],
        };
        collection_lines(&widget, &layout)
            .unwrap()
            .into_iter()
            .map(|line| line.text)
            .collect()
    }

    fn column(header: &str, align: Align) -> Column {
        Column {
            header: header.into(),
            align,
        }
    }

    /// GV-31: both sides padded, the odd cell on the end side, the header
    /// too.
    #[test]
    fn a_centred_column_pads_both_sides() {
        let columns = vec![column("State", Align::Center), column("Size", Align::End)];
        let rows: [&[&str]; 3] = [&["on", "1"], &["off", "2"], &["paused", "3"]];
        assert_eq!(
            aligned(columns, &rows, None),
            [
                "   State   Size",
                "1)   on       1",
                "2)  off       2",
                "3) paused     3",
            ]
        );
    }

    /// GV-31: a centred column is the one cut, as a start-aligned one.
    #[test]
    fn a_centred_column_is_cut_as_a_start_aligned_one() {
        let columns = vec![column("Size", Align::End), column("Name", Align::Center)];
        let rows: [&[&str]; 2] = [&["1", "a-long-name.txt"], &["22", "b"]];
        assert_eq!(
            aligned(columns, &rows, Some(16)),
            ["   Size   Name", "1)    1  a-long~", "2)   22     b"]
        );
    }

    /// GV-31, Installer's review: beside a start-aligned column, a centred
    /// one stays whole, and the start-aligned name loses what is missing.
    #[test]
    fn a_start_aligned_column_is_cut_before_a_centred_one() {
        let columns = vec![
            column("State", Align::Center),
            column("Name", Align::Start),
            column("Size", Align::End),
        ];
        let rows: [&[&str]; 2] = [
            &["running", "a-long-file-name.txt", "12 MiB"],
            &["off", "b", "1 KiB"],
        ];
        let lines = aligned(columns.clone(), &rows, None);
        assert_eq!(lines[1].chars().count(), 40, "{lines:#?}");
        assert_eq!(
            aligned(columns, &rows, Some(39)),
            [
                "    State   Name                   Size",
                "1) running  a-long-file-name.t~  12 MiB",
                "2)   off    b                     1 KiB",
            ]
            .map(|line| line.trim_end())
        );
    }

    /// GV-32: a number column is drawn and kept whole as an end-aligned one.
    #[test]
    fn a_number_column_is_drawn_as_an_end_aligned_one() {
        let rows: [&[&str]; 2] = [&["a-long-name.txt", "1,204"], &["b", "7"]];
        for fit in [None, Some(18)] {
            let end = aligned(
                vec![column("Name", Align::Start), column("Items", Align::End)],
                &rows,
                fit,
            );
            let number = aligned(
                vec![column("Name", Align::Start), column("Items", Align::Number)],
                &rows,
                fit,
            );
            assert_eq!(number, end);
        }
    }

    /// GV-33: on the first mark next to a digit, else after the last
    /// digits, else at the end; the block end-aligned under a wider header.
    #[test]
    fn a_decimal_column_aligns_on_its_point() {
        let columns = vec![
            column("Name", Align::Start),
            column("Size in bytes", Align::Decimal('.')),
        ];
        let rows: [&[&str]; 6] = [
            &["a", "4.2 KB"],
            &["b", "12.75 MB"],
            &["c", "640 B"],
            &["d", "1 GB"],
            &["e", "-"],
            &["f", "1.5.3"],
        ];
        assert_eq!(
            aligned(columns, &rows, None),
            [
                "   Name  Size in bytes",
                "1) a           4.2 KB",
                "2) b          12.75 MB",
                "3) c         640 B",
                "4) d           1 GB",
                "5) e           -",
                "6) f           1.5.3",
            ]
        );
    }

    /// GV-33, Installer's review: a mark counts only next to a digit. The
    /// points of `p.m.` and `v.` are text; `.5` and `5.` align on theirs.
    #[test]
    fn a_decimal_mark_away_from_digits_is_text() {
        let columns = vec![column("Time", Align::Decimal('.'))];
        let rows: [&[&str]; 5] = [&["4.25"], &["640 p.m."], &["v. 12"], &[".5"], &["5."]];
        assert_eq!(
            aligned(columns, &rows, None),
            [
                "         Time",
                "1)     4.25",
                "2)   640 p.m.",
                "3) v. 12",
                "4)      .5",
                "5)     5.",
            ]
        );
    }

    /// GV-33: a comma or an Arabic decimal separator is a mark like any
    /// other, and Arabic-Indic digits end a number.
    #[test]
    fn a_decimal_column_takes_any_mark() {
        let comma = vec![column("Taille", Align::Decimal(','))];
        let rows: [&[&str]; 3] = [&["4,2 Ko"], &["12,75 Mo"], &["640 o"]];
        assert_eq!(
            aligned(comma, &rows, None),
            ["      Taille", "1)   4,2 Ko", "2)  12,75 Mo", "3) 640 o"]
        );
        let arabic = vec![column("S", Align::Decimal('\u{66B}'))];
        let rows: [&[&str]; 2] = [&["\u{664}\u{66B}\u{662}"], &["\u{661}\u{662}"]];
        assert_eq!(
            aligned(arabic, &rows, None),
            ["      S", "1)  \u{664}\u{66B}\u{662}", "2) \u{661}\u{662}",]
        );
    }

    /// GV-33 in a right-to-left paragraph (UT-20): the sides swapped in
    /// logical order, so that numbers, drawn left to right, line up once
    /// the line is mirrored.
    #[test]
    fn a_right_to_left_decimal_column_pads_the_other_sides() {
        let widget = Widget::Table {
            id: "t".into(),
            columns: vec![column("S", Align::Decimal('.'))],
            sort: None,
            rows: ["4.2", "12.75", "640"]
                .iter()
                .map(|cell| TableRow {
                    id: (*cell).into(),
                    cells: vec![(*cell).into()],
                })
                .collect(),
            window: None,
            focused: None,
        };
        let layout = CollectionLayout {
            marker: false,
            focused: None,
            width: |text| text.chars().count(),
            fit: None,
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Rtl,
            icons: &[],
        };
        let lines: Vec<String> = collection_lines(&widget, &layout)
            .unwrap()
            .into_iter()
            .map(|line| line.text)
            .collect();
        // In logical order, ` 4.2  `, `12.75 ` and `   640`; mirrored,
        // `  4.2 `, ` 12.75` and `640   `: each point, or the end of the
        // digits, three columns from the block's left.
        assert_eq!(lines, ["        S", "1)  4.2", "2) 12.75", "3)    640"]);
    }

    /// GV-33: a decimal column stays whole while the name is cut.
    #[test]
    fn a_decimal_column_is_kept_whole() {
        let columns = vec![
            column("Name", Align::Start),
            column("Size", Align::Decimal('.')),
        ];
        let rows: [&[&str]; 2] = [&["a-long-name.txt", "4.2 KB"], &["b", "12.75 MB"]];
        assert_eq!(
            aligned(columns, &rows, Some(22)),
            [
                "   Name           Size",
                "1) a-long-n~   4.2 KB",
                "2) b          12.75 MB",
            ]
        );
    }

    fn marked(
        widget: &Widget,
        icons: &[(String, Icon)],
        fit: Option<usize>,
        focused: Option<&str>,
    ) -> Vec<String> {
        let layout = CollectionLayout {
            marker: true,
            focused,
            width: |text| text.chars().count(),
            fit: fit.map(|columns| Fit {
                columns,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons,
        };
        collection_lines(widget, &layout)
            .unwrap()
            .into_iter()
            .map(|line| line.text)
            .collect()
    }

    fn files() -> Widget {
        Widget::Table {
            id: "files".into(),
            columns: vec![column("Name", Align::Start), column("Size", Align::End)],
            sort: None,
            rows: [
                ("docs", "Documents", ""),
                ("run", "run.sh", "640 B"),
                ("latest", "latest", "1 GB"),
                ("notes", "notes.txt", "4 KB"),
            ]
            .iter()
            .map(|(id, name, size)| TableRow {
                id: (*id).into(),
                cells: vec![(*name).into(), (*size).into()],
            })
            .collect(),
            window: None,
            focused: None,
        }
    }

    fn file_icons() -> Vec<(String, Icon)> {
        [
            ("docs", Icon::Folder),
            ("run", Icon::Executable),
            ("latest", Icon::Link),
        ]
        .iter()
        .map(|(item, icon)| ((*item).to_owned(), *icon))
        .collect()
    }

    /// GV-11: `/` and `@` and a space before the first cell, two spaces
    /// for an executable and for a row without an icon, counted in the
    /// column's width; no icons, no marker column (GV-12).
    #[test]
    fn icon_markers_stand_before_the_first_cell() {
        assert_eq!(
            marked(&files(), &file_icons(), None, Some("run")),
            [
                "     Name          Size",
                "  1) / Documents",
                "> 2)   run.sh     640 B",
                "  3) @ latest      1 GB",
                "  4)   notes.txt   4 KB",
            ]
        );
        assert_eq!(
            marked(&files(), &[], None, Some("run")),
            [
                "     Name        Size",
                "  1) Documents",
                "> 2) run.sh     640 B",
                "  3) latest      1 GB",
                "  4) notes.txt   4 KB",
            ]
        );
    }

    /// GV-11: a tree's marker after its indentation and `[+]`, before the
    /// name.
    #[test]
    fn a_tree_row_marker_follows_its_expansion_mark() {
        let row = |id: &str, depth, expandable| crate::TreeRow {
            id: id.into(),
            depth,
            expandable,
            expanded: expandable,
            cells: vec![id.into()],
        };
        let tree = Widget::Tree {
            id: "places".into(),
            columns: vec![column("Name", Align::Start)],
            rows: vec![
                row("home", 0, true),
                row("Music", 1, false),
                row("usb", 0, false),
            ],
            window: None,
            ancestors: Vec::new(),
            focused: None,
        };
        let icons = vec![
            ("home".to_owned(), Icon::Home),
            ("Music".to_owned(), Icon::Folder),
            ("usb".to_owned(), Icon::Removable),
        ];
        assert_eq!(
            marked(&tree, &icons, None, None),
            [
                "     Name",
                "  1) [-]   home",
                "  2)       / Music",
                "  3)       usb",
            ]
            .map(|line| line.trim_end())
        );
    }

    /// GV-11: a cut keeps the marker, down to the cut marker alone after
    /// it; then columns are dropped.
    #[test]
    fn a_cut_never_removes_an_icon_marker() {
        for (columns, name) in [
            (18, "  1) / Documen~"),
            (13, "  1) / Do~"),
            (11, "  1) / ~"),
        ] {
            let lines = marked(&files(), &file_icons(), Some(columns), None);
            assert_eq!(lines[1], name, "{lines:#?}");
            assert!(lines.iter().all(|line| line.chars().count() <= columns));
            assert!(lines[3].starts_with("  3) @ "), "{lines:#?}");
        }
        let lines = marked(&files(), &file_icons(), Some(10), None);
        assert_eq!(lines[1], "  1) ~", "{lines:#?}");
    }

    /// A chain of folders `folder0` to `folder{deepest}`, each expanded,
    /// with a size and an item count, every row a folder when `icons`.
    fn deep_tree(deepest: usize, columns: usize, icons: bool) -> Vec<String> {
        deep_tree_in(deepest, columns, icons, &["Name", "Size", "Items"], false)
    }

    /// A tree of `deepest` + 1 folders, each the parent of the next, with
    /// `headers` (`Name` then end-aligned ones), fitted to `columns`, the
    /// last row focused when `marker`.
    fn deep_tree_in(
        deepest: usize,
        columns: usize,
        icons: bool,
        headers: &[&str],
        marker: bool,
    ) -> Vec<String> {
        let rows: Vec<crate::TreeRow> = (0..=deepest)
            .map(|depth| crate::TreeRow {
                id: format!("folder{depth}"),
                depth,
                expandable: depth < deepest,
                expanded: depth < deepest,
                cells: std::iter::once(format!("folder{depth}"))
                    .chain(headers[1..].iter().map(|header| match *header {
                        "Size" => "4 KB".into(),
                        _ => "12".into(),
                    }))
                    .collect(),
            })
            .collect();
        let marks: Vec<(String, Icon)> = match icons {
            true => rows
                .iter()
                .map(|row| (row.id.clone(), Icon::Folder))
                .collect(),
            false => Vec::new(),
        };
        let tree = Widget::Tree {
            id: "folders".into(),
            columns: headers
                .iter()
                .enumerate()
                .map(|(index, header)| match index {
                    0 => column(header, Align::Start),
                    _ => column(header, Align::End),
                })
                .collect(),
            rows,
            window: None,
            ancestors: Vec::new(),
            focused: marker.then(|| format!("folder{deepest}")),
        };
        let focused = format!("folder{deepest}");
        let layout = CollectionLayout {
            marker,
            focused: marker.then_some(focused.as_str()),
            width: |text| text.chars().count(),
            fit: Some(Fit {
                columns,
                cut: |text, room| text.chars().take(room).collect(),
            }),
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons: &marks,
        };
        collection_lines(&tree, &layout)
            .unwrap()
            .into_iter()
            .map(|line| line.text)
            .collect()
    }

    /// A deep tree's rows checked (GV-11): none wider than `columns`, each
    /// lead showing its row's depth, by its indentation or its depth text,
    /// one form of depth text for the whole tree. Gives each row's name
    /// after its marker, or `None` for a row whose first column is hidden.
    fn deep_names(lines: &[String], deepest: usize, columns: usize) -> Vec<Option<String>> {
        assert!(
            lines.iter().all(|line| line.chars().count() <= columns),
            "{lines:#?}"
        );
        let mut forms = std::collections::HashSet::new();
        let names = lines[1..]
            .iter()
            .enumerate()
            .map(|(depth, line)| {
                let line = line.strip_prefix("> ").unwrap_or(line);
                let (_, rest) = line.trim_start().split_once(") ").unwrap();
                if rest == "~" {
                    return None;
                }
                let (lead, name) = rest.split_once("/ ").unwrap();
                let expansion = if depth == deepest { "    " } else { "[-] " };
                let levels = lead.strip_suffix(expansion).unwrap();
                let full = format!("(depth {depth}) ");
                let short = format!("({depth}) ");
                if levels.ends_with(&full) {
                    forms.insert("full");
                } else if levels.ends_with(&short) {
                    forms.insert("short");
                } else {
                    assert_eq!(levels, "  ".repeat(depth), "{lines:#?}");
                }
                Some(name.to_owned())
            })
            .collect();
        assert!(forms.len() <= 1, "{lines:#?}");
        names
    }

    /// GV-11, Installer's probe: in a narrow tree with icons, one deep row
    /// no longer leaves every row with only its cut marker. The
    /// indentation shrinks first, rows deeper than it showing `(depth N) `,
    /// else `(N) `; each marker is kept and the name cut after; without
    /// icons, as before.
    #[test]
    fn a_deep_narrow_tree_indents_fewer_levels_and_keeps_its_names() {
        assert_eq!(
            deep_tree(6, 26, true),
            [
                "   Name +2",
                "1) [-] / folder0",
                "2)   [-] / folder1",
                "3)   (2) [-] / folder2",
                "4)   (3) [-] / folder3",
                "5)   (4) [-] / folder4",
                "6)   (5) [-] / folder5",
                "7)   (6)     / folder6",
            ]
        );
        assert_eq!(
            deep_tree(6, 26, false),
            [
                "   Name +2",
                "1) [-] folder0",
                "2)   [-] folder1",
                "3)     [-] folder2",
                "4)       [-] folder3",
                "5)         [-] folder4",
                "6)           [-] folde~",
                "7)                 fol~",
            ]
        );
        // Room for `(depth N) ` and eight columns of the name.
        assert_eq!(deep_tree(6, 30, true)[7], "7) (depth 6)     / folder6");
        // Beyond 16 levels, rows switch to `(N) ` too when room is short.
        let lines = deep_tree(20, 26, true);
        assert_eq!(lines[21], "21) (20)     / folder20");
        for name in deep_names(&lines, 20, 26) {
            assert!(
                name.is_some_and(|name| name.starts_with("fol")),
                "{lines:#?}"
            );
        }
        // Shallow enough, the levels are kept and only names are cut.
        assert_eq!(
            deep_tree(2, 20, true),
            [
                "   Name +2",
                "1) [-] / folder0",
                "2)   [-] / folde~",
                "3)         / fol~",
            ]
        );
        for deepest in [2, 6, 9] {
            for columns in [40, 26, 20] {
                let lines = deep_tree(deepest, columns, true);
                for name in deep_names(&lines, deepest, columns) {
                    assert!(
                        name.is_some_and(|name| name.starts_with("fo")),
                        "{lines:#?}"
                    );
                }
            }
        }
        // Wide enough: indented as before, the deepest row's depth shown
        // after 16 levels.
        let wide = deep_tree(6, 80, true);
        assert_eq!(wide[7], "7)                 / folder6  4 KB     12");
        let deepest = deep_tree(20, 120, true);
        assert!(
            deepest[21].starts_with(&format!("21) {}(depth 20)     / folder20", "  ".repeat(16)))
        );
    }

    /// GV-11, Installer's prototype: a `Name` and `Items` tree, its last
    /// row focused. The name the last row keeps at each width; below about
    /// 20 columns, rows may keep only their number (an accepted limit).
    #[test]
    fn a_deep_focused_tree_keeps_its_names_down_to_twenty_columns() {
        let tree =
            |deepest, columns| deep_tree_in(deepest, columns, true, &["Name", "Items"], true);
        for (columns, deepest, last) in [
            (26, 6, Some("folder6")),
            (26, 9, Some("folder9")),
            (24, 6, Some("folde~")),
            (24, 9, Some("fold~")),
            (20, 6, Some("f~")),
            (20, 9, Some("~")),
            (18, 6, None),
        ] {
            let lines = tree(deepest, columns);
            let names = deep_names(&lines, deepest, columns);
            assert_eq!(names[deepest].as_deref(), last, "{lines:#?}");
            assert!(lines[deepest + 1].starts_with("> "), "{lines:#?}");
        }
        assert!(deep_names(&tree(6, 18), 6, 18).iter().all(Option::is_none));
        // At 26 and 24 columns, no row is reduced to its cut marker.
        for deepest in [6, 9, 12] {
            for columns in [26, 24] {
                let lines = tree(deepest, columns);
                for name in deep_names(&lines, deepest, columns) {
                    assert!(
                        name.is_some_and(|name| name.starts_with("fol")),
                        "{lines:#?}"
                    );
                }
            }
        }
        assert_eq!(
            tree(6, 26),
            [
                "     Name +1",
                "  1) [-] / folder0",
                "  2) (1) [-] / folder1",
                "  3) (2) [-] / folder2",
                "  4) (3) [-] / folder3",
                "  5) (4) [-] / folder4",
                "  6) (5) [-] / folder5",
                "> 7) (6)     / folder6",
            ]
        );
    }

    /// Trees and tables of every kind of column, fitted or not.
    fn planned() -> Vec<Widget> {
        let column = |header: &str, align| Column {
            header: header.into(),
            align,
        };
        let columns = vec![
            column("Name", Align::Start),
            column("Size", Align::End),
            column("Mid", Align::Center),
            column("Share", Align::Decimal('.')),
        ];
        let cells = |n: usize| -> Vec<String> {
            vec![
                format!("{}{n}", "name-".repeat(n % 7)),
                format!("{} KiB", n * 37),
                "x".repeat(n % 4),
                format!("{}.{}", n * 13 % 1000, n % 10),
            ]
        };
        let table = Widget::Table {
            id: "t".into(),
            columns: columns.clone(),
            sort: Some(Sort {
                column: 3,
                direction: SortDirection::Descending,
            }),
            rows: (0..40)
                .map(|n| TableRow {
                    id: format!("r{n}"),
                    cells: cells(n),
                })
                .collect(),
            window: Some(Window {
                offset: 95,
                total: 1000,
            }),
            focused: None,
        };
        let tree = Widget::Tree {
            id: "t".into(),
            columns,
            rows: (0..40)
                .map(|n| crate::TreeRow {
                    id: format!("r{n}"),
                    depth: 2 + n % 20,
                    expandable: true,
                    expanded: true,
                    cells: cells(n),
                })
                .collect(),
            window: Some(Window {
                offset: 7,
                total: 47,
            }),
            ancestors: vec!["home".into(), "alice".into()],
            focused: None,
        };
        vec![table, tree]
    }

    #[test]
    fn a_plan_lays_out_each_row_as_the_whole_does() {
        let icons: Vec<(String, Icon)> = (0..40)
            .step_by(3)
            .map(|n| (format!("r{n}"), Icon::Folder))
            .collect();
        for widget in planned() {
            for fit in [None, Some(12), Some(30), Some(60), Some(200)] {
                for (untrusted, icons) in [(&[][..], &[][..]), (&[0, 2][..], &icons[..])] {
                    for direction in [Direction::Ltr, Direction::Rtl] {
                        let layout = CollectionLayout {
                            marker: true,
                            focused: Some("r5"),
                            width: |text| text.chars().count(),
                            fit: fit.map(|columns| Fit {
                                columns,
                                cut: |text, room| text.chars().take(room).collect(),
                            }),
                            untrusted,
                            untrusted_mark: "untrusted",
                            direction,
                            icons,
                        };
                        let whole = collection_lines(&widget, &layout).unwrap();
                        let plan = CollectionPlan::new(&widget, &layout).unwrap();
                        let mut parts = plan.head();
                        parts.extend(
                            (0..plan.rows()).map(|row| plan.row_line(&widget, row).unwrap()),
                        );
                        parts.extend(plan.tail());
                        assert_eq!(parts, whole);
                        assert_eq!(plan.row_line(&widget, plan.rows()), None);
                        // No row is wider than the plan says.
                        let widest = whole
                            .iter()
                            .filter(|line| line.item.is_some())
                            .map(|line| line.text.chars().count())
                            .max()
                            .unwrap();
                        assert!(widest <= plan.max_row_width(), "{widest} {fit:?}");
                        if fit.is_some_and(|columns| columns >= 30) {
                            assert!(plan.max_row_width() <= fit.unwrap());
                        }
                    }
                }
            }
        }
        // Neither a tree nor a table.
        let text = Widget::Text {
            id: "x".into(),
            text: "x".into(),
        };
        let layout = CollectionLayout {
            marker: false,
            focused: None,
            width: |text| text.len(),
            fit: None,
            untrusted: &[],
            untrusted_mark: "",
            direction: Direction::Ltr,
            icons: &[],
        };
        assert!(CollectionPlan::new(&text, &layout).is_none());
    }

    #[test]
    fn a_plan_given_another_widget_misaligns_and_never_panics() {
        let table = |cells: &[&[&str]], columns: usize| Widget::Table {
            id: "t".into(),
            columns: (0..columns)
                .map(|index| Column {
                    header: format!("C{index}"),
                    align: [Align::Decimal('.'), Align::Start, Align::Center][index % 3],
                })
                .collect(),
            sort: None,
            rows: cells
                .iter()
                .enumerate()
                .map(|(n, cells)| TableRow {
                    id: format!("r{n}"),
                    cells: cells.iter().map(|cell| (*cell).into()).collect(),
                })
                .collect(),
            window: None,
            focused: None,
        };
        let measured = table(&[&["1.5", "a", "b"]], 3);
        let others = [
            table(&[&["12345.678", "a much longer name", "centred text"]], 3),
            table(&[&["12345.678"], &["9.99999"]], 1),
            table(&[&["1.5", "a", "b", "c", "d"], &["", "", "", "", ""]], 5),
        ];
        for direction in [Direction::Ltr, Direction::Rtl] {
            for fit in [None, Some(10)] {
                let layout = CollectionLayout {
                    marker: true,
                    focused: Some("r0"),
                    width: |text| text.chars().count(),
                    fit: fit.map(|columns| Fit {
                        columns,
                        cut: |text, room| text.chars().take(room).collect(),
                    }),
                    untrusted: &[],
                    untrusted_mark: "",
                    direction,
                    icons: &[],
                };
                let plan = CollectionPlan::new(&measured, &layout).unwrap();
                for other in &others {
                    let line = plan.row_line(other, 0).unwrap();
                    assert_eq!(line.item, Some("r0"));
                    assert_eq!(line.position, Some(1));
                    // Rows beyond those measured have no lead: none.
                    assert_eq!(plan.row_line(other, 1), None);
                }
            }
        }
    }
}
