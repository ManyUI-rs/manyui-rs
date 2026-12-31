//! Toolkit-independent focus for a tree or table (MUI-022, MUI-026,
//! MUI-027): keys move focus over absolute row positions, ask for rows the
//! window does not hold, and follow the host across revisions. It emits
//! intents and executes nothing.
use alloc::{borrow::ToOwned, string::String, vec::Vec};

use crate::{
    Document, ItemAction, ItemIntent, Sort, SortDirection, TableRow, Tile, TreeRow, Widget, Window,
    WINDOW_ROWS,
};

/// Abstract keys for a tree or table. Decoding terminal or browser input is
/// separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// Tree: collapse an expanded row, or go to the parent.
    Left,
    /// Tree: expand a collapsed row, or go to the first child.
    Right,
    Activate,
    /// Table: sort by the next column, ascending.
    SortNext,
    /// Table: reverse the sort direction.
    SortReverse,
}

/// Rows asked for at once by default when focus leaves the window (MUI-026).
pub const NEED_BLOCK: u32 = 256;

/// Focus on one tree or table of a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListFocus {
    widget: String,
    item: Option<String>,
    position: Option<u64>,
    /// The position focus is waiting for after a `Need`.
    pending: Option<u64>,
    /// The host's `focused` in the last revision seen.
    host: Option<String>,
    block: u32,
    /// The focused item the adapter last drew, confirmed by `shown`.
    seen: Option<String>,
    /// The focused row a person's `Need` reached, which the host has not
    /// been told (MUI-026, MUI-027).
    reached: Option<String>,
}

/// The rows of a tree or table seen by position.
struct Rows<'a> {
    offset: u64,
    total: u64,
    ids: Vec<&'a str>,
    tree: Option<&'a [TreeRow]>,
    sort: Option<Sort>,
    columns: usize,
    focused: Option<&'a str>,
}

impl<'a> Rows<'a> {
    fn of(document: &'a Document, widget: &str) -> Option<Self> {
        let window = |window: &Option<Window>, held: usize| {
            window.map_or((0, held as u64), |window| (window.offset, window.total))
        };
        document
            .entries()
            .into_iter()
            .find_map(|entry| match entry.widget {
                Widget::Tree {
                    id,
                    columns,
                    rows,
                    window: w,
                    focused,
                    ..
                } if id == widget => {
                    let (offset, total) = window(w, rows.len());
                    Some(Rows {
                        offset,
                        total,
                        ids: rows.iter().map(|row| row.id.as_str()).collect(),
                        tree: Some(rows),
                        sort: None,
                        columns: columns.len(),
                        focused: focused.as_deref(),
                    })
                }
                Widget::Table {
                    id,
                    columns,
                    sort,
                    rows,
                    window: w,
                    focused,
                } if id == widget => {
                    let (offset, total) = window(w, rows.len());
                    Some(Rows {
                        offset,
                        total,
                        ids: rows.iter().map(|row: &TableRow| row.id.as_str()).collect(),
                        tree: None,
                        sort: *sort,
                        columns: columns.len(),
                        focused: focused.as_deref(),
                    })
                }
                _ => None,
            })
    }

    fn id_at(&self, position: u64) -> Option<&'a str> {
        let index = usize::try_from(position.checked_sub(self.offset)?).ok()?;
        self.ids.get(index).copied()
    }

    fn position_of(&self, item: &str) -> Option<u64> {
        let index = self.ids.iter().position(|id| *id == item)?;
        Some(self.offset + index as u64)
    }

    fn tree_row(&self, position: u64) -> Option<&'a TreeRow> {
        let index = usize::try_from(position.checked_sub(self.offset)?).ok()?;
        self.tree?.get(index)
    }
}

impl ListFocus {
    /// Focus on the widget `widget` of `document`: the host's `focused` row,
    /// else the first row held. `None` when the document has no such tree or
    /// table.
    pub fn new(document: &Document, widget: &str) -> Option<Self> {
        let rows = Rows::of(document, widget)?;
        let item = rows.focused.or_else(|| rows.ids.first().copied());
        Some(Self {
            widget: widget.to_owned(),
            item: item.map(str::to_owned),
            position: item.and_then(|item| rows.position_of(item)),
            pending: None,
            host: rows.focused.map(str::to_owned),
            block: NEED_BLOCK,
            seen: None,
            reached: None,
        })
    }

    /// Rows asked for by one `Need`, at most [`WINDOW_ROWS`].
    pub fn with_block(mut self, block: u32) -> Self {
        self.block = block.clamp(1, WINDOW_ROWS as u32);
        self
    }

    pub fn widget(&self) -> &str {
        &self.widget
    }

    /// The focused row's item ID; it is always held by the last document.
    pub fn focused_item(&self) -> Option<&str> {
        self.item.as_deref()
    }

    /// The focused row's absolute position.
    pub fn position(&self) -> Option<u64> {
        self.position
    }

    /// The position focus waits for after a `Need`, if any.
    pub fn pending(&self) -> Option<u64> {
        self.pending
    }

    /// The focused row a person's `Need` asked for, once a revision went
    /// there (MUI-026, MUI-027), while the host has not been told: the
    /// adapter tells it with a select of that row, once a frame presents it
    /// focused, and then [`Self::take_reached`]. Set by [`Self::rebase`]
    /// when focus goes to the position the `Need` asked for and the host's
    /// `focused` does not name that row; kept by later revisions while they
    /// keep focus on it by ID. Cleared by any later move ([`Self::handle`]
    /// moving focus to a held row, with a select), by a pointer focus
    /// ([`Self::focus`]), by a host's `focused` that moves focus or names
    /// that row, and when focus leaves it in a revision. A key that only
    /// asks for rows (a `Need`) moves nothing and keeps it; the revision
    /// that answers it replaces it when it reaches the row asked for.
    pub fn reached(&self) -> Option<&str> {
        self.reached.as_deref()
    }

