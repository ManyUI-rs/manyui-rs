//! A small ordered widget tree, independent of presentation and execution.
use std::collections::HashSet;

use crate::collections::{
    check_focused, check_table, check_tiles, check_tree, CollectionProblem, Column, Shading, Sort,
    TableRow, Tile, TreeRow, Window,
};
use crate::{Choice, Screen};

/// A public display value. Absence and an unknown value are distinct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    Known(String),
    Unknown,
    NotProvided,
}

/// A check outcome; a skipped check is not a successful check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Passed,
    Failed,
    Skipped,
    Pending,
}

/// Localized labels supplied by the embedding application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Labels<'a> {
    pub unknown: &'a str,
    pub not_provided: &'a str,
    pub passed: &'a str,
    pub failed: &'a str,
    pub skipped: &'a str,
    pub pending: &'a str,
    pub unavailable: &'a str,
    /// Prefix that keeps a warning distinguishable without colour.
    pub warning: &'a str,
}

impl Labels<'static> {
    pub const fn english() -> Self {
        Self {
            unknown: "unknown",
            not_provided: "not provided",
            passed: "passed",
            failed: "failed",
            skipped: "skipped",
            pending: "pending",
            unavailable: "unavailable",
            warning: "Warning",
        }
    }
}

impl FieldValue {
    pub fn display<'a>(&'a self, labels: &'a Labels<'_>) -> &'a str {
        match self {
            Self::Known(value) => value,
            Self::Unknown => labels.unknown,
            Self::NotProvided => labels.not_provided,
        }
    }
}

/// `done/total unit`, or `done unit` without a total.
pub fn progress_amount(done: u64, total: Option<u64>, unit: Option<&str>) -> String {
    let total = total.map_or(String::new(), |t| format!("/{t}"));
    match unit {
        Some(unit) if !unit.is_empty() => format!("{done}{total} {unit}"),
        _ => format!("{done}{total}"),
    }
}

impl CheckState {
    pub fn display<'a>(self, labels: &'a Labels<'_>) -> &'a str {
        match self {
            Self::Passed => labels.passed,
            Self::Failed => labels.failed,
            Self::Skipped => labels.skipped,
            Self::Pending => labels.pending,
        }
    }
}

/// One node. Groups preserve child order; only choices can be selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Widget {
    Group {
        id: String,
        label: String,
        children: Vec<Widget>,
    },
    Text {
        id: String,
        text: String,
    },
    /// Secondary text, such as examples or plan steps: renderers that can
    /// de-emphasise it do so without colour (the TUI uses the dim attribute,
    /// which survives monochrome); others print it as plain text.
    Muted {
        id: String,
        text: String,
    },
    /// Text that must stay distinguishable, such as data that will be erased.
    /// Renderers prefix it with `Labels::warning` so it survives without colour.
    Warning {
        id: String,
        text: String,
    },
    /// Public information only: product adapters must exclude secrets.
    Field {
        id: String,
        label: String,
        value: FieldValue,
    },
    /// A status provided by the product, not inferred from rendering.
    Check {
        id: String,
        label: String,
        state: CheckState,
    },
    Choice(Choice),
    /// Placeholder for content shown on screen only. The document never holds
    /// that content; a [`crate::PrivateView`] pairs the slot with it.
    Slot {
        id: String,
    },
    /// Measured progress, such as paths copied. `total` is absent when unknown.
    Progress {
        id: String,
        label: String,
        done: u64,
        total: Option<u64>,
        unit: Option<String>,
    },
    /// A step of a running operation and its state. Text renderers mark it
    /// `[ ]`, `[x]` or `[!]`; a failed step is drawn like a warning.
    Step {
        id: String,
        label: String,
        state: StepState,
    },
    /// Time elapsed in a running operation. While `running`, text renderers
    /// draw an activity indicator from `frame`, which the product advances
    /// (`| / - \`); a graphical renderer may animate its own.
    Elapsed {
        id: String,
        label: String,
        seconds: u64,
        running: bool,
        frame: u8,
    },
    /// Rows of a hierarchy in display order (MUI-024), possibly a window of
    /// a longer one (MUI-026). `ancestors` are the public labels of the first
    /// held row's ancestors, outermost first, for a path header.
    Tree {
        id: String,
        columns: Vec<Column>,
        rows: Vec<TreeRow>,
        window: Option<Window>,
        ancestors: Vec<String>,
        /// The row the host puts focus on, if any (MUI-027): set it to
        /// move focus (a tile selected, back from a zoom, a collapsed
        /// ancestor). A frontend follows it when it changes from the
        /// previous revision, and otherwise keeps focus by item ID.
        focused: Option<String>,
    },
    /// Rows under column headers, sorted by at most one column (MUI-025).
    Table {
        id: String,
        columns: Vec<Column>,
        sort: Option<Sort>,
        rows: Vec<TableRow>,
        window: Option<Window>,
        /// The row the host puts focus on, if any, as for a tree.
        focused: Option<String>,
    },
    /// A treemap (MUI-028). `equivalent` names the tree or table of the same
    /// document listing the same items, for anyone who cannot use the
    /// drawing. `fallback` is public text a renderer that does not draw
    /// tiles (line mode, MUI-031) prints in their place, such as "Treemap
    /// not shown; the same entries are listed below"; it may be empty.
    Tiles {
        id: String,
        equivalent: String,
        tiles: Vec<Tile>,
        selected: Option<String>,
        shading: Shading,
        fallback: String,
    },
}

