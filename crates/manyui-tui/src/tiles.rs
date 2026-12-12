//! Tiles drawn on a grid of character cells (MUI-028 to MUI-030).
//!
//! Tiles are painted in preorder, so that deeper tiles cover the frames that
//! hold them; a tile is clipped to the inner cells of its frame, so that the
//! host's rounding never breaks a border. A frame is drawn as a border, with
//! its label in its top edge when it fits whole; a file is filled with its
//! tone, its label and detail inside it when they fit whole. Frames are thus
//! distinguishable from files without colour. A file at least two cells wide
//! or high ends in a dark separator where another file follows, so that
//! neighbours of the same tone stay apart. The selected tile is always drawn
//! on at least one cell, in reverse video and, when it has room, with a
//! border (MUI-029); [`tile_lines`] says whether its label was drawn whole,
//! so that the caller can show it otherwise. Glyphs stay within the Linux
//! console font (MUI-023); a renderer that cannot shade draws flat, as this
//! one does, and its separators stand for the cushion.
use manyui_core::{Tile, Tone, TILE_GRID};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use crate::present::Presentation;

/// The console colour of a tone (MUI-030): the 16 VGA colours, less black
/// (the background), red (warning), dark grey (neutral) and light red, too
/// close to warning.
pub fn tone_colour(tone: Tone) -> Color {
    const CATEGORIES: [Color; manyui_core::TONE_CATEGORIES as usize] = [
        Color::Blue,
        Color::Green,
        Color::Cyan,
        Color::Magenta,
        Color::Yellow,
        Color::LightBlue,
        Color::LightGreen,
        Color::LightCyan,
        Color::LightMagenta,
        Color::LightYellow,
        Color::Gray,
        Color::White,
    ];
    match tone {
        Tone::Category(n) => CATEGORIES[usize::from(n).min(CATEGORIES.len() - 1)],
        Tone::Neutral => Color::DarkGray,
        Tone::Warning => Color::Red,
    }
}

/// Text drawn on a tone's colour, readable on it.
fn on(colour: Color) -> Color {
    match colour {
        Color::Blue | Color::Magenta | Color::DarkGray | Color::Red => Color::White,
        _ => Color::Black,
    }
}

#[derive(Clone, Copy)]
struct Cell {
    symbol: char,
    style: Style,
    /// The tile painted here last, and whether as a border.
    owner: Option<usize>,
    border: bool,
}

/// A tile's cells: its edges rounded to the grid, so that edges shared by
/// siblings stay shared (MUI-028).
fn cells(tile: &Tile, columns: usize, rows: usize) -> (usize, usize, usize, usize) {
    let edge = |value: u16, size: usize| {
        (usize::from(value) * size + usize::from(TILE_GRID) / 2) / usize::from(TILE_GRID)
    };
    let x0 = edge(tile.x, columns);
    let y0 = edge(tile.y, rows);
    let x1 = edge(tile.x.saturating_add(tile.w).min(TILE_GRID), columns);
    let y1 = edge(tile.y.saturating_add(tile.h).min(TILE_GRID), rows);
    (x0, y0, x1, y1)
}

