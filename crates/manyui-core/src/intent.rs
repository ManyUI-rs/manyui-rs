//! Intents on the items of a tree, table or tiles (MUI-024 to MUI-029), and
//! their check against the document shown (MUI-027). Nothing here executes
//! an intent: the application decides, after its own checks.
use alloc::string::String;

use crate::{Document, LinkTarget, PageStep, SortDirection, StandardCommand, Widget, WINDOW_ROWS};

/// An action on a collection, made against one revision of one screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemIntent {
    pub screen_id: String,
    /// The revision shown when the intent was made, `None` for a document
    /// without revisions.
    pub revision: Option<u64>,
    /// The widget ID of the tree, table, tiles, link, filter or pager.
    pub widget: String,
    pub action: ItemAction,
}

/// What an item intent asks. An application decides on each action.
///
/// More actions may come (MUI-069): match with a wildcard arm that fails
/// closed, refusing an action it does not know.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemAction {
    /// Focus reached an item (a row or a tile). Host state, such as a details
    /// panel; it changes nothing else.
    Select(String),
    /// Open an item: a directory in a tree, a frame in tiles (zoom in).
    Activate(String),
    /// Expand or collapse an expandable tree row (MUI-024).
    Toggle(String),
    /// Focus the parent of a held tree row, which the window may not hold:
    /// the host reveals it and sets the tree's `focused`.
    Parent(String),
    /// Sort a table by one column (MUI-025).
    Sort {
        column: usize,
        direction: SortDirection,
    },
    /// Rows at absolute positions `first..first + count` of a windowed tree
    /// or table are needed (MUI-026).
    Need { first: u64, count: u32 },
    /// Leave the current tiles level (zoom out). The host ignores it at the
    /// top level. Also the standard command Back of a tree, table or tiles
    /// that declares it (MUI-068 SC-03), such as a file manager's previous
    /// folder.
    Back,
    /// The standard command Forward of a tree, table or tiles that
    /// declares it (MUI-068 SC-03).
    Forward,
    /// Follow a link to a route of the console (MUI-046).
    Follow,
    /// Choose a filter's option (MUI-046).
    Filter(String),
    /// Move a pager (MUI-046).
    Page(PageStep),
}

/// Why an item intent does not apply to the document shown. The application
/// must reject such an intent, never apply it to another screen, revision or
/// item (MUI-003, MUI-027).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentError {
    /// Made on another screen instance.
    StaleScreen,
    /// Made on another revision of this screen; for a split intent, on a
    /// revision this document cannot follow (MUI-070 LR-27).
    StaleRevision,
    /// No tree, table or tiles with this widget ID; for a split intent, no
    /// region with this group ID (MUI-070).
    UnknownWidget,
    /// This widget kind has no such action (toggling a table, sorting a
    /// tree, going back from a list, resizing `Main` or `Toolbar`).
    UnsupportedAction,
    /// The item is not held by this revision: not in the window shown, or
    /// not a tile.
    UnknownItem,
    /// Toggling a row that is not expandable.
    NotExpandable,
    /// Asking for the parent of a row at depth 0.
    NoParent,
    /// A sort column beyond the table's columns.
    UnknownColumn,
    /// A need on a collection that is not windowed, empty, longer than
    /// [`WINDOW_ROWS`], or beyond its total.
    InvalidRange,
    /// An edit of a text entry or text area that is disabled (MUI-048,
    /// MUI-059), or a host
    /// command (MUI-061 IA-03) or a standard command (MUI-068 SC-03) that
    /// is declared disabled.
    Disabled,
    /// An insert that is empty, longer than [`crate::MAX_INSERT_BYTES`]
    /// ([`crate::MAX_AREA_INSERT_BYTES`] into a text area), or holds a
    /// control, line or paragraph separator (LF excepted, into a text
    /// area).
    InvalidText,
    /// No longer produced since MUI-057: an insert may hold right-to-left
    /// text (UT-06). Kept so that matches on it still build.
    Direction,
    /// A caret position beyond the value or inside a grapheme cluster.
    InvalidCaret,
    /// A host command that the widget does not declare (MUI-061 IA-03).
    UnknownCommand,
    /// A standard command that the widget does not declare (MUI-068
    /// SC-03). One it declares disabled is [`Self::Disabled`].
    StandardNotDeclared,
    /// A command target that the command does not take: the widget for a
    /// host command, Copy or Cut, an item for Paste or Undo (MUI-068 CM-04,
    /// SC-03).
    UnsupportedTarget,
    /// A host command outside the command set declared for the item
    /// (MUI-061 IA-02, [`Document::with_item_command_set`]): declared by
    /// the widget and enabled, but not one that applies to this item.
    NotApplicable,
    /// A split intent's width is 0 (MUI-070 LR-27,
    /// [`Document::check_split_intent`]).
    InvalidWidth,
    /// An edit of MUI-059's stage 2, undo, redo or a caret move that
    /// extends a selection ([`crate::TextEdit::is_stage_two`]), which this
    /// version does not accept yet, in a text area as in a text entry
    /// (TA-59).
    NotYetSupported,
}