/// The state of a [`Widget::Step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Started,
    Done,
    Failed,
}

impl StepState {
    /// The text mark: `[ ]`, `[x]` or `[!]`.
    pub fn mark(self) -> &'static str {
        match self {
            Self::Started => "[ ]",
            Self::Done => "[x]",
            Self::Failed => "[!]",
        }
    }
}

/// The text of an elapsed time, as `label: m:ss`, preceded by an activity
/// indicator (`| / - \`, chosen by `frame`) while running.
pub fn elapsed_text(label: &str, seconds: u64, running: bool, frame: u8) -> String {
    let time = format!("{label}: {}:{:02}", seconds / 60, seconds % 60);
    if running {
        let spinner = ['|', '/', '-', '\\'][usize::from(frame % 4)];
        format!("{spinner} {time}")
    } else {
        time
    }
}

impl Widget {
    /// The widget ID (a choice's ID for a choice).
    pub fn id(&self) -> &str {
        match self {
            Self::Group { id, .. }
            | Self::Text { id, .. }
            | Self::Muted { id, .. }
            | Self::Warning { id, .. }
            | Self::Field { id, .. }
            | Self::Check { id, .. }
            | Self::Progress { id, .. }
            | Self::Step { id, .. }
            | Self::Elapsed { id, .. }
            | Self::Tree { id, .. }
            | Self::Table { id, .. }
            | Self::Tiles { id, .. }
            | Self::Slot { id } => id,
            Self::Choice(choice) => &choice.id,
        }
    }
}

/// Why a document cannot be constructed.
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub enum DocumentError {
    EmptyScreenId,
    EmptyWidgetId,
    DuplicateWidgetId,
    /// Footer content is always visible and informational; it cannot hold choices.
    ChoiceInFooter,
    /// A tree, table or tiles widget is invalid: the widget ID, the item ID
    /// when one is concerned (else empty), and the problem.
    InvalidCollection {
        widget: String,
        item: String,
        problem: CollectionProblem,
    },
    /// The revision of a changing document did not increase, or was dropped
    /// on the same screen.
    RevisionBackwards,
    /// Trees, tables and tiles cannot be in the footer, which is always
    /// shown whole.
    CollectionInFooter,
}

/// Host IDs in an error are public (MUI-018) but up to 8 KiB: `Debug`
/// shows at most this many bytes of each, then their length.
const ERROR_ID_BYTES: usize = 64;

struct ShortId<'a>(&'a str);

impl std::fmt::Debug for ShortId<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.len() <= ERROR_ID_BYTES {
            return std::fmt::Debug::fmt(self.0, f);
        }
        let mut end = ERROR_ID_BYTES;
        while !self.0.is_char_boundary(end) {
            end -= 1;
        }
        write!(f, "{:?}… ({} bytes)", &self.0[..end], self.0.len())
    }
}

impl std::fmt::Debug for DocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyScreenId => f.write_str("EmptyScreenId"),
            Self::EmptyWidgetId => f.write_str("EmptyWidgetId"),
            Self::DuplicateWidgetId => f.write_str("DuplicateWidgetId"),
            Self::ChoiceInFooter => f.write_str("ChoiceInFooter"),
            Self::InvalidCollection {
                widget,
                item,
                problem,
            } => f
                .debug_struct("InvalidCollection")
                .field("widget", &ShortId(widget))
                .field("item", &ShortId(item))
                .field("problem", problem)
                .finish(),
            Self::RevisionBackwards => f.write_str("RevisionBackwards"),
            Self::CollectionInFooter => f.write_str("CollectionInFooter"),
        }
    }
}

