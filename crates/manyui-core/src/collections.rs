//! Trees, tables and tiles (MUI-024 to MUI-030): what to show of a
//! collection the host owns. Every text here is public (MUI-018).
use alloc::{borrow::ToOwned, collections::BTreeSet, string::String, vec::Vec};

/// How a column's cells are aligned (MUI-025, MUI-071 §7). Cells stay text
/// the host has formatted: no renderer parses, rounds or reformats a
/// number, since the locale is the product's (GV-34).
///
/// More alignments may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// At the start side; the first such column, a name, is the one text
    /// renderers cut to fit (MUI-031).
    Start,
    /// At the end side, kept whole when fitting, such as a size.
    End,
    /// Centred (GV-31): text renderers pad both sides, the odd cell going
    /// to the end side. The first centred column is cut, as a
    /// start-aligned one, only in a table without a start-aligned column.
    Center,
    /// Numbers (GV-32): at the end side, mirrored as `End`, with tabular
    /// figures where the font has them. Text renderers draw it as `End`.
    Number,
    /// On an alignment point (GV-33): the first occurrence of the mark
    /// next to a decimal digit ([`is_decimal_digit`]), else the end of the
    /// cell's last run of decimal digits, else the cell's end; `640 p.m.`
    /// aligned on `.` aligns after `640`. The mark is one ASCII
    /// punctuation character, U+00B7 MIDDLE DOT, U+2019 RIGHT SINGLE
    /// QUOTATION MARK or U+066B ARABIC DECIMAL SEPARATOR
    /// ([`is_decimal_mark`]). The column is kept
    /// whole as an end-aligned one. Line mode aligns by character count,
    /// the TUI by terminal columns.
    Decimal(char),
}

impl Align {
    /// Whether text renderers keep the column whole when fitting rows, as
    /// an end-aligned one (MUI-031): `End`, `Number` and `Decimal`. The
    /// first `Start` column is the one cut, else the first `Center` one.
    pub const fn kept_whole(self) -> bool {
        !matches!(self, Self::Start | Self::Center)
    }
}

/// Whether `mark` may be the mark of [`Align::Decimal`] (GV-33), from a
/// closed list: ASCII punctuation (`.`, `,`, `'`...), U+00B7 MIDDLE DOT,
/// U+2019 RIGHT SINGLE QUOTATION MARK and U+066B ARABIC DECIMAL SEPARATOR.
/// Any other character, a combining mark, a joiner, a variation selector,
/// a soft hyphen or a private-use one among them, could move the alignment
/// point unseen.
pub fn is_decimal_mark(mark: char) -> bool {
    mark.is_ascii_punctuation() || matches!(mark, '\u{B7}' | '\u{2019}' | '\u{66B}')
}

/// The decimal digits [`Align::Decimal`] finds the end of a number by,
/// when a cell holds no mark: ASCII digits, and the Arabic-Indic and
/// Extended Arabic-Indic digits (U+0660 to U+0669, U+06F0 to U+06F9).
pub fn is_decimal_digit(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '\u{660}'..='\u{669}' | '\u{6F0}'..='\u{6F9}')
}

/// A column: a public header and an alignment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub header: String,
    pub align: Align,
}

/// The direction of a table's single sort key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// The column a table is sorted by, and in which direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub column: usize,
    pub direction: SortDirection,
}

/// A row of a [`crate::Widget::Tree`], with one pre-formatted cell per
/// column. Expansion is host state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub id: String,
    pub depth: usize,
    pub expandable: bool,
    pub expanded: bool,
    pub cells: Vec<String>,
}

/// A row of a [`crate::Widget::Table`], with one pre-formatted cell per
/// column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub id: String,
    pub cells: Vec<String>,
}

/// The part of a long collection a document holds (MUI-026): rows start at
/// absolute position `offset` out of exactly `total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub offset: u64,
    pub total: u64,
}

/// Rows a window may hold.
pub const WINDOW_ROWS: usize = 4096;
/// Bytes an item ID may take.
pub const ITEM_ID_BYTES: usize = 8192;
/// Tiles a widget may hold.
pub const MAX_TILES: usize = 65_535;
/// The side of the tile area, in tile coordinates.
pub const TILE_GRID: u16 = 10_000;
/// Categories a tone may name: `Tone::Category(0..=11)`. Twelve, so that
/// a product with that many kinds of content (the ClusterConsole console) need
/// not merge them; the console palette still tells them apart (MUI-030).
pub const TONE_CATEGORIES: u8 = 12;