    /// [`Self::reached`], taken: the adapter has told the host, or will
    /// not (the person left the tree or table).
    pub fn take_reached(&mut self) -> Option<String> {
        self.reached.take()
    }

    /// The adapter has drawn the current focus, scrolled into view. Only
    /// then may `Activate` act on it: focus that moved since, by a key or a
    /// revision, is not activated until drawn (MUI-029). Call it after each
    /// draw, never on a timer.
    pub fn shown(&mut self) {
        self.seen = self.item.clone();
    }

    /// Follow a new revision of the screen (MUI-027), in order:
    /// - a host `focused` that changed from the previous revision;
    /// - the position a `Need` asked for, if now held (beyond a shrunken
    ///   total, the last row);
    /// - the focused item, by ID;
    /// - the row now at the same absolute position;
    /// - none.
    ///
    /// Nothing is emitted or activated, and nothing is activated until the
    /// new revision is drawn (`shown`): the same item may look different.
    ///
    /// When focus goes to the position a person's `Need` asked for, and the
    /// host's `focused` does not name that row, it is [`Self::reached`].
    pub fn rebase(&mut self, document: &Document) {
        self.seen = None;
        let Some(rows) = Rows::of(document, &self.widget) else {
            self.item = None;
            self.position = None;
            self.pending = None;
            self.host = None;
            self.reached = None;
            return;
        };
        let host = rows.focused.map(str::to_owned);
        let host_changed = host.is_some() && host != self.host;
        self.host = host;
        let pending = self.pending.take().map(|target| {
            if rows.total == 0 {
                target
            } else {
                target.min(rows.total - 1)
            }
        });
        let item = if host_changed {
            rows.focused
        } else {
            pending
                .and_then(|target| rows.id_at(target))
                .or_else(|| {
                    let item = self.item.as_deref()?;
                    rows.ids.iter().copied().find(|id| *id == item)
                })
                .or_else(|| self.position.and_then(|position| rows.id_at(position)))
        };
        // Still waiting when the target is not in this window either.
        let held = pending.map(|target| rows.id_at(target).is_some());
        if !host_changed && held == Some(false) {
            self.pending = pending;
        }
        self.position = item.and_then(|item| rows.position_of(item));
        self.item = item.map(str::to_owned);
        // Reached now, or earlier and still focused; never a row the host's
        // `focused` names, nor after the host moved focus.
        if !host_changed && held == Some(true) {
            self.reached = self.item.clone();
        }
        if host_changed || self.reached != self.item || rows.focused == item {
            self.reached = None;
        }
    }

    /// Apply one key to `document`, the one shown. `page` is the number of
    /// rows a page key moves. Returns the intent to give the application,
    /// already checked against `document`; focus changes only to a held row.
    pub fn handle(&mut self, document: &Document, key: ListKey, page: u64) -> Option<ItemIntent> {
        let rows = Rows::of(document, &self.widget)?;
        let before = self.clone();
        let action = self.action(&rows, key, page.max(1))?;
        let intent = ItemIntent {
            screen_id: document.screen_id().to_owned(),
            revision: document.revision(),
            widget: self.widget.clone(),
            action,
        };
        if document.check_item_intent(&intent).is_err() {
            // Never reached with a valid document; focus stays as it was.
            *self = before;
            return None;
        }
        Some(intent)
    }

    /// Focus `item` by pointer (a click or tap on its row) and select it.
    /// Returns the select intent, checked against `document`; `None` when
    /// the item is not held or is focused already. Like a key, it is not
    /// activated until drawn (`shown`). The adapter finds `item` under the
    /// pointer in what it drew (the rows of the drawn revision), never in a
    /// newer document: a click names the item the person saw, and if that
    /// item is no longer held, the check refuses it.
    pub fn focus(&mut self, document: &Document, item: &str) -> Option<ItemIntent> {
        let rows = Rows::of(document, &self.widget)?;
        let position = rows.position_of(item)?;
        if self.item.as_deref() == Some(item) {
            return None;
        }
        let intent = ItemIntent {
            screen_id: document.screen_id().to_owned(),
            revision: document.revision(),
            widget: self.widget.clone(),
            action: ItemAction::Select(item.to_owned()),
        };
        document.check_item_intent(&intent).ok()?;
        self.item = Some(item.to_owned());
        self.position = Some(position);
        self.pending = None;
        self.reached = None;
        Some(intent)
    }

