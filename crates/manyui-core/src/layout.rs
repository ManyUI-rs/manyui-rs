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
    /// Fit rows in a number of columns (a TUI); `None` keeps every cell
    /// whole (line mode).
    pub fit: Option<Fit>,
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

/// Ends a cell cut to fit (ASCII, within the console font, MUI-023).
pub const CUT_MARKER: &str = "~";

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
    let lead_width = if layout.marker { 2 } else { 0 } + number_width + 2;
    // Columns shown: all, unless fitting drops some from the right.
    let mut shown = columns.len();
    if let Some(fit) = layout.fit {
        let total = |widths: &[usize], shown: usize| {
            lead_width + widths[..shown].iter().sum::<usize>() + 2 * shown.saturating_sub(1)
        };
        let over = total(&widths, shown).saturating_sub(fit.columns);
        let name = columns.iter().position(|c| c.align == Align::Start);
        let natural = name.map(|name| widths[name]);
        if let Some(name) = name {
            widths[name] = widths[name].saturating_sub(over).max(CUT_MARKER.len());
        }
        while shown > 0 && total(&widths, shown) > fit.columns {
            shown -= 1;
        }
        // Room freed by dropped columns goes back to the name.
        if let (Some(name), Some(natural)) = (name.filter(|name| *name < shown), natural) {
            let room = fit.columns.saturating_sub(total(&widths, shown));
            widths[name] = natural.min(widths[name] + room);
        }
    }
    let cell = |text: &String, column_width: usize| -> String {
        match layout.fit {
            Some(fit) if width(text) > column_width => {
                let room = column_width.saturating_sub(CUT_MARKER.len());
                format!("{}{CUT_MARKER}", (fit.cut)(text, room))
            }
            _ => text.clone(),
        }
    };
    let align = |texts: &[String]| -> String {
        let mut line = String::new();
        for (index, ((text, column_width), column)) in texts
            .iter()
            .zip(&widths)
            .zip(columns)
            .take(shown)
            .enumerate()
        {
            if index > 0 {
                line.push_str("  ");
            }
            let text = &cell(text, *column_width);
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
        let cells = if shown == 0 && !columns.is_empty() {
            CUT_MARKER.to_owned()
        } else {
            align(&texts)
        };
        let text = format!("{marker}{position:>number_width$}) {cells}");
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
        // Wide enough: nothing is cut.
        assert_eq!(
            fitted(80)[1],
            "> 1) a-very-long-file-name.tar.gz  12 MiB    40%"
        );
    }

    #[test]
    fn columns_are_dropped_from_the_right_then_only_the_marker_is_left() {
        // Without the share, the name gets the room back.
        assert_eq!(fitted(18), ["     Name     Size", "> 1) a-ve~  12 MiB"]);
        assert_eq!(fitted(8), ["     Na~", "> 1) a-~"]);
        // Not even the name fits beside the row number.
        assert_eq!(fitted(5)[1], "> 1) ~");
    }
}