/// A semantic tone, never a colour (MUI-030). The application gives
/// categories their meaning; adapters map tones to their palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Category(u8),
    Neutral,
    Warning,
}

/// How a renderer fills tiles; it never changes what a tile means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shading {
    #[default]
    Flat,
    Cushion,
}

/// One rectangle of a treemap, in integer coordinates of the widget's area
/// (0..=10000 on each axis).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub id: String,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub tone: Tone,
    pub depth: usize,
    /// A frame holds deeper tiles (a directory).
    pub frame: bool,
    pub label: Option<String>,
    /// A second line, such as a size.
    pub detail: Option<String>,
}

impl Tile {
    fn right(&self) -> u32 {
        u32::from(self.x) + u32::from(self.w)
    }
    fn bottom(&self) -> u32 {
        u32::from(self.y) + u32::from(self.h)
    }
    fn holds(&self, other: &Tile) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }
}

/// What is wrong in a tree, table or tiles widget. Names no content.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionProblem {
    EmptyItemId,
    ItemIdTooLong,
    DuplicateItemId,
    /// A row does not have one cell per column.
    CellCount,
    /// A row is deeper than its predecessor allows (MUI-024).
    Depth,
    /// Rows beyond the window's total, or more than a window may hold.
    Window,
    /// The sort column does not exist.
    SortColumn,
    /// A tile is empty or outside the area.
    TileGeometry,
    /// A tile is out of preorder or outside the frame holding it.
    TileNesting,
    TooManyTiles,
    /// A tone names a category beyond 8.
    Tone,
    /// The selected tile or the focused row is not held.
    Selection,
    /// The equivalent is missing or is not a tree or table.
    Equivalent,
    /// A column's decimal mark is a digit, a letter, a space, a control or
    /// a bidirectional formatting character (MUI-071 GV-33): JSON code
    /// `column.align`.
    Align,
}

/// Every column's alignment is valid (GV-33).
fn check_columns(columns: &[Column]) -> Result<(), (CollectionProblem, String)> {
    let invalid =
        |column: &Column| matches!(column.align, Align::Decimal(mark) if !is_decimal_mark(mark));
    if columns.iter().any(invalid) {
        return Err((CollectionProblem::Align, String::new()));
    }
    Ok(())
}

/// Check an item ID, borrowing it: validating copies no ID, whatever the
/// document holds; only an error owns one.
fn check_id<'a>(
    id: &'a str,
    seen: &mut BTreeSet<&'a str>,
) -> Result<(), (CollectionProblem, String)> {
    if id.is_empty() {
        return Err((CollectionProblem::EmptyItemId, String::new()));
    }
    if id.len() > ITEM_ID_BYTES {
        return Err((CollectionProblem::ItemIdTooLong, String::new()));
    }
    if !seen.insert(id) {
        return Err((CollectionProblem::DuplicateItemId, id.to_owned()));
    }
    Ok(())
}

/// Rows held: at most [`WINDOW_ROWS`], windowed or not (a longer collection
/// needs a window), and within the window's total.
fn check_window(rows: usize, window: Option<&Window>) -> Result<(), (CollectionProblem, String)> {
    if rows > WINDOW_ROWS {
        return Err((CollectionProblem::Window, String::new()));
    }
    if let Some(window) = window {
        let held = rows as u64;
        if rows > WINDOW_ROWS
            || window
                .offset
                .checked_add(held)
                .is_none_or(|end| end > window.total)
        {
            return Err((CollectionProblem::Window, String::new()));
        }
    }
    Ok(())
}