/// A validated, read-only public document. Screen IDs identify instances, not types.
///
/// This type is not a secret container: source adapters must omit passwords,
/// one-time recovery keys and other sensitive content before construction.
/// Its `Debug` output includes public labels and values.
#[derive(Clone, PartialEq, Eq)]
pub struct Document {
    screen_id: String,
    title: String,
    root: Widget,
    footer: Vec<Widget>,
    revision: Option<u64>,
}

/// As derived, with the revision only when there is one, so that a document
/// without one prints as before revisions existed.
impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("Document");
        out.field("screen_id", &self.screen_id)
            .field("title", &self.title)
            .field("root", &self.root)
            .field("footer", &self.footer);
        if let Some(revision) = &self.revision {
            out.field("revision", revision);
        }
        out.finish()
    }
}

/// A node in preorder, with its depth relative to the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub depth: usize,
    pub widget: &'a Widget,
}

impl Document {
    /// Reject empty or ambiguous IDs across all widget kinds before projection.
    pub fn new(screen_id: String, title: String, root: Widget) -> Result<Self, DocumentError> {
        if screen_id.is_empty() {
            return Err(DocumentError::EmptyScreenId);
        }
        validate_ids(std::iter::once(&root))?;
        Ok(Self {
            screen_id,
            title,
            root,
            footer: Vec::new(),
            revision: None,
        })
    }

    /// Mark this document as revision `revision` of a screen that changes
    /// while shown (MUI-027); the screen ID stays the same.
    pub fn with_revision(mut self, revision: u64) -> Self {
        self.revision = Some(revision);
        self
    }

    /// The revision, for a document that changes while shown.
    pub fn revision(&self) -> Option<u64> {
        self.revision
    }

    /// Check that `next` may follow this document on the same screen: its
    /// revision must increase (MUI-027), so that two different documents
    /// never share one; the same document may be sent again. A screen may
    /// start changing (no revision, then one) but not stop: dropping the
    /// revision would let intents made on any revision through. Another
    /// screen starts afresh.
    pub fn check_next_revision(&self, next: &Document) -> Result<(), DocumentError> {
        if self.screen_id != next.screen_id {
            return Ok(());
        }
        match (self.revision, next.revision) {
            (Some(_), None) => Err(DocumentError::RevisionBackwards),
            (Some(current), Some(following))
                if following < current || (following == current && self != next) =>
            {
                Err(DocumentError::RevisionBackwards)
            }
            _ => Ok(()),
        }
    }

    /// Add content that renderers keep visible below the body, such as an
    /// input line, refused-answer feedback or key hints. IDs stay unique
    /// across the whole document; choices are not allowed in the footer.
    pub fn with_footer(mut self, footer: Vec<Widget>) -> Result<Self, DocumentError> {
        let mut pending: Vec<&Widget> = footer.iter().collect();
        while let Some(node) = pending.pop() {
            match node {
                Widget::Choice(_) => return Err(DocumentError::ChoiceInFooter),
                Widget::Tree { .. } | Widget::Table { .. } | Widget::Tiles { .. } => {
                    return Err(DocumentError::CollectionInFooter)
                }
                Widget::Group { children, .. } => pending.extend(children.iter()),
                _ => {}
            }
        }
        validate_ids(std::iter::once(&self.root).chain(footer.iter()))?;
        self.footer = footer;
        Ok(self)
    }

    pub fn footer(&self) -> &[Widget] {
        &self.footer
    }