struct Grid {
    columns: usize,
    rows: usize,
    cells: Vec<Cell>,
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, symbol: char, style: Style) {
        if x < self.columns && y < self.rows {
            let cell = &mut self.cells[y * self.columns + x];
            cell.symbol = symbol;
            cell.style = style;
        }
    }

    fn fill(&mut self, (x0, y0, x1, y1): (usize, usize, usize, usize), style: Style, owner: usize) {
        for y in y0..y1.min(self.rows) {
            for x in x0..x1.min(self.columns) {
                self.cells[y * self.columns + x] = Cell {
                    symbol: ' ',
                    style,
                    owner: Some(owner),
                    border: false,
                };
            }
        }
    }

    /// Whether `width` cells from (x, y) are still `owner`'s, not a border.
    fn free(&self, x: usize, y: usize, width: usize, owner: usize) -> bool {
        y < self.rows
            && x + width <= self.columns
            && (x..x + width).all(|x| {
                let cell = &self.cells[y * self.columns + x];
                cell.owner == Some(owner) && !cell.border
            })
    }

    fn border(
        &mut self,
        (x0, y0, x1, y1): (usize, usize, usize, usize),
        style: Style,
        ascii: bool,
    ) {
        for y in y0..y1.min(self.rows) {
            for x in x0..x1.min(self.columns) {
                if y == y0 || y == y1 - 1 || x == x0 || x == x1 - 1 {
                    self.cells[y * self.columns + x].border = true;
                }
            }
        }
        let [h, v, tl, tr, bl, br] = if ascii {
            ['-', '|', '+', '+', '+', '+']
        } else {
            ['─', '│', '┌', '┐', '└', '┘']
        };
        for x in x0..x1 {
            self.set(x, y0, h, style);
            self.set(x, y1 - 1, h, style);
        }
        for y in y0..y1 {
            self.set(x0, y, v, style);
            self.set(x1 - 1, y, v, style);
        }
        self.set(x0, y0, tl, style);
        self.set(x1 - 1, y0, tr, style);
        self.set(x0, y1 - 1, bl, style);
        self.set(x1 - 1, y1 - 1, br, style);
    }

    /// Write `text` at (x, y) only if it fits whole within `room` columns,
    /// on cells `owner` still holds (`border` cells for a frame's label).
    fn label(
        &mut self,
        (x, y, room): (usize, usize, usize),
        text: &str,
        style: Style,
        (owner, border): (usize, bool),
    ) {
        let width = UnicodeWidthStr::width(text);
        if text.is_empty() || width > room || text.chars().count() != width {
            return;
        }
        let held = y < self.rows
            && x + width <= self.columns
            && (x..x + width).all(|x| {
                let cell = &self.cells[y * self.columns + x];
                cell.owner == Some(owner) && cell.border == border
            });
        if !held {
            return;
        }
        self.put((x, y, room), text, style);
    }

    /// Write `text` at (x, y) if it fits whole within `room` columns, over
    /// whatever is there (the selection, drawn last); whether it was.
    fn put(&mut self, (x, y, room): (usize, usize, usize), text: &str, style: Style) -> bool {
        let width = UnicodeWidthStr::width(text);
        if text.is_empty() || width > room || text.chars().count() != width {
            return false;
        }
        if y >= self.rows || x + width > self.columns {
            return false;
        }
        // Only single-column characters: drawn cell by cell.
        for (column, ch) in (x..).zip(text.chars()) {
            self.set(column, y, ch, style);
        }
        true
    }
}

/// Tiles drawn as lines of cells.
pub(crate) struct TileLines {
    pub(crate) lines: Vec<Line<'static>>,
    /// Whether the selected tile's label was drawn whole inside it; false
    /// without a selection.
    pub(crate) selected_label_drawn: bool,
}

/// Clip `rect` to `within`; an empty result keeps its corner inside.
fn clip(
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    (wx0, wy0, wx1, wy1): (usize, usize, usize, usize),
) -> (usize, usize, usize, usize) {
    let x0 = x0.max(wx0).min(wx1);
    let y0 = y0.max(wy0).min(wy1);
    (x0, y0, x1.min(wx1).max(x0), y1.min(wy1).max(y0))
}

