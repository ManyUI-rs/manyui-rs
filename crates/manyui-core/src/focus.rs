//! Toolkit-independent focus for a tree or table (MUI-022, MUI-026,
//! MUI-027): keys move focus over absolute row positions, ask for rows the
//! window does not hold, and follow the host across revisions. It emits
//! intents and executes nothing.
use crate::{
    Document, ItemAction, ItemIntent, Sort, SortDirection, TableRow, TreeRow, Widget, Window,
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

    /// Follow a new revision of the screen (MUI-027), in order:
    /// - a host `focused` that changed from the previous revision;
    /// - the position a `Need` asked for, if now held (beyond a shrunken
    ///   total, the last row);
    /// - the focused item, by ID;
    /// - the row now at the same absolute position;
    /// - none.
    ///
    /// Nothing is emitted or activated.
    pub fn rebase(&mut self, document: &Document) {
        let Some(rows) = Rows::of(document, &self.widget) else {
            self.item = None;
            self.position = None;
            self.pending = None;
            self.host = None;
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
        if !host_changed && pending.is_some_and(|target| rows.id_at(target).is_none()) {
            self.pending = pending;
        }
        self.position = item.and_then(|item| rows.position_of(item));
        self.item = item.map(str::to_owned);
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
            ListKey::Activate => return self.item.clone().map(ItemAction::Activate),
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
        let activate = focus.handle(&document, ListKey::Activate, 1).unwrap();
        assert!(!activate.supersedes(&second));
        assert!(!second.supersedes(&activate));
    }
}