    /// Body nodes to display, in preorder. A group with an empty label is
    /// purely structural: it produces no row and adds no indentation.
    pub fn display_entries(&self) -> Vec<Entry<'_>> {
        display(std::slice::from_ref(&self.root))
    }

    /// Footer nodes to display, with the same rule as `display_entries`.
    pub fn footer_entries(&self) -> Vec<Entry<'_>> {
        display(&self.footer)
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The root widget of the body.
    pub fn root(&self) -> &Widget {
        &self.root
    }
    pub fn screen_id(&self) -> &str {
        &self.screen_id
    }

    /// Visit every node in document order without depending on a UI toolkit.
    pub fn entries(&self) -> Vec<Entry<'_>> {
        let mut result = Vec::new();
        let mut pending = vec![(&self.root, 0)];
        while let Some((widget, depth)) = pending.pop() {
            result.push(Entry { depth, widget });
            if let Widget::Group { children, .. } = widget {
                pending.extend(children.iter().rev().map(|child| (child, depth + 1)));
            }
        }
        result
    }

    /// Project the document's choices to the existing selection interaction.
    pub fn choice_screen(&self) -> Screen {
        Screen {
            id: self.screen_id.clone(),
            title: self.title.clone(),
            choices: self
                .entries()
                .into_iter()
                .filter_map(|entry| match entry.widget {
                    Widget::Choice(choice) => Some(choice.clone()),
                    Widget::Group { .. }
                    | Widget::Text { .. }
                    | Widget::Muted { .. }
                    | Widget::Warning { .. }
                    | Widget::Field { .. }
                    | Widget::Check { .. }
                    | Widget::Progress { .. }
                    | Widget::Step { .. }
                    | Widget::Elapsed { .. }
                    | Widget::Tree { .. }
                    | Widget::Table { .. }
                    | Widget::Tiles { .. }
                    | Widget::Slot { .. } => None,
                })
                .collect(),
        }
    }
}

fn validate_ids<'a>(roots: impl Iterator<Item = &'a Widget>) -> Result<(), DocumentError> {
    let mut ids = HashSet::new();
    let mut collections = HashSet::new();
    let mut tiles = Vec::new();
    let mut pending: Vec<&Widget> = roots.collect();
    while let Some(node) = pending.pop() {
        if node.id().is_empty() {
            return Err(DocumentError::EmptyWidgetId);
        }
        if !ids.insert(node.id()) {
            return Err(DocumentError::DuplicateWidgetId);
        }
        let invalid =
            |(problem, item): (CollectionProblem, String)| DocumentError::InvalidCollection {
                widget: node.id().to_owned(),
                item,
                problem,
            };
        match node {
            Widget::Group { children, .. } => pending.extend(children.iter()),
            Widget::Tree {
                columns,
                rows,
                window,
                ancestors,
                focused,
                ..
            } => {
                check_tree(columns, rows, window.as_ref(), ancestors).map_err(invalid)?;
                check_focused(focused.as_deref(), rows.iter().map(|row| row.id.as_str()))
                    .map_err(invalid)?;
                collections.insert(node.id());
            }
            Widget::Table {
                columns,
                sort,
                rows,
                window,
                focused,
                ..
            } => {
                check_table(columns, sort.as_ref(), rows, window.as_ref()).map_err(invalid)?;
                check_focused(focused.as_deref(), rows.iter().map(|row| row.id.as_str()))
                    .map_err(invalid)?;
                collections.insert(node.id());
            }
            Widget::Tiles {
                tiles: list,
                selected,
                equivalent,
                ..
            } => {
                check_tiles(list, selected.as_deref()).map_err(invalid)?;
                tiles.push((node.id(), equivalent.as_str()));
            }
            _ => {}
        }
    }
    // A treemap is never the only way to reach its items (MUI-028).
    for (widget, equivalent) in tiles {
        if !collections.contains(equivalent) {
            return Err(DocumentError::InvalidCollection {
                widget: widget.to_owned(),
                item: String::new(),
                problem: CollectionProblem::Equivalent,
            });
        }
    }
    Ok(())
}