/// Draw `tiles` on `columns` × `rows` cells; `selected` is the selected
/// tile's item ID. Labels go through the presentation's text profile.
pub(crate) fn tile_lines(
    tiles: &[Tile],
    selected: Option<&str>,
    columns: usize,
    rows: usize,
    presentation: &Presentation<'_>,
) -> TileLines {
    let mut grid = Grid {
        columns,
        rows,
        cells: vec![
            Cell {
                symbol: ' ',
                style: Style::default(),
                owner: None,
                border: false,
            };
            columns * rows
        ],
    };
    let ascii = presentation.ascii_borders;
    let text = |label: &Option<String>| {
        label
            .as_deref()
            .map(|label| presentation.text(label))
            .unwrap_or_default()
    };
    let drawn = |(x0, y0, x1, y1): (usize, usize, usize, usize)| x1 > x0 && y1 > y0;
    // Each tile clipped to the inner cells of the frame holding it: the
    // nearest earlier tile one level up (preorder, MUI-028).
    let mut rects = Vec::with_capacity(tiles.len());
    let mut frames: Vec<(usize, (usize, usize, usize, usize))> = Vec::new();
    for tile in tiles {
        while frames.last().is_some_and(|&(depth, _)| depth >= tile.depth) {
            frames.pop();
        }
        let mut rect = cells(tile, columns, rows);
        if let Some(&(_, inner)) = frames.last() {
            rect = clip(rect, inner);
        }
        rects.push(rect);
        if tile.frame {
            let (x0, y0, x1, y1) = rect;
            // Within its border; a frame too small for one holds nothing.
            let inner = if x1 - x0 >= 2 && y1 - y0 >= 2 {
                (x0 + 1, y0 + 1, x1 - 1, y1 - 1)
            } else {
                (x0, y0, x0, y0)
            };
            frames.push((tile.depth, inner));
        }
    }
    // Fills, in preorder: deeper tiles cover the frames holding them. A
    // tile too small for a cell is left undrawn; the equivalent lists it.
    for (index, (tile, rect)) in tiles.iter().zip(&rects).enumerate() {
        if !drawn(*rect) {
            continue;
        }
        let style = if tile.frame {
            Style::default()
        } else {
            let colour = tone_colour(tile.tone);
            Style::default().bg(colour).fg(on(colour))
        };
        grid.fill(*rect, style, index);
    }
    // Frame borders over the fills, outer frames first, so that the
    // nesting stays visible; a frame too small for a border is `+`.
    for (index, (tile, &(x0, y0, x1, y1))) in tiles.iter().zip(&rects).enumerate() {
        if !tile.frame || !drawn((x0, y0, x1, y1)) {
            continue;
        }
        let style = Style::default().fg(tone_colour(tile.tone));
        if x1 - x0 >= 2 && y1 - y0 >= 2 {
            grid.border((x0, y0, x1, y1), style, ascii);
            for x in x0..x1 {
                for y in [y0, y1 - 1] {
                    grid.cells[y * columns + x].owner = Some(index);
                }
            }
            grid.label(
                (x0 + 1, y0, x1 - x0 - 2),
                &text(&tile.label),
                style,
                (index, true),
            );
        } else {
            for y in y0..y1 {
                for x in x0..x1 {
                    grid.set(x, y, '+', style);
                }
            }
        }
    }
    // Separators: the last column and row of a file at least two cells
    // wide or high, where another file follows (MUI-030).
    let file_at = |grid: &Grid, x: usize, y: usize| {
        (x < columns && y < rows)
            .then(|| grid.cells[y * columns + x])
            .and_then(|cell| cell.owner.filter(|_| !cell.border))
            .filter(|&owner| !tiles[owner].frame)
    };
    for (index, (tile, &(x0, y0, x1, y1))) in tiles.iter().zip(&rects).enumerate() {
        if tile.frame || !drawn((x0, y0, x1, y1)) {
            continue;
        }
        let colour = tone_colour(tile.tone);
        let style = Style::default().bg(colour).fg(Color::Black);
        let held = |grid: &Grid, x: usize, y: usize| grid.free(x, y, 1, index);
        let mut marks = Vec::new();
        if x1 - x0 >= 2 {
            for y in y0..y1 {
                let next = file_at(&grid, x1, y);
                if next.is_some_and(|next| next != index) && held(&grid, x1 - 1, y) {
                    marks.push((x1 - 1, y, '│'));
                }
            }
        }
        if y1 - y0 >= 2 {
            for x in x0..x1 {
                let next = file_at(&grid, x, y1);
                if next.is_some_and(|next| next != index) && held(&grid, x, y1 - 1) {
                    let corner = marks.iter().any(|&(mx, my, _)| (mx, my) == (x, y1 - 1));
                    marks.retain(|&(mx, my, _)| (mx, my) != (x, y1 - 1));
                    marks.push((x, y1 - 1, if corner { '┘' } else { '─' }));
                }
            }
        }
        for (x, y, symbol) in marks {
            grid.set(x, y, symbol, style);
            grid.cells[y * columns + x].border = true;
        }
    }
    // File labels and details last, only on cells the file still holds.
    for (index, (tile, &(x0, y0, x1, y1))) in tiles.iter().zip(&rects).enumerate() {
        if tile.frame || !drawn((x0, y0, x1, y1)) {
            continue;
        }
        let colour = tone_colour(tile.tone);
        let style = Style::default().bg(colour).fg(on(colour));
        // The first row and column the file holds.
        let Some((x, y)) = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .find(|&(x, y)| grid.free(x, y, 1, index))
        else {
            continue;
        };
        grid.label((x, y, x1 - x), &text(&tile.label), style, (index, false));
        grid.label(
            (x, y + 1, x1 - x),
            &text(&tile.detail),
            style,
            (index, false),
        );
    }
    let chosen = selected.and_then(|selected| {
        tiles
            .iter()
            .zip(&rects)
            .find(|(tile, _)| tile.id == selected)
            .map(|(tile, rect)| (tile, *rect))
    });
    // The selection, last, on at least one cell (MUI-029).
    let mut selected_label_drawn = false;
    if let Some((tile, (x0, y0, x1, y1))) = chosen {
        let x0 = x0.min(columns.saturating_sub(1));
        let y0 = y0.min(rows.saturating_sub(1));
        let (x1, y1) = (x1.max(x0 + 1).min(columns), y1.max(y0 + 1).min(rows));
        let reversed = Modifier::REVERSED | Modifier::BOLD;
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(cell) = grid.cells.get_mut(y * columns + x) {
                    cell.style = cell.style.add_modifier(reversed);
                }
            }
        }
        let style = Style::default()
            .fg(tone_colour(tile.tone))
            .add_modifier(reversed);
        if x1 - x0 >= 2 && y1 - y0 >= 2 {
            grid.border((x0, y0, x1, y1), style, ascii);
            // Its own label stays readable: in the top edge for a frame,
            // inside the border for a file.
            let label = text(&tile.label);
            if tile.frame {
                selected_label_drawn = grid.put((x0 + 1, y0, x1 - x0 - 2), &label, style);
            } else if y1 - y0 >= 3 {
                selected_label_drawn = grid.put((x0 + 1, y0 + 1, x1 - x0 - 2), &label, style);
                if y1 - y0 >= 4 {
                    grid.put((x0 + 1, y0 + 2, x1 - x0 - 2), &text(&tile.detail), style);
                }
            }
        } else if x1 - x0 == 1 && y1 - y0 == 1 {
            grid.set(x0, y0, '*', style);
        }
    }
    let lines = (0..rows)
        .map(|y| {
            let row = &grid.cells[y * columns..(y + 1) * columns];
            let mut spans: Vec<Span<'static>> = Vec::new();
            let mut current = String::new();
            let mut style = row.first().map_or(Style::default(), |cell| cell.style);
            for cell in row {
                if cell.style != style {
                    spans.push(Span::styled(std::mem::take(&mut current), style));
                    style = cell.style;
                }
                current.push(cell.symbol);
            }
            spans.push(Span::styled(current, style));
            Line::from(spans)
        })
        .collect();
    TileLines {
        lines,
        selected_label_drawn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Theme;
    use manyui_core::Labels;

    fn tile(id: &str, frame: bool, (x, y, w, h): (u16, u16, u16, u16), depth: usize) -> Tile {
        Tile {
            id: id.into(),
            x,
            y,
            w,
            h,
            tone: if frame {
                Tone::Neutral
            } else {
                Tone::Category(0)
            },
            depth,
            frame,
            label: Some(id.into()),
            detail: None,
        }
    }

    fn symbols(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect()
    }

    fn tiles() -> Vec<Tile> {
        vec![
            tile("home", true, (0, 0, 10_000, 10_000), 0),
            tile("docs", false, (1_000, 2_000, 4_000, 7_000), 1),
            tile("x", false, (5_000, 2_000, 4_000, 7_000), 1),
            tile("tiny", false, (9_000, 9_000, 1, 1), 1),
        ]
    }

    #[test]
    fn frames_have_borders_and_files_labels_where_they_fit() {
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let lines = tile_lines(&tiles(), None, 20, 5, &presentation).lines;
        assert_eq!(
            symbols(&lines),
            [
                "┌home──────────────┐",
                "│ docs   │x        │",
                "│        │         │",
                "│        │         │",
                "└──────────────────┘",
            ]
        );
    }

    #[test]
    fn neighbours_of_one_tone_stay_apart() {
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        // Four files of one tone in a 2 × 2 grid, no frame.
        let tiles = [
            tile("a", false, (0, 0, 5_000, 5_000), 0),
            tile("b", false, (5_000, 0, 5_000, 5_000), 0),
            tile("c", false, (0, 5_000, 5_000, 5_000), 0),
            tile("d", false, (5_000, 5_000, 5_000, 5_000), 0),
        ];
        let lines = tile_lines(&tiles, None, 8, 4, &presentation).lines;
        assert_eq!(
            symbols(&lines),
            ["a  │b   ", "───┘────", "c  │d   ", "   │    "]
        );
    }

    #[test]
    fn a_child_rounded_onto_its_frame_keeps_the_border() {
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        // Children touching their frames' edges (MUI-028), on few cells.
        let tiles = [
            tile("r", true, (0, 0, 10_000, 10_000), 0),
            tile("d", true, (0, 0, 10_000, 10_000), 1),
            tile("f", false, (0, 0, 10_000, 10_000), 2),
        ];
        let lines = tile_lines(&tiles, None, 8, 5, &presentation).lines;
        assert_eq!(
            symbols(&lines),
            ["┌r─────┐", "│┌d───┐│", "││f   ││", "│└────┘│", "└──────┘"]
        );
    }

    #[test]
    fn the_selection_is_reversed_with_a_border_and_never_vanishes() {
        let presentation = Presentation::console(Labels::english(), Theme::plain());
        let lines = tile_lines(&tiles(), Some("x"), 20, 5, &presentation).lines;
        assert_eq!(symbols(&lines)[1], "│ docs   │┌──────┐ │");
        let selected = lines[1]
            .spans
            .iter()
            .find(|span| span.content.contains("┌──────┐"))
            .unwrap();
        assert!(selected.style.add_modifier.contains(Modifier::REVERSED));
        // A tile too small for a cell is still drawn when selected.
        let lines = tile_lines(&tiles(), Some("tiny"), 20, 5, &presentation).lines;
        assert!(symbols(&lines).concat().contains('*'));
    }

    #[test]
    fn ascii_borders_when_asked() {
        let presentation = Presentation {
            ascii_borders: true,
            ..Presentation::console(Labels::english(), Theme::plain())
        };
        let lines = tile_lines(&tiles()[..1], None, 6, 3, &presentation).lines;
        assert_eq!(symbols(&lines), ["+home+", "|    |", "+----+"]);
    }
}