    fn action(&mut self, rows: &Rows<'_>, key: ListKey, page: u64) -> Option<ItemAction> {
        if rows.total == 0 {
            return None;
        }
        let last = rows.total - 1;
        let current = self.position;
        let target = match key {
            ListKey::Up => current.map_or(0, |p| p.saturating_sub(1)),
            ListKey::Down => current.map_or(0, |p| p.saturating_add(1).min(last)),
            ListKey::PageUp => current.map_or(0, |p| p.saturating_sub(page)),
            ListKey::PageDown => current.map_or(0, |p| p.saturating_add(page).min(last)),
            ListKey::Home => 0,
            ListKey::End => last,
            // Never activate a focus the person has not seen drawn.
            ListKey::Activate => {
                return self
                    .item
                    .clone()
                    .filter(|_| self.item == self.seen)
                    .map(ItemAction::Activate)
            }
            ListKey::SortNext | ListKey::SortReverse => {
                if rows.tree.is_some() || rows.columns == 0 {
                    return None;
                }
                let (column, direction) = match (key, rows.sort) {
                    (ListKey::SortReverse, Some(sort)) => (
                        sort.column,
                        match sort.direction {
                            SortDirection::Ascending => SortDirection::Descending,
                            SortDirection::Descending => SortDirection::Ascending,
                        },
                    ),
                    (ListKey::SortReverse, None) => (0, SortDirection::Descending),
                    (_, Some(sort)) => ((sort.column + 1) % rows.columns, SortDirection::Ascending),
                    (_, None) => (0, SortDirection::Ascending),
                };
                return Some(ItemAction::Sort { column, direction });
            }
            ListKey::Left | ListKey::Right => {
                let position = current?;
                let row = rows.tree_row(position)?;
                return match (key, row.expandable, row.expanded) {
                    (ListKey::Left, true, true) | (ListKey::Right, true, false) => {
                        Some(ItemAction::Toggle(row.id.clone()))
                    }
                    (ListKey::Left, _, _) if row.depth > 0 => {
                        // The nearest shallower row before this one is the
                        // parent, when the window holds it.
                        let parent = (rows.offset..position)
                            .rev()
                            .filter_map(|p| rows.tree_row(p).map(|r| (p, r)))
                            .find(|(_, r)| r.depth < row.depth);
                        match parent {
                            Some((p, _)) => self.move_to(rows, p),
                            None => Some(ItemAction::Parent(row.id.clone())),
                        }
                    }
                    (ListKey::Right, true, true) if position < last => {
                        self.move_to(rows, position + 1)
                    }
                    _ => None,
                };
            }
        };
        if current == Some(target) {
            return None;
        }
        self.move_to(rows, target)
    }

    /// Focus a held row and select it, or ask for the block holding an
    /// absolute position and keep focus where it is (MUI-026).
    fn move_to(&mut self, rows: &Rows<'_>, target: u64) -> Option<ItemAction> {
        if let Some(id) = rows.id_at(target) {
            self.item = Some(id.to_owned());
            self.position = Some(target);
            self.pending = None;
            // The person moved on: their own select tells the host. A key
            // that only asks for rows moves nothing, and keeps it until the
            // answer reaches another row.
            self.reached = None;
            return Some(ItemAction::Select(id.to_owned()));
        }
        let count = u64::from(self.block).min(rows.total);
        let first = target.saturating_sub(count / 2).min(rows.total - count);
        self.pending = Some(target);
        Some(ItemAction::Need {
            first,
            count: count as u32,
        })
    }
}

/// Abstract keys for tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileKey {
    Up,
    Down,
    Left,
    Right,
    /// Open the selected tile (zoom in on a frame; the host decides for a
    /// file).
    Activate,
    /// Leave the current level (zoom out).
    Back,
}

/// The selection in one tiles widget (MUI-029).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileFocus {
    widget: String,
    item: Option<String>,
    /// The host's `selected` in the last revision seen.
    host: Option<String>,
    /// The selected tile the adapter last drew, confirmed by `shown`.
    seen: Option<String>,
}

fn tiles_of<'a>(document: &'a Document, widget: &str) -> Option<(&'a [Tile], Option<&'a str>)> {
    document
        .entries()
        .into_iter()
        .find_map(|entry| match entry.widget {
            Widget::Tiles {
                id,
                tiles,
                selected,
                ..
            } if id == widget => Some((tiles.as_slice(), selected.as_deref())),
            _ => None,
        })
}

/// The tile next to `from` in the direction of `key`: among tiles lying
/// entirely on that side and sharing part of an edge with it, the largest
/// shared edge, then the smallest distance, then document order (MUI-029).
fn neighbour<'a>(tiles: &'a [Tile], from: &Tile, key: TileKey) -> Option<&'a Tile> {
    let span = |start: u16, size: u16| (u32::from(start), u32::from(start) + u32::from(size));
    let (fx, fy) = (span(from.x, from.w), span(from.y, from.h));
    let overlap = |a: (u32, u32), b: (u32, u32)| a.1.min(b.1).saturating_sub(a.0.max(b.0));
    tiles
        .iter()
        .enumerate()
        .filter_map(|(index, tile)| {
            let (tx, ty) = (span(tile.x, tile.w), span(tile.y, tile.h));
            let (distance, shared) = match key {
                TileKey::Left if tx.1 <= fx.0 => (fx.0 - tx.1, overlap(fy, ty)),
                TileKey::Right if tx.0 >= fx.1 => (tx.0 - fx.1, overlap(fy, ty)),
                TileKey::Up if ty.1 <= fy.0 => (fy.0 - ty.1, overlap(fx, tx)),
                TileKey::Down if ty.0 >= fy.1 => (ty.0 - fy.1, overlap(fx, tx)),
                _ => return None,
            };
            (shared > 0).then_some((core::cmp::Reverse(shared), distance, index, tile))
        })
        .min_by_key(|&(shared, distance, index, _)| (shared, distance, index))
        .map(|(_, _, _, tile)| tile)
}

impl TileFocus {
    /// The selection in the tiles `widget` of `document`, starting from the
    /// host's `selected`. `None` when there is no such widget.
    pub fn new(document: &Document, widget: &str) -> Option<Self> {
        let (_, selected) = tiles_of(document, widget)?;
        Some(Self {
            widget: widget.to_owned(),
            item: selected.map(str::to_owned),
            host: selected.map(str::to_owned),
            seen: None,
        })
    }

    pub fn widget(&self) -> &str {
        &self.widget
    }

    /// The selected tile, which the last document holds.
    pub fn selected(&self) -> Option<&str> {
        self.item.as_deref()
    }