impl Document {
    /// Check an item intent against this document, the one shown: same
    /// screen and revision, a collection that holds the item named, an action
    /// that widget supports. A frontend checks before emitting, and the
    /// application checks again on receipt.
    ///
    /// Back and Forward on a widget that declares them as standard commands
    /// (MUI-068 SC-03) pass while enabled, and are
    /// [`IntentError::Disabled`] otherwise.
    pub fn check_item_intent(&self, intent: &ItemIntent) -> Result<(), IntentError> {
        if intent.screen_id != self.screen_id() {
            return Err(IntentError::StaleScreen);
        }
        if intent.revision != self.revision() {
            return Err(IntentError::StaleRevision);
        }
        // Collections are never in the footer (`CollectionInFooter`).
        let widget = self
            .entries()
            .into_iter()
            .map(|entry| entry.widget)
            .find(|widget| {
                matches!(
                    widget,
                    Widget::Tree { .. }
                        | Widget::Table { .. }
                        | Widget::Tiles { .. }
                        | Widget::Link { .. }
                        | Widget::Filter { .. }
                        | Widget::Pager { .. }
                ) && widget.id() == intent.widget
            })
            .ok_or(IntentError::UnknownWidget)?;
        // A widget that declares Back or Forward (MUI-068 SC-03) takes it
        // while enabled; without the mark, tiles take Back as before.
        let declared = match intent.action {
            ItemAction::Back => self.standard_command(&intent.widget, StandardCommand::Back),
            ItemAction::Forward => self.standard_command(&intent.widget, StandardCommand::Forward),
            _ => None,
        };
        if let Some(declared) = declared {
            return if declared.enabled {
                Ok(())
            } else {
                Err(IntentError::Disabled)
            };
        }
        match (&intent.action, widget) {
            (ItemAction::Select(item) | ItemAction::Activate(item), _) => {
                if !holds_item(widget, item) {
                    return Err(IntentError::UnknownItem);
                }
            }
            (ItemAction::Toggle(item), Widget::Tree { rows, .. }) => {
                let row = rows
                    .iter()
                    .find(|row| row.id == *item)
                    .ok_or(IntentError::UnknownItem)?;
                if !row.expandable {
                    return Err(IntentError::NotExpandable);
                }
            }
            (ItemAction::Parent(item), Widget::Tree { rows, .. }) => {
                let row = rows
                    .iter()
                    .find(|row| row.id == *item)
                    .ok_or(IntentError::UnknownItem)?;
                if row.depth == 0 {
                    return Err(IntentError::NoParent);
                }
            }
            (ItemAction::Sort { column, .. }, Widget::Table { columns, .. }) => {
                if *column >= columns.len() {
                    return Err(IntentError::UnknownColumn);
                }
            }
            (
                ItemAction::Need { first, count },
                Widget::Tree { window, .. } | Widget::Table { window, .. },
            ) => {
                let window = window.ok_or(IntentError::InvalidRange)?;
                let count = u64::from(*count);
                let within = first
                    .checked_add(count)
                    .is_some_and(|end| end <= window.total);
                if count == 0 || count > WINDOW_ROWS as u64 || !within {
                    return Err(IntentError::InvalidRange);
                }
            }
            (ItemAction::Back, Widget::Tiles { .. })
            | (
                ItemAction::Follow,
                Widget::Link {
                    target: LinkTarget::Route(_),
                    ..
                },
            ) => {}
            (ItemAction::Filter(option), Widget::Filter { options, .. }) => {
                if !options.iter().any(|known| known.id == *option) {
                    return Err(IntentError::UnknownItem);
                }
            }
            (ItemAction::Page(step), Widget::Pager { previous, next, .. }) => {
                let allowed = match step {
                    PageStep::Previous => *previous,
                    PageStep::Next => *next,
                };
                if !allowed {
                    return Err(IntentError::UnsupportedAction);
                }
            }
            _ => return Err(IntentError::UnsupportedAction),
        }
        Ok(())
    }
}