fn display(roots: &[Widget]) -> Vec<Entry<'_>> {
    let mut result = Vec::new();
    let mut pending: Vec<(&Widget, usize)> = roots.iter().rev().map(|w| (w, 0)).collect();
    while let Some((widget, depth)) = pending.pop() {
        let mut child_depth = depth;
        if let Widget::Group {
            label, children, ..
        } = widget
        {
            if !label.is_empty() {
                result.push(Entry { depth, widget });
                child_depth += 1;
            }
            pending.extend(children.iter().rev().map(|child| (child, child_depth)));
        } else {
            result.push(Entry { depth, widget });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, Interaction, Select};

    #[test]
    fn unlabelled_groups_are_structural_and_footer_excludes_choices() {
        let root = Widget::Group {
            id: "body".into(),
            label: String::new(),
            children: vec![
                Widget::Text {
                    id: "t".into(),
                    text: "Text".into(),
                },
                Widget::Group {
                    id: "list".into(),
                    label: String::new(),
                    children: vec![Widget::Choice(Choice {
                        id: "a".into(),
                        label: "A".into(),
                        enabled: true,
                    })],
                },
                Widget::Group {
                    id: "named".into(),
                    label: "Named".into(),
                    children: vec![Widget::Text {
                        id: "n".into(),
                        text: "Inner".into(),
                    }],
                },
            ],
        };
        let doc = Document::new("s".into(), "T".into(), root).unwrap();
        let shown: Vec<_> = doc
            .display_entries()
            .iter()
            .map(|e| (e.depth, e.widget.id()))
            .collect();
        assert_eq!(shown, [(0, "t"), (0, "a"), (0, "named"), (1, "n")]);
        let hint = Widget::Text {
            id: "hint".into(),
            text: "Enter: confirm".into(),
        };
        let doc = doc.with_footer(vec![hint.clone()]).unwrap();
        assert_eq!(doc.footer_entries().len(), 1);
        assert_eq!(doc.choice_screen().choices.len(), 1);
        assert_eq!(
            doc.clone().with_footer(vec![Widget::Text {
                id: "t".into(),
                text: "dup".into()
            }]),
            Err(DocumentError::DuplicateWidgetId)
        );
        assert_eq!(
            doc.with_footer(vec![Widget::Group {
                id: "g".into(),
                label: String::new(),
                children: vec![Widget::Choice(Choice {
                    id: "c".into(),
                    label: "C".into(),
                    enabled: true,
                })],
            }]),
            Err(DocumentError::ChoiceInFooter)
        );
    }

    fn tree() -> Widget {
        Widget::Group {
            id: "root".into(),
            label: "Actions".into(),
            children: vec![
                Widget::Text {
                    id: "description".into(),
                    text: "Read only".into(),
                },
                Widget::Group {
                    id: "nested".into(),
                    label: "Options".into(),
                    children: vec![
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
            ],
        }
    }

    #[test]
    fn ordered_tree_projects_only_choices_and_preserves_validation() {
        let document = Document::new("instance-1".into(), "Choose".into(), tree()).unwrap();
        let entries = document.entries();
        let ids: Vec<_> = entries.iter().map(|e| (e.depth, e.widget.id())).collect();
        assert_eq!(
            ids,
            [
                (0, "root"),
                (1, "description"),
                (1, "nested"),
                (2, "a"),
                (2, "b")
            ]
        );
        let mut interaction = Interaction::new(document.choice_screen()).unwrap();
        assert_eq!(
            interaction.select(&Select {
                screen_id: "instance-1".into(),
                choice_id: "description".into()
            }),
            Err(Error::UnknownChoice)
        );
        assert_eq!(
            interaction.select(&Select {
                screen_id: "instance-1".into(),
                choice_id: "b".into()
            }),
            Err(Error::DisabledChoice)
        );
        assert_eq!(
            interaction.select(&Select {
                screen_id: "old".into(),
                choice_id: "a".into()
            }),
            Err(Error::StaleScreen)
        );
        assert_eq!(
            interaction
                .select(&Select {
                    screen_id: "instance-1".into(),
                    choice_id: "a".into()
                })
                .unwrap()
                .choice_id,
            "a"
        );
    }

    #[test]
    fn rejects_empty_and_duplicate_ids_across_widget_kinds() {
        let duplicate = Widget::Group {
            id: "same".into(),
            label: "Group".into(),
            children: vec![Widget::Text {
                id: "same".into(),
                text: "Text".into(),
            }],
        };
        assert_eq!(
            Document::new("screen".into(), "Title".into(), duplicate),
            Err(DocumentError::DuplicateWidgetId)
        );
        let empty = Widget::Text {
            id: String::new(),
            text: "Text".into(),
        };
        assert_eq!(
            Document::new("screen".into(), "Title".into(), empty),
            Err(DocumentError::EmptyWidgetId)
        );
        assert_eq!(
            Document::new(String::new(), "Title".into(), tree()),
            Err(DocumentError::EmptyScreenId)
        );
    }

    #[test]
    fn informational_nodes_never_become_choices() {
        let doc = Document::new(
            "screen".into(),
            "Info".into(),
            Widget::Group {
                id: "root".into(),
                label: "Info".into(),
                children: vec![
                    Widget::Field {
                        id: "version".into(),
                        label: "Version".into(),
                        value: FieldValue::Unknown,
                    },
                    Widget::Check {
                        id: "verify".into(),
                        label: "Verify".into(),
                        state: CheckState::Skipped,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(doc.choice_screen().choices.len(), 0);
        let mut interaction = Interaction::new(doc.choice_screen()).unwrap();
        assert_eq!(
            interaction.select(&Select {
                screen_id: "screen".into(),
                choice_id: "verify".into()
            }),
            Err(Error::UnknownChoice)
        );
    }
}