/// Check a tree: item IDs, cells, depth from the first row held, the
/// ancestors of the first row, window.
pub(crate) fn check_tree(
    columns: &[Column],
    rows: &[TreeRow],
    window: Option<&Window>,
    ancestors: &[String],
) -> Result<(), (CollectionProblem, String)> {
    check_columns(columns)?;
    check_window(rows.len(), window)?;
    // Only a window may start below the root; its path header, if any,
    // names exactly the first row's ancestors.
    let first_depth = rows.first().map_or(0, |row| row.depth);
    let first_id = || rows.first().map_or(String::new(), |row| row.id.clone());
    if (window.is_none() && (first_depth != 0 || !ancestors.is_empty()))
        || (!ancestors.is_empty() && ancestors.len() != first_depth)
    {
        return Err((CollectionProblem::Depth, first_id()));
    }
    let mut seen = BTreeSet::new();
    let mut previous: Option<&TreeRow> = None;
    for row in rows {
        check_id(&row.id, &mut seen)?;
        if row.cells.len() != columns.len() {
            return Err((CollectionProblem::CellCount, row.id.clone()));
        }
        if let Some(previous) = previous {
            // `row.depth - 1` cannot underflow once the row is deeper, and
            // a depth of `usize::MAX` cannot overflow.
            let deeper = row.depth > previous.depth;
            if deeper
                && !(row.depth - 1 == previous.depth && previous.expandable && previous.expanded)
            {
                return Err((CollectionProblem::Depth, row.id.clone()));
            }
        }
        previous = Some(row);
    }
    Ok(())
}

/// The row a host focuses must be held.
pub(crate) fn check_focused<'a>(
    focused: Option<&str>,
    mut held: impl Iterator<Item = &'a str>,
) -> Result<(), (CollectionProblem, String)> {
    match focused {
        Some(focused) if !held.any(|id| id == focused) => {
            Err((CollectionProblem::Selection, focused.to_owned()))
        }
        _ => Ok(()),
    }
}

/// Check a table: item IDs, cells, sort column, window.
pub(crate) fn check_table(
    columns: &[Column],
    sort: Option<&Sort>,
    rows: &[TableRow],
    window: Option<&Window>,
) -> Result<(), (CollectionProblem, String)> {
    check_columns(columns)?;
    check_window(rows.len(), window)?;
    if sort.is_some_and(|sort| sort.column >= columns.len()) {
        return Err((CollectionProblem::SortColumn, String::new()));
    }
    let mut seen = BTreeSet::new();
    for row in rows {
        check_id(&row.id, &mut seen)?;
        if row.cells.len() != columns.len() {
            return Err((CollectionProblem::CellCount, row.id.clone()));
        }
    }
    Ok(())
}