    /// The adapter has drawn the current selection; only then may
    /// `Activate` act on it, as for [`ListFocus::shown`].
    pub fn shown(&mut self) {
        self.seen = self.item.clone();
    }

    /// Follow a new revision: a host `selected` that changed, else the same
    /// tile by ID, else none. Nothing is emitted, and nothing is activated
    /// until the new revision is drawn (`shown`).
    pub fn rebase(&mut self, document: &Document) {
        self.seen = None;
        let Some((tiles, selected)) = tiles_of(document, &self.widget) else {
            self.item = None;
            self.host = None;
            return;
        };
        let host = selected.map(str::to_owned);
        if host.is_some() && host != self.host {
            self.item = host.clone();
        } else if let Some(item) = &self.item {
            if !tiles.iter().any(|tile| tile.id == *item) {
                self.item = None;
            }
        }
        self.host = host;
    }

    /// Select `item` by pointer (a click or tap on its tile, or the tile
    /// under a gesture's centre). Returns the select intent, checked against
    /// `document`; `None` when it is not a tile or is selected already. Like
    /// a key, it is not activated until drawn (`shown`). The adapter finds
    /// `item` under the pointer in what it drew (the tiles of the drawn
    /// revision), never in a newer document, as for [`ListFocus::focus`].
    pub fn select(&mut self, document: &Document, item: &str) -> Option<ItemIntent> {
        if self.item.as_deref() == Some(item) {
            return None;
        }
        let intent = ItemIntent {
            screen_id: document.screen_id().to_owned(),
            revision: document.revision(),
            widget: self.widget.clone(),
            action: ItemAction::Select(item.to_owned()),
        };
        document.check_item_intent(&intent).ok()?;
        self.item = Some(item.to_owned());
        Some(intent)
    }

    /// Apply one key; returns the intent, already checked against
    /// `document`. With nothing in a direction, the selection stays and
    /// nothing is emitted.
    pub fn handle(&mut self, document: &Document, key: TileKey) -> Option<ItemIntent> {
        let (tiles, _) = tiles_of(document, &self.widget)?;
        let current = self
            .item
            .as_deref()
            .and_then(|item| tiles.iter().find(|tile| tile.id == item));
        let action = match key {
            TileKey::Activate if self.item == self.seen => {
                ItemAction::Activate(current?.id.clone())
            }
            TileKey::Activate => return None,
            TileKey::Back => ItemAction::Back,
            _ => {
                // Nothing selected yet: an arrow selects the first tile.
                let next = match current {
                    Some(current) => neighbour(tiles, current, key)?,
                    None => tiles.first()?,
                };
                ItemAction::Select(next.id.clone())
            }
        };
        let intent = ItemIntent {
            screen_id: document.screen_id().to_owned(),
            revision: document.revision(),
            widget: self.widget.clone(),
            action,
        };
        document.check_item_intent(&intent).ok()?;
        if let ItemAction::Select(item) = &intent.action {
            self.item = Some(item.clone());
        }
        Some(intent)
    }
}

impl ItemIntent {
    /// Whether this intent makes `earlier` pointless: both select on the same
    /// widget of the same revision. An adapter may deliver only the later one
    /// while keys repeat, so that scrolling does not cost a revision per row.
    pub fn supersedes(&self, earlier: &ItemIntent) -> bool {
        matches!(
            (&self.action, &earlier.action),
            (ItemAction::Select(_), ItemAction::Select(_))
        ) && self.screen_id == earlier.screen_id
            && self.revision == earlier.revision
            && self.widget == earlier.widget
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Align, Column};

    fn column() -> Vec<Column> {
        vec![Column {
            header: "Name".into(),
            align: Align::Start,
        }]
    }

    /// A tree of `ids` (depth, expandable, expanded) held at `offset` of
    /// `total`, with the given revision and host focus.
    fn tree(
        rows: &[(&str, usize, bool, bool)],
        offset: u64,
        total: u64,
        revision: u64,
        focused: Option<&str>,
    ) -> Document {
        let rows: Vec<TreeRow> = rows
            .iter()
            .map(|&(id, depth, expandable, expanded)| TreeRow {
                id: id.into(),
                depth,
                expandable,
                expanded,
                cells: vec![id.into()],
            })
            .collect();
        Document::new(
            "s".into(),
            "T".into(),
            Widget::Tree {
                id: "t".into(),
                columns: column(),
                rows,
                window: Some(Window { offset, total }),
                ancestors: Vec::new(),
                focused: focused.map(Into::into),
            },
        )
        .unwrap()
        .with_revision(revision)
    }

    fn flat(first: u64, count: u64, total: u64, revision: u64) -> Document {
        let ids: Vec<String> = (first..first + count).map(|p| format!("r{p}")).collect();
        let rows: Vec<(&str, usize, bool, bool)> = ids
            .iter()
            .map(|id| (id.as_str(), 0, false, false))
            .collect();
        tree(&rows, first, total, revision, None)
    }

    fn action(intent: Option<ItemIntent>) -> Option<ItemAction> {
        intent.map(|intent| intent.action)
    }

