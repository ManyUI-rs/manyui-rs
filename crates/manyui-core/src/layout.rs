//! The text lines of a tree or table, shared by the line-mode CLI and the
//! TUI so that both show the same rows (MUI-026, MUI-031). Nothing here
//! checks text for control characters: each renderer checks the lines it
//! prints.
use crate::{Align, Column, Sort, SortDirection, Widget, Window};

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
}

/// The lines of `widget` when it is a tree or table, else `None`. Rows are
/// numbered by absolute position, numbers right-aligned; the header marks
/// the sort column ` ^` or ` v`, so the direction is not shown by colour
/// alone (MUI-025); a tree's first cell is indented two spaces per depth,
/// up to [`TREE_INDENT_LEVELS`], after `[+]`, `[-]` or blanks; a windowed
/// tree's ancestors come first as a path (`home > alice`) and a window
/// last as `[first-last/total]`.
pub fn collection_lines<'a>(
    widget: &'a Widget,
    layout: &CollectionLayout<'_>,
) -> Option<Vec<CollectionLine<'a>>> {
    let mut lines = Vec::new();
    let (columns, sort, window, rows): (_, _, _, Vec<(&str, String, &[String])>) = match widget {
        Widget::Tree {
            columns,
            rows,
            window,
            ancestors,
            ..
        } => {
            if !ancestors.is_empty() {
                lines.push(CollectionLine {
                    text: ancestors.join(" > "),
                    item: None,
                });
            }
            let rows = rows
                .iter()
                .map(|row| {
                    let marker = match (row.expandable, row.expanded) {
                        (true, true) => "[-] ",
                        (true, false) => "[+] ",
                        (false, _) => "    ",
                    };
                    let lead = if row.depth > TREE_INDENT_LEVELS {
                        format!("{}(depth {}) ", "  ".repeat(TREE_INDENT_LEVELS), row.depth)
                    } else {
                        "  ".repeat(row.depth)
                    };
                    (row.id.as_str(), lead + marker, &row.cells[..])
                })
                .collect();
            (columns, None, *window, rows)
        }
        Widget::Table {
            columns,
            sort,
            rows,
            window,
            ..
        } => {
            let rows = rows
                .iter()
                .map(|row| (row.id.as_str(), String::new(), &row.cells[..]))
                .collect();
            (columns, *sort, *window, rows)
        }
        _ => return None,
    };
    rows_lines(columns, sort, window, rows, layout, &mut lines);
    Some(lines)
}

fn rows_lines<'a>(
    columns: &[Column],
    sort: Option<Sort>,
    window: Option<Window>,
    rows: Vec<(&'a str, String, &[String])>,
    layout: &CollectionLayout<'_>,
    lines: &mut Vec<CollectionLine<'a>>,
) {
    let width = layout.width;
    let offset = window.map_or(0, |window| window.offset);
    let count = rows.len() as u64;
    let last = offset + count;
    let number_width = last.max(1).to_string().len();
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
            format!("{}{mark}", column.header)
        })
        .collect();
    let body: Vec<(u64, &str, Vec<String>)> = (offset + 1..)
        .zip(rows)
        .map(|(position, (id, lead, cells))| {
            let texts = cells
                .iter()
                .enumerate()
                .map(|(index, cell)| {
                    if index == 0 {
                        format!("{lead}{cell}")
                    } else {
                        cell.clone()
                    }
                })
                .collect();
            (position, id, texts)
        })
        .collect();
    let mut widths: Vec<usize> = header.iter().map(|text| width(text)).collect();
    for (_, _, texts) in &body {
        for (column, text) in widths.iter_mut().zip(texts) {
            *column = (*column).max(width(text));
        }
    }
    let align = |texts: &[String]| -> String {
        let mut line = String::new();
        for (index, ((text, column_width), column)) in
            texts.iter().zip(&widths).zip(columns).enumerate()
        {
            if index > 0 {
                line.push_str("  ");
            }
            let pad = " ".repeat(column_width.saturating_sub(width(text)));
            match column.align {
                Align::Start => {
                    line.push_str(text);
                    line.push_str(&pad);
                }
                Align::End => {
                    line.push_str(&pad);
                    line.push_str(text);
                }
            }
        }
        line.trim_end().to_owned()
    };
    let lead_width = if layout.marker { 2 } else { 0 } + number_width + 2;
    if !columns.is_empty() {
        let text = format!("{}{}", " ".repeat(lead_width), align(&header));
        lines.push(CollectionLine {
            text: text.trim_end().to_owned(),
            item: None,
        });
    }
    for (position, id, texts) in body {
        let marker = match layout.marker {
            true if layout.focused == Some(id) => "> ",
            true => "  ",
            false => "",
        };
        let text = format!("{marker}{position:>number_width$}) {}", align(&texts));
        lines.push(CollectionLine {
            text: text.trim_end().to_owned(),
            item: Some(id),
        });
    }
    if let Some(window) = window {
        let text = if count == 0 {
            format!("[0/{}]", window.total)
        } else {
            format!("[{}-{last}/{}]", offset + 1, window.total)
        };
        lines.push(CollectionLine { text, item: None });
    }
}