/// Check tiles: geometry, preorder nesting, IDs, tones and selection. The
/// equivalent is checked by the document, which knows its widgets.
pub(crate) fn check_tiles(
    tiles: &[Tile],
    selected: Option<&str>,
) -> Result<(), (CollectionProblem, String)> {
    if tiles.len() > MAX_TILES {
        return Err((CollectionProblem::TooManyTiles, String::new()));
    }
    let mut seen = BTreeSet::new();
    // The frames enclosing the current tile, outermost first.
    let mut frames: Vec<&Tile> = Vec::new();
    for tile in tiles {
        check_id(&tile.id, &mut seen)?;
        let grid = u32::from(TILE_GRID);
        if tile.w == 0 || tile.h == 0 || tile.right() > grid || tile.bottom() > grid {
            return Err((CollectionProblem::TileGeometry, tile.id.clone()));
        }
        if matches!(tile.tone, Tone::Category(category) if category >= TONE_CATEGORIES) {
            return Err((CollectionProblem::Tone, tile.id.clone()));
        }
        // Preorder: a tile at depth d sits in the d-th enclosing frame.
        if tile.depth > frames.len() {
            return Err((CollectionProblem::TileNesting, tile.id.clone()));
        }
        frames.truncate(tile.depth);
        if frames.last().is_some_and(|frame| !frame.holds(tile)) {
            return Err((CollectionProblem::TileNesting, tile.id.clone()));
        }
        if tile.frame {
            frames.push(tile);
        }
    }
    if selected.is_some_and(|selected| !seen.contains(selected)) {
        return Err((
            CollectionProblem::Selection,
            selected.unwrap_or_default().to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_tree;
    use crate::{
        Align, CollectionProblem, Column, Document, DocumentError, Shading, Sort, SortDirection,
        TableRow, Tile, Tone, TreeRow, Widget, Window,
    };

    fn columns() -> Vec<Column> {
        vec![
            Column {
                header: "Name".into(),
                align: Align::Start,
            },
            Column {
                header: "Size".into(),
                align: Align::End,
            },
        ]
    }

    fn row(id: &str, depth: usize, expandable: bool, expanded: bool) -> TreeRow {
        TreeRow {
            id: id.into(),
            depth,
            expandable,
            expanded,
            cells: vec![id.into(), "1 KB".into()],
        }
    }

    fn tree(rows: Vec<TreeRow>, window: Option<Window>) -> Widget {
        Widget::Tree {
            id: "tree".into(),
            columns: columns(),
            rows,
            window,
            ancestors: Vec::new(),
            focused: None,
        }
    }

    fn tile(id: &str, depth: usize, frame: bool, (x, y, w, h): (u16, u16, u16, u16)) -> Tile {
        Tile {
            id: id.into(),
            x,
            y,
            w,
            h,
            tone: if frame {
                Tone::Neutral
            } else {
                Tone::Category(3)
            },
            depth,
            frame,
            label: Some(id.into()),
            detail: None,
        }
    }

    fn tiles(tiles: Vec<Tile>, selected: Option<&str>, equivalent: &str) -> Widget {
        Widget::Tiles {
            id: "map".into(),
            equivalent: equivalent.into(),
            tiles,
            selected: selected.map(Into::into),
            shading: Shading::Cushion,
            fallback: String::new(),
        }
    }

    fn document(children: Vec<Widget>) -> Result<Document, DocumentError> {
        Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children,
            },
        )
    }

    fn problem(result: Result<Document, DocumentError>) -> (String, String, CollectionProblem) {
        match result {
            Err(DocumentError::InvalidCollection {
                widget,
                item,
                problem,
            }) => (widget, item, problem),
            other => panic!("expected an invalid collection: {other:?}"),
        }
    }

    #[test]
    fn a_focused_row_must_be_held() {
        let row = TreeRow {
            id: "a".into(),
            depth: 0,
            expandable: false,
            expanded: false,
            cells: vec!["a".into(), "1".into()],
        };
        let focused = |focus: &str| Widget::Tree {
            id: "tree".into(),
            columns: columns(),
            rows: vec![row.clone()],
            window: None,
            ancestors: Vec::new(),
            focused: Some(focus.into()),
        };
        assert!(document(vec![focused("a")]).is_ok());
        assert_eq!(
            problem(document(vec![focused("b")])),
            ("tree".into(), "b".into(), CollectionProblem::Selection)
        );
        let table = |focus: &str| Widget::Table {
            id: "table".into(),
            columns: columns(),
            sort: None,
            rows: vec![TableRow {
                id: "a".into(),
                cells: vec!["a".into(), "1".into()],
            }],
            window: None,
            focused: Some(focus.into()),
        };
        assert!(document(vec![table("a")]).is_ok());
        assert_eq!(
            problem(document(vec![table("z")])),
            ("table".into(), "z".into(), CollectionProblem::Selection)
        );
    }

    #[test]
    fn extreme_depths_do_not_overflow() {
        let row = |id: &str, depth, expandable| TreeRow {
            id: id.into(),
            depth,
            expandable,
            expanded: expandable,
            cells: Vec::new(),
        };
        let window = Window {
            offset: 1,
            total: 9,
        };
        let rows = [row("a", usize::MAX, true), row("b", usize::MAX, false)];
        assert_eq!(check_tree(&[], &rows, Some(&window), &[]), Ok(()));
        let rows = [row("a", usize::MAX - 1, true), row("b", usize::MAX, false)];
        assert_eq!(check_tree(&[], &rows, Some(&window), &[]), Ok(()));
        let rows = [row("a", 0, false), row("b", usize::MAX, false)];
        assert_eq!(
            check_tree(&[], &rows, Some(&window), &[]),
            Err((CollectionProblem::Depth, "b".into()))
        );
    }

    #[test]
    fn a_tree_checks_ids_cells_and_depth_from_the_first_row_held() {
        let good = vec![
            row("/", 0, true, true),
            row("/a", 1, true, false),
            row("/b", 1, true, true),
            row("/b/c", 2, false, false),
            row("/d", 1, false, false),
        ];
        assert!(document(vec![tree(good, None)]).is_ok());
        // A window may start deep: its ancestors lie before it.
        let window = Some(Window {
            offset: 10,
            total: 13,
        });
        assert!(document(vec![tree(vec![row("/x/y", 3, false, false)], window)]).is_ok());

        let collapsed = vec![row("/a", 0, true, false), row("/a/b", 1, false, false)];
        assert_eq!(
            problem(document(vec![tree(collapsed, None)])),
            ("tree".into(), "/a/b".into(), CollectionProblem::Depth)
        );
        let jump = vec![row("/", 0, true, true), row("/a/b", 2, false, false)];
        assert_eq!(
            problem(document(vec![tree(jump, None)])).2,
            CollectionProblem::Depth
        );
        let duplicate = vec![row("/a", 0, false, false), row("/a", 0, false, false)];
        assert_eq!(
            problem(document(vec![tree(duplicate, None)])).2,
            CollectionProblem::DuplicateItemId
        );
        let mut short = row("/a", 0, false, false);
        short.cells.pop();
        assert_eq!(
            problem(document(vec![tree(vec![short], None)])).2,
            CollectionProblem::CellCount
        );
        let long = row(&"x".repeat(crate::ITEM_ID_BYTES + 1), 0, false, false);
        assert_eq!(
            problem(document(vec![tree(vec![long], None)])).2,
            CollectionProblem::ItemIdTooLong
        );
        assert_eq!(
            problem(document(vec![tree(vec![row("", 0, false, false)], None)])).2,
            CollectionProblem::EmptyItemId
        );
    }

    #[test]
    fn ancestors_name_exactly_the_first_rows_ancestors() {
        let with = |rows: Vec<TreeRow>, window: Option<Window>, ancestors: &[&str]| {
            document(vec![Widget::Tree {
                id: "tree".into(),
                columns: columns(),
                rows,
                window,
                ancestors: ancestors.iter().map(|a| (*a).to_owned()).collect(),
                focused: None,
            }])
        };
        let window = Some(Window {
            offset: 5,
            total: 9,
        });
        assert!(with(vec![row("/a/b/c", 2, false, false)], window, &["/", "a"]).is_ok());
        assert!(with(vec![row("/a/b/c", 2, false, false)], window, &[]).is_ok());
        assert_eq!(
            problem(with(vec![row("/a/b/c", 2, false, false)], window, &["/"])),
            ("tree".into(), "/a/b/c".into(), CollectionProblem::Depth)
        );
        // Without a window, the tree starts at the root, with no path.
        assert_eq!(
            problem(with(vec![row("/a", 1, false, false)], None, &[])).2,
            CollectionProblem::Depth
        );
        assert_eq!(
            problem(with(vec![row("/", 0, false, false)], None, &["x"])).2,
            CollectionProblem::Depth
        );
    }

    #[test]
    fn a_window_stays_within_its_total_and_its_size() {
        let rows = |n: usize| {
            (0..n)
                .map(|i| row(&format!("r{i}"), 0, false, false))
                .collect()
        };
        let window = |offset, total| Some(Window { offset, total });
        assert!(document(vec![tree(rows(2), window(8, 10))]).is_ok());
        assert_eq!(
            problem(document(vec![tree(rows(3), window(8, 10))])).2,
            CollectionProblem::Window
        );
        assert_eq!(
            problem(document(vec![tree(rows(1), window(u64::MAX, 5))])).2,
            CollectionProblem::Window
        );
        let too_many = crate::WINDOW_ROWS + 1;
        assert_eq!(
            problem(document(vec![tree(rows(too_many), window(0, 1 << 20))])).2,
            CollectionProblem::Window
        );
        // More rows than a window holds need a window.
        assert_eq!(
            problem(document(vec![tree(rows(too_many), None)])).2,
            CollectionProblem::Window
        );
        assert!(document(vec![tree(rows(crate::WINDOW_ROWS), None)]).is_ok());
    }

    #[test]
    fn a_table_sorts_by_an_existing_column() {
        let table = |sort| Widget::Table {
            id: "types".into(),
            columns: columns(),
            sort,
            rows: vec![TableRow {
                id: "rs".into(),
                cells: vec![".rs".into(), "4 MB".into()],
            }],
            window: None,
            focused: None,
        };
        let by = |column| {
            Some(Sort {
                column,
                direction: SortDirection::Descending,
            })
        };
        assert!(document(vec![table(by(1))]).is_ok());
        assert!(document(vec![table(None)]).is_ok());
        assert_eq!(
            problem(document(vec![table(by(2))])).2,
            CollectionProblem::SortColumn
        );
    }

    #[test]
    fn tiles_check_geometry_preorder_nesting_tones_and_selection() {
        let equivalent = || tree(vec![row("/", 0, true, false)], None);
        let good = vec![
            tile("/", 0, true, (0, 0, 10_000, 10_000)),
            tile("/a", 1, true, (0, 500, 6_000, 9_500)),
            tile("/a/f", 2, false, (100, 900, 5_800, 9_000)),
            tile("/b", 1, false, (6_000, 500, 4_000, 9_500)),
        ];
        assert!(document(vec![
            equivalent(),
            tiles(good.clone(), Some("/a/f"), "tree")
        ])
        .is_ok());

        let with =
            |list: Vec<Tile>| problem(document(vec![equivalent(), tiles(list, None, "tree")])).2;
        let mut bad = good.clone();
        bad[3].w = 0;
        assert_eq!(with(bad), CollectionProblem::TileGeometry);
        let mut bad = good.clone();
        bad[3].x = 6_001;
        assert_eq!(with(bad), CollectionProblem::TileGeometry);
        // A child outside the frame holding it.
        let mut bad = good.clone();
        bad[2].x = 6_100;
        bad[2].w = 100;
        assert_eq!(with(bad), CollectionProblem::TileNesting);
        // Out of preorder: a child before its frame.
        let bad = vec![good[2].clone(), good[0].clone()];
        assert_eq!(with(bad), CollectionProblem::TileNesting);
        // Deeper than a file allows.
        let bad = vec![
            good[0].clone(),
            good[3].clone(),
            tile("/b/x", 2, false, (6_100, 600, 10, 10)),
        ];
        assert_eq!(with(bad), CollectionProblem::TileNesting);
        let mut bad = good.clone();
        bad[3].tone = Tone::Category(crate::TONE_CATEGORIES);
        assert_eq!(with(bad), CollectionProblem::Tone);

        assert_eq!(
            problem(document(vec![
                equivalent(),
                tiles(good.clone(), Some("/z"), "tree")
            ]))
            .2,
            CollectionProblem::Selection
        );
    }

    #[test]
    fn tiles_need_a_tree_or_table_equivalent() {
        let list = vec![tile("/", 0, false, (0, 0, 10_000, 10_000))];
        let note = Widget::Text {
            id: "note".into(),
            text: "x".into(),
        };
        for children in [
            vec![tiles(list.clone(), None, "missing")],
            vec![note, tiles(list.clone(), None, "note")],
        ] {
            assert_eq!(
                problem(document(children)),
                ("map".into(), String::new(), CollectionProblem::Equivalent)
            );
        }
        // The equivalent may come after the tiles, and its window need not
        // hold the tiles' items (MUI-028).
        let window = Some(Window {
            offset: 0,
            total: 1,
        });
        assert!(document(vec![
            tiles(list, None, "tree"),
            tree(vec![row("/other", 0, false, false)], window),
        ])
        .is_ok());
    }

    #[test]
    fn a_revision_leaves_documents_without_one_unchanged() {
        let plain = document(vec![Widget::Text {
            id: "t".into(),
            text: "x".into(),
        }])
        .unwrap();
        let debug = format!("{plain:?}");
        assert!(debug.starts_with("Document { screen_id: \"s\", title: \"T\", root: Group"));
        assert!(debug.ends_with("footer: [] }"), "{debug}");
        assert!(!debug.contains("revision"));
        assert_eq!(plain.revision(), None);

        let first = plain.clone().with_revision(3);
        assert!(format!("{first:?}").ends_with("footer: [], revision: 3 }"));
        assert_ne!(first, plain);
        let next = plain.clone().with_revision(4);
        assert_eq!(first.check_next_revision(&next), Ok(()));
        assert_eq!(
            next.check_next_revision(&first),
            Err(DocumentError::RevisionBackwards)
        );
        // Dropping the revision on the same screen is refused; starting one
        // is not; another screen starts afresh.
        assert_eq!(
            first.check_next_revision(&plain),
            Err(DocumentError::RevisionBackwards)
        );
        let elsewhere = Document::new(
            "other".into(),
            "T".into(),
            Widget::Text {
                id: "t".into(),
                text: "x".into(),
            },
        )
        .unwrap();
        assert_eq!(first.check_next_revision(&elsewhere), Ok(()));
        // An equal revision only for the same document, sent again.
        assert_eq!(first.check_next_revision(&first.clone()), Ok(()));
        let other = document(vec![Widget::Text {
            id: "t".into(),
            text: "y".into(),
        }])
        .unwrap()
        .with_revision(3);
        assert_eq!(
            first.check_next_revision(&other),
            Err(DocumentError::RevisionBackwards)
        );
        assert_eq!(plain.check_next_revision(&first), Ok(()));
    }

    #[test]
    fn collections_cannot_be_in_the_footer() {
        let body = Widget::Text {
            id: "t".into(),
            text: "x".into(),
        };
        let footer = vec![tree(vec![row("/", 0, false, false)], None)];
        assert_eq!(
            Document::new("s".into(), "T".into(), body)
                .unwrap()
                .with_footer(footer),
            Err(DocumentError::CollectionInFooter)
        );
    }

    #[test]
    fn error_debug_shortens_long_host_ids_only() {
        assert_eq!(
            format!("{:?}", DocumentError::ChoiceInFooter),
            "ChoiceInFooter"
        );
        let long = "é".repeat(4_000);
        let error = DocumentError::InvalidCollection {
            widget: "map".into(),
            item: long,
            problem: CollectionProblem::Selection,
        };
        let debug = format!("{error:?}");
        assert!(
            debug.starts_with("InvalidCollection { widget: \"map\", item: \"éé"),
            "{debug}"
        );
        assert!(
            debug.ends_with("\"… (8000 bytes), problem: Selection }"),
            "{debug}"
        );
        assert!(debug.len() < 200);
    }

    /// MUI-071 GV-33: a decimal mark that is a digit, a letter, a space, a
    /// control or a bidirectional formatting character is refused, in a
    /// tree as in a table; any other alignment is taken.
    #[test]
    fn a_decimal_mark_is_checked() {
        let with = |align| {
            let columns = vec![Column {
                header: "Size".into(),
                align,
            }];
            let table = Widget::Table {
                id: "table".into(),
                columns: columns.clone(),
                sort: None,
                rows: Vec::new(),
                window: None,
                focused: None,
            };
            let tree = Widget::Tree {
                id: "tree".into(),
                columns,
                rows: Vec::new(),
                window: None,
                ancestors: Vec::new(),
                focused: None,
            };
            [document(vec![table]), document(vec![tree])]
        };
        for align in [
            Align::Start,
            Align::End,
            Align::Center,
            Align::Number,
            Align::Decimal('.'),
            Align::Decimal(','),
            Align::Decimal('\u{66B}'),
            Align::Decimal('\''),
            Align::Decimal('\u{B7}'),
            Align::Decimal('\u{2019}'),
        ] {
            for built in with(align) {
                assert!(built.is_ok(), "{align:?}");
            }
        }
        for mark in [
            '0', '\u{663}', 'a', '\u{5D0}', ' ', '\u{A0}', '\t', '\u{200F}', '\u{2066}',
            // Installer's review: accepted by the earlier deny-list.
            '\u{301}', '\u{200D}', '\u{FE0F}', '\u{AD}', '\u{2060}', '\u{200B}', '\u{FEFF}',
            '\u{E000}',
        ] {
            assert!(!crate::is_decimal_mark(mark), "{mark:?}");
            for (built, widget) in with(Align::Decimal(mark))
                .into_iter()
                .zip(["table", "tree"])
            {
                assert_eq!(
                    built,
                    Err(DocumentError::InvalidCollection {
                        widget: widget.into(),
                        item: String::new(),
                        problem: CollectionProblem::Align,
                    }),
                    "{mark:?}"
                );
            }
        }
    }
}