    #[test]
    fn moves_select_held_rows_and_need_the_others() {
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap().with_block(100);
        assert_eq!(focus.focused_item(), Some("r0"));
        assert_eq!(action(focus.handle(&document, ListKey::Up, 5)), None);
        assert_eq!(
            action(focus.handle(&document, ListKey::Down, 5)),
            Some(ItemAction::Select("r1".into()))
        );
        assert_eq!(
            action(focus.handle(&document, ListKey::PageDown, 5)),
            Some(ItemAction::Select("r6".into()))
        );
        // Past the window: ask for the block around the target, stay put.
        assert_eq!(
            action(focus.handle(&document, ListKey::PageDown, 5)),
            Some(ItemAction::Need {
                first: 0,
                count: 100
            })
        );
        assert_eq!(focus.focused_item(), Some("r6"));
        assert_eq!(focus.pending(), Some(11));
        assert_eq!(
            action(focus.handle(&document, ListKey::End, 5)),
            Some(ItemAction::Need {
                first: 900,
                count: 100
            })
        );
        assert_eq!(focus.pending(), Some(999));
        // The host answers with another window than asked: the target is
        // found by absolute position.
        focus.rebase(&flat(950, 50, 1000, 2));
        assert_eq!(focus.focused_item(), Some("r999"));
        assert_eq!(focus.position(), Some(999));
        assert_eq!(focus.pending(), None);
    }

    #[test]
    fn a_target_beyond_a_shrunken_total_goes_to_the_last_row() {
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap();
        focus.handle(&document, ListKey::End, 5);
        focus.rebase(&flat(400, 100, 500, 2));
        assert_eq!(focus.focused_item(), Some("r499"));
    }

    /// `flat`, with the host's `focused`.
    fn flat_focused(
        first: u64,
        count: u64,
        total: u64,
        revision: u64,
        focused: Option<&str>,
    ) -> Document {
        let ids: Vec<String> = (first..first + count).map(|p| format!("r{p}")).collect();
        let rows: Vec<(&str, usize, bool, bool)> = ids
            .iter()
            .map(|id| (id.as_str(), 0, false, false))
            .collect();
        tree(&rows, first, total, revision, focused)
    }

    /// A focus on the first ten rows of a thousand that pressed End.
    fn after_end() -> ListFocus {
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap().with_block(100);
        assert!(matches!(
            action(focus.handle(&document, ListKey::End, 5)),
            Some(ItemAction::Need { .. })
        ));
        focus
    }

    #[test]
    fn a_need_reached_is_kept_until_taken() {
        let mut focus = after_end();
        assert_eq!(focus.reached(), None);
        focus.rebase(&flat(900, 100, 1000, 2));
        assert_eq!(focus.reached(), Some("r999"));
        // Later revisions keep it while they keep focus on it by ID.
        focus.rebase(&flat(950, 50, 1000, 3));
        assert_eq!(focus.reached(), Some("r999"));
        assert_eq!(focus.take_reached(), Some("r999".into()));
        assert_eq!(focus.reached(), None);
        focus.rebase(&flat(950, 50, 1000, 4));
        assert_eq!(focus.reached(), None);

        // Page Down past the window: a revision that does not hold the
        // target yet reaches nothing, the next one does.
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap().with_block(10);
        focus.handle(&document, ListKey::Down, 5);
        focus.handle(&document, ListKey::PageDown, 9);
        assert_eq!(focus.pending(), Some(10));
        focus.rebase(&flat(0, 10, 1000, 2));
        assert_eq!((focus.reached(), focus.pending()), (None, Some(10)));
        focus.rebase(&flat(5, 10, 1000, 3));
        assert_eq!(focus.reached(), Some("r10"));

        // Beyond a shrunken total: the last row is reached.
        let mut focus = after_end();
        focus.rebase(&flat(400, 100, 500, 2));
        assert_eq!(focus.reached(), Some("r499"));

        // The host's `focused` unchanged since the last revision, on
        // another row: the person's need is followed, and reached.
        let document = flat_focused(0, 10, 1000, 1, Some("r2"));
        let mut focus = ListFocus::new(&document, "t").unwrap();
        focus.handle(&document, ListKey::PageDown, 12);
        focus.rebase(&flat_focused(0, 20, 1000, 2, Some("r2")));
        assert_eq!(focus.reached(), Some("r14"));
    }

    #[test]
    fn a_need_reached_is_cleared_by_the_host_and_by_any_later_move() {
        // The host's `focused` moved focus elsewhere in its answer.
        let mut focus = after_end();
        focus.rebase(&flat_focused(900, 100, 1000, 2, Some("r950")));
        assert_eq!(
            (focus.focused_item(), focus.reached()),
            (Some("r950"), None)
        );

        // The host's `focused` names the row reached, in its answer or later.
        let mut focus = after_end();
        focus.rebase(&flat_focused(900, 100, 1000, 2, Some("r999")));
        assert_eq!(
            (focus.focused_item(), focus.reached()),
            (Some("r999"), None)
        );
        let mut focus = after_end();
        focus.rebase(&flat(900, 100, 1000, 2));
        focus.rebase(&flat_focused(900, 100, 1000, 3, Some("r999")));
        assert_eq!(focus.reached(), None);

        // A later move: End, then Up and Down back onto the same row.
        let mut focus = after_end();
        let answer = flat(900, 100, 1000, 2);
        focus.rebase(&answer);
        focus.handle(&answer, ListKey::Up, 5);
        assert_eq!(focus.reached(), None);
        focus.handle(&answer, ListKey::Down, 5);
        assert_eq!(
            (focus.focused_item(), focus.reached()),
            (Some("r999"), None)
        );

        // A key that only asks for rows is no move: the row reached stays
        // focused, and still to tell, until the answer reaches another.
        let mut focus = after_end();
        focus.rebase(&answer);
        focus.handle(&answer, ListKey::Home, 5);
        assert_eq!(
            (focus.focused_item(), focus.pending(), focus.reached()),
            (Some("r999"), Some(0), Some("r999"))
        );
        focus.rebase(&flat(900, 100, 1000, 3));
        assert_eq!(focus.reached(), Some("r999"));
        focus.rebase(&flat(0, 100, 1000, 4));
        assert_eq!(
            (focus.focused_item(), focus.reached()),
            (Some("r0"), Some("r0"))
        );
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap().with_block(10);
        focus.handle(&document, ListKey::PageDown, 12);
        let window = flat(5, 10, 1000, 2);
        focus.rebase(&window);
        assert_eq!(focus.reached(), Some("r12"));
        focus.handle(&window, ListKey::PageDown, 9);
        assert_eq!((focus.pending(), focus.reached()), (Some(21), Some("r12")));

        // A pointer focus.
        let mut focus = after_end();
        focus.rebase(&answer);
        focus.focus(&answer, "r950");
        assert_eq!(focus.reached(), None);

        // Focus leaves the row in a revision, or the widget goes.
        let mut focus = after_end();
        focus.rebase(&answer);
        focus.rebase(&flat(0, 100, 1000, 3));
        assert_eq!(focus.reached(), None);
        let mut focus = after_end();
        focus.rebase(&answer);
        focus.rebase(&tiles(None, 3));
        assert_eq!(focus.reached(), None);

        // No need asked: revisions move focus by ID or position only.
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap();
        focus.handle(&document, ListKey::Down, 5);
        focus.rebase(&flat(0, 10, 1000, 2));
        focus.rebase(&flat(500, 10, 1000, 3));
        assert_eq!(focus.reached(), None);
    }

