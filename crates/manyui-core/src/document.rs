//! A small ordered widget tree, independent of presentation and execution.
use std::collections::HashSet;

use crate::{Choice, Screen};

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
    Choice(Choice),
}

impl Widget {
    fn id(&self) -> &str {
        match self {
            Self::Group { id, .. } | Self::Text { id, .. } => id,
            Self::Choice(choice) => &choice.id,
        }
    }
}

/// Why a document cannot be constructed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentError {
    EmptyScreenId,
    EmptyWidgetId,
    DuplicateWidgetId,
}

/// A validated, read-only document. Screen IDs identify instances, not types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    screen_id: String,
    title: String,
    root: Widget,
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
        let mut ids = HashSet::new();
        let mut pending = vec![&root];
        while let Some(node) = pending.pop() {
            if node.id().is_empty() {
                return Err(DocumentError::EmptyWidgetId);
            }
            if !ids.insert(node.id()) {
                return Err(DocumentError::DuplicateWidgetId);
            }
            if let Widget::Group { children, .. } = node {
                pending.extend(children.iter());
            }
        }
        Ok(Self {
            screen_id,
            title,
            root,
        })
    }

    pub fn title(&self) -> &str {
        &self.title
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
                    Widget::Group { .. } | Widget::Text { .. } => None,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, Interaction, Select};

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
}