/// Whether the tree, table or tiles `widget` holds the item `item` in the
/// revision shown: a row of its window, or a tile.
pub(crate) fn holds_item(widget: &Widget, item: &str) -> bool {
    match widget {
        Widget::Tree { rows, .. } => rows.iter().any(|row| row.id == item),
        Widget::Table { rows, .. } => rows.iter().any(|row| row.id == item),
        Widget::Tiles { tiles, .. } => tiles.iter().any(|tile| tile.id == item),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Align, Column, Shading, Tile, Tone, TreeRow, Window};

    fn document() -> Document {
        let column = Column {
            header: "Name".into(),
            align: Align::Start,
        };
        let row = |id: &str, depth, expandable| TreeRow {
            id: id.into(),
            depth,
            expandable,
            expanded: expandable,
            cells: vec![id.into()],
        };
        Document::new(
            "scan".into(),
            "Scan".into(),
            Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![
                    Widget::Tiles {
                        id: "map".into(),
                        equivalent: "tree".into(),
                        tiles: vec![Tile {
                            id: "docs".into(),
                            x: 0,
                            y: 0,
                            w: 10_000,
                            h: 10_000,
                            tone: Tone::Neutral,
                            depth: 0,
                            frame: false,
                            label: None,
                            detail: None,
                        }],
                        selected: None,
                        shading: Shading::Flat,
                        fallback: String::new(),
                    },
                    Widget::Tree {
                        id: "tree".into(),
                        columns: vec![column.clone()],
                        rows: vec![row("docs", 0, true), row("a.txt", 1, false)],
                        window: Some(Window {
                            offset: 0,
                            total: 100,
                        }),
                        ancestors: Vec::new(),
                        focused: None,
                    },
                    Widget::Table {
                        id: "table".into(),
                        columns: vec![column],
                        sort: None,
                        rows: vec![crate::TableRow {
                            id: "docs".into(),
                            cells: vec!["docs".into()],
                        }],
                        window: None,
                        focused: None,
                    },
                    Widget::Text {
                        id: "note".into(),
                        text: "Scanning".into(),
                    },
                ],
            },
        )
        .unwrap()
        .with_revision(7)
    }

    fn intent(widget: &str, action: ItemAction) -> ItemIntent {
        ItemIntent {
            screen_id: "scan".into(),
            revision: Some(7),
            widget: widget.into(),
            action,
        }
    }

    #[test]
    fn valid_intents_pass() {
        let document = document();
        for intent in [
            intent("tree", ItemAction::Select("a.txt".into())),
            intent("tree", ItemAction::Activate("docs".into())),
            intent("tree", ItemAction::Toggle("docs".into())),
            intent("tree", ItemAction::Parent("a.txt".into())),
            intent(
                "tree",
                ItemAction::Need {
                    first: 2,
                    count: 98,
                },
            ),
            intent(
                "table",
                ItemAction::Sort {
                    column: 0,
                    direction: SortDirection::Descending,
                },
            ),
            intent("map", ItemAction::Select("docs".into())),
            intent("map", ItemAction::Activate("docs".into())),
            intent("map", ItemAction::Back),
        ] {
            assert_eq!(document.check_item_intent(&intent), Ok(()), "{intent:?}");
        }
    }

    #[test]
    fn another_screen_or_revision_is_stale() {
        let document = document();
        let mut other = intent("tree", ItemAction::Select("docs".into()));
        other.screen_id = "other".into();
        assert_eq!(
            document.check_item_intent(&other),
            Err(IntentError::StaleScreen)
        );
        for revision in [Some(6), Some(8), None] {
            let mut old = intent("tree", ItemAction::Select("docs".into()));
            old.revision = revision;
            assert_eq!(
                document.check_item_intent(&old),
                Err(IntentError::StaleRevision)
            );
        }
    }

    #[test]
    fn widgets_items_and_actions_must_exist() {
        let document = document();
        for (intent, error) in [
            (
                intent("note", ItemAction::Select("docs".into())),
                IntentError::UnknownWidget,
            ),
            (
                intent("nothing", ItemAction::Back),
                IntentError::UnknownWidget,
            ),
            // An item not in the window shown, even if the host knows it.
            (
                intent("tree", ItemAction::Select("b.txt".into())),
                IntentError::UnknownItem,
            ),
            (
                intent("map", ItemAction::Activate("a.txt".into())),
                IntentError::UnknownItem,
            ),
            (
                intent("tree", ItemAction::Toggle("b.txt".into())),
                IntentError::UnknownItem,
            ),
            (
                intent("tree", ItemAction::Toggle("a.txt".into())),
                IntentError::NotExpandable,
            ),
            (
                intent("tree", ItemAction::Parent("b.txt".into())),
                IntentError::UnknownItem,
            ),
            (
                intent("tree", ItemAction::Parent("docs".into())),
                IntentError::NoParent,
            ),
            (
                intent("table", ItemAction::Parent("docs".into())),
                IntentError::UnsupportedAction,
            ),
            (
                intent("table", ItemAction::Toggle("docs".into())),
                IntentError::UnsupportedAction,
            ),
            (
                intent(
                    "tree",
                    ItemAction::Sort {
                        column: 0,
                        direction: SortDirection::Ascending,
                    },
                ),
                IntentError::UnsupportedAction,
            ),
            (
                intent("tree", ItemAction::Back),
                IntentError::UnsupportedAction,
            ),
            (
                intent(
                    "table",
                    ItemAction::Sort {
                        column: 1,
                        direction: SortDirection::Ascending,
                    },
                ),
                IntentError::UnknownColumn,
            ),
        ] {
            assert_eq!(
                document.check_item_intent(&intent),
                Err(error),
                "{intent:?}"
            );
        }
    }

    #[test]
    fn needs_stay_within_the_total_and_a_window() {
        let document = document();
        for (widget, first, count) in [
            ("tree", 0, 0),
            ("tree", 99, 2),
            ("tree", u64::MAX, 1),
            ("tree", 0, WINDOW_ROWS as u32 + 1),
            // Not windowed: every row is already held.
            ("table", 0, 1),
        ] {
            assert_eq!(
                document.check_item_intent(&intent(widget, ItemAction::Need { first, count })),
                Err(IntentError::InvalidRange),
                "{widget} {first} {count}"
            );
        }
        assert_eq!(
            document.check_item_intent(&intent("map", ItemAction::Need { first: 0, count: 1 })),
            Err(IntentError::UnsupportedAction)
        );
    }
}