    #[test]
    fn revisions_keep_focus_by_id_then_position_and_follow_the_host() {
        let first = tree(
            &[
                ("a", 0, false, false),
                ("b", 0, false, false),
                ("c", 0, false, false),
            ],
            0,
            3,
            1,
            None,
        );
        let mut focus = ListFocus::new(&first, "t").unwrap();
        focus.handle(&first, ListKey::Down, 1);
        assert_eq!(focus.focused_item(), Some("b"));
        // Rows inserted before: focus stays on "b", at its new position.
        let inserted = tree(
            &[
                ("z", 0, false, false),
                ("a", 0, false, false),
                ("b", 0, false, false),
            ],
            0,
            3,
            2,
            None,
        );
        focus.rebase(&inserted);
        assert_eq!(
            (focus.focused_item(), focus.position()),
            (Some("b"), Some(2))
        );
        // "b" gone: the row now at the same position.
        let gone = tree(
            &[
                ("z", 0, false, false),
                ("a", 0, false, false),
                ("c", 0, false, false),
            ],
            0,
            3,
            3,
            None,
        );
        focus.rebase(&gone);
        assert_eq!(focus.focused_item(), Some("c"));
        // The host moves focus once; later revisions keep the user's focus.
        let host = tree(
            &[
                ("z", 0, false, false),
                ("a", 0, false, false),
                ("c", 0, false, false),
            ],
            0,
            3,
            4,
            Some("z"),
        );
        focus.rebase(&host);
        assert_eq!(focus.focused_item(), Some("z"));
        focus.handle(&host, ListKey::Down, 1);
        let same_host = tree(
            &[
                ("z", 0, false, false),
                ("a", 0, false, false),
                ("c", 0, false, false),
            ],
            0,
            3,
            5,
            Some("z"),
        );
        focus.rebase(&same_host);
        assert_eq!(focus.focused_item(), Some("a"));
        // Nothing at the same position: no focus, nothing activated.
        focus.rebase(&tree(&[], 0, 0, 6, None));
        assert_eq!(focus.focused_item(), None);
        assert_eq!(
            action(focus.handle(&tree(&[], 0, 0, 6, None), ListKey::Activate, 1)),
            None
        );
    }

    #[test]
    fn tree_keys_toggle_and_walk_the_hierarchy() {
        let document = tree(
            &[
                ("docs", 1, true, true),
                ("a.txt", 2, false, false),
                ("pics", 1, true, false),
            ],
            5,
            50,
            1,
            None,
        );
        let mut focus = ListFocus::new(&document, "t").unwrap();
        // An expanded row: Right goes to its first child, Left collapses it.
        assert_eq!(
            action(focus.handle(&document, ListKey::Right, 1)),
            Some(ItemAction::Select("a.txt".into()))
        );
        assert_eq!(
            action(focus.handle(&document, ListKey::Left, 1)),
            Some(ItemAction::Select("docs".into()))
        );
        assert_eq!(
            action(focus.handle(&document, ListKey::Left, 1)),
            Some(ItemAction::Toggle("docs".into()))
        );
        // Collapsing changes nothing until the host's revision.
        assert_eq!(focus.focused_item(), Some("docs"));
        focus.handle(&document, ListKey::End, 1);
        let document = tree(&[("pics", 1, true, false)], 7, 8, 2, None);
        focus.rebase(&document);
        assert_eq!(focus.focused_item(), Some("pics"));
        assert_eq!(
            action(focus.handle(&document, ListKey::Right, 1)),
            Some(ItemAction::Toggle("pics".into()))
        );
        // The parent lies before the window: the host reveals it.
        assert_eq!(
            action(focus.handle(&document, ListKey::Left, 1)),
            Some(ItemAction::Parent("pics".into()))
        );
        assert_eq!(action(focus.handle(&document, ListKey::Activate, 1)), None);
        focus.shown();
        assert_eq!(
            action(focus.handle(&document, ListKey::Activate, 1)),
            Some(ItemAction::Activate("pics".into()))
        );
    }

    #[test]
    fn table_keys_sort_and_every_intent_is_checked() {
        let rows = |n: u64| -> Vec<TableRow> {
            (0..n)
                .map(|p| TableRow {
                    id: format!("r{p}"),
                    cells: vec![format!("{p}"), String::new()],
                })
                .collect()
        };
        let table = |sort| {
            Document::new(
                "s".into(),
                "T".into(),
                Widget::Table {
                    id: "t".into(),
                    columns: vec![column()[0].clone(), column()[0].clone()],
                    sort,
                    rows: rows(3),
                    window: None,
                    focused: None,
                },
            )
            .unwrap()
        };
        let document = table(None);
        let mut focus = ListFocus::new(&document, "t").unwrap();
        let sort = |column, direction| Some(ItemAction::Sort { column, direction });
        assert_eq!(
            action(focus.handle(&document, ListKey::SortNext, 1)),
            sort(0, SortDirection::Ascending)
        );
        let document = table(Some(Sort {
            column: 1,
            direction: SortDirection::Ascending,
        }));
        assert_eq!(
            action(focus.handle(&document, ListKey::SortNext, 1)),
            sort(0, SortDirection::Ascending)
        );
        assert_eq!(
            action(focus.handle(&document, ListKey::SortReverse, 1)),
            sort(1, SortDirection::Descending)
        );
        // Trees do not sort, tables do not toggle.
        assert_eq!(action(focus.handle(&document, ListKey::Right, 1)), None);
        let intent = focus.handle(&document, ListKey::Down, 1).unwrap();
        assert_eq!(document.check_item_intent(&intent), Ok(()));
        assert_eq!(intent.revision, None);
        // Unknown widget: no focus.
        assert!(ListFocus::new(&document, "x").is_none());
    }

    #[test]
    fn a_later_select_supersedes_an_earlier_one() {
        let document = flat(0, 10, 10, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap();
        let first = focus.handle(&document, ListKey::Down, 1).unwrap();
        let second = focus.handle(&document, ListKey::Down, 1).unwrap();
        assert!(second.supersedes(&first));
        focus.shown();
        let activate = focus.handle(&document, ListKey::Activate, 1).unwrap();
        assert!(!activate.supersedes(&second));
        assert!(!second.supersedes(&activate));
    }

    /// Tiles: a root frame; inside it, `a` on the left half, `b` top right,
    /// `c` and `d` bottom right side by side.
    fn tiles(selected: Option<&str>, revision: u64) -> Document {
        let tile = |id: &str, depth, frame, x, y, w, h| Tile {
            id: id.into(),
            x,
            y,
            w,
            h,
            tone: crate::Tone::Neutral,
            depth,
            frame,
            label: None,
            detail: None,
        };
        let equivalent: Vec<TreeRow> = ["root", "a", "b", "c", "d"]
            .iter()
            .map(|id| TreeRow {
                id: (*id).into(),
                depth: 0,
                expandable: false,
                expanded: false,
                cells: vec![(*id).into()],
            })
            .collect();
        Document::new(
            "s".into(),
            "T".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "map".into(),
                        equivalent: "t".into(),
                        tiles: vec![
                            tile("root", 0, true, 0, 0, 10_000, 10_000),
                            tile("a", 1, false, 0, 1_000, 5_000, 9_000),
                            tile("b", 1, false, 5_000, 1_000, 5_000, 4_000),
                            tile("c", 1, false, 5_000, 5_000, 2_000, 5_000),
                            tile("d", 1, false, 7_000, 5_000, 3_000, 5_000),
                        ],
                        selected: selected.map(Into::into),
                        shading: crate::Shading::Flat,
                        fallback: String::new(),
                    },
                    Widget::Tree {
                        id: "t".into(),
                        columns: column(),
                        rows: equivalent,
                        window: None,
                        ancestors: Vec::new(),
                        focused: None,
                    },
                ],
            },
        )
        .unwrap()
        .with_revision(revision)
    }

    #[test]
    fn arrows_move_to_the_neighbour_with_the_largest_shared_edge() {
        let document = tiles(Some("a"), 1);
        let mut focus = TileFocus::new(&document, "map").unwrap();
        let mut press = |key| action(focus.handle(&document, key));
        // From a, right: b and c both touch it; b shares 4000, c 5000.
        assert_eq!(press(TileKey::Right), Some(ItemAction::Select("c".into())));
        assert_eq!(press(TileKey::Right), Some(ItemAction::Select("d".into())));
        assert_eq!(press(TileKey::Up), Some(ItemAction::Select("b".into())));
        // Nothing above b inside the area but the band of the root frame,
        // which holds b: the selection stays.
        assert_eq!(press(TileKey::Up), None);
        assert_eq!(press(TileKey::Left), Some(ItemAction::Select("a".into())));
        assert_eq!(press(TileKey::Left), None);
        // Not drawn yet since it moved: not activated.
        assert_eq!(press(TileKey::Activate), None);
        assert_eq!(press(TileKey::Back), Some(ItemAction::Back));
        assert_eq!(focus.selected(), Some("a"));
    }

    #[test]
    fn the_root_and_nothing_selected() {
        let document = tiles(Some("root"), 1);
        let mut focus = TileFocus::new(&document, "map").unwrap();
        // The whole area: no tile lies beside it, arrows never zoom.
        for key in [TileKey::Left, TileKey::Right, TileKey::Up, TileKey::Down] {
            assert_eq!(action(focus.handle(&document, key)), None);
        }
        let document = tiles(None, 1);
        let mut focus = TileFocus::new(&document, "map").unwrap();
        assert_eq!(action(focus.handle(&document, TileKey::Activate)), None);
        assert_eq!(
            action(focus.handle(&document, TileKey::Down)),
            Some(ItemAction::Select("root".into()))
        );
    }

    #[test]
    fn tile_selection_follows_the_host_once_and_keeps_its_own_otherwise() {
        let document = tiles(Some("a"), 1);
        let mut focus = TileFocus::new(&document, "map").unwrap();
        focus.handle(&document, TileKey::Right);
        assert_eq!(focus.selected(), Some("c"));
        focus.rebase(&tiles(Some("a"), 2));
        assert_eq!(focus.selected(), Some("c"));
        focus.rebase(&tiles(Some("b"), 3));
        assert_eq!(focus.selected(), Some("b"));
    }

    #[test]
    fn enter_never_activates_a_focus_not_yet_drawn() {
        let rows = [("a", 0, false, false), ("b", 0, false, false)];
        let first = tree(&rows, 0, 2, 1, None);
        let mut focus = ListFocus::new(&first, "t").unwrap();
        // Not drawn at all yet.
        assert_eq!(action(focus.handle(&first, ListKey::Activate, 1)), None);
        focus.shown();
        assert_eq!(
            action(focus.handle(&first, ListKey::Activate, 1)),
            Some(ItemAction::Activate("a".into()))
        );
        // The host moves focus in a revision; Enter right after it does
        // nothing until the new focus is drawn.
        let moved = tree(&rows, 0, 2, 2, Some("b"));
        focus.rebase(&moved);
        assert_eq!(focus.focused_item(), Some("b"));
        assert_eq!(action(focus.handle(&moved, ListKey::Activate, 1)), None);
        focus.shown();
        assert_eq!(
            action(focus.handle(&moved, ListKey::Activate, 1)),
            Some(ItemAction::Activate("b".into()))
        );
        // A key queued before the redraw: Up then Enter.
        focus.handle(&moved, ListKey::Up, 1);
        assert_eq!(action(focus.handle(&moved, ListKey::Activate, 1)), None);
        // A gone item replaced by the row at its position: not activated
        // either.
        focus.handle(&moved, ListKey::Down, 1);
        focus.shown();
        let gone = tree(
            &[("a", 0, false, false), ("c", 0, false, false)],
            0,
            2,
            3,
            None,
        );
        focus.rebase(&gone);
        assert_eq!(focus.focused_item(), Some("c"));
        assert_eq!(action(focus.handle(&gone, ListKey::Activate, 1)), None);
    }

    #[test]
    fn a_tile_selected_by_the_host_is_not_activated_before_drawn() {
        let document = tiles(Some("a"), 1);
        let mut focus = TileFocus::new(&document, "map").unwrap();
        focus.shown();
        assert_eq!(
            action(focus.handle(&document, TileKey::Activate)),
            Some(ItemAction::Activate("a".into()))
        );
        let moved = tiles(Some("b"), 2);
        focus.rebase(&moved);
        assert_eq!(action(focus.handle(&moved, TileKey::Activate)), None);
        focus.shown();
        assert_eq!(
            action(focus.handle(&moved, TileKey::Activate)),
            Some(ItemAction::Activate("b".into()))
        );
    }

    #[test]
    fn every_revision_is_undrawn_until_shown() {
        let rows = [("a", 0, false, false), ("b", 0, false, false)];
        let first = tree(&rows, 0, 2, 1, None);
        let mut focus = ListFocus::new(&first, "t").unwrap();
        focus.shown();
        // Same item focused, but its cells may have changed.
        let next = tree(&rows, 0, 2, 2, None);
        focus.rebase(&next);
        assert_eq!(focus.focused_item(), Some("a"));
        assert_eq!(action(focus.handle(&next, ListKey::Activate, 1)), None);
        focus.shown();
        assert_eq!(
            action(focus.handle(&next, ListKey::Activate, 1)),
            Some(ItemAction::Activate("a".into()))
        );
        let document = tiles(Some("a"), 1);
        let mut tile = TileFocus::new(&document, "map").unwrap();
        tile.shown();
        let next = tiles(Some("a"), 2);
        tile.rebase(&next);
        assert_eq!(tile.selected(), Some("a"));
        assert_eq!(action(tile.handle(&next, TileKey::Activate)), None);
        tile.shown();
        assert_eq!(
            action(tile.handle(&next, TileKey::Activate)),
            Some(ItemAction::Activate("a".into()))
        );
    }

    #[test]
    fn a_pointer_selects_a_held_row_or_tile_and_activates_only_once_drawn() {
        let document = flat(0, 10, 1000, 1);
        let mut focus = ListFocus::new(&document, "t").unwrap();
        focus.shown();
        assert_eq!(
            action(focus.focus(&document, "r4")),
            Some(ItemAction::Select("r4".into()))
        );
        assert_eq!(focus.position(), Some(4));
        // Already focused, or not held: nothing.
        assert_eq!(focus.focus(&document, "r4"), None);
        assert_eq!(focus.focus(&document, "r500"), None);
        assert_eq!(focus.focused_item(), Some("r4"));
        // A double click's second click before the draw: not activated.
        assert_eq!(focus.handle(&document, ListKey::Activate, 5), None);
        focus.shown();
        assert_eq!(
            action(focus.handle(&document, ListKey::Activate, 5)),
            Some(ItemAction::Activate("r4".into()))
        );

        let document = tiles(Some("a"), 1);
        let mut tile = TileFocus::new(&document, "map").unwrap();
        tile.shown();
        assert_eq!(
            action(tile.select(&document, "d")),
            Some(ItemAction::Select("d".into()))
        );
        assert_eq!(tile.select(&document, "d"), None);
        assert_eq!(tile.select(&document, "nowhere"), None);
        assert_eq!(tile.selected(), Some("d"));
        assert_eq!(tile.handle(&document, TileKey::Activate), None);
        tile.shown();
        assert_eq!(
            action(tile.handle(&document, TileKey::Activate)),
            Some(ItemAction::Activate("d".into()))
        );
    }
}
